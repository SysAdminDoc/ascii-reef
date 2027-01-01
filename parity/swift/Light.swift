import Foundation
#if canImport(simd)
import simd
#endif

/// Where the light of a place comes from, and how far the shadows it throws carry through the water.
struct Light {
    /// a unit vector towards it from the floor it lights
    let toward: V3
    /// where it is, and how far that is from the floor
    let at: V3
    let away: Float
    /// the side of a cell of the shadow map on the floor, in world units
    var grain: Float = 0.025
    /// how far under something its shadow is still firm, and where that firm shadow has gone
    var firm: Float = 0.2
    var gone: Float = 0.45
    /// how far under something the faint, wide shadow of the light scattered in the water still falls
    var reach: Float = 0.45

    /// further above the floor than this, nothing casts a shadow
    var farthest: Float { max(gone, reach) }
    /// whether its rays are parallel: the sun
    let parallel: Bool
    /// how wide it is, for what stands in a place: the half-angle the water scatters the sun into, or a lamp's radius
    var size: Float
    /// how much of its light the water has scattered so far that it comes from all over above, and how far from
    /// straight up that comes
    var scattered: Float = 0
    var sky: Float = 0.8

    /// The sun, so far away that its rays are parallel.
    init(sun toward: V3) {
        self.toward = norm(toward)
        away = 100
        at = self.toward * away
        parallel = true
        size = 0.35
        scattered = 0.4
    }

    /// A lamp at `at`, aimed at `aim` on the floor: its rays spread from where it is.
    init(lamp at: V3, aim: V3) {
        toward = norm(at - aim)
        self.at = at
        away = simd_length(at - aim)
        parallel = false
        size = 0.3
        scattered = 0.4
        sky = 1.25
    }
}

/// What the light reaches: whoever can cast a shadow is drawn once more, with a camera at the light, into a small
/// buffer that keeps for each of its cells how far along the light the underside of what is there lies. A point of the
/// floor is in shadow where something is between it and the light: firmly when that is close above it, not at all when
/// it is high above. The light the water scatters comes from all over above: what is close over the floor also darkens
/// it faintly, over a wider patch, straight under it.
final class ShadowMap {
    let light: Light
    /// how dark the firm shadow is, and the faint wide one right under what casts it
    static let firmly: Float = 0.72
    static let hazy: Float = 0.4
    /// the most cells it has across and down
    static let most = 640
    /// the wide shadow has a cell for this many of the map's along each side
    static let block = 4

    private(set) var cam: Camera
    private(set) var buf: CellBuffer
    /// the part of `buf` drawn into for this frame, from its top left corner
    private(set) var wide = 0
    private(set) var high = 0
    /// cells of the map something was drawn into
    private(set) var covered = 0
    private var empty = true
    /// the wide shadow on the floor, a cell for each block of the map, blurred
    private var haze: [Float] = []
    private var hazeTmp: [Float] = []
    /// for each block, whether it or one next to it has anything drawn in it, so that the firm shadow can be there
    private var firmHere: [Bool] = []
    /// where on the floor a shadow can fall in this frame, across and along: nowhere else is the map asked
    private var box = (x0: Float(0), x1: Float(0), z0: Float(0), z1: Float(0))

    init(_ light: Light) {
        self.light = light
        let fwd = -light.toward
        let right = norm(V3(1, 0, 0) - fwd * fwd.x, V3(0, 0, 1))
        cam = Camera(pos: light.at, right: right, up: simd_cross(right, fwd), fwd: fwd, focal: light.away / light.grain,
                     aspect: 1, cx: 0, cy: 0)
        buf = CellBuffer(cols: 64, rows: 64)
        buf.undersides = true
    }

    /// Nothing casts a shadow in this frame.
    func clear() {
        empty = true
        covered = 0
    }

