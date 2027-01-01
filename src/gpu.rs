//! Direct3D 11 renderer (after the original saver's Metal one): draws the
//! character grid of a scene in one full-screen pass that looks every pixel
//! up in a glyph atlas.

use std::ffi::c_void;

use windows::core::{s, Interface, Result, PCSTR};
use windows::Win32::Foundation::{E_FAIL, HMODULE, HWND};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Factory, D2D1_FACTORY_OPTIONS, D2D1_FACTORY_TYPE_SINGLE_THREADED,
};
use windows::Win32::Graphics::Direct3D::Fxc::{D3DCompile, D3DCOMPILE_OPTIMIZATION_LEVEL3};
use windows::Win32::Graphics::Direct3D::{
    ID3DBlob, ID3DInclude, D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL,
    D3D_FEATURE_LEVEL_10_0, D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_11_0, D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST,
};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectWrite::{DWriteCreateFactory, IDWriteFactory, DWRITE_FACTORY_TYPE_SHARED};
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;

use crate::atlas;
use crate::scene::ReefScene;

const SHADER: &str = include_str!("shader.hlsl");

/// How strong the halo around the characters is (the Metal renderer's 0.34).
const GLOW: f32 = 0.34;

/// The picture's colors: the reef's own, or one phosphor color, the way an
/// old monochrome terminal would show it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Theme {
    #[default]
    Reef,
    Green,
    Amber,
    White,
}

impl Theme {
    pub const ALL: [Theme; 4] = [Theme::Reef, Theme::Green, Theme::Amber, Theme::White];

    pub fn name(self) -> &'static str {
        match self {
            Theme::Reef => "Reef",
            Theme::Green => "Green",
            Theme::Amber => "Amber",
            Theme::White => "White",
        }
    }

    /// The stored number; anything unknown is the reef's own colors.
    pub fn from_index(i: u32) -> Theme {
        Theme::ALL.get(i as usize).copied().unwrap_or_default()
    }

    pub fn index(self) -> u32 {
        Theme::ALL.iter().position(|&t| t == self).unwrap_or(0) as u32
    }

    pub fn from_name(s: &str) -> Option<Theme> {
        Theme::ALL.into_iter().find(|t| t.name().eq_ignore_ascii_case(s))
    }

    /// For the shader: the phosphor's color and 1, or all 0 for the reef's own colors.
    fn tint(self) -> [f32; 4] {
        match self {
            Theme::Reef => [0.0; 4],
            Theme::Green => [0.30, 1.0, 0.45, 1.0],
            Theme::Amber => [1.0, 0.68, 0.12, 1.0],
            Theme::White => [0.92, 0.95, 1.0, 1.0],
        }
    }
}

/// The device and everything every target shares.
pub struct Gpu {
    pub device: ID3D11Device,
    pub ctx: ID3D11DeviceContext,
    pub factory: IDXGIFactory2,
    pub d2d: ID2D1Factory,
    pub dwrite: IDWriteFactory,
    /// "hardware" or "WARP (software)"
    pub kind: &'static str,
    pub adapter: String,
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    sampler: ID3D11SamplerState,
    raster: ID3D11RasterizerState,
    uniforms: ID3D11Buffer,
}

fn create_device(driver: D3D_DRIVER_TYPE) -> Result<(ID3D11Device, ID3D11DeviceContext)> {
    let levels = [D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_10_0];
    let mut device = None;
    let mut ctx = None;
    unsafe {
        D3D11CreateDevice(
            None,
            driver,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&levels),
            D3D11_SDK_VERSION,
            Some(&mut device),
            None::<*mut D3D_FEATURE_LEVEL>,
            Some(&mut ctx),
        )?;
    }
    match (device, ctx) {
        (Some(d), Some(c)) => Ok((d, c)),
        _ => Err(E_FAIL.into()),
    }
}

