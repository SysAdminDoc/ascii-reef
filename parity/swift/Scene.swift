import Foundation
#if canImport(simd)
import simd
#endif

/// Whoever is in the water, the place they are in, and the pass that turns it all into characters.
final class ReefScene {
    let cols: Int
    let rows: Int
    let kind: SceneKind
    let seed: UInt64
    /// what of the place was left out when it was made
    let hidden: Set<Scenery>
    let buf: CellBuffer
    let place: Habitat
    var cam: Camera { place.cam }
    private(set) var time: Float = 0
    var showHUD = true
    /// frames a second as whoever shows the scene counts them, for the status line; 0 leaves it out
    var fps: Float = 0
    /// how many characters the eye flies over the place, either way, for OLED screens; 0 keeps it where it was
    var drift: Float = 0 { didSet { place.flight.chars = max(drift, 0) } }
    /// The status line when it is not in the cells: on a grid that is not of the default size the
    /// renderer draws it over the picture, in characters of the default size.
    private(set) var hudLine: String?
    static let hudTint = V3(0.50, 0.55, 0.63)
    /// where the status line begins, in cells of the default size
    static let hudAt = (col: 4, row: 2)
    /// shown in place of the status line
    var hudText: String?
    /// Set to keep a list of what could be heard, for putting sound to a recording: when, what,
    /// how hard and where across the screen (-1...1).
    var keepsCues = false
    private(set) var cues: [(time: Float, kind: String, force: Float, pan: Float)] = []

    private var seabed: Seabed { place.seabed }
    private(set) var charCount = 0

    /// rgb + glyph index (0 = nothing, otherwise ASCII code - 32), one per cell
    private(set) var cells: [UInt8]
    /// soft light around the characters, rgba per cell
    private(set) var glow: [UInt8]
    /// light on what is behind the characters, rgba per cell
    private(set) var backdrop: [UInt8]
    var water: (top: V3, deep: V3) { place.water }

    /// Sand off the bottom: fine silt that hangs in the water, and grains that drop straight back.
    private struct Silt { var p: V3; var v: V3; var age: Float; var life: Float; var grain: Bool }

    private var silt: [Silt] = []
    /// how many specks of it there are now
    var siltCount: Int { silt.count }
    /// and how many have gone up since the scene began
    private(set) var siltRaised = 0
    /// How much of the dust colour each body cell takes from the thin silt in front of it, the colour it takes, and
    /// which cells those are in this frame.
    private var hazeAmount: [Float]
    private var hazeColor: [V3]
    private var hazed: [Int] = []
    /// how far towards the dust one thin speck takes the body cell it is in front of, while it is still dense
    private static let hazeOfSpeck: Float = 1.0
    /// and all of them together: a body never goes to dust, its characters stay readable
    private static let hazeMost: Float = 0.8
    /// how much brighter than the body behind it the veil is at least
    private static let hazeLift: Float = 1.4
    /// A thin speck is a small cloud: the cells round its own, nearer ones more, two columns to a row as cells are tall.
    private static let hazeSpread: [(dc: Int, dr: Int, w: Float)] = {
        var out: [(Int, Int, Float)] = []
        for dr in -1...1 {
            for dc in -2...2 {
                let d = (Float(dc * dc) / 4 + Float(dr * dr)).squareRoot()
                let w = 1 - d / 1.6
                if w > 0 { out.append((dc, dr, w)) }
            }
        }
        return out
    }()
    /// For the checks: where the silt that has thinned out is, and whether it hazes the bodies behind it.
    var thinSilt: [V3] { silt.filter { !$0.grain && $0.age > 0.5 * $0.life }.map(\.p) }
    var hazes = true
    private var acc: Float = 0
    /// dice for the silt anyone raises: the silt changes nothing anyone does
    private var stirRng: RNG
    /// the place's own dice, the ones it was made with: nobody else draws from them
    private var placeDice: RNG
    /// The species in common/Creatures, each with its animals, in the order of `Creatures.all`.
    private(set) var troupes: [Troupe] = []
    /// what the scene shares with those that came with the project
    /// who of them is in the water now, and what is not theirs to say about themselves
    private var guests: [Creature] = []
    private var guestTags: [(key: String, id: Int, heft: Float, onFloor: Bool, k: Int)] = []
    /// each guest's trunk as the keeping apart takes it, and how far inside each edge of the room it was before anyone
    /// was pushed
    private var trunks: [(facing: V3, radius: Float, reach: Float, heft: Float, walks: Bool, leash: Room.Leash)] = []
    /// and where each is while they are pushed apart
    private var spots: [V3] = []
    /// who draws with each object id: an index into `owners`, -1 for nobody
    private var ownerAt: [Int32] = []
    private var owners: [Creature] = []
    /// the object ids of each of `owners`
    private var idsOf: [Pen.Ids] = []
    /// each of `owners` as the scene keeps an eye on it, and where in `owners` each troupe's animals begin
    private var kept: [Kept] = []
    private var ownerFrom: [Int] = []
    private var nextOid = Troupe.firstOid
    private var nextId = Troupe.firstId
    private let stirred = Stirred()
    /// the day outside, as whoever shows the scene says
    var clock = Clock()
    /// where the animals may be
    private(set) lazy var room = place.room
    /// For the checks: every time the animals are shown to one another, what they were shown.
    var bodiesShown: (([Body]) -> Void)?
    private var glowA: [V3]
    private var glowB: [V3]
    private var lit: [V3]
    /// the glow is measured in cells: more of them on a finer grid, to look the same
    private let blurAcross: (Int, Int)
    private let blurDown: Int
    private let density: Float
    /// what the light of the place reaches in this frame
    let shadows: ShadowMap