    /// Draws what casts a shadow in this frame: `casters` are where each is and how far from there it reaches;
    /// `floor` is the height of the floor at a place.
    func make(_ casters: [(at: V3, extent: Float)], floor: (Float, Float) -> Float, draw: (CellBuffer, Camera) -> Void) {
        clear()
        guard !casters.isEmpty else { return }
        var at = cam
        at.cx = 0
        at.cy = 0
        var lo = V3(repeating: .greatestFiniteMagnitude), hi = -lo
        box = (.greatestFiniteMagnitude, -.greatestFiniteMagnitude, .greatestFiniteMagnitude, -.greatestFiniteMagnitude)
        for c in casters {
            let s = at.project(c.at), e = c.extent * cam.focal / s.z
            lo = pointwiseMin(lo, s - V3(e, e, 0))
            hi = pointwiseMax(hi, s + V3(e, e, 0))
            // under it along the light, wider by as far as the shadow of its top can be thrown sideways
            let up = norm(light.at - c.at, light.toward), slant = max(up.y, 0.2)
            let foot = c.at - up * (max(c.at.y - floor(c.at.x, c.at.z), 0) / slant)
            let r = c.extent * (1 + simd_length(V3(up.x, 0, up.z)) / slant) + 12 * light.grain
            box = (min(box.x0, min(c.at.x, foot.x) - r), max(box.x1, max(c.at.x, foot.x) + r),
                   min(box.z0, min(c.at.z, foot.z) - r), max(box.z1, max(c.at.z, foot.z) + r))
        }
        guard lo.x.isFinite, lo.y.isFinite, hi.x.isFinite, hi.y.isFinite,
              hi.x - lo.x < 1e5, hi.y - lo.y < 1e5, abs(lo.x) < 1e6, abs(lo.y) < 1e6 else { return }
        // on the map's own grid, in whole blocks, so that a thing is drawn into the same cells wherever the window is
        let b = ShadowMap.block, pad = 2 * b
        let x0 = floorDiv(Int(lo.x.rounded(.down)) - pad, b) * b, y0 = floorDiv(Int(lo.y.rounded(.down)) - pad, b) * b
        wide = min((Int(hi.x.rounded(.up)) + pad - x0 + b - 1) / b * b, ShadowMap.most)
        high = min((Int(hi.y.rounded(.up)) + pad - y0 + b - 1) / b * b, ShadowMap.most)
        if buf.cols < wide || buf.rows < high {
            buf = CellBuffer(cols: max(buf.cols, (wide + 63) / 64 * 64), rows: max(buf.rows, (high + 63) / 64 * 64))
            buf.undersides = true
        }
        cam.cx = -Float(x0)
        cam.cy = -Float(y0)
        let cols = buf.cols, w = wide, h = high
        buf.depth.withUnsafeMutableBufferPointer { d in
            for r in 0..<h {
                for c in 0..<w { d[r * cols + c] = .greatestFiniteMagnitude }
            }
        }
        draw(buf, cam)
        spread(floor)
        empty = false
    }

    /// How faint the wide shadow is this far under what casts it.
    @inline(__always) private func faint(_ gap: Float) -> Float { gap > -0.05 ? ShadowMap.hazy * smooth(light.reach, 0, gap) : 0 }