fn compile(entry: PCSTR, target: PCSTR) -> Result<Vec<u8>> {
    let mut code: Option<ID3DBlob> = None;
    let mut errors: Option<ID3DBlob> = None;
    let r = unsafe {
        D3DCompile(
            SHADER.as_ptr() as *const c_void,
            SHADER.len(),
            s!("shader.hlsl"),
            None,
            None::<&ID3DInclude>,
            entry,
            target,
            D3DCOMPILE_OPTIMIZATION_LEVEL3,
            0,
            &mut code,
            Some(&mut errors),
        )
    };
    if let Err(e) = r {
        let msg = errors
            .map(|b| unsafe {
                let p = b.GetBufferPointer() as *const u8;
                String::from_utf8_lossy(std::slice::from_raw_parts(p, b.GetBufferSize())).into_owned()
            })
            .unwrap_or_default();
        return Err(windows::core::Error::new(e.code(), format!("shader: {msg}")));
    }
    let blob = code.ok_or_else(|| windows::core::Error::from(E_FAIL))?;
    unsafe {
        let p = blob.GetBufferPointer() as *const u8;
        Ok(std::slice::from_raw_parts(p, blob.GetBufferSize()).to_vec())
    }
}

impl Gpu {
    /// A hardware device, or WARP when there is none (a VM, a remote
    /// session, a broken driver). `force_warp` skips the hardware try.
    pub fn new(force_warp: bool) -> Result<Gpu> {
        let (device, ctx, kind) = if force_warp {
            let (d, c) = create_device(D3D_DRIVER_TYPE_WARP)?;
            (d, c, "WARP (software)")
        } else {
            match create_device(D3D_DRIVER_TYPE_HARDWARE) {
                Ok((d, c)) => (d, c, "hardware"),
                Err(_) => {
                    let (d, c) = create_device(D3D_DRIVER_TYPE_WARP)?;
                    (d, c, "WARP (software)")
                }
            }
        };
        let dxgi: IDXGIDevice = device.cast()?;
        let adapter = unsafe { dxgi.GetAdapter()? };
        let factory: IDXGIFactory2 = unsafe { adapter.GetParent()? };
        let desc = unsafe { adapter.GetDesc()? };
        let name_len = desc.Description.iter().position(|&c| c == 0).unwrap_or(desc.Description.len());
        let adapter_name = String::from_utf16_lossy(&desc.Description[..name_len]);

        let vs_code = compile(s!("vs_main"), s!("vs_4_0"))?;
        let ps_code = compile(s!("ps_main"), s!("ps_4_0"))?;
        let mut vs = None;
        let mut ps = None;
        unsafe {
            device.CreateVertexShader(&vs_code, None, Some(&mut vs))?;
            device.CreatePixelShader(&ps_code, None, Some(&mut ps))?;
        }

        let sd = D3D11_SAMPLER_DESC {
            Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
            AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
            MaxAnisotropy: 1,
            ComparisonFunc: D3D11_COMPARISON_NEVER,
            MaxLOD: f32::MAX,
            ..Default::default()
        };
        let mut sampler = None;
        unsafe { device.CreateSamplerState(&sd, Some(&mut sampler))? };

        // Direct3D culls counter-clockwise triangles by default and Metal
        // culls nothing; the full-screen triangle must never be culled.
        let rd = D3D11_RASTERIZER_DESC {
            FillMode: D3D11_FILL_SOLID,
            CullMode: D3D11_CULL_NONE,
            DepthClipEnable: true.into(),
            ..Default::default()
        };
        let mut raster = None;
        unsafe { device.CreateRasterizerState(&rd, Some(&mut raster))? };

        let bd = D3D11_BUFFER_DESC {
            ByteWidth: 112,
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
            ..Default::default()
        };
        let mut uniforms = None;
        unsafe { device.CreateBuffer(&bd, None, Some(&mut uniforms))? };

        let opts = D2D1_FACTORY_OPTIONS::default();
        let d2d: ID2D1Factory = unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, Some(&opts))? };
        let dwrite: IDWriteFactory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)? };

        let missing = || windows::core::Error::from(E_FAIL);
        Ok(Gpu {
            device,
            ctx,
            factory,
            d2d,
            dwrite,
            kind,
            adapter: adapter_name,
            vs: vs.ok_or_else(missing)?,
            ps: ps.ok_or_else(missing)?,
            sampler: sampler.ok_or_else(missing)?,
            raster: raster.ok_or_else(missing)?,
            uniforms: uniforms.ok_or_else(missing)?,
        })
    }

    fn texture(&self, w: u32, h: u32, format: DXGI_FORMAT, bind: u32) -> Result<ID3D11Texture2D> {
        let d = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: bind,
            ..Default::default()
        };
        let mut t = None;
        unsafe { self.device.CreateTexture2D(&d, None, Some(&mut t))? };
        t.ok_or_else(|| E_FAIL.into())
    }

    pub(crate) fn srv(&self, t: &ID3D11Texture2D) -> Result<ID3D11ShaderResourceView> {
        let mut v = None;
        unsafe { self.device.CreateShaderResourceView(t, None, Some(&mut v))? };
        v.ok_or_else(|| E_FAIL.into())
    }

    pub(crate) fn render_texture(&self, w: u32, h: u32) -> Result<ID3D11Texture2D> {
        self.texture(
            w,
            h,
            DXGI_FORMAT_B8G8R8A8_UNORM,
            (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
        )
    }

    fn rtv(&self, t: &ID3D11Texture2D) -> Result<ID3D11RenderTargetView> {
        let mut v = None;
        unsafe { self.device.CreateRenderTargetView(t, None, Some(&mut v))? };
        v.ok_or_else(|| E_FAIL.into())
    }
}

