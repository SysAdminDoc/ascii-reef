import Foundation
#if canImport(simd)
import simd
#endif

enum SceneKind: String, CaseIterable {
    case reef, aquarium, forest
    /// open water seen from its floor, looking up at the surface
    case surface
    /// bare sand and the crab close up, to look at it
    case stage
    /// open water over bare sand and a jellyfish close up
    case water
}

/// What stands or grows in a scene and can be left out of it.
enum Scenery: String, CaseIterable {
    case anemone, fans, stones, grass, clam, kelp

    var scene: SceneKind {
        switch self {
        case .anemone, .fans: return .reef
        case .stones, .grass, .clam: return .aquarium
        case .kelp: return .forest
        }
    }

    var title: String {
        switch self {
        case .anemone: return "Anemone and its mound"
        case .fans: return "Red sea fans"
        case .stones: return "Stones"
        case .grass: return "Sea grass"
        case .clam: return "Clam"
        case .kelp: return "Kelp"
        }
    }
}

/// How a scene is described to the options, the settings file and the menus: what `Species` is for an animal. Each
/// habitat says it of itself, in `place`.
struct Place {
    /// its `SceneKind`, as it is written: "surface"
    let key: String
    /// its name in a menu, "Kelp forest", and on a tab, where room is short: "Kelp"
    let title: String
    let tab: String
    /// one sentence for a tooltip and the settings file
    let about: String
    /// what its options' keys have in front of them in the macOS property list; the reef's came first and have nothing
    let prefix: String
    /// whether there is a floor to walk on: without one nothing that walks is there
    let hasFloor: Bool
    /// what about the place itself the user can turn, while the scene runs
    let knobs: [Knob]

    init(key: String, title: String, tab: String? = nil, about: String, prefix: String? = nil, hasFloor: Bool = true,
         knobs: [Knob] = []) {
        self.key = key
        self.title = title
        self.tab = tab ?? title
        self.about = about
        self.prefix = prefix ?? key
        self.hasFloor = hasFloor
        self.knobs = knobs
    }

    /// One thing about a place the user can turn: a number of its own or one of a few words, the usual until the user
    /// says otherwise. The place is given it as it is, by `Habitat.set`, whenever it changes.
    struct Knob {
        /// how a number reads: 35°, +20%, or 0.35
        enum Unit {
            case degrees
            /// next to the usual, 0 being the usual
            case percent
            case plain
        }

        /// What kind of setting it is.
        enum Kind {
            /// a number within a range, `usual` until the user says otherwise; `step` is how far one press of an
            /// arrow moves its slider
            case number(ClosedRange<Float>, usual: Float, step: Float, unit: Unit)
            /// one of these words, the first until the user says otherwise, each with its name in a menu
            case choice([(word: String, title: String)])
        }

        /// "tilt": lower-case letters, 3...12; no option of an animal has the same
        let key: String
        /// "Camera angle"
        let title: String
        /// one sentence about what it does
        let about: String
        let kind: Kind

        init(key: String, title: String, about: String, range: ClosedRange<Float>, usual: Float, step: Float, unit: Unit) {
            self.key = key
            self.title = title
            self.about = about
            kind = .number(range, usual: usual, step: step, unit: unit)
        }

        init(key: String, title: String, about: String, choice: [(word: String, title: String)]) {
            self.key = key
            self.title = title
            self.about = about
            kind = .choice(choice)
        }

        /// the words of a choice, the default first; none for a number
        var words: [String] {
            if case .choice(let all) = kind { return all.map(\.word) }
            return []
        }

        /// the usual of a number; 0 for a choice
        var usual: Float {
            if case .number(_, let usual, _, _) = kind { return usual }
            return 0
        }

