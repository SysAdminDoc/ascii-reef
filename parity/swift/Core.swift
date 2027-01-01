import Foundation
#if canImport(simd)
import simd
#endif

typealias V3 = SIMD3<Float>

let TAU: Float = 2 * .pi

// What is not a number comes out as the low end, where `max` would pass it on.
@inline(__always) func clamp01(_ x: Float) -> Float { min(x > 0 ? x : 0, 1) }
@inline(__always) func clampf(_ x: Float, _ a: Float, _ b: Float) -> Float { min(x > a ? x : a, b) }
@inline(__always) func lerp(_ a: Float, _ b: Float, _ t: Float) -> Float { a + (b - a) * t }
@inline(__always) func lerp(_ a: V3, _ b: V3, _ t: Float) -> V3 { a + (b - a) * t }
/// Division that rounds down for negative numbers too, as `>>` does.
@inline(__always) func floorDiv(_ a: Int, _ b: Int) -> Int { a >= 0 ? a / b : -((-a + b - 1) / b) }

@inline(__always) func smooth(_ e0: Float, _ e1: Float, _ x: Float) -> Float {
    let t = clamp01((x - e0) / (e1 - e0))
    return t * t * (3 - 2 * t)
}

@inline(__always) func rgb(_ r: Float, _ g: Float, _ b: Float) -> V3 { V3(r, g, b) / 255 }

@inline(__always) func norm(_ v: V3, _ fallback: V3 = V3(0, 1, 0)) -> V3 {
    let l2 = simd_length_squared(v)
    return l2 > 1e-12 ? v / l2.squareRoot() : fallback
}

@inline(__always) func wrapAngle(_ a: Float) -> Float {
    var x = a
    while x > .pi { x -= TAU }
    while x < -.pi { x += TAU }
    return x
}

@inline(__always) func ch(_ s: Unicode.Scalar) -> UInt8 { UInt8(s.value) }

/// Small deterministic generator (xorshift64*).
struct RNG {
    private var s: UInt64

    init(_ seed: UInt64) {
        s = (seed &+ 0x9E37_79B9_7F4A_7C15) | 1
        for _ in 0..<8 { _ = next() }
    }

    mutating func next() -> UInt64 {
        s ^= s >> 12
        s ^= s << 25
        s ^= s >> 27
        return s &* 2_685_821_657_736_338_717
    }

    mutating func uni() -> Float { Float(next() >> 40) / 16_777_216 }
    mutating func range(_ a: Float, _ b: Float) -> Float { a + (b - a) * uni() }
    mutating func int(_ n: Int) -> Int { Int(next() >> 33) % max(n, 1) }

    mutating func normal() -> Float {
        let u = max(uni(), 1e-6)
        let v = uni()
        return (-2 * log(u)).squareRoot() * cos(TAU * v)
    }
}

@inline(__always) func hash01(_ x: Int, _ y: Int) -> Float {
    var h = UInt32(truncatingIfNeeded: x) &* 0x85EB_CA6B
    h ^= UInt32(truncatingIfNeeded: y) &* 0xC2B2_AE35
    h ^= h >> 15
    h = h &* 0x2C1B_3C6D
    h ^= h >> 12
    h = h &* 0x297A_2D39
    h ^= h >> 15
    return Float(h >> 8) / 16_777_216
}

/// Value noise in [0, 1].
func vnoise(_ x: Float, _ y: Float) -> Float {
    // far out, or not a number, it is the middle: Int() would stop the program
    guard abs(x) < 1e9, abs(y) < 1e9 else { return 0.5 }
    let xi = x.rounded(.down), yi = y.rounded(.down)
    let fx = x - xi, fy = y - yi
    let ix = Int(xi), iy = Int(yi)
    let u = fx * fx * (3 - 2 * fx)
    let v = fy * fy * (3 - 2 * fy)
    let a = lerp(hash01(ix, iy), hash01(ix + 1, iy), u)
    let b = lerp(hash01(ix, iy + 1), hash01(ix + 1, iy + 1), u)
    return lerp(a, b, v)
}

/// The eye of the scene. Screen space is the character grid: x in columns,
/// y in rows (down), z is the distance along the view axis.
struct Camera {
    var pos = V3(0, 0.45, 5.6)
    var right = V3(1, 0, 0)
    var up = V3(0, 1, 0)
    var fwd = V3(0, 0, -1)
    var focal: Float = 100  // rows per world unit at distance 1
    var aspect: Float = 2   // cell height / cell width
    var cx: Float = 0
    var cy: Float = 0
    /// how far from the eye the water starts to dim things
    var hazeFrom: Float = 4.7

    @inline(__always) func project(_ p: V3) -> V3 {
        let d = p - pos
        let z = max(simd_dot(d, fwd), 0.05)
        let k = focal / z
        return V3(cx + simd_dot(d, right) * k * aspect, cy - simd_dot(d, up) * k, z)
    }

    /// Things further from the eye sink into the dark water.
    @inline(__always) func fog(_ z: Float) -> Float { clampf(1 - (z - hazeFrom) * 0.3, 0.3, 1) }

    /// How far off the ray through the middle of a cell meets ground drawn in steps of `step`, the step that reached it
    /// being at `p`, depth `d`: where the plane through `p` with that slope is, within that step.
    @inline(__always) func depth(_ c: Int, _ r: Int, ground p: V3, slope: (x: Float, z: Float) = (0, 0), drawn d: Float,
                                 step: Float) -> Float {
        let a = (Float(c) + 0.5 - cx) / (focal * aspect), b = (cy - Float(r) - 0.5) / focal
        let across = b - slope.x * a + slope.z
        let off = p.y - pos.y + slope.x * (pos.x - p.x) + slope.z * (pos.z - p.z)
        return across != 0 ? clampf(off / across, d - step, d) : d
    }

    /// How many cells across and down from where this eye shows what is at depth `d`, `first` saw it: `first` being this
    /// eye before it moved across its view.
    @inline(__always) func shift(depth d: Float, by first: Camera) -> SIMD2<Float> {
        let moved = pos - first.pos
        return SIMD2(first.cx - cx + simd_dot(moved, right) * focal * aspect / d, first.cy - cy - simd_dot(moved, up) * focal / d)
    }

    /// The cell `first` saw what this cell shows at depth `d` in.
    @inline(__always) func laid(_ c: Int, _ r: Int, depth d: Float, by first: Camera) -> (c: Int, r: Int) {
        Camera.laid(c, r, shift(depth: d, by: first))
    }

    @inline(__always) static func laid(_ c: Int, _ r: Int, _ shift: SIMD2<Float>) -> (c: Int, r: Int) {
        (Int((Float(c) + 0.5 + shift.x).rounded(.down)), Int((Float(r) + 0.5 + shift.y).rounded(.down)))
    }
}

@inline(__always) func armFog(_ z: Float) -> Float { clampf(1.04 - (z - 4.9) * 0.36, 0.36, 1) }

let lightDir: V3 = norm(V3(-0.3, 0.9, 0.35))
/// The light the anemone's arms are shaded with comes more from the side,
/// so that each arm is round rather than flat.
let sideLight: V3 = norm(V3(-0.75, 0.5, 0.45))
