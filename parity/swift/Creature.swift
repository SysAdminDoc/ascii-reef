import Foundation
#if canImport(simd)
import simd
#endif

/// Something that pushes the arms of the anemone aside as it moves.
protocol Mover: AnyObject {
    var pos: V3 { get }
    var vel: V3 { get }
    func pushOut(_ p: V3, margin: Float) -> V3?
}

/// Where a kind of animal lives: in open water, or on the floor.
enum Realm {
    /// swims anywhere there is water
    case water
    /// needs a floor to stand on: it is not in a scene without one
    case floor
}

/// How a kind of animal is described to the options, the settings file and the menus.
struct Species {
    /// "seahorse": lower-case letters and digits, 3...16; the stem of its options' keys
    let key: String
    /// "seahorse", as in a sentence
    let name: String
    /// "seahorses"
    let names: String
    /// "Seahorse", on its box in the options windows
    let title: String
    /// One sentence for a tooltip and the settings file: "The seahorse: it swims upright and snaps up food."
    let about: String
    /// whether it swims or walks
    let realm: Realm
    /// the scenes it is in until the user says otherwise (may be empty)
    let home: [SceneKind]
    /// across its body in world units, on the reef, before any option
    let size: Float
    /// across its body before any option in a scene where it is not `size` × how large animals are there next to the
    /// reef: a crab of the tank is as large as one of the reef, where a fish is smaller
    let sizes: [SceneKind: Float]
    /// how many there can be at most, 1...9
    let most: Int
    /// how many parts one animal draws with, 1...64: a part gets a rim of its own where it lies on another
    let parts: Int
    /// how hard it is to push aside when it is in another's way: a fish is 1, a crab 3, a jellyfish 0.4
    let heft: Float
    /// what about it the user can turn
    let knobs: [Knob]
    /// how many of it a scene has until the user says otherwise, and how far from one size, where that is not one
    let crowds: [SceneKind: Crowd]

    /// `title`: its name with a capital unless it says otherwise.
    init(key: String, name: String, names: String, title: String? = nil, about: String, realm: Realm, home: [SceneKind] = [],
         size: Float, sizes: [SceneKind: Float] = [:], most: Int = 5, parts: Int = 8, heft: Float = 1, knobs: [Knob] = [],
         crowds: [SceneKind: Crowd] = [:]) {
        self.key = key
        self.name = name
        self.names = names
        self.title = title ?? name.prefix(1).uppercased() + name.dropFirst()
        self.about = about
        self.realm = realm
        self.home = home
        self.size = size
        self.sizes = sizes
        self.most = most
        self.parts = parts
        self.heft = heft
        self.knobs = knobs
        self.crowds = crowds
    }

    /// What a scene has of it until the user says otherwise: in each of its homes, its crowd there, or one of one size.
    func defaults(in kind: SceneKind) -> SpeciesOptions {
        var o = SpeciesOptions()
        o.on = home.contains(kind)
        if let c = crowds[kind] {
            o.count = c.count
            o.spread = c.spread
        }
        return o
    }

    /// How many there are of a kind, and how far they are from one size, 0...1 either way.
    struct Crowd {
        let count: Int
        let spread: Float
    }

    /// One thing about a species the user can turn. Nested, because the options windows have sliders of that name.
    struct Knob {
        enum Kind {
            /// Next to the usual: 0 is the usual, and the range must hold 0. The animal is given 1 + the value, after the spread.
            case amount(ClosedRange<Float>)
            /// A value of its own, `usual` until the user says otherwise. The animal is given it as it is, the spread
            /// added to it and the sum kept in the range.
            case level(ClosedRange<Float>, usual: Float)
            /// one of these words; the first is the default
            case choice([String])
        }

        /// "tail": lower-case letters, 3...12
        let key: String
        /// "Tail"
        let title: String
        /// one sentence about what it does
        let about: String
        let kind: Kind
        /// how far one press of an arrow moves a slider: 0.01 unless it says otherwise
        let step: Float?
        /// For the tools that show one animal alone: no option, no window, no flag has it.
        let tool: Bool
        /// For the species that came with the project, whose keys are older than this scheme: the key it is stored
        /// under in place of the one `SceneOptions.key` makes. Refused for any other species.
        let storedKey: String?
        /// For the same: a choice of two words stored as a flag, false for the first and true for the second.
        let storedAsFlag: Bool

        init(key: String, title: String, about: String, kind: Kind, step: Float? = nil, tool: Bool = false,
             storedKey: String? = nil, storedAsFlag: Bool = false) {
            self.key = key
            self.title = title
            self.about = about
            self.kind = kind
            self.step = step
            self.tool = tool
            self.storedKey = storedKey
            self.storedAsFlag = storedAsFlag
        }
    }
}

