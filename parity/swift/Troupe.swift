import Foundation

/// The animals of one species in a scene, and what the options have set for them.
final class Troupe {
    /// the object ids of the animals begin here, above every one a place draws with
    static let firstOid = 2048
    /// and their `Body.id`s here
    static let firstId = 1
    /// the most object ids one animal may have
    static let mostParts = 64

    let species: Species
    let animals: [Creature]
    /// the object ids each animal draws with: its parts in order
    let oids: [Range<Int>]
    let firstId: Int
    /// whether the place can hold them: a walker needs a floor
    let fits: Bool
    var shown = false { didSet { if shown && !oldValue { wake() } } }
    var count = 1 { didSet { count = min(max(count, 1), animals.count) } }
    /// next to the size the place gives them, 1 as it is
    var scale: Float = 1 { didSet { if scale != oldValue { refresh() } } }
    /// how far they are from one size, 0...1 either way
    var spread: Float = 0 { didSet { if spread != oldValue { refresh() } } }
    /// the amount and level knobs as the options have them, and how far the animals are from one another in each
    private(set) var values: [String: Float] = [:]
    private(set) var spreads: [String: Float] = [:]
    private(set) var choices: [String: String] = [:]

    /// the size of one in this place
    private let usual: Float
    private let sizeAt: [Float]
    private var knobAt: [String: [Float]] = [:]
    /// what each animal was last given
    private var sizes: [Float]
    private var given: [[String: Float]]
    private var told: [[String: String]]
    private let world: () -> World

    /// who is in the water now
    var active: ArraySlice<Creature> { shown && fits ? animals.prefix(count) : [] }

    /// `world` is the scene as it is now, for those that are made and those that are woken.
    init(_ type: Creature.Type, place: Habitat, seed: UInt64, firstOid: Int, firstId: Int,
         scattered: Bool, world: @escaping () -> World) {
        let s = type.species
        species = s
        self.firstId = firstId
        self.world = world
        fits = s.realm != .floor || place.walkable
        let now = world()
        usual = s.sizes[now.scene] ?? s.size * place.scale
        let most = min(max(s.most, 1), 9)
        let parts = min(max(s.parts, 1), Troupe.mostParts)
        sizeAt = Troupe.order(0, "size")
        let born = usual
        var made: [Creature] = []
        var ids: [Range<Int>] = []
        for i in 0..<most {
            let dice = Troupe.dice(seed: seed, key: s.key, index: i)
            ids.append((firstOid + i * parts)..<(firstOid + (i + 1) * parts))
            let birth = Birth(index: i, id: firstId + i, dice: dice, size: born, world: now, kin: made, scattered: scattered)
            made.append(type.init(birth))
        }
        // not scattered (--dump, --fixed-start): an added species' first one begins where the place puts its realm, as
        // the first three species do of themselves
        if !scattered, Creatures.added.contains(where: { $0.species.key == s.key }), let first = made.first,
           let at = now.room.landmarks(.start(s.realm)).first?.at {
            let to = s.realm == .floor ? now.room.stand(at) : now.room.fit(at, radius: first.radius)
            first.shove(to - first.pos)
        }
        animals = made
        oids = ids
        sizes = [Float](repeating: born, count: most)
        given = [[String: Float]](repeating: [:], count: most)
        told = [[String: String]](repeating: [:], count: most)
        for (j, k) in s.knobs.enumerated() { knobAt[k.key] = Troupe.order(j + 1, k.key) }
        // in the water from the start where the scene has it until the user says otherwise
        shown = fits && s.defaults(in: now.scene).on
        refresh()
    }

    /// An amount knob, 0 the usual, or a level knob as it is.
    func set(_ knob: String, to value: Float) {
        guard values[knob] != value else { return }
        values[knob] = value
        refresh()
    }

    func set(_ knob: String, spread: Float) {
        guard spreads[knob, default: 0] != spread else { return }
        spreads[knob] = spread
        refresh()
    }

    func set(_ knob: String, choice: String) {
        guard choices[knob] != choice else { return }
        choices[knob] = choice
        refresh()
    }

    private func wake() {
        let now = world()
        for a in animals { a.wake(world: now) }
    }

    /// Gives each animal what the options make of it, where that is not what it has.
    private func refresh() {
        for (i, a) in animals.enumerated() {
            let size = usual * scale * (1 + spread * sizeAt[i])
            if size != sizes[i] {
                sizes[i] = size
                a.size = size
            }
            for k in species.knobs {
                switch k.kind {
                case .amount:
                    let at = knobAt[k.key]?[i] ?? 0
                    give(a, i, k.key, (1 + values[k.key, default: 0]) * (1 + spreads[k.key, default: 0] * at))
                case .level(let r, let usual):
                    let at = knobAt[k.key]?[i] ?? 0
                    give(a, i, k.key, clampf(values[k.key, default: usual] + spreads[k.key, default: 0] * at, r.lowerBound, r.upperBound))
                case .choice(let words):
                    let w = choices[k.key] ?? words.first ?? ""
                    if told[i][k.key] != w {
                        told[i][k.key] = w
                        a.set(k.key, to: w)
                    }
                }
            }
        }
    }

    private func give(_ a: Creature, _ i: Int, _ key: String, _ v: Float) {
        guard given[i][key] != v else { return }
        given[i][key] = v
        a.set(key, to: v)
    }

    /// How far each of a kind is from the middle, as a share of the spread, of its size (`place` 0) or of the knob at
    /// `place` - 1: the first in the middle, the next two at the ends, so that three already span it, then the others in
    /// pairs. The largest is never the one with the most of a knob, and the pairs come in another order for each knob.
    static func order(_ place: Int, _ key: String) -> [Float] {
        var pairs: [Float] = [0.5, 0.75, 0.25]
        if place > 0 { pairs = Array(pairs[(place % 3)...] + pairs[..<(place % 3)]) }
        let signs = hash(key)
        var all: [Float] = place == 0 ? [0, 1, -1] : [0, -1, 1]
        for (i, p) in pairs.enumerated() {
            let s: Float = place == 0 || signs >> UInt64(i) & 1 == 0 ? 1 : -1
            all += [s * p, -s * p]
        }
        return all
    }

    /// The dice of one animal: its own whatever else is in the scene, from the scene's seed, its species and which one
    /// of its kind it is.
    static func dice(seed: UInt64, key: String, index: Int) -> RNG {
        RNG(mix(seed ^ mix(hash(key) &+ UInt64(index))))
    }

    /// splitmix64's finish: inputs next to each other come out far apart, where `RNG` begins alike for n and n + 1
    /// whenever n is odd
    static func mix(_ x: UInt64) -> UInt64 {
        var z = x &+ 0x9E37_79B9_7F4A_7C15
        z = (z ^ (z >> 30)) &* 0xBF58_476D_1CE4_E5B9
        z = (z ^ (z >> 27)) &* 0x94D0_49BB_1331_11EB
        return z ^ (z >> 31)
    }

    static func hash(_ s: String) -> UInt64 {
        var h: UInt64 = 0xcbf2_9ce4_8422_2325
        for b in s.utf8 { h = (h ^ UInt64(b)) &* 0x100_0000_01b3 }
        return h
    }
}