    /// `scattered`: the animals begin anywhere they might be, not at the one place the scene gives each.
    /// `first`: what is done before the scene settles, such as leaving a species out; each is as its species says until then.
    init(cols: Int, rows: Int, cellAspect: Float, seed: UInt64, kind: SceneKind = .reef, density: Float = 1,
         scattered: Bool = false, hidden: Set<Scenery> = [], first: (ReefScene) -> Void = { _ in }) {
        self.seed = seed
        self.hidden = hidden
        self.cols = max(cols, 8)
        self.rows = max(rows, 4)
        blurAcross = (max(Int((3 * density).rounded()), 1), max(Int((2 * density).rounded()), 1))
        blurDown = max(Int(density.rounded()), 1)
        self.density = density
        self.kind = kind
        buf = CellBuffer(cols: self.cols, rows: self.rows)
        var rng = RNG(seed)
        cells = [UInt8](repeating: 0, count: self.cols * self.rows * 4)
        glow = cells
        backdrop = cells
        glowA = [V3](repeating: .zero, count: self.cols * self.rows)
        glowB = glowA
        lit = glowA
        hazeAmount = [Float](repeating: 0, count: self.cols * self.rows)
        hazeColor = glowA

        let grid = Grid(cols: self.cols, rows: self.rows, cellAspect: cellAspect, density: density)
        switch kind {
        case .aquarium: place = Aquarium(grid: grid, seed: seed, rng: &rng, hidden: hidden)
        case .forest: place = Forest(grid: grid, seed: seed, rng: &rng, hidden: hidden)
        case .surface: place = Surface(grid: grid, seed: seed, rng: &rng)
        case .reef, .stage, .water:
            place = Reef(grid: grid, seed: seed, rng: &rng, bare: kind != .reef, open: kind == .water, hidden: hidden)
        }
        shadows = ShadowMap(place.light)
        stirRng = RNG(seed ^ 0x5717)
        place.flight = Flight(seed: seed)
        placeDice = rng
        makeTroupes(scattered: scattered)
        first(self)
        // let everything settle before the first frame
        for _ in 0..<90 { tick(1 / 60) }
        place.look(time)
        place.firstEye = place.cam
    }