/// The cell width in pixels for a target of `w` by `h` pixels at display
/// scale `scale` and character size `size` (0.5 to 2.0); cells are twice as
/// tall. About 110 columns and 60 rows at the usual size, whichever asks for
/// smaller cells, and never under 4 pixels. That floor grows with a bigger
/// character size, so the preview box, which is always at the floor, still
/// shows bigger characters.
pub fn cell_width(w: u32, h: u32, scale: f64, size: f64) -> u32 {
    let s = scale.max(1.0);
    let (w_pt, h_pt) = (w as f64 / s, h as f64 / s);
    let cw_pt = (w_pt / 110.0).min(h_pt / 60.0 / 2.0);
    let least = (4.0 * size.max(1.0)).round() as u32;
    ((cw_pt * s * size).round() as u32).max(least)
}

/// The grid a target of `w` by `h` pixels gets: columns, rows and the cell
/// width in pixels (cells are twice as tall).
pub fn grid_size(w: u32, h: u32, scale: f64, size: f64) -> (usize, usize, u32) {
    let cw = cell_width(w, h, scale, size);
    ((w as f64 / cw as f64).ceil() as usize, (h as f64 / (cw * 2) as f64).ceil() as usize, cw)
}

/// The character size stops (percent, 50 to 200) for one monitor: one for
/// each cell width the range gives there, so every stop draws a different
/// grid. Each is the percent closest to its width's exact size, and 100
/// stays a stop.
pub struct SizeStops {
    w: u32,
    h: u32,
    scale: f64,
    pub stops: Vec<u32>,
}

impl SizeStops {
    pub fn new(w: u32, h: u32, scale: f64) -> SizeStops {
        let s = scale.max(1.0);
        // the cell width at 100% before rounding
        let exact = ((w as f64 / s) / 110.0).min((h as f64 / s) / 120.0) * s;
        let off = |px: u32, pct: u32| (px as f64 / exact * 100.0 - pct as f64).abs();
        let mut groups: Vec<(u32, u32)> = Vec::new();
        for pct in 50..=200 {
            // cell_width never shrinks as the size grows, so equal widths are neighbors
            let px = cell_width(w, h, scale, pct as f64 / 100.0);
            match groups.last_mut() {
                Some((last, best)) if *last == px => {
                    if *best != 100 && (pct == 100 || off(px, pct) < off(px, *best)) {
                        *best = pct;
                    }
                }
                _ => groups.push((px, pct)),
            }
        }
        SizeStops { w, h, scale, stops: groups.into_iter().map(|(_, pct)| pct).collect() }
    }

    fn width(&self, pct: u32) -> u32 {
        cell_width(self.w, self.h, self.scale, pct.clamp(50, 200) as f64 / 100.0)
    }

    /// The stop that draws `pct` (any saved percent) with the same cells.
    pub fn index(&self, pct: u32) -> usize {
        let px = self.width(pct);
        self.stops.iter().position(|&s| self.width(s) == px).unwrap_or(0)
    }
}

