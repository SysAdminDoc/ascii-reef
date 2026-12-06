// Stand-ins for the Apple simd functions the scene code calls, so the
// original sources build unchanged with the Swift toolchain for Windows.
// The Rust port (src/core.rs) computes these the same way.

@inline(__always) func simd_dot(_ a: SIMD3<Float>, _ b: SIMD3<Float>) -> Float {
    a.x * b.x + a.y * b.y + a.z * b.z
}

@inline(__always) func simd_length_squared(_ a: SIMD3<Float>) -> Float { simd_dot(a, a) }

@inline(__always) func simd_length(_ a: SIMD3<Float>) -> Float { simd_length_squared(a).squareRoot() }

@inline(__always) func simd_cross(_ a: SIMD3<Float>, _ b: SIMD3<Float>) -> SIMD3<Float> {
    SIMD3(a.y * b.z - a.z * b.y, a.z * b.x - a.x * b.z, a.x * b.y - a.y * b.x)
}

@inline(__always) func simd_clamp(_ x: SIMD3<Float>, _ lo: SIMD3<Float>, _ hi: SIMD3<Float>) -> SIMD3<Float> {
    SIMD3(min(max(x.x, lo.x), hi.x), min(max(x.y, lo.y), hi.y), min(max(x.z, lo.z), hi.z))
}