    /// Every species in one pass, each told of those already in the water.
    private func makeTroupes(scattered: Bool) {
        for type in Creatures.all {
            cast()
            ownerFrom.append(owners.count)
            let t = Troupe(type, place: place, seed: seed, firstOid: nextOid, firstId: nextId,
                           scattered: scattered) { [unowned self] in self.makeWorld() }
            for (i, a) in t.animals.enumerated() {
                let ids = t.oids[i]
                precondition(ids.upperBound <= Int(UInt16.max), "the species have more parts than there are object ids")
                if ownerAt.count < ids.upperBound { ownerAt += [Int32](repeating: -1, count: ids.upperBound - ownerAt.count) }
                for k in ids { ownerAt[k] = Int32(owners.count) }
                nextOid = ids.upperBound
                owners.append(a)
                idsOf.append(Pen.Ids(ids))
                kept.append(Kept(a, room: room))
            }
            nextId += t.animals.count
            troupes.append(t)
        }
        stirred.drain { _, _, _ in }
        stirred.hear { _, _, _ in }
    }

    /// One of the place's own knobs, turned while the scene runs: see `Place.Knob`.
    func set(_ knob: String, to value: Float) { place.set(knob, to: value) }
    func set(_ knob: String, to word: String) { place.set(knob, to: word) }

    /// The troupe of a species, by its key.
    func troupe(_ key: String) -> Troupe? { troupes.first { $0.species.key == key } }

    /// What the animals would be told now: for drawing one of them with an eye of one's own, as `make mesh` does.
    func worldNow() -> World {
        cast()
        return makeWorld()
    }

    /// The index in `Creatures.all` of the species whose animal owns the object id drawn at cell `i`, or nil.
    func speciesIndex(ofCell i: Int) -> Int? {
        let k = Int(buf.oid[i])
        guard k < ownerAt.count, ownerAt[k] >= 0 else { return nil }
        let key = type(of: owners[Int(ownerAt[k])]).species.key
        return Creatures.all.firstIndex { $0.species.key == key }
    }

    // MARK: simulation

    /// How long a step of the animals is: 1/60, or a frame's when the frames come faster than that.
    private(set) var stepLength: Float = 1 / 60

    /// Steps of one frame each when the frames come `hz` a second, for more than 60; 1/60 otherwise.
    func keepUp(with hz: Double) {
        stepLength = hz > 60 ? Float(1 / hz) : 1 / 60
    }

    func advance(_ dt: Float) {
        acc += min(max(dt, 0), 0.1)
        let h = stepLength
        // a step shorter than 1/60 is taken from half of it on: a frame a little early still gets its own
        let enough = h < 1 / 60 ? h / 2 : h
        while acc >= enough {
            acc -= h
            tick(h)
        }
    }

    /// Who is in the water now, for this tick or this frame.
    private func cast() {
        guests.removeAll(keepingCapacity: true)
        guestTags.removeAll(keepingCapacity: true)
        var movers: [Mover] = []
        for (n, t) in troupes.enumerated() {
            for (i, a) in t.active.enumerated() {
                let k = ownerFrom[n] + i
                guests.append(a)
                guestTags.append((t.species.key, t.firstId + i, t.species.heft, t.species.realm == .floor, k))
                movers.append(kept[k])
            }
        }
        place.movers = movers
    }

    private func tick(_ h: Float) {
        time += h
        cast()
        for t in troupes { step(t, h) }
        if !guests.isEmpty { afterGuests() }
        place.step(dt: h, t: time, rng: &placeDice)
        settleSilt(h)
    }

    // MARK: the species in common/Creatures

    /// What every animal is told on a step: the species in common/Creatures in the order of `Creatures.all`, each
    /// where it is now.
    private func makeWorld() -> World {
        var bodies: [Body] = []
        bodies.reserveCapacity(guests.count)
        for (g, tag) in zip(guests, guestTags) {
            let k = kept[tag.k]
            bodies.append(Body(species: tag.key, id: tag.id, pos: k.pos, vel: k.vel, facing: Kept.unit(g.facing), size: Kept.measure(g.size),
                               radius: Kept.measure(g.radius), reach: Kept.measure(g.reach), heft: tag.heft, onFloor: tag.onFloor,
                               alarm: clamp01(g.alarm), mood: g.mood))
        }
        bodiesShown?(bodies)
        // the place's light as it is now: under the surface the sun can be moved while the scene runs
        return World(time: time, clock: clock, scene: kind, room: room, current: place.current(time), bodies: bodies,
                     light: place.light.toward, stirred: stirred)
    }