/// The day outside. The engine never reads the system clock: whoever shows the scene sets this.
struct Clock: Equatable {
    /// 0..<24, local time
    var hour: Float = 12
    /// of the year, 1...366
    var day: Int = 172

    /// 0 in daylight, 1 at night, easing over dawn (6 to 7) and dusk (19 to 20)
    var night: Float {
        let h = hour - 24 * (hour / 24).rounded(.down)
        return 1 - smooth(6, 7, h) + smooth(19, 20, h)
    }
}

/// What another animal looks like from outside.
struct Body {
    /// its `Species.key`
    let species: String
    /// the same for the whole life of the animal, and no other has it
    let id: Int
    let pos: V3
    let vel: V3
    /// a unit vector: where its front points
    let facing: V3
    /// across its body, as its species means it
    let size: Float
    /// how thick its trunk is, from the line through its middle
    let radius: Float
    /// half its length along `facing`, the rounded ends not counted: 0 for something round
    let reach: Float
    /// how hard it is to push aside
    let heft: Float
    /// whether it walks on the floor
    let onFloor: Bool
    /// 0 calm ... 1 threatening, as a crab with its claws up
    let alarm: Float
    /// a word its species uses for what it is doing now; "" if it says nothing
    let mood: String
}

extension Body {
    /// the line through the middle of its trunk, front end first
    var spine: (front: V3, back: V3) { (pos + facing * reach, pos - facing * reach) }

    /// How far its trunk is from another's, below 0 where the two are in one another; of two that walk, across the floor.
    func gap(to o: Body) -> Float {
        let a = spine, b = o.spine
        let (pa, pb) = closest(a.front, a.back, b.front, b.back)
        var d = pb - pa
        if onFloor && o.onFloor { d.y = 0 }
        return simd_length(d) - radius - o.radius
    }

    /// How far its trunk is from a ball at `p`, below 0 where the ball is in it.
    func gap(to p: V3, radius r: Float) -> Float { simd_length(p - onSpine(p)) - radius - r }

    /// Where a point that is within `margin` of its trunk goes to be out of it; nil if it is not in it.
    func clear(_ p: V3, margin: Float) -> V3? {
        let n = onSpine(p), off = p - n, len = simd_length(off), r = radius + margin
        guard len < r else { return nil }
        return n + (len > 1e-5 ? off / len : V3(0, 1, 0)) * r
    }

    private func onSpine(_ p: V3) -> V3 {
        let s = spine, d = s.back - s.front, l2 = simd_length_squared(d)
        return l2 > 1e-12 ? s.front + d * clamp01(simd_dot(p - s.front, d) / l2) : pos
    }
}

/// The nearest points of two segments, either of which may be a single point.
func closest(_ p1: V3, _ q1: V3, _ p2: V3, _ q2: V3) -> (V3, V3) {
    let d1 = q1 - p1, d2 = q2 - p2, r = p1 - p2
    let a = simd_dot(d1, d1), e = simd_dot(d2, d2), f = simd_dot(d2, r)
    let tiny: Float = 1e-8
    if a <= tiny && e <= tiny { return (p1, p2) }
    var s: Float = 0, t: Float = 0
    if a <= tiny {
        t = clamp01(f / e)
    } else {
        let c = simd_dot(d1, r)
        if e <= tiny {
            s = clamp01(-c / a)
        } else {
            let b = simd_dot(d1, d2)
            let den = a * e - b * b
            s = den > tiny ? clamp01((b * f - c * e) / den) : 0
            t = (b * s + f) / e
            if t < 0 {
                t = 0
                s = clamp01(-c / a)
            } else if t > 1 {
                t = 1
                s = clamp01((b - c) / a)
            }
        }
    }
    return (p1 + d1 * s, p2 + d2 * t)
}

/// Where in the sand silt is to be raised, and what could be heard; the scene takes them once every animal has had its
/// step.
final class Stirred {
    fileprivate(set) var list: [(at: V3, force: Float, dig: Bool)] = []
    fileprivate(set) var sounds: [(kind: String, at: V3, force: Float)] = []

    /// Hands over each place stirred since the last time, and forgets them.
    func drain(_ each: (_ at: V3, _ force: Float, _ dig: Bool) -> Void) {
        for s in list { each(s.at, s.force, s.dig) }
        list.removeAll(keepingCapacity: true)
    }

    /// And each sound.
    func hear(_ each: (_ kind: String, _ at: V3, _ force: Float) -> Void) {
        for s in sounds { each(s.kind, s.at, s.force) }
        sounds.removeAll(keepingCapacity: true)
    }
}