    /// The wide shadow, of the light the water scatters, which comes from all over above: each block of the map as one
    /// cell, as dark as what is in it is near the floor, moved from where the light's ray meets the floor to straight
    /// under it, then spread a little further.
    private func spread(_ floor: (Float, Float) -> Float) {
        let b = ShadowMap.block, bw = wide / b, bh = high / b, cols = buf.cols
        let n = bw * bh
        if haze.count < n {
            haze = [Float](repeating: 0, count: n)
            hazeTmp = haze
            firmHere = [Bool](repeating: false, count: n)
        }
        for k in 0..<n {
            firmHere[k] = false
            haze[k] = 0
        }
        var covered = 0
        let depth = buf.depth
        let fb = Float(b)
        for by in 0..<bh {
            for bx in 0..<bw {
                // the depths are kept as their negatives
                var lowest = Float.greatestFiniteMagnitude
                for r in (by * b)..<(by * b + b) {
                    for c in (bx * b)..<(bx * b + b) { lowest = min(lowest, depth[r * cols + c]) }
                }
                guard lowest < 1e30 else { continue }
                for y in max(by - 1, 0)...min(by + 1, bh - 1) {
                    for x in max(bx - 1, 0)...min(bx + 1, bw - 1) { firmHere[y * bw + x] = true }
                }
                let (under, along) = floorDepth((Float(bx) + 0.5) * fb, (Float(by) + 0.5) * fb, from: -lowest, floor)
                var sum: Float = 0, gap: Float = 0
                for r in (by * b)..<(by * b + b) {
                    for c in (bx * b)..<(bx * b + b) {
                        let z = depth[r * cols + c]
                        guard z < 1e30 else { continue }
                        covered += 1
                        let f = faint(under + z)
                        sum += f
                        gap += f * (under + z)
                    }
                }
                guard sum > 0 else { continue }
                // from where the ray meets the floor to straight under what casts the shadow
                let aside = V3(-along.x, 0, -along.z) * (gap / sum), k = cam.focal / max(under, 1e-3)
                let fx = Float(bx) + simd_dot(aside, cam.right) * k * cam.aspect / fb
                let fy = Float(by) - simd_dot(aside, cam.up) * k / fb
                guard abs(fx) < 1e6, abs(fy) < 1e6 else { continue }
                let ix = Int(fx.rounded(.down)), iy = Int(fy.rounded(.down))
                let u = fx - Float(ix), v = fy - Float(iy), m = sum / Float(b * b)
                for (x, y, w) in [(ix, iy, (1 - u) * (1 - v)), (ix + 1, iy, u * (1 - v)), (ix, iy + 1, (1 - u) * v), (ix + 1, iy + 1, u * v)]
                    where x >= 0 && y >= 0 && x < bw && y < bh {
                    haze[y * bw + x] += m * w
                }
            }
        }
        self.covered = covered
        // twice [1 2 1] each way
        for _ in 0..<2 {
            for y in 0..<bh {
                for x in 0..<bw {
                    let l = x > 0 ? haze[y * bw + x - 1] : 0, r = x < bw - 1 ? haze[y * bw + x + 1] : 0
                    hazeTmp[y * bw + x] = 0.25 * (l + r) + 0.5 * haze[y * bw + x]
                }
            }
            for y in 0..<bh {
                for x in 0..<bw {
                    let u = y > 0 ? hazeTmp[(y - 1) * bw + x] : 0, d = y < bh - 1 ? hazeTmp[(y + 1) * bw + x] : 0
                    haze[y * bw + x] = 0.25 * (u + d) + 0.5 * hazeTmp[y * bw + x]
                }
            }
        }
    }

    /// The depth at which the ray of the light through this point of the map meets the floor, looked for from `z` on,
    /// and the way the ray runs, a step of it for each of depth.
    private func floorDepth(_ x: Float, _ y: Float, from z: Float, _ floor: (Float, Float) -> Float) -> (Float, V3) {
        let along: V3 = cam.fwd + cam.right * ((x - cam.cx) / (cam.focal * cam.aspect)) + cam.up * ((cam.cy - y) / cam.focal)
        guard along.y < -0.05 else { return (z, along) }
        var z = z
        for _ in 0..<3 {
            let p = cam.pos + along * z
            z += (p.y - floor(p.x, p.z)) / -along.y
        }
        return (z, along)
    }

    /// Whether a shadow can fall near this point in this frame.
    func mayFall(_ p: V3) -> Bool { !empty && p.x > box.x0 && p.x < box.x1 && p.z > box.z0 && p.z < box.z1 }

    /// Whether a shadow falls within a block of the map of this point in this frame.
    func near(_ p: V3) -> Bool {
        guard mayFall(p) else { return false }
        let s = cam.project(p)
        guard s.x >= 0, s.y >= 0, s.x < Float(wide), s.y < Float(high) else { return false }
        let b = ShadowMap.block
        let k = Int(s.y) / b * (wide / b) + Int(s.x) / b
        return firmHere[k] || haze[k] > 0
    }