    /// A species' turn, told afresh where everyone is now.
    private func step(_ t: Troupe, _ h: Float) {
        let active = t.active
        guard !active.isEmpty else { return }
        let world = makeWorld()
        for a in active { a.step(dt: h, world: world) }
        for tag in guestTags { kept[tag.k].check() }
    }

    /// Once everyone has stepped: they are kept out of one another and in the room, the silt they raised goes up, the
    /// sand gives where it was dug into, and what they did is heard.
    private func afterGuests() {
        keepGuestsApart()
        stirred.drain { at, force, dig in
            let x = at.x, z = at.z
            guard place.walkable, seabed.bare || seabed.spread(x, z) > 1.05 else { return }
            let y = seabed.height(x, z)
            if dig { seabed.press(x, z, radius: 0.055, depth: 0.014) }
            raise(at: V3(x, y, z), force: force, dig: dig, dice: &stirRng)
        }
        stirred.hear { what, at, force in
            guard keepsCues else { return }
            cues.append((time, what, force, clampf(cam.project(at).x / Float(cols) * 2 - 1, -1, 1)))
        }
    }

    /// No animal can be where another is. Each is a rod from its front to its back with some thickness, of two that
    /// walk a ring on the floor; where two go into each other both are pushed out along the line between them, the
    /// lighter the further, and what one does not move, because it will not or the room holds it, the other does. Pairs
    /// in a fixed order, a few times over while anyone is still pushed. The room holds a walker on its floor, and a
    /// swimmer within what nothing may pass and no further past any edge of the picture than it already was: nobody is
    /// pushed out of it by another, and nobody who went out of it on its own is pulled in.
    private func keepGuestsApart() {
        trunks.removeAll(keepingCapacity: true)
        spots.removeAll(keepingCapacity: true)
        for (g, tag) in zip(guests, guestTags) {
            let radius = Kept.measure(g.radius), at = kept[tag.k].pos
            let facing = Kept.unit(g.facing), reach = Kept.measure(g.reach)
            let leash = tag.onFloor ? Room.Leash(floor: 0, ceiling: 0, side: 0, back: 0, front: 0)
                : room.leash(at, radius: radius, drop: reach * abs(facing.y))
            trunks.append((facing, radius, reach, tag.heft, tag.onFloor, leash))
            spots.append(at)
        }
        for i in guests.indices { putBack(i) }
        // one held at the edge of the picture and pushed against it from both sides: in a last sweep the picture gives
        for sweep in 0..<5 {
            var pushed = false
            for i in guests.indices {
                for j in (i + 1)..<guests.count where part(i, j, leashed: sweep < 4) { pushed = true }
            }
            if !pushed { break }
        }
        for tag in guestTags { kept[tag.k].check() }
    }

    /// `leashed` false: within what nothing may pass only.
    private func putBack(_ i: Int, leashed: Bool = true) {
        let at = spots[i], t = trunks[i], f = t.facing * t.reach
        func hold(_ p: V3) -> V3 {
            t.walks ? room.onFloor(p, radius: t.radius) : room.contain(leashed ? room.keep(p, t.leash) : p, radius: 0, solids: false)
        }
        var to = hold(at)
        // out of what stands on the floor and held again; where the two will not agree, the solid wins
        for _ in 0..<2 {
            guard let by = room.clear(to + f, to - f, radius: t.radius, walks: t.walks) else { break }
            to = hold(to + by)
        }
        if let by = room.clear(to + f, to - f, radius: t.radius, walks: t.walks) { to += by }
        guard to != at else { return }
        guests[i].shove(to - at)
        spots[i] = kept[guestTags[i].k].pos
    }