/// Everything an animal is told about the scene on each step.
struct World {
    /// seconds since the scene began
    let time: Float
    let clock: Clock
    let scene: SceneKind
    let room: Room
    /// which way the water as a whole is going, and how fast
    let current: V3
    /// every animal in the water now, the three built in among them, the same order on every step: where each is
    /// now, those that have had their step in this tick among them
    let bodies: [Body]
    /// the way the light comes from: a unit vector towards it
    let light: V3
    private let stirred: Stirred

    init(time: Float, clock: Clock, scene: SceneKind, room: Room, current: V3, bodies: [Body], light: V3, stirred: Stirred) {
        self.time = time
        self.clock = clock
        self.scene = scene
        self.room = room
        self.current = current
        self.bodies = bodies
        self.light = light
        self.stirred = stirred
    }

    /// Raises silt from the sand under this place, 0...1 how much, and where it is dug into, grains too and a hollow
    /// that slowly fills in again; nothing where there is no bare sand.
    func stir(at p: V3, force: Float, dig: Bool = false) {
        guard p.x.isFinite, p.z.isFinite, !force.isNaN, stirred.list.count < 64 else { return }
        stirred.list.append((p, clampf(force, 0, 1), dig))
    }

    /// Something that could be heard, for the sound put to a recording: a word for what, where and how hard, 0...1.
    func sound(_ kind: String, at p: V3, force: Float) {
        guard p.x.isFinite, p.y.isFinite, p.z.isFinite, !force.isNaN, stirred.sounds.count < 64 else { return }
        stirred.sounds.append((String(kind.prefix(16)), p, clampf(force, 0, 1)))
    }

    /// every animal but this one
    func others(than id: Int) -> [Body] { bodies.filter { $0.id != id } }

    /// The nearest other animal to `p` that passes `test`.
    func nearest(to p: V3, not id: Int, where test: (Body) -> Bool = { _ in true }) -> Body? {
        var best: Body?
        var bestD = Float.greatestFiniteMagnitude
        for b in bodies where b.id != id && test(b) {
            let d = simd_length_squared(b.pos - p)
            if d < bestD {
                bestD = d
                best = b
            }
        }
        return best
    }
}

/// What an animal is given when it is made.
struct Birth {
    /// which one of its kind, from 0
    let index: Int
    /// its `Body.id`
    let id: Int
    /// its own dice, the same for the same scene every time: use them for everything random
    var dice: RNG
    /// across its body, as it will be set
    let size: Float
    /// the scene as it is when the animal is made
    let world: World
    /// those of its kind already made, in order
    let kin: [Creature]
    /// whether the scene was asked to begin with everyone anywhere they might be, not where it puts each
    let scattered: Bool
}

/// An animal: one class for each species, in common/Creatures. One is made for each that may be shown and lives as
/// long as the scene; what it did before is its own to keep.
protocol Creature: Mover {
    static var species: Species { get }
    init(_ birth: Birth)
    var pos: V3 { get set }
    var vel: V3 { get }
    /// a unit vector: where its front points
    var facing: V3 { get }
    /// across its body, as the options and the spread set it; setting it may rebuild what depends on it
    var size: Float { get set }
    /// how thick its trunk is, from the line through its middle; 0.5 × size unless it says otherwise
    var radius: Float { get }
    /// half its length along `facing`, the rounded ends not counted; 0 unless it says otherwise
    var reach: Float { get }
    /// 0 calm ... 1 threatening
    var alarm: Float { get }
    /// a word for what it is doing now, for others to read
    var mood: String { get }
    /// An amount knob, 1 the usual; or a level knob, as it is.
    func set(_ knob: String, to value: Float)
    /// A choice knob: one of its words.
    func set(_ knob: String, to word: String)
    /// 1/60 s of its life.
    func step(dt: Float, world: World)
    /// Its kind has just been switched on: every one of them, in the water or not, is told once.
    func wake(world: World)
    /// Moved out of another it ran into, or back into the room, once every animal has had its step: what it does not
    /// move, the other one does.
    func shove(_ by: V3)
    /// Draws it, as `pen.cam` sees it.
    func draw(_ pen: Pen, world: World)
    /// The character and colour of one of its cells, once everything is drawn.
    func cell(_ patch: Patch) -> (glyph: UInt8, color: V3)
}

extension Creature {
    var radius: Float { 0.5 * size }
    var reach: Float { 0 }
    var alarm: Float { 0 }
    var mood: String { "" }
    func set(_ knob: String, to value: Float) {}
    func set(_ knob: String, to word: String) {}
    func wake(world: World) {}
    func shove(_ by: V3) { pos += by }
}