    /// How much of the light reaches this point of the world: 1 all of it, 0 none.
    func reaches(_ p: V3) -> Float {
        guard mayFall(p) else { return 1 }
        let s = cam.project(p)
        guard s.x >= 0, s.y >= 0, s.x < Float(wide), s.y < Float(high) else { return 1 }
        let b = ShadowMap.block
        let k = Int(s.y) / b * (wide / b) + Int(s.x) / b
        return 1 - clamp01((firmHere[k] ? ShadowMap.firmly * firm(s) : 0) + hazy(s))
    }

    /// The firm shadow at a point of the map: the depths of the four by four cells round it, weighted by how near
    /// their middles are, so that it changes smoothly from cell to cell.
    private func firm(_ s: V3) -> Float {
        let fx = s.x - 0.5, fy = s.y - 0.5
        let ix = Int(fx.rounded(.down)), iy = Int(fy.rounded(.down))
        let u = fx - Float(ix), v = fy - Float(iy)
        let wx = SIMD4<Float>(1 - u, 2 - u, 1 + u, u) / 2, wy = SIMD4<Float>(1 - v, 2 - v, 1 + v, v) / 2
        let cols = buf.cols, w = wide, h = high
        let near = light.firm, far = light.gone, bias = 0.25 * light.grain
        var sum: Float = 0
        buf.depth.withUnsafeBufferPointer { d in
            for j in 0..<4 {
                let r = iy - 1 + j
                guard r >= 0, r < h else { continue }
                for i in 0..<4 {
                    let c = ix - 1 + i
                    guard c >= 0, c < w else { continue }
                    let z = d[r * cols + c]
                    guard z < 1e30, s.z + z > -bias else { continue }
                    let gap = s.z + z
                    sum += wx[i] * wy[j] * smooth(far, near, gap)
                }
            }
        }
        return sum / 4
    }

    /// The faint wide shadow at a point of the map, from the blocks round it.
    private func hazy(_ s: V3) -> Float {
        let b = Float(ShadowMap.block), bw = wide / ShadowMap.block, bh = high / ShadowMap.block
        let fx = s.x / b - 0.5, fy = s.y / b - 0.5
        let ix = Int(fx.rounded(.down)), iy = Int(fy.rounded(.down))
        let u = fx - Float(ix), v = fy - Float(iy)
        @inline(__always) func at(_ x: Int, _ y: Int) -> Float {
            x >= 0 && y >= 0 && x < bw && y < bh ? haze[y * bw + x] : 0
        }
        return lerp(lerp(at(ix, iy), at(ix + 1, iy), u), lerp(at(ix, iy + 1), at(ix + 1, iy + 1), u), v)
    }
}

/// How much of a place's light reaches its floor past what stands there and past the floor's own rises, worked out
/// once over a grid. The light is a spread of rays, the sun widened by the water into a cone or a lamp a disk; each ray
/// tests the floor as a hard shadow would, against what stands there drawn as that ray sees it and against the heights
/// on the way to it, and their mean is soft by itself: dark under a wide canopy however high, a short streak under a
/// stalk. What sways is taken where it rests.
final class FloorShade {
    /// how many rays the light is taken as, and the light the water scatters
    static let rays = 12
    static let skyRays = 12

    private let x0: Float, z0: Float, cell: Float
    private let nx: Int, nz: Int
    /// for each point of the grid the share of the light that reaches it, row by row along x
    private(set) var lit: [Float]

    /// Nothing anywhere is in shadow.
    init() {
        x0 = 0
        z0 = 0
        cell = 1
        nx = 0
        nz = 0
        lit = []
    }