    /// Pushes two apart if they are more than a hair in one another; true if they were.
    private func part(_ i: Int, _ j: Int, leashed: Bool) -> Bool {
        let pa = spots[i], pb = spots[j], a = trunks[i], b = trunks[j]
        let walkers = a.walks && b.walks
        var apart = pb - pa
        if walkers { apart.y = 0 }
        let room = a.radius + b.radius
        let far = room + a.reach + b.reach
        guard simd_length_squared(apart) < far * far else { return false }
        let (ca, cb) = closest(pa + a.facing * a.reach, pa - a.facing * a.reach, pb + b.facing * b.reach, pb - b.facing * b.reach)
        var d = cb - ca
        if walkers { d.y = 0 }
        let dist = simd_length(d)
        guard dist < room - ReefScene.skin else { return false }
        let away = dist > 1e-4 ? d / dist : (walkers ? V3(1, 0, 0) : V3(0, 1, 0))
        // pushed to the skin, not past it: a resting touch is held still, not shaken
        let all = away * (room - ReefScene.skin - dist)
        let both = a.heft + b.heft
        let share = both > 0 ? b.heft / both : 0.5
        let left = shove(i, all * -share, leashed: leashed)
        let back = shove(j, all * (1 - share) - left, leashed: leashed)
        if simd_length_squared(back) > 1e-12 { _ = shove(i, -back, leashed: leashed) }
        return true
    }

    /// how far two may be in one another and stay as they are
    private static let skin: Float = 0.002

    /// Moves one by this much as far as it lets itself be moved and the room lets it go; what it did not move.
    private func shove(_ i: Int, _ by: V3, leashed: Bool) -> V3 {
        let was = spots[i]
        guests[i].shove(by)
        spots[i] = kept[guestTags[i].k].pos
        putBack(i, leashed: leashed)
        return by - (spots[i] - was)
    }

    /// Silt goes up from the sand at a place, and grains when it was dug into.
    private func raise(at: V3, force: Float, dig: Bool, dice: inout RNG) {
        func fling(_ up: Float, _ out: Float, life: Float, grain: Bool) {
            guard silt.count < 400 else { return }
            let a = dice.range(0, TAU), away = V3(cos(a), 0, sin(a))
            silt.append(Silt(p: at + away * dice.range(0, 0.03) + V3(0, 0.012, 0),
                             v: away * out + V3(0, up, 0), age: 0, life: life, grain: grain))
            siltRaised += 1
        }
        let much = 0.4 + 0.6 * force
        for _ in 0..<Int(3 + 13 * force) {
            fling(dice.range(0.02, 0.12) * much, dice.range(0.04, 0.22) * much,
                  life: dice.range(2, 4.5), grain: false)
        }
        if dig {
            for _ in 0..<5 { fling(dice.range(0.15, 0.3), dice.range(0.04, 0.16), life: 3, grain: true) }
        }
    }

    private func settleSilt(_ h: Float) {
        var k = 0
        while k < silt.count {
            var s = silt[k]
            s.age += h
            if s.grain {
                s.v.y -= 0.9 * h
                s.v *= 1 - 0.8 * h
            } else {
                // the water stops it almost at once; then it drifts with the current and sinks slowly
                s.v *= 1 - 2.4 * h
                s.v.y -= 0.012 * h
                s.p.x += (0.025 + 0.012 * sin(time * 1.1 + s.p.z * 31 + s.life * 5)) * h
            }
            s.p += s.v * h
            let floor = seabed.height(s.p.x, s.p.z)
            if s.age > s.life || (s.grain && s.p.y < floor) {
                silt.remove(at: k)
                continue
            }
            s.p.y = max(s.p.y, floor + 0.004)
            silt[k] = s
            k += 1
        }
    }

    // MARK: drawing

    /// `eye`: this frame as that eye sees it, in place of the place's own, as `make mesh` looks closer.
    func render(eye: Camera? = nil) {
        cast()
        place.look(time)
        let own = place.cam
        if let eye = eye { place.cam = eye }
        defer { place.cam = own }
        let seen = guests.isEmpty ? nil : makeWorld()
        castShadows(seen)
        buf.clear()
        place.draw(buf, t: time, cast: { into, cam in
            guard let world = seen else { return }
            for (g, tag) in zip(guests, guestTags) { g.draw(Pen(into, cam, ids: idsOf[tag.k]), world: world) }
        }, silt: drawSilt)
        resolve()
        haze()
        for i in lit.indices { lit[i] = .zero }
        place.finish(buf, backdrop: &lit, t: time)
        hudLine = nil
        if showHUD { drawHUD() }
        pack()
    }

