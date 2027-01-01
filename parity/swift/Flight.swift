import Foundation
#if canImport(simd)
import simd
#endif

/// A slow flight of the eye over what the place built, for screens that keep what stands still on them (OLED): it goes
/// sideways and up and down, looking the same way, on two sums of slow sines whose periods never come round together.
struct Flight {
    /// how far it goes either way: about this many characters at the middle of the place; 0 stays put
    var chars: Float = 0
    private var phase = SIMD4<Float>.zero
    /// seconds: two for going across, two for going up and down
    private static let periods = SIMD4<Float>(241, 397, 293, 461)

    init() {}

    /// Its own dice, from the seed: nobody else draws from them.
    init(seed: UInt64) {
        var dice = RNG(seed ^ 0xF1_1647)
        phase = SIMD4(dice.range(0, TAU), dice.range(0, TAU), dice.range(0, TAU), dice.range(0, TAU))
    }

    /// Where along each way it is at `t`, -1...1.
    func at(_ t: Float) -> SIMD2<Float> {
        let a = SIMD4<Float>(t, t, t, t) * (TAU / Flight.periods) + phase
        return SIMD2(0.6 * sin(a.x) + 0.4 * sin(a.y), 0.6 * sin(a.z) + 0.4 * sin(a.w))
    }

    /// How far the eye is moved at `t`. `perUnit`: how many columns what is at the middle of the place moves for each
    /// unit the eye does; `across`, `down`, `up`: the most the place lets it go each way, in units.
    func offset(_ t: Float, perUnit: Float, across: Float = .infinity, down: Float, up: Float) -> V3 {
        guard chars > 0, perUnit > 0 else { return .zero }
        let reach = chars / perUnit, p = at(t)
        // the two ways up and down meet smoothly at the middle
        let vertical = lerp(min(reach, down), min(reach, up), smooth(-1, 1, p.y))
        return V3(p.x * min(reach, across), p.y * vertical, 0)
    }
}