/// How long the picture stays in one place before it moves a cell, seconds.
pub const SHIFT_EVERY: f64 = 120.0;

/// The offsets the picture walks round, a cell a step: the edge of a box
/// two cells wide around where it starts.
const SHIFT_RING: [(i32, i32); 8] = [(0, -1), (1, -1), (1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0), (-1, -1)];

/// How many places the walk has: the middle, then the ring.
pub const SHIFT_PLACES: u64 = SHIFT_RING.len() as u64 + 1;

/// Where the picture sits, in whole cells, after `secs` seconds on screen:
/// a step along the walk each `every` seconds, starting `start` steps in.
/// Step 0 is the middle, and the steps after it go round the ring for good.
/// The status line, the anemone's foot and the sea floor then never stay on
/// the same pixels for long, which is what burns in on an OLED panel. A run
/// that starts at a random step spreads short runs over every place, instead
/// of all of them sitting in the middle for their first `every` seconds.
pub fn burn_in_shift(secs: f64, every: f64, start: u64) -> (i32, i32) {
    let every = every.max(0.001);
    let steps = if secs.is_nan() || secs < 0.0 { 0 } else { (secs / every).floor() as u64 };
    match steps.saturating_add(start) {
        0 => (0, 0),
        k => SHIFT_RING[((k - 1) % SHIFT_RING.len() as u64) as usize],
    }
}

/// The character grid for one target: cell size, layout and the textures
/// that go with them.
pub struct Grid {
    pub cell_w: u32,
    pub cell_h: u32,
    pub cols: usize,
    pub rows: usize,
    pub target_w: u32,
    pub target_h: u32,
    pub font: String,
    /// where the picture is drawn, in whole cells from its place (`burn_in_shift`)
    pub shift: (i32, i32),
    /// the character size setting, 1.0 for the usual cells
    size: f64,
    origin_x: f32,
    origin_y: f32,
    /// where the water's gradient and vignette lie on the target, in
    /// pixels: the target itself, or the whole reef across the monitors
    frame: [f32; 4],
    atlas: Option<ID3D11ShaderResourceView>,
    cells: Option<(ID3D11Texture2D, ID3D11ShaderResourceView)>,
    glow: Option<(ID3D11Texture2D, ID3D11ShaderResourceView)>,
}

impl Default for Grid {
    fn default() -> Grid {
        Grid::new()
    }
}

impl Grid {
    pub fn new() -> Grid {
        Grid {
            cell_w: 0,
            cell_h: 0,
            cols: 0,
            rows: 0,
            target_w: 0,
            target_h: 0,
            font: String::new(),
            shift: (0, 0),
            size: 1.0,
            origin_x: 0.0,
            origin_y: 0.0,
            frame: [0.0; 4],
            atlas: None,
            cells: None,
            glow: None,
        }
    }

    pub fn cell_aspect(&self) -> f32 {
        if self.cell_w > 0 {
            self.cell_h as f32 / self.cell_w as f32
        } else {
            2.0
        }
    }

    /// Choose a cell size for a target of the given size in pixels and build
    /// the atlas for it. `scale` is the display scale (1.0 at 96 dpi) and
    /// `size` the character size setting (0.5 to 2.0, 1.0 for about 60 rows).
    /// Returns false if nothing changed.
    pub fn layout(&mut self, gpu: &Gpu, w: u32, h: u32, scale: f64, size: f64) -> Result<bool> {
        if w < 16 || h < 16 {
            return Ok(false);
        }
        let size = if size.is_finite() { size.clamp(0.5, 2.0) } else { 1.0 };
        if w == self.target_w && h == self.target_h && size == self.size && self.atlas.is_some() {
            return Ok(false);
        }
        self.target_w = w;
        self.target_h = h;
        self.size = size;
        let (wf, hf) = (w as f64, h as f64);
        let (cols, rows, cw) = grid_size(w, h, scale, size);
        self.cols = cols;
        self.rows = rows;
        self.origin_x = ((wf - (cols as f64 * cw as f64)) / 2.0).round() as f32;
        self.origin_y = ((hf - (rows as f64 * (cw * 2) as f64)) / 2.0).round() as f32;
        self.frame = [0.0, 0.0, wf as f32, hf as f32];
        self.make(gpu, cw)?;
        Ok(true)
    }

