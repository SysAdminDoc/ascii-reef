import Foundation
import simd

enum SceneKind: String, CaseIterable {
    case reef, aquarium
    /// bare sand and the crab close up, to look at it
    case stage
}

/// The character grid a scene is drawn into.
struct Grid {
    let cols: Int
    let rows: Int
    let cellAspect: Float

    /// width over height of the whole picture
    var aspect: Float { Float(cols) / (Float(rows) * cellAspect) }
}

/// A place the fish and the crab can be put in: its floor, what stands and grows there, its water and its light.
protocol Habitat: AnyObject {
    var seabed: Seabed { get }
    var ground: CrabGround { get }
    var bounds: SwimBounds { get set }
    var cam: Camera { get }
    /// who is in the water now
    var school: [Fish] { get set }
    var crab: Crab? { get set }
    var crabStart: V3 { get }
    var fishStart: V3 { get }
    var fishSize: Float { get }
    /// the water behind everything, at the top of the picture and at its bottom
    var water: (top: V3, deep: V3) { get }
    /// how far from the eye things start to dim
    var hazeFrom: Float { get }

    func step(dt: Float, t: Float, rng: inout RNG)
    func look(_ t: Float)
    /// Draws everything. `cast` draws the fish and the crab as an eye sees them, `silt` what they raised from the floor.
    func draw(_ buf: CellBuffer, t: Float, cast: (Camera) -> Void, silt: (Camera) -> Void)
    /// The character and colour of a cell that is water, floor or something of this place. True if it is a character of an object.
    func resolve(_ buf: CellBuffer, _ c: Int, _ r: Int, t: Float) -> Bool
    /// After every cell has its character: light that falls on whole surfaces, per cell.
    func finish(_ buf: CellBuffer, backdrop: inout [V3], t: Float)
}

extension Habitat {
    var fishSize: Float { 1.2 }
    var hazeFrom: Float { 4.7 }
    var water: (top: V3, deep: V3) { (V3(0.016, 0.026, 0.050), V3(0.004, 0.006, 0.012)) }
    func finish(_ buf: CellBuffer, backdrop: inout [V3], t: Float) {}
}
