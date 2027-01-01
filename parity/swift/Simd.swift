#if !canImport(simd)
// Apple's simd module is not there on Linux or Windows; the vector types are in the standard library.

@inlinable @inline(__always)
func simd_dot(_ a: SIMD3<Float>, _ b: SIMD3<Float>) -> Float { a.x * b.x + a.y * b.y + a.z * b.z }

@inlinable @inline(__always)
func simd_dot(_ a: SIMD2<Float>, _ b: SIMD2<Float>) -> Float { a.x * b.x + a.y * b.y }

@inlinable @inline(__always)
func simd_length_squared(_ v: SIMD3<Float>) -> Float { simd_dot(v, v) }

@inlinable @inline(__always)
func simd_length_squared(_ v: SIMD2<Float>) -> Float { simd_dot(v, v) }

@inlinable @inline(__always)
func simd_length(_ v: SIMD3<Float>) -> Float { simd_dot(v, v).squareRoot() }

@inlinable @inline(__always)
func simd_length(_ v: SIMD2<Float>) -> Float { simd_dot(v, v).squareRoot() }

@inlinable @inline(__always)
func simd_cross(_ a: SIMD3<Float>, _ b: SIMD3<Float>) -> SIMD3<Float> {
    SIMD3<Float>(a.y * b.z - a.z * b.y, a.z * b.x - a.x * b.z, a.x * b.y - a.y * b.x)
}

@inlinable @inline(__always)
func simd_clamp(_ x: SIMD3<Float>, _ lo: SIMD3<Float>, _ hi: SIMD3<Float>) -> SIMD3<Float> {
    x.clamped(lowerBound: lo, upperBound: hi)
}

@inlinable @inline(__always)
func simd_clamp(_ x: Float, _ lo: Float, _ hi: Float) -> Float { min(max(x, lo), hi) }
#endif