    /// One monitor's part of a reef that spans them all: the whole reef's
    /// `cols` by `rows` cells of `cw` pixels, with its top left corner at
    /// `at` on this `w` by `h` target (negative on every monitor but the
    /// one holding that corner), and the water `reef` pixels across.
    /// Returns false if nothing changed.
    pub fn layout_slice(
        &mut self,
        gpu: &Gpu,
        (w, h): (u32, u32),
        (cols, rows, cw): (usize, usize, u32),
        at: (i32, i32),
        reef: (u32, u32),
    ) -> Result<bool> {
        let cw = cw.max(1);
        let frame = [at.0 as f32, at.1 as f32, reef.0.max(1) as f32, reef.1.max(1) as f32];
        if w == self.target_w
            && h == self.target_h
            && (cols, rows, cw) == (self.cols, self.rows, self.cell_w)
            && frame == self.frame
            && self.atlas.is_some()
        {
            return Ok(false);
        }
        self.target_w = w;
        self.target_h = h;
        // no character size for `layout` to find unchanged
        self.size = f64::NAN;
        self.cols = cols;
        self.rows = rows;
        self.origin_x = frame[0];
        self.origin_y = frame[1];
        self.frame = frame;
        self.make(gpu, cw)?;
        Ok(true)
    }

    /// A grid of `cols` by `rows` cells `cw` pixels wide on a target of
    /// exactly that size: the Settings window's picture of a monitor, with
    /// that monitor's cells drawn smaller. Returns false if nothing changed.
    pub fn layout_cells(&mut self, gpu: &Gpu, cols: usize, rows: usize, cw: u32) -> Result<bool> {
        let cw = cw.max(1);
        let (w, h) = (cols as u32 * cw, rows as u32 * cw * 2);
        if w == self.target_w && h == self.target_h && cw == self.cell_w && self.atlas.is_some() {
            return Ok(false);
        }
        self.target_w = w;
        self.target_h = h;
        // no character size for `layout` to find unchanged
        self.size = f64::NAN;
        self.cols = cols;
        self.rows = rows;
        self.origin_x = 0.0;
        self.origin_y = 0.0;
        self.frame = [0.0, 0.0, w as f32, h as f32];
        self.make(gpu, cw)?;
        Ok(true)
    }

    /// The atlas for cells `cw` pixels wide, made again only when that
    /// changes, and the cell textures for the grid.
    fn make(&mut self, gpu: &Gpu, cw: u32) -> Result<()> {
        let ch = cw * 2;
        if cw != self.cell_w || self.atlas.is_none() {
            let (srv, font) = atlas::make(gpu, cw, ch)?;
            self.atlas = Some(srv);
            self.font = font;
        }
        self.cell_w = cw;
        self.cell_h = ch;
        let bind = D3D11_BIND_SHADER_RESOURCE.0 as u32;
        let ct = gpu.texture(self.cols as u32, self.rows as u32, DXGI_FORMAT_R8G8B8A8_UNORM, bind)?;
        let gt = gpu.texture(self.cols as u32, self.rows as u32, DXGI_FORMAT_R8G8B8A8_UNORM, bind)?;
        self.cells = Some((ct.clone(), gpu.srv(&ct)?));
        self.glow = Some((gt.clone(), gpu.srv(&gt)?));
        Ok(())
    }