    /// `things` is the box round everything `draw` draws; `floor` the height of the floor and `stone` which stone is
    /// there, 0 for none: a stone shades all but itself, which is lit or not by which way it faces. The shade counts
    /// `deep` times over, as if what casts it were that much thicker.
    init(_ light: Light, x: ClosedRange<Float>, z: ClosedRange<Float>, cell: Float, deep: Float = 1, things: (lo: V3, hi: V3)?,
         floor: (Float, Float) -> Float, stone: (Float, Float) -> UInt8, draw: (CellBuffer, Camera) -> Void) {
        x0 = x.lowerBound
        z0 = z.lowerBound
        self.cell = cell
        nx = max(Int(((x.upperBound - x0) / cell).rounded(.up)) + 1, 2)
        nz = max(Int(((z.upperBound - z0) / cell).rounded(.up)) + 1, 2)
        lit = []
        let nx = self.nx, nz = self.nz, n = nx * nz
        var high = [Float](repeating: 0, count: n), own = [UInt8](repeating: 0, count: n)
        for j in 0..<nz {
            for i in 0..<nx {
                let px = x0 + Float(i) * cell, pz = z0 + Float(j) * cell
                high[j * nx + i] = floor(px, pz)
                own[j * nx + i] = stone(px, pz)
            }
        }
        let top = high.max() ?? 0
        var sum = [Float](repeating: 0, count: n)

        // the rays, spread evenly over the cone or the disk and over the sky, and a camera at each looking at what
        // stands there
        let t = light.toward
        let u = norm(simd_cross(t, V3(0, 0, 1)), V3(1, 0, 0)), v = simd_cross(t, u)
        let aim = light.at - t * light.away
        let mid = V3((x.lowerBound + x.upperBound) / 2, top, (z.lowerBound + z.upperBound) / 2)
        let direct = FloorShade.rays, sky = light.scattered > 0 ? FloorShade.skyRays : 0
        var rays: [(from: V3, parallel: Bool, weight: Float, eye: Camera, wide: Int, high: Int)] = []
        for k in 0..<(direct + sky) {
            let inSky = k >= direct, m = inSky ? k - direct : k, of = inSky ? sky : direct
            let r = ((Float(m) + 0.5) / Float(of)).squareRoot(), a = Float(m) * 2.39996
            let parallel = inSky || light.parallel
            let from: V3
            if inSky {
                from = V3(sin(r * light.sky) * cos(a), cos(r * light.sky), sin(r * light.sky) * sin(a))
            } else {
                let side = u * cos(a) + v * sin(a)
                from = light.parallel ? norm(t * cos(r * light.size) + side * sin(r * light.size)) : light.at + side * (r * light.size)
            }
            let at = parallel ? mid + from * 100 : from
            let fwd = parallel ? -from : norm(aim - from)
            let right = norm(V3(1, 0, 0) - fwd * fwd.x, V3(0, 0, 1))
            var eye = Camera(pos: at, right: right, up: simd_cross(right, fwd), fwd: fwd,
                             focal: (parallel ? 100 : simd_length(aim - at)) / light.grain, aspect: 1, cx: 0, cy: 0)
            var w = 0, h = 0
            if let box = things {
                var lo = V3(repeating: .greatestFiniteMagnitude), hi = -lo
                for c in 0..<8 {
                    let q = V3(c & 1 == 0 ? box.lo.x : box.hi.x, c & 2 == 0 ? box.lo.y : box.hi.y, c & 4 == 0 ? box.lo.z : box.hi.z)
                    let s = eye.project(q)
                    lo = pointwiseMin(lo, s)
                    hi = pointwiseMax(hi, s)
                }
                if lo.x.isFinite, hi.x.isFinite, lo.y.isFinite, hi.y.isFinite {
                    eye.cx = 2 - lo.x.rounded(.down)
                    eye.cy = 2 - lo.y.rounded(.down)
                    w = min(Int((hi.x - lo.x).rounded(.up)) + 4, ShadowMap.most * 2)
                    h = min(Int((hi.y - lo.y).rounded(.up)) + 4, ShadowMap.most * 2)
                }
            }
            let weight = inSky ? light.scattered / Float(sky) : (1 - light.scattered) / Float(direct)
            rays.append((parallel ? from : at, parallel, weight, eye, w, h))
        }
        let map = CellBuffer(depths: max(rays.map(\.wide).max() ?? 1, 1), rows: max(rays.map(\.high).max() ?? 1, 1))
        let cols = map.cols, bias = 0.5 * light.grain

        var over = [Float](repeating: 0, count: n)
        for ray in rays {
            let eye = ray.eye, w = ray.wide, h = ray.high
            if ray.parallel { shadowOfFloor(ray.from, high, into: &over) }
            if w > 0 && h > 0 {
                for r in 0..<h {
                    for c in 0..<w { map.depth[r * cols + c] = .greatestFiniteMagnitude }
                }
                draw(map, eye)
            }
            map.depth.withUnsafeBufferPointer { d in high.withUnsafeBufferPointer { high in own.withUnsafeBufferPointer { own in
                for j in 0..<nz {
                    for i in 0..<nx {
                        let k = j * nx + i
                        let p = V3(x0 + Float(i) * cell, high[k], z0 + Float(j) * cell)
                        var seen: Float = 1
                        if w > 0 && h > 0 {
                            // what stands there: the four cells of the map round the point, each a hard test
                            let s = eye.project(p)
                            let fx = s.x - 0.5, fy = s.y - 0.5
                            if fx > -1, fy > -1, fx < Float(w), fy < Float(h) {
                                let ix = Int(fx.rounded(.down)), iy = Int(fy.rounded(.down))
                                let a = fx - Float(ix), b = fy - Float(iy), z = s.z - bias
                                @inline(__always) func hid(_ c: Int, _ r: Int) -> Float {
                                    c >= 0 && r >= 0 && c < w && r < h && d[r * cols + c] < z ? 1 : 0
                                }
                                seen -= lerp(lerp(hid(ix, iy), hid(ix + 1, iy), a), lerp(hid(ix, iy + 1), hid(ix + 1, iy + 1), a), b)
                            }
                        }
                        // the floor's own rises, in one sweep for parallel rays; a stone, which is lit or not by
                        // which way it faces, looks past itself
                        if seen > 0 && (ray.parallel && own[k] == 0 ? over[k] > p.y + 0.002
                                        : floorHides(p, k, from: ray.from, parallel: ray.parallel, high, own, top)) { seen = 0 }
                        sum[k] += seen * ray.weight
                    }
                }
            } } }
        }
        // where every ray gets through, all of the light does
        lit = sum.map { $0 > 0.9999 ? 1 : pow(max($0, 0), deep) }
    }