        /// How a number reads next to its slider.
        func shows(_ value: Float) -> String {
            guard case .number(_, _, let step, let unit) = kind else { return "" }
            switch unit {
            case .degrees: return String(format: step < 1 ? "%.1f°" : "%.0f°", value)
            case .percent: return String(format: "%+.0f%%", value * 100)
            case .plain: return String(format: "%.2f", value)
            }
        }
    }
}

extension SceneKind {
    /// What the scene says of itself; the two close-ups are no scene of their own and say the least.
    var place: Place {
        switch self {
        case .reef: return Reef.place
        case .aquarium: return Aquarium.place
        case .forest: return Forest.place
        case .surface: return Surface.place
        case .stage, .water:
            return Place(key: rawValue, title: rawValue.capitalized, about: "One animal alone, close up.", hasFloor: self == .stage)
        }
    }
}

/// The character grid a scene is drawn into.
struct Grid {
    let cols: Int
    let rows: Int
    let cellAspect: Float
    /// Cells along a line for each one at the default character size (see `ReefRenderer.density`).
    /// What a place measures in cells takes this many times more of them, to look the same.
    var density: Float = 1

    /// width over height of the whole picture
    var aspect: Float { Float(cols) / (Float(rows) * cellAspect) }
}

/// A place animals can be put in: its floor, what stands and grows there, its water and its light.
protocol Habitat: AnyObject {
    /// what the options, the settings file and the menus are told of it
    static var place: Place { get }
    var seabed: Seabed { get }
    /// where the animals may be, and what is there for them, as the place describes it
    var room: Room { get }
    var cam: Camera { get set }
    /// The eye of the first frame. What is laid on the world a cell at a time (grains, specks, lanes of light) is laid
    /// out by the cells it sees and stays where it was laid as the eye sways.
    var firstEye: Camera { get set }
    /// how the eye flies over the place, on top of its own sway
    var flight: Flight { get set }
    /// everyone in the water now, in the order they step
    var movers: [Mover] { get set }
    /// whether there is a floor to walk on
    var walkable: Bool { get }
    /// how large animals are here next to the reef
    var scale: Float { get }
    /// which way the water as a whole is going, and how fast
    func current(_ t: Float) -> V3
    /// the water behind everything, at the top of the picture and at its bottom
    var water: (top: V3, deep: V3) { get }
    /// where its light comes from
    var light: Light { get }

    func step(dt: Float, t: Float, rng: inout RNG)
    func look(_ t: Float)
    /// One of its `place.knobs` that is a number has been turned, or is as it was saved: its value as it is. It may come at any moment
    /// between two frames, and the picture follows without the scene starting over.
    func set(_ knob: String, to value: Float)
    /// The same for a knob that is a choice: the word chosen.
    func set(_ knob: String, to word: String)
    /// Draws everything. `cast` draws the animals as an eye sees them, into the picture or into a map of the place's
    /// own, such as one of what its light reaches; `silt` what they raised from the floor.
    func draw(_ buf: CellBuffer, t: Float, cast: (CellBuffer, Camera) -> Void, silt: (Camera) -> Void)
    /// The character and colour of a cell that is water, floor or something of this place, `lit` saying how much of
    /// the light reaches a point. True if it is a character of an object.
    func resolve(_ buf: CellBuffer, _ c: Int, _ r: Int, t: Float, lit: ShadowMap) -> Bool
    /// After every cell has its character: light that falls on whole surfaces, per cell.
    func finish(_ buf: CellBuffer, backdrop: inout [V3], t: Float)
}

extension Habitat {
    var scale: Float { 1 }
    var walkable: Bool { true }
    func current(_ t: Float) -> V3 { .zero }
    func set(_ knob: String, to value: Float) {}
    func set(_ knob: String, to word: String) {}
    var water: (top: V3, deep: V3) { (V3(0.016, 0.026, 0.050), V3(0.004, 0.006, 0.012)) }
    var light: Light { Light(sun: lightDir) }
    func finish(_ buf: CellBuffer, backdrop: inout [V3], t: Float) {}
}