    /// Draw one frame of `scene`, which must have been built for this grid.
    pub fn draw(&self, gpu: &Gpu, scene: &ReefScene, theme: Theme, rtv: &ID3D11RenderTargetView) -> bool {
        let (Some(atlas), Some((ct, cs)), Some((gt, gs))) = (&self.atlas, &self.cells, &self.glow) else {
            return false;
        };
        if scene.cols != self.cols || scene.rows != self.rows {
            return false;
        }
        let pitch = (self.cols * 4) as u32;
        let tint = theme.tint();
        // the water behind everything: each scene has its own
        let (top, deep) = scene.water();
        let u: [f32; 28] = [
            self.origin_x + (self.shift.0 * self.cell_w as i32) as f32,
            self.origin_y + (self.shift.1 * self.cell_h as i32) as f32,
            self.cell_w as f32,
            self.cell_h as f32,
            self.cols as f32,
            self.rows as f32,
            self.target_w as f32,
            self.target_h as f32,
            scene.time,
            GLOW,
            0.0,
            0.0,
            tint[0],
            tint[1],
            tint[2],
            tint[3],
            top.x,
            top.y,
            top.z,
            0.0,
            deep.x,
            deep.y,
            deep.z,
            0.0,
            self.frame[0],
            self.frame[1],
            self.frame[2],
            self.frame[3],
        ];
        let ctx = &gpu.ctx;
        unsafe {
            ctx.UpdateSubresource(ct, 0, None, scene.cells.as_ptr() as *const c_void, pitch, 0);
            ctx.UpdateSubresource(gt, 0, None, scene.glow.as_ptr() as *const c_void, pitch, 0);
            ctx.UpdateSubresource(&gpu.uniforms, 0, None, u.as_ptr() as *const c_void, 0, 0);
            ctx.OMSetRenderTargets(Some(&[Some(rtv.clone())]), None);
            let vp = D3D11_VIEWPORT {
                TopLeftX: 0.0,
                TopLeftY: 0.0,
                Width: self.target_w as f32,
                Height: self.target_h as f32,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            };
            ctx.RSSetViewports(Some(&[vp]));
            ctx.RSSetState(&gpu.raster);
            ctx.OMSetBlendState(None, None, u32::MAX);
            ctx.OMSetDepthStencilState(None, 0);
            ctx.IASetInputLayout(None);
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            ctx.VSSetShader(&gpu.vs, None);
            ctx.PSSetShader(&gpu.ps, None);
            ctx.PSSetConstantBuffers(0, Some(&[Some(gpu.uniforms.clone())]));
            ctx.PSSetShaderResources(0, Some(&[Some(cs.clone()), Some(atlas.clone()), Some(gs.clone())]));
            ctx.PSSetSamplers(0, Some(&[Some(gpu.sampler.clone())]));
            ctx.Draw(3, 0);
        }
        true
    }
}

/// A window's swap chain.
pub struct WindowTarget {
    swap: IDXGISwapChain1,
    rtv: Option<ID3D11RenderTargetView>,
    pub w: u32,
    pub h: u32,
}

impl WindowTarget {
    pub fn new(gpu: &Gpu, hwnd: HWND, w: u32, h: u32) -> Result<WindowTarget> {
        let w = w.max(1);
        let h = h.max(1);
        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: w,
            Height: h,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
            AlphaMode: DXGI_ALPHA_MODE_IGNORE,
            ..Default::default()
        };
        let swap = unsafe { gpu.factory.CreateSwapChainForHwnd(&gpu.device, hwnd, &desc, None, None)? };
        unsafe {
            // no exclusive full screen on Alt+Enter
            let _ = gpu.factory.MakeWindowAssociation(hwnd, DXGI_MWA_NO_ALT_ENTER);
        }
        let mut t = WindowTarget { swap, rtv: None, w, h };
        t.rtv = Some(t.make_rtv(gpu)?);
        Ok(t)
    }

    fn make_rtv(&self, gpu: &Gpu) -> Result<ID3D11RenderTargetView> {
        let back: ID3D11Texture2D = unsafe { self.swap.GetBuffer(0)? };
        gpu.rtv(&back)
    }

    pub fn resize(&mut self, gpu: &Gpu, w: u32, h: u32) -> Result<()> {
        let (w, h) = (w.max(1), h.max(1));
        if w == self.w && h == self.h {
            return Ok(());
        }
        self.rtv = None;
        unsafe {
            gpu.ctx.OMSetRenderTargets(None, None);
            gpu.ctx.ClearState();
            gpu.ctx.Flush();
            self.swap.ResizeBuffers(0, w, h, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(0))?;
        }
        self.w = w;
        self.h = h;
        self.rtv = Some(self.make_rtv(gpu)?);
        Ok(())
    }

    pub fn rtv(&self) -> Option<&ID3D11RenderTargetView> {
        self.rtv.as_ref()
    }

    /// Fill with the water colour, for frames before the first scene.
    pub fn clear(&self, gpu: &Gpu) {
        if let Some(rtv) = &self.rtv {
            unsafe { gpu.ctx.ClearRenderTargetView(rtv, &[0.008, 0.012, 0.024, 1.0]) };
        }
    }

    /// Show the frame at the next vertical blank. Returns false when the
    /// device was lost and everything has to be built again.
    pub fn present(&self) -> bool {
        let hr = unsafe { self.swap.Present(1, DXGI_PRESENT(0)) };
        !(hr == DXGI_ERROR_DEVICE_REMOVED || hr == DXGI_ERROR_DEVICE_RESET)
    }
}