    /// Whether the floor itself is between a point of the grid and the light, marched towards it a point of the grid at
    /// a time until the ray is over the highest point there is. `from` is the way to the light when its rays are
    /// parallel, else where it is.
    @inline(__always) private func floorHides(_ p: V3, _ k: Int, from: V3, parallel: Bool, _ high: UnsafeBufferPointer<Float>,
                                              _ own: UnsafeBufferPointer<UInt8>, _ top: Float) -> Bool {
        let to = parallel ? from : from - p
        let flat = (to.x * to.x + to.z * to.z).squareRoot()
        guard flat > 1e-5 else { return false }
        let rise = to.y / flat, dx = to.x / flat, dz = to.z / flat, end = parallel ? Float.greatestFiniteMagnitude : flat
        guard rise > 0 else { return true }
        let me = own[k], nx = self.nx
        let lastX = Float(nx - 1), lastZ = Float(nz - 1), climb = rise * cell
        let sx = (p.x - x0) / cell, sz = (p.z - z0) / cell, far = end / cell
        var t: Float = 1
        while t < far {
            let y = p.y + climb * t
            if y > top { return false }
            let fx = sx + dx * t, fz = sz + dz * t
            guard fx >= 0, fz >= 0, fx < lastX, fz < lastZ else { return false }
            let i = Int(fx), j = Int(fz)
            let a = fx - Float(i), b = fz - Float(j), q = j * nx + i
            let hh = lerp(lerp(high[q], high[q + 1], a), lerp(high[q + nx], high[q + nx + 1], a), b)
            if hh > y + 0.002 {
                let there = own[(j + (b < 0.5 ? 0 : 1)) * nx + i + (a < 0.5 ? 0 : 1)]
                if me == 0 || there != me { return true }
            }
            t += 1
        }
        return false
    }

