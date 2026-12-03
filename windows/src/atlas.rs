//! The glyph atlas: printable ASCII drawn once per cell size with DirectWrite,
//! one glyph per cell, white on black. Same layout as `makeAtlas` in
//! Sources/AsciiReef/Renderer.swift: glyph `i` (code 32 + i) sits at
//! x = i * cw, and the font is sized so one advance is exactly one cell.

use std::mem::ManuallyDrop;

use windows::core::{w, Interface, Result, BOOL, PCWSTR};
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_ALIASED, D2D1_FEATURE_LEVEL_DEFAULT, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_RENDER_TARGET_USAGE_NONE, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
use windows::Win32::Graphics::Direct3D11::ID3D11ShaderResourceView;
use windows::Win32::Graphics::DirectWrite::{
    IDWriteFontCollection, IDWriteFontFace, DWRITE_FONT_METRICS, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_GLYPH_METRICS, DWRITE_GLYPH_RUN, DWRITE_MEASURING_MODE_NATURAL,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Dxgi::IDXGISurface;
use windows_numerics::Vector2;

use crate::gpu::Gpu;

/// Glyphs in the atlas, including the empty slot 0 (space).
pub const SLOTS: u32 = 96;

/// Monospaced faces to try, best first. Cascadia Mono ships with Windows 11
/// and Windows Terminal; Consolas is on every Windows since Vista.
const FAMILIES: [(PCWSTR, &str); 3] = [
    (w!("Cascadia Mono"), "Cascadia Mono"),
    (w!("Consolas"), "Consolas"),
    (w!("Courier New"), "Courier New"),
];

fn font_face(gpu: &Gpu) -> Result<(IDWriteFontFace, &'static str)> {
    let mut coll: Option<IDWriteFontCollection> = None;
    unsafe { gpu.dwrite.GetSystemFontCollection(&mut coll, false)? };
    let coll = coll.ok_or_else(|| windows::core::Error::from(E_FAIL))?;
    for (family, name) in FAMILIES {
        let mut index = 0u32;
        let mut exists = BOOL(0);
        unsafe { coll.FindFamilyName(family, &mut index, &mut exists)? };
        if !exists.as_bool() {
            continue;
        }
        let fam = unsafe { coll.GetFontFamily(index)? };
        let font = unsafe {
            fam.GetFirstMatchingFont(DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL)?
        };
        return Ok((unsafe { font.CreateFontFace()? }, name));
    }
    Err(windows::core::Error::new(E_FAIL, "no monospaced font found"))
}

/// Builds the atlas texture for cells of `cw` x `ch` pixels. Returns the
/// view and the name of the font that was used.
pub fn make(gpu: &Gpu, cw: u32, ch: u32) -> Result<(ID3D11ShaderResourceView, String)> {
    let (face, name) = font_face(gpu)?;

    let mut m = DWRITE_FONT_METRICS::default();
    unsafe { face.GetMetrics(&mut m) };
    let upem = m.designUnitsPerEm.max(1) as f32;

    // size the font so that one advance is exactly one cell
    let zero = [b'0' as u32];
    let mut zg = [0u16];
    unsafe { face.GetGlyphIndices(zero.as_ptr(), 1, zg.as_mut_ptr())? };
    let mut gm = [DWRITE_GLYPH_METRICS::default()];
    unsafe { face.GetDesignGlyphMetrics(zg.as_ptr(), 1, gm.as_mut_ptr(), false)? };
    let adv = gm[0].advanceWidth as f32 / upem;
    let ratio = if adv > 0.01 { adv } else { 0.6 };
    let size = cw as f32 / ratio;
    let ascent = m.ascent as f32 / upem * size;
    let descent = m.descent as f32 / upem * size;
    // Core Graphics measures the baseline up from the bottom
    let from_bottom = ((ch as f32 - (ascent + descent)) / 2.0 + descent).round();
    let baseline = ch as f32 - from_bottom;

    let tex = gpu.render_texture(cw * SLOTS, ch)?;
    let surface: IDXGISurface = tex.cast()?;
    let props = D2D1_RENDER_TARGET_PROPERTIES {
        r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
        pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
        // 96 dpi: one DIP is one pixel
        dpiX: 96.0,
        dpiY: 96.0,
        usage: D2D1_RENDER_TARGET_USAGE_NONE,
        minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
    };
    let rt = unsafe { gpu.d2d.CreateDxgiSurfaceRenderTarget(&surface, &props)? };
    let white = D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 1.0 };
    let black = D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 1.0 };
    let brush = unsafe { rt.CreateSolidColorBrush(&white, None)? };

    let codes: Vec<u32> = (0..SLOTS - 1).map(|i| 32 + i).collect();
    let mut glyphs = vec![0u16; codes.len()];
    unsafe { face.GetGlyphIndices(codes.as_ptr(), codes.len() as u32, glyphs.as_mut_ptr())? };

    unsafe {
        rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        rt.BeginDraw();
        rt.Clear(Some(&black));
        for i in 1..(SLOTS - 1) as usize {
            let g = glyphs[i];
            if g == 0 {
                continue;
            }
            let x = (i as u32 * cw) as f32;
            let clip = D2D_RECT_F { left: x, top: 0.0, right: x + cw as f32, bottom: ch as f32 };
            rt.PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_ALIASED);
            let index = [g];
            let advance = [cw as f32];
            let run = DWRITE_GLYPH_RUN {
                fontFace: ManuallyDrop::new(Some(face.clone())),
                fontEmSize: size,
                glyphCount: 1,
                glyphIndices: index.as_ptr(),
                glyphAdvances: advance.as_ptr(),
                glyphOffsets: std::ptr::null(),
                isSideways: BOOL(0),
                bidiLevel: 0,
            };
            rt.DrawGlyphRun(Vector2 { X: x, Y: baseline }, &run, &brush, DWRITE_MEASURING_MODE_NATURAL);
            // the run held its own reference to the face
            let _ = ManuallyDrop::into_inner(run.fontFace);
            rt.PopAxisAlignedClip();
        }
        rt.EndDraw(None, None)?;
    }
    Ok((gpu.srv(&tex)?, name.to_string()))
}