    /// Everyone low enough over the floor for their shadow to be seen, drawn once more as the light sees them.
    private func castShadows(_ world: World?) {
        guard place.walkable, let world = world else { return shadows.clear() }
        var casters: [(at: V3, extent: Float)] = []
        var who: [(animal: Creature, ids: Pen.Ids)] = []
        let reach = shadows.light.farthest
        for (g, tag) in zip(guests, guestTags) {
            let at = kept[tag.k].pos
            let radius = Kept.measure(g.radius), along = Kept.measure(g.reach)
            // as low as its body goes, the line through its middle tilted as it is
            let low = at.y - radius - along * abs(Kept.unit(g.facing).y)
            guard low - seabed.height(at.x, at.z) < reach else { continue }
            // what sticks out of its trunk, legs and fins, reaches about half its size further
            casters.append((at, radius + max(along, 0.5 * Kept.measure(g.size))))
            who.append((g, idsOf[tag.k]))
        }
        shadows.make(casters, floor: seabed.height) { map, eye in
            for w in who { w.animal.draw(Pen(map, eye, ids: w.ids), world: world) }
        }
    }

    @inline(never) private func drawSilt(_ cam: Camera) {
        let dust = rgb(226, 204, 164)
        for s in silt {
            let p = cam.project(s.p)
            if p.z < 0.6 { continue }
            if s.grain {
                buf.plot(p, s.v.y > 0 ? ch("'") : ch(","), dust * (0.9 * cam.fog(p.z)))
                continue
            }
            // thick at first and hiding what is behind it; thinned out, a veil over the bodies behind it
            let f = 1 - s.age / s.life
            if f < 0.5 {
                guard p.x >= 0, p.y >= 0, p.x < Float(cols), p.y < Float(rows) else { continue }
                let c = Int(p.x), r = Int(p.y)
                // dense still when it has just thinned out, and gone only at the very end
                let a = ReefScene.hazeOfSpeck * smooth(0, 0.25, f)
                if a > 0 {
                    let pale = dust * cam.fog(p.z)
                    for o in ReefScene.hazeSpread {
                        let cc = c + o.dc, rr = r + o.dr
                        guard cc >= 0, rr >= 0, cc < cols, rr < rows else { continue }
                        let j = rr * cols + cc
                        let m = buf.mat[j]
                        guard m != Mat.empty && m != Mat.sand && m != Mat.direct && p.z < buf.depth[j] else { continue }
                        if hazeAmount[j] == 0 { hazed.append(j) }
                        hazeAmount[j] += a * o.w
                        hazeColor[j] += pale * (a * o.w)
                    }
                }
                let m = buf.mat[r * cols + c]
                if m != Mat.empty && m != Mat.sand && m != Mat.direct { continue }
            }
            buf.plot(p, f > 0.5 ? ch(":") : ch("."), dust * ((0.4 + 0.6 * f) * cam.fog(p.z)))
        }
    }

    /// Each body cell with thin silt in front of it keeps its character and goes paler, towards the colour of the dust;
    /// more silt adds up, and never past `hazeMost`.
    @inline(never) private func haze() {
        for i in hazed {
            let a = hazeAmount[i]
            let m = buf.mat[i]
            if hazes && m != Mat.empty && m != Mat.sand && m != Mat.direct && buf.glyph[i] != 0 {
                let most = ReefScene.hazeMost, body = buf.color[i]
                var veil = hazeColor[i] / a
                // the dust is lit by the same light as the body behind it, so the veil is paler than the body, never darker
                let lift = ReefScene.hazeLift * luma(body) / max(luma(veil), 1e-4)
                if lift > 1 { veil *= lift }
                buf.color[i] = lerp(body, veil, most * (1 - exp(-a / most)))
            }
            hazeAmount[i] = 0
            hazeColor[i] = .zero
        }
        hazed.removeAll(keepingCapacity: true)
    }

    @inline(__always) private func luma(_ c: V3) -> Float { 0.3 * c.x + 0.59 * c.y + 0.11 * c.z }