    /// For parallel rays along `to`: how high over each point of the grid the shadow of the floor between it and the
    /// light reaches, found in one sweep from the side the light is on, a row or a column at a time.
    private func shadowOfFloor(_ to: V3, _ high: [Float], into over: inout [Float]) {
        let nx = self.nx, nz = self.nz
        for k in over.indices { over[k] = -.greatestFiniteMagnitude }
        let flat = (to.x * to.x + to.z * to.z).squareRoot()
        guard flat > 1e-5 else { return }
        // along x when the light is more to a side than in front or behind, else along z
        let alongX = abs(to.x) >= abs(to.z)
        let lead = alongX ? to.x : to.z, slant = (alongX ? to.z : to.x) / abs(lead)
        let drop = to.y * cell / abs(lead), step = lead > 0 ? 1 : -1
        let lines = alongX ? nx : nz, across = alongX ? nz : nx
        @inline(__always) func at(_ line: Int, _ a: Int) -> Int { alongX ? a * nx + line : line * nx + a }
        // the shadow over each point: the higher of the floor there and the shadow one line nearer the light, lower by
        // as much as the ray falls in between
        var line = lead > 0 ? lines - 2 : 1
        while line >= 0 && line < lines {
            let up = line + step
            for a in 0..<across {
                let f = Float(a) + slant, i = Int(f.rounded(.down)), u = f - Float(i)
                guard i >= 0, i + 1 < across else { continue }
                let si = max(over[at(up, i)], high[at(up, i)]), sj = max(over[at(up, i + 1)], high[at(up, i + 1)])
                over[at(line, a)] = lerp(si, sj, u) - drop
            }
            line -= step
        }
    }

    /// How far over a floor at height `floor` the shadow of what is in a box can fall, and `margin` more.
    static func reach(of box: (lo: V3, hi: V3), _ light: Light, floor: Float, margin: Float)
        -> (x: ClosedRange<Float>, z: ClosedRange<Float>) {
        var lo = box.lo, hi = box.hi
        let t = light.toward
        let u = norm(simd_cross(t, V3(0, 0, 1)), V3(1, 0, 0)), v = simd_cross(t, u)
        for k in 0..<(light.scattered > 0 ? 18 : 9) {
            let a = Float(k) * TAU / 8, side = k % 9 == 8 ? V3.zero : u * cos(a) + v * sin(a)
            for c in 0..<8 {
                let q = V3(c & 1 == 0 ? box.lo.x : box.hi.x, c & 2 == 0 ? box.lo.y : box.hi.y, c & 4 == 0 ? box.lo.z : box.hi.z)
                let d = k >= 9 ? V3(sin(light.sky) * cos(a), cos(light.sky), sin(light.sky) * sin(a))
                    : light.parallel ? norm(t * cos(light.size) + side * sin(light.size)) : norm(light.at + side * light.size - q)
                guard d.y > 0.05 else { continue }
                let f = q - d * (max(q.y - floor, 0) / d.y)
                lo = pointwiseMin(lo, f)
                hi = pointwiseMax(hi, f)
            }
        }
        return (lo.x - margin...hi.x + margin, lo.z - margin...hi.z + margin)
    }

    /// Whether the grid reaches this place.
    func covers(_ x: Float, _ z: Float) -> Bool {
        let fx = (x - x0) / cell, fz = (z - z0) / cell
        return fx >= 0 && fz >= 0 && fx < Float(nx - 1) && fz < Float(nz - 1)
    }

    /// The share of the light that reaches the floor at this place, 1 off the grid.
    @inline(__always) func at(_ x: Float, _ z: Float) -> Float {
        let fx = (x - x0) / cell, fz = (z - z0) / cell
        guard fx >= 0, fz >= 0, fx < Float(nx - 1), fz < Float(nz - 1) else { return 1 }
        let i = Int(fx), j = Int(fz), a = fx - Float(i), b = fz - Float(j), k = j * nx + i
        return lit.withUnsafeBufferPointer { l in lerp(lerp(l[k], l[k + 1], a), lerp(l[k + nx], l[k + nx + 1], a), b) }
    }
}