/// An off-screen target that can be read back (reef-render, tests).
pub struct Offscreen {
    tex: ID3D11Texture2D,
    staging: ID3D11Texture2D,
    rtv: ID3D11RenderTargetView,
    pub w: u32,
    pub h: u32,
}

impl Offscreen {
    pub fn new(gpu: &Gpu, w: u32, h: u32) -> Result<Offscreen> {
        let tex = gpu.render_texture(w, h)?;
        let rtv = gpu.rtv(&tex)?;
        let d = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_STAGING,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            ..Default::default()
        };
        let mut staging = None;
        unsafe { gpu.device.CreateTexture2D(&d, None, Some(&mut staging))? };
        Ok(Offscreen { tex, staging: staging.ok_or_else(|| windows::core::Error::from(E_FAIL))?, rtv, w, h })
    }

    pub fn rtv(&self) -> &ID3D11RenderTargetView {
        &self.rtv
    }

    /// The pixels, BGRA, top row first.
    pub fn read(&self, gpu: &Gpu) -> Result<Vec<u8>> {
        let mut out = vec![0u8; (self.w * self.h * 4) as usize];
        unsafe {
            gpu.ctx.CopyResource(&self.staging, &self.tex);
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            gpu.ctx.Map(&self.staging, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
            let row = (self.w * 4) as usize;
            for y in 0..self.h as usize {
                let src = (m.pData as *const u8).add(y * m.RowPitch as usize);
                std::ptr::copy_nonoverlapping(src, out.as_mut_ptr().add(y * row), row);
            }
            gpu.ctx.Unmap(&self.staging, 0);
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cell_width_follows_the_character_size() {
        // a 1080p monitor at 96 dpi: 9 px cells at the usual size (214 x 60)
        assert_eq!(cell_width(1920, 1080, 1.0, 1.0), 9);
        assert_eq!(cell_width(1920, 1080, 1.0, 2.0), 18);
        assert_eq!(cell_width(1920, 1080, 1.0, 1.5), 14);
        // the preview box sits at the 4 px floor, but bigger sizes still show
        assert_eq!(cell_width(152, 112, 1.0, 1.0), 4);
        assert_eq!(cell_width(152, 112, 1.0, 0.5), 4);
        assert_eq!(cell_width(152, 112, 1.0, 1.5), 6);
        assert_eq!(cell_width(152, 112, 1.0, 2.0), 8);
        assert_eq!(cell_width(152, 112, 1.25, 2.0), 8);
    }

    #[test]
    fn every_size_stop_changes_the_grid() {
        for (w, h, scale) in
            [(1366, 768, 1.0), (3840, 2160, 1.0), (3840, 2160, 1.5), (3840, 2160, 2.0), (1920, 1080, 1.25)]
        {
            let s = SizeStops::new(w, h, scale);
            assert!(s.stops.len() > 1, "{w}x{h}");
            assert!(s.stops.windows(2).all(|p| p[0] < p[1]), "{w}x{h}: {:?}", s.stops);
            assert!(s.stops.iter().all(|p| (50..=200).contains(p)));
            assert!(s.stops.contains(&100), "{w}x{h}: {:?}", s.stops);
            let grids: Vec<(u32, u32)> = s
                .stops
                .iter()
                .map(|&p| {
                    let cw = cell_width(w, h, scale, p as f64 / 100.0);
                    (w.div_ceil(cw), h.div_ceil(cw * 2))
                })
                .collect();
            for pair in grids.windows(2) {
                assert!(pair[0].0 > pair[1].0, "{w}x{h} at {scale}: columns {grids:?} for {:?}", s.stops);
                assert!(pair[0].1 >= pair[1].1);
            }
            // nothing between 50% and 200% draws a grid the stops leave out
            let first = cell_width(w, h, scale, 0.5);
            let last = cell_width(w, h, scale, 2.0);
            assert_eq!(cell_width(w, h, scale, s.stops[0] as f64 / 100.0), first);
            assert_eq!(cell_width(w, h, scale, *s.stops.last().unwrap() as f64 / 100.0), last);
        }
    }

    #[test]
    fn the_picture_walks_a_cell_at_a_time_round_a_small_box() {
        assert_eq!(burn_in_shift(0.0, SHIFT_EVERY, 0), (0, 0));
        assert_eq!(burn_in_shift(119.9, SHIFT_EVERY, 0), (0, 0));
        assert_eq!(burn_in_shift(f64::NAN, SHIFT_EVERY, 0), (0, 0));
        // no overflow, however long it runs
        assert!(SHIFT_RING.contains(&burn_in_shift(f64::INFINITY, SHIFT_EVERY, SHIFT_PLACES - 1)));
        // a day, second by second, from each place a run can start at
        for start in 0..SHIFT_PLACES {
            let mut at = burn_in_shift(0.0, SHIFT_EVERY, start);
            assert_eq!(at, if start == 0 { (0, 0) } else { SHIFT_RING[start as usize - 1] }, "start {start}");
            let (mut since, mut x_since, mut y_since) = (0, 0, 0);
            let mut seen = vec![at];
            for s in 1..=86_400 {
                let now = burn_in_shift(s as f64, SHIFT_EVERY, start);
                assert!(now.0.abs() <= 1 && now.1.abs() <= 1, "{s}s: {now:?} is outside the box");
                if now != at {
                    assert_eq!(
                        (now.0 - at.0).abs() + (now.1 - at.1).abs(),
                        1,
                        "{s}s: {at:?} -> {now:?} is not one cell"
                    );
                    assert!(s - since >= 120, "{s}s: moved after only {}s", s - since);
                    since = s;
                    if now.0 != at.0 {
                        x_since = s;
                    }
                    if now.1 != at.1 {
                        y_since = s;
                    }
                    at = now;
                    if !seen.contains(&now) {
                        seen.push(now);
                    }
                }
                // a column or a row of the picture moves within 10 minutes as well
                assert!(s - x_since < 600, "{s}s, start {start}: no sideways move for 10 minutes");
                assert!(s - y_since < 600, "{s}s, start {start}: no move up or down for 10 minutes");
            }
            assert_eq!(seen.len(), if start == 0 { 9 } else { 8 }, "start {start}: {seen:?}");
        }
        // the test knob speeds the same walk up
        assert_eq!(burn_in_shift(1.5, 1.0, 0), SHIFT_RING[0]);
        assert_eq!(burn_in_shift(2.5, 1.0, 0), SHIFT_RING[1]);
    }

    #[test]
    fn a_saved_size_lands_on_the_stop_that_draws_it() {
        // 1366x768: 6.4 px cells at 100%, so 50% to 70% all draw 4 px
        let s = SizeStops::new(1366, 768, 1.0);
        assert_eq!(s.stops[0], 62);
        assert_eq!(s.stops[s.index(50)], 62);
        assert_eq!(s.stops[s.index(70)], 62);
        assert_eq!(s.stops[s.index(100)], 100);
        // every percent v1.1.0 could save keeps its cells on its stop
        for (w, h, scale) in [(1366, 768, 1.0), (3840, 2160, 1.5), (152, 112, 1.0)] {
            let s = SizeStops::new(w, h, scale);
            for pct in 50..=200 {
                let stop = s.stops[s.index(pct)];
                assert_eq!(
                    cell_width(w, h, scale, stop as f64 / 100.0),
                    cell_width(w, h, scale, pct as f64 / 100.0),
                    "{w}x{h}: {pct}% -> {stop}%"
                );
            }
        }
    }
}