    private func resolve() {
        var n = 0
        var last = (oid: -1, owner: Creature?.none, ids: Pen.Ids(0..<1))
        var patch = Patch.Cursor(buf)
        for r in 0..<rows {
            for c in 0..<cols {
                let i = r * cols + c
                switch buf.mat[i] {
                case Mat.direct:
                    // a colour that is not a number would spread over its row and column in the glow
                    let col = buf.color[i]
                    guard col.x.isFinite && col.y.isFinite && col.z.isFinite else {
                        buf.glyph[i] = 0
                        buf.color[i] = .zero
                        continue
                    }
                    n += 1

                case Mat.empty:
                    if place.resolve(buf, c, r, t: time, lit: shadows) { n += 1 }

                case Mat.creature:
                    saneLight(i)
                    if animalCell(i, c, r, &last, &patch) { n += 1 }

                default:
                    saneLight(i)
                    if place.resolve(buf, c, r, t: time, lit: shadows) { n += 1 }
                }
            }
        }
        charCount = n
    }

    /// The character of a cell of an animal, as its owner says; false where nobody owns it or it says nothing.
    /// `last` is the owner of the cell before.
    @inline(never) private func animalCell(_ i: Int, _ c: Int, _ r: Int, _ last: inout (oid: Int, owner: Creature?, ids: Pen.Ids),
                                           _ patch: inout Patch.Cursor) -> Bool {
        let k = Int(buf.oid[i])
        if k != last.oid {
            last.oid = k
            last.owner = nil
            if k < ownerAt.count && ownerAt[k] >= 0 {
                last.owner = owners[Int(ownerAt[k])]
                last.ids = idsOf[Int(ownerAt[k])]
            }
        }
        guard let who = last.owner else { return false }
        let (g, col) = patch.cell(who, c, r, i, ids: last.ids)
        // a colour that is not a number would spread through the glow of the whole frame
        guard g != 0 && col.x.isFinite && col.y.isFinite && col.z.isFinite else { return false }
        buf.glyph[i] = g
        buf.color[i] = col
        return true
    }

    /// A light that is not a number, below nothing or out of all measure is none: a ramp would stop at it.
    @inline(__always) private func saneLight(_ i: Int) {
        if !(buf.lum[i] >= 0 && buf.lum[i] < 1e6) { buf.lum[i] = 0 }
    }

    private func drawHUD() {
        guard Float(rows) > 24 * density, Float(cols) > 60 * density else { return }
        let text = (hudText ?? "chars \(charCount)") + (fps > 0 ? String(format: "   %.0f fps", fps) : "")
        let row = ReefScene.hudAt.row
        var col = ReefScene.hudAt.col
        if density != 1 {
            hudLine = text
            // room for it among the characters
            let c0 = max(Int(Float(col) * density) - 1, 0)
            let c1 = min(Int((Float(col + text.utf8.count) * density).rounded(.up)) + 1, cols)
            let r0 = max(Int(Float(row) * density) - 1, 0)
            let r1 = min(Int((Float(row + 1) * density).rounded(.up)) + 1, rows)
            for r in r0..<max(r1, r0) {
                for c in c0..<max(c1, c0) { buf.glyph[r * cols + c] = 0 }
            }
            return
        }
        let tint = ReefScene.hudTint
        for b in text.utf8 {
            if col >= cols - 1 { break }
            let i = row * cols + col
            buf.glyph[i] = b == 32 ? 0 : b
            buf.color[i] = tint
            col += 1
        }
    }

    @inline(__always) private func ink(_ g: UInt8) -> Float {
        switch g {
        case 0, 32: return 0
        case 46, 44, 39, 96: return 0.3            // . , ' `
        case 45, 95, 58, 59, 47, 92, 124, 40, 41, 43, 61, 42: return 0.6
        default: return 1
        }
    }

    private func pack() {
        let n = cols * rows
        for i in 0..<n {
            let g = buf.glyph[i]
            let c = buf.color[i]
            cells[i * 4] = UInt8(clamp01(c.x) * 255)
            cells[i * 4 + 1] = UInt8(clamp01(c.y) * 255)
            cells[i * 4 + 2] = UInt8(clamp01(c.z) * 255)
            cells[i * 4 + 3] = g > 32 && g < 127 ? g - 32 : 0
            glowA[i] = c * ink(g)
        }
        // blur: wide across, narrow down (cells are twice as tall as wide)
        blurH(&glowA, &glowB, blurAcross.0)
        blurH(&glowB, &glowA, blurAcross.1)
        blurV(&glowA, &glowB, blurDown)
        blurV(&glowB, &glowA, blurDown)
        for i in 0..<n {
            let c = glowA[i]
            glow[i * 4] = UInt8(clamp01(c.x) * 255)
            glow[i * 4 + 1] = UInt8(clamp01(c.y) * 255)
            glow[i * 4 + 2] = UInt8(clamp01(c.z) * 255)
            glow[i * 4 + 3] = 255
            let b = lit[i]
            backdrop[i * 4] = UInt8(clamp01(b.x) * 255)
            backdrop[i * 4 + 1] = UInt8(clamp01(b.y) * 255)
            backdrop[i * 4 + 2] = UInt8(clamp01(b.z) * 255)
            backdrop[i * 4 + 3] = 255
        }
    }

    private func blurH(_ src: inout [V3], _ dst: inout [V3], _ rad: Int) {
        let k = 1 / Float(2 * rad + 1)
        for r in 0..<rows {
            let o = r * cols
            var sum = V3.zero
            for c in -rad...rad { sum += src[o + min(max(c, 0), cols - 1)] }
            for c in 0..<cols {
                dst[o + c] = sum * k
                let step: V3 = src[o + min(c + rad + 1, cols - 1)] - src[o + max(c - rad, 0)]
                sum += step
            }
        }
    }

    private func blurV(_ src: inout [V3], _ dst: inout [V3], _ rad: Int) {
        let k = 1 / Float(2 * rad + 1)
        for c in 0..<cols {
            var sum = V3.zero
            for r in -rad...rad { sum += src[min(max(r, 0), rows - 1) * cols + c] }
            for r in 0..<rows {
                dst[r * cols + c] = sum * k
                let step: V3 = src[min(r + rad + 1, rows - 1) * cols + c] - src[max(r - rad, 0) * cols + c]
                sum += step
            }
        }
    }

    /// The frame as plain text (for tests and curiosity).
    func text() -> String {
        var out = ""
        for r in 0..<rows {
            var line = [UInt8]()
            for c in 0..<cols {
                let g = buf.glyph[r * cols + c]
                line.append(g > 32 && g < 127 ? g : 32)
            }
            out += String(decoding: line, as: UTF8.self) + "\n"
        }
        return out
    }
}

/// An animal as the scene keeps an eye on it: the last place it was that was a place at all, and how the others and
/// the place see it move: never a number that is not one, or out of all measure.
private final class Kept: Mover {
    let animal: Creature
    private var last: V3

    init(_ animal: Creature, room: Room) {
        self.animal = animal
        let p = animal.pos
        last = Kept.placed(p) ? p : room.fit(room.eye, radius: 0)
    }

    /// in or near the room: no animal is a hundred units from it
    static func placed(_ p: V3) -> Bool { abs(p.x) < 100 && abs(p.y) < 100 && abs(p.z) < 100 }
    static func measure(_ x: Float) -> Float { x >= 0 && x < 100 ? x : 0 }
    static func unit(_ f: V3) -> V3 {
        let l2 = simd_length_squared(f)
        if l2 > 0.25 && l2 < 4 { return f }
        return l2 > 1e-12 && l2 < .infinity ? f / l2.squareRoot() : V3(1, 0, 0)
    }

    var pos: V3 {
        let p = animal.pos
        return Kept.placed(p) ? p : last
    }

    var vel: V3 {
        let v = animal.vel
        return simd_length_squared(v) < 1e4 ? v : .zero
    }

    func pushOut(_ p: V3, margin: Float) -> V3? {
        guard let q = animal.pushOut(p, margin: margin), simd_length_squared(q - p) < 16 else { return nil }
        return q
    }

    /// Once it has moved: where it is now if that is a place, or back where it last was.
    func check() {
        let p = animal.pos
        if Kept.placed(p) { last = p } else { animal.pos = last }
    }
}
