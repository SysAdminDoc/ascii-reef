import Foundation
#if canImport(simd)
import simd
#endif

/// A reef manta ray, Mobula alfredi: a disc more than twice as wide as it is long that flies on two wings. A stroke
/// runs out along each wing from its root to its tip, the tip late; the lobes either side of the mouth are rolled into
/// horns while it travels and opened into scoops while it feeds; the whip of a tail trails behind.
final class Manta: Creature {
    static let species = Species(
        key: "manta", name: "manta ray", names: "manta rays",
        about: "The reef manta ray: it flies on slow wingbeats, hangs almost still where it is cleaned and turns "
            + "back-loops as it feeds.",
        // a real one is thirty clownfish across: this is a manta seen small, as large as the picture has room for
        realm: .water, home: [.surface], size: 1.6, sizes: [.aquarium: 0.62, .stage: 0.8], most: 5, parts: 10,
        heft: 5,
        knobs: [
            Species.Knob(key: "pace", title: "Pace",
                         about: "How fast a manta ray flies next to the usual; its wings beat faster with it.",
                         kind: .amount(-0.5...1)),
            Species.Knob(key: "loops", title: "Somersaults",
                         about: "How often a feeding manta ray turns back-loops next to the usual: at the least, never.",
                         kind: .amount(-1...2), step: 0.05),
            Species.Knob(key: "colour", title: "Colour",
                         about: "Black all over but for a white blaze on its belly, or the pale shoulders and white belly "
                             + "of most reef mantas.",
                         kind: .choice(["black", "chevron"])),
        ],
        // three pass over the eye that looks up from the floor, not quite of one size
        crowds: [.surface: Species.Crowd(count: 3, spread: 0.25)])

    static let ink = rgb(30, 44, 92)
    static let slate = rgb(70, 100, 178)
    static let steel = rgb(150, 178, 232)
    static let pale = rgb(216, 226, 242)
    static let white = rgb(252, 250, 244)
    static let ash = rgb(176, 184, 204)
    static let soot = rgb(96, 106, 138)
    static let maw = rgb(46, 38, 58)
    static let rake = rgb(168, 132, 140)
    static let ramp: [UInt8] = Array("-=+*x#%8@".utf8)
    /// its parts: the back, the belly, the inside of the mouth, the two lobes, the tail, the fin on its back, the eyes,
    /// the gill slits and the spots on its belly
    static let backPart = 0, bellyPart = 1, mouthPart = 2, lobePart = 3, tailPart = 5, finPart = 6, eyePart = 7
    static let gillPart = 8, spotPart = 9

    // MARK: the disc, in spans: x ahead, z out along a wing

    /// how far out from the middle each line of the surface runs from the front edge to the trailing one
    private static let across: [Float] = [0, 0.03, 0.06, 0.085, 0.105, 0.14, 0.18, 0.22, 0.26, 0.30, 0.34, 0.38, 0.42, 0.455,
                                          0.48, 0.494, 0.5]
    /// the first of them that bends: the wing's root, at the side of the head
    private static let root = 4
    private static let along = 10
    /// more of them near the front edge, which is round
    private static let chord: [Float] = (0...along).map { pow(Float($0) / Float(along), 1.6) }
    private static let hull: [SIMD2<Float>] = across.flatMap { z in chord.map { skin($0, z) } }
    private static let lips: [Float] = across.flatMap { z in chord.map { lip($0, z) } }
    private static let links = 11

    /// The front edge: the head stands out before the wings, which sweep back to their tips.
    static func front(_ z: Float) -> Float {
        let a = abs(z)
        if a <= 0.085 { return 0.2 - 0.008 * (a / 0.085) * (a / 0.085) }
        if a <= 0.105 { return lerp(0.192, 0.158, smooth(0.085, 0.105, a)) }
        let e = min((a - 0.105) / 0.395, 1)
        return 0.158 - 0.268 * (0.62 * e + 0.38 * pow(e, 2.6))
    }

    /// The trailing edge: hollow along the wing, with the two small fins either side of the tail.
    static func back(_ z: Float) -> Float {
        let a = abs(z)
        if a <= 0.105 {
            let q = (a - 0.04) / 0.025
            return -0.25 - 0.02 * exp(-q * q) + 0.007 * smooth(0.07, 0.105, a)
        }
        let e = min((a - 0.105) / 0.395, 1)
        return -0.11 - 0.133 * pow(1 - e, 1.5)
    }

    /// How far the skin is above and below the sheet through the middle of the disc, the mouth shut: `c` the share of
    /// the way from the front edge to the trailing one.
    static func skin(_ c: Float, _ z: Float) -> SIMD2<Float> {
        let a = abs(z), e = clamp01((a - 0.105) / 0.395)
        let foil = 2.8 * max(c, 0).squareRoot() * pow(max(1 - c, 0), 1.2)
        let wing = (0.03 * pow(1 - e, 1.2) + 0.009) * foil
        let trunk = exp(-a * a / 0.0121) * foil
        return SIMD2(1.15 * wing + 0.036 * trunk, 0.85 * wing + 0.018 * trunk)
    }

    /// how much of the mouth's opening a place on the head takes part in
    static func lip(_ c: Float, _ z: Float) -> Float { (1 - smooth(0.055, 0.085, abs(z))) * (1 - smooth(0, 0.3, c)) }

    /// One line of a wing as the last step left it: how high and how far out it is, how far the wing has swung up
    /// there and how far it is twisted nose up.
    private struct Line {
        var y: Float
        var z: Float
        var roll: Float
        var twist: Float
    }

    // MARK: what it is

    var pos: V3
    private(set) var vel = V3.zero
    var size: Float {
        didSet {
            guard size != oldValue, oldValue > 0 else { return }
            let k = size / oldValue
            guard k.isFinite else { return }
            for i in tail.indices { tail[i] = pos + (tail[i] - pos) * k }
        }
    }
    /// the size its scene gave it: one made smaller beats faster
    private let born: Float
    private let id: Int
    private var dice: RNG

    private var F = V3(1, 0, 0), U = V3(0, 1, 0), S = V3(0, 0, 1)
    private var yaw: Float = 0, pitch: Float = 0, bank: Float = 0, yawRate: Float = 0
    private var speed: Float
    private var pace: Float = 1, loopy: Float = 1, black = true

    private enum Leg: String { case cruise, clean, feed, loop, follow, bolt }
    private var leg = Leg.cruise
    private var legTime: Float = 0
    private var goal: V3
    private var sinceClean = 0
    /// where it is cleaned: over what, how far across, whether it is there yet and how long it stays
    private var hub = V3.zero, ring: Float = 1, hovering = false, hoverFor: Float = 15
    /// which way round a tank it goes
    private var way: Float = 1
    /// the back-loops it still means to turn on this run, when, how far round it is and how the loops drift
    private var loopsDue = 0, loopAt: Float = 0, looped: Float = 0, loopSpin: Float = 0
    /// the one it follows, for how long and how fast
    private var leader = 0, followFor: Float = 0, tow: Float = 0.26
    /// until it can take fright again
    private var calm: Float = 0

    private var beat: Float
    private var flap: Float = 1, lean: Float = 0, bob: Float = 0
    private var beatsLeft = 4, glideLeft: Float = 0
    /// how far the mouth is open and the lobes are rolled up
    private var gape: Float = 0.2, furl: Float = 1
    private var wings: [[Line]]
    private var tail: [V3]
    /// the spots on its belly, no two mantas alike: where, in spans, and how large
    private let spots: [V3]

    var facing: V3 { F }
    var radius: Float { 0.1 * size }
    var reach: Float { 0.12 * size }
    var mood: String { leg.rawValue }

    init(_ birth: Birth) {
        var dice = birth.dice
        id = birth.id
        size = birth.size
        born = birth.size
        let w = Waters(birth.world, size: birth.size)
        var at = w.anywhere(&dice)
        for _ in 0..<8 where birth.kin.contains(where: { simd_length($0.pos - at) < birth.size }) { at = w.anywhere(&dice) }
        pos = at
        goal = w.tank ? w.around(from: at, 1, &dice) : w.across(from: at, &dice)
        yaw = atan2(goal.z - at.z, goal.x - at.x)
        speed = 0.26 * birth.size
        beat = dice.range(0, TAU)
        beatsLeft = 3 + dice.int(5)
        way = dice.uni() < 0.5 ? 1 : -1
        var marks: [V3] = [V3(-0.012, 0.062, 0.012), V3(-0.012, -0.062, 0.012)]
        for _ in 0..<(6 + dice.int(6)) {
            marks.append(V3(dice.range(-0.2, -0.02), dice.range(-0.16, 0.16), dice.range(0.007, 0.013)))
        }
        spots = marks
        wings = [[Line]](repeating: Manta.across.map { Line(y: 0, z: $0, roll: 0, twist: 0) }, count: 2)
        tail = []
        self.dice = dice
        frame()
        pose()
        tail = (0..<Manta.links).map { place(-0.245 - 0.55 * Float($0) / Float(Manta.links - 1), 0.004, 0) }
    }

    func set(_ knob: String, to value: Float) {
        switch knob {
        case "pace": pace = clampf(value, 0.3, 3)
        case "loops": loopy = clampf(value, 0, 4)
        default: break
        }
    }

    func set(_ knob: String, to word: String) {
        if knob == "colour" { black = word == "black" }
    }

    func shove(_ by: V3) {
        pos += by
        for i in tail.indices { tail[i] += by }
    }

    private func frame() {
        let cp = cos(pitch)
        F = V3(cp * cos(yaw), sin(pitch), cp * sin(yaw))
        let s0 = norm(simd_cross(F, V3(0, 1, 0)), V3(0, 0, 1))
        let u0 = simd_cross(s0, F)
        U = u0 * cos(bank) + s0 * sin(bank)
        S = s0 * cos(bank) - u0 * sin(bank)
    }

    /// A point of its body, given in spans ahead, up and to its right.
    @inline(__always) private func place(_ x: Float, _ y: Float, _ z: Float) -> V3 {
        pos + (F * x + U * (y + bob) + S * z) * size
    }

    // MARK: what it does

    func step(dt: Float, world: World) {
        let w = Waters(world, size: size)
        let others = world.others(than: id)
        legTime += dt
        calm -= dt
        decide(world, w, others)
        beatWings(dt)
        fly(dt, world, w, others)
        hold(world.room)
        trail(dt, world.room)
    }

    /// Something with its claws up close by, or something much larger coming at it: where that is.
    private func fright(_ others: [Body]) -> V3? {
        for o in others {
            let d = simd_length(o.pos - pos)
            if o.alarm > 0.5 && d < 0.75 * size + o.radius { return o.pos }
            if !o.onFloor && o.size > 1.3 * size && d < o.size + 0.5 * size && simd_dot(o.vel, pos - o.pos) > 0 { return o.pos }
        }
        return nil
    }

    private func decide(_ world: World, _ w: Waters, _ others: [Body]) {
        if leg != .bolt, calm <= 0, let from = fright(others) {
            calm = 12
            leg = .bolt
            legTime = 0
            loopsDue = 0
            glideLeft = 0
            if looped > 0 { level() }
            let away = norm(V3(pos.x - from.x, 0, pos.z - from.z), V3(F.x, 0, F.z))
            goal = w.fit(pos + away * (1.6 * size) + V3(0, 0.6 * size, 0))
            return
        }
        let to = goal - pos, far = simd_length(to)
        // it begins to turn for the next place before it is at this one
        let there = far < (leg == .cruise || leg == .feed ? 0.8 : 0.45) * size || (far < 1.1 * size && simd_dot(to, F) < 0)
        switch leg {
        case .cruise:
            if there || legTime > 30 { next(world, w, others) }
        case .feed:
            if loopsDue > 0, legTime > loopAt, abs(pitch) < 0.2, abs(bank) < 0.35, roomToLoop(w) {
                leg = .loop
                looped = 0
                glideLeft = 0
            } else if there || legTime > 40 {
                next(world, w, others)
            }
        case .loop:
            break
        case .clean:
            if !hovering {
                let off = V3(hub.x - pos.x, 0, hub.z - pos.z)
                if simd_length(off) < ring || legTime > 40 {
                    // over it, it all but stops: on across, as slowly as a manta can and still breathe
                    hovering = true
                    legTime = 0
                    goal = w.fit(pos + norm(V3(F.x, 0, F.z), V3(1, 0, 0)) * (2 * ring) + V3(0, hub.y - pos.y, 0))
                }
            } else if there || legTime > hoverFor || world.clock.night > 0.5 {
                next(world, w, others)
            }
        case .follow:
            guard legTime < followFor, let o = others.first(where: { $0.id == leader }), simd_length(o.pos - pos) < 4 * size else {
                next(world, w, others)
                return
            }
            // head to tail, a little under the one ahead
            goal = w.fit(o.pos - o.facing * (0.4 * o.size + 0.35 * size) - V3(0, 0.14 * size, 0))
            tow = clampf(simd_length(o.vel) / max(size, 1e-3) + 0.3 * (simd_length(goal - pos) / max(size, 1e-3) - 0.1), 0.08, 0.5)
        case .bolt:
            if legTime > 2.6 { next(world, w, others) }
        }
    }

    /// What it does next: by the hour, what the place has and who of its kind is about.
    private func next(_ world: World, _ w: Waters, _ others: [Body]) {
        sinceClean += 1
        legTime = 0
        loopsDue = 0
        let hour = world.clock.hour, night = world.clock.night
        let ahead = others.first { $0.species == Manta.species.key && $0.id < id && simd_length($0.pos - pos) < 3.5 * size }
        if leg != .follow, let o = ahead, dice.uni() < 0.3 {
            leg = .follow
            leader = o.id
            followFor = dice.range(14, 28)
            goal = o.pos
            return
        }
        // to be cleaned it comes in the morning, and less and less as the day goes on
        let marks = w.stations
        if !marks.isEmpty, sinceClean > 2, dice.uni() < (1 - night) * lerp(0.55, 0.15, smooth(8, 17, hour)) {
            let m = marks[dice.int(marks.count)]
            let zs = w.depths
            ring = max(min(0.55 * size, 0.5 * (zs.upperBound - zs.lowerBound)), 0.05)
            let top = m.at.y + m.high + (m.kind == .shelter ? 1.25 : 0.7)
            hub = V3(m.at.x, top + 0.3 * size, clampf(m.at.z, zs.lowerBound + ring, max(zs.upperBound - ring, zs.lowerBound + ring)))
            hovering = false
            hoverFor = dice.range(10, 22)
            sinceClean = 0
            leg = .clean
            goal = w.fit(hub)
            return
        }
        if w.tank, dice.uni() < 0.2 { way = -way }
        goal = w.tank ? w.around(from: pos, way, &dice) : w.across(from: pos, &dice)
        // it feeds more as the day goes on, most in the late afternoon and after dark
        if dice.uni() < lerp(0.15, 0.55, max(smooth(11, 17, hour), night)) {
            leg = .feed
            if dice.uni() < 0.6 * loopy {
                loopsDue = 2 + dice.int(4)
                loopAt = dice.range(2, 7)
                loopSpin = dice.range(-0.15, 0.15)
                // from low in its water there is room over it
                goal.y = w.low(goal.x, goal.z)
            }
        } else {
            leg = .cruise
        }
    }

    /// Whether a back-loop from here stays in its water: the loop is over it, three tenths of a span in radius.
    private func roomToLoop(_ w: Waters) -> Bool {
        let r = 0.3 * size, top = pos.y + 2 * r + 0.1 * size
        if w.tank {
            guard top < w.room.ceiling(pos.z) - 0.1 * size else { return false }
            for end in [pos + F * (r + 0.3 * size), pos - F * (r + 0.3 * size), pos + S * (0.5 * size), pos - S * (0.5 * size)] {
                let held = w.room.contain(end, radius: 0.03 * size, solids: false)
                if simd_length_squared(held - end) > 1e-8 { return false }
            }
            return true
        }
        // in open water the top of a loop may leave the picture for a moment, its sides not
        return top < w.room.ceiling(pos.z) + 0.25 * size && abs(pos.x) < w.side(pos.z) - 0.2 * size
    }

    /// Out of a loop: it flies on the way it points.
    private func level() {
        yaw = atan2(F.z, F.x)
        pitch = asin(clampf(F.y, -1, 1))
        let s0 = norm(simd_cross(F, V3(0, 1, 0)), S), u0 = simd_cross(s0, F)
        bank = atan2(simd_dot(U, s0), simd_dot(U, u0))
        yawRate = 0
        looped = 0
    }

    /// The beat of the wings: as fast as mantas of its pace beat, a glide from the top of an upstroke now and then.
    private func beatWings(_ dt: Float) {
        let gliding = glideLeft > 0
        let full: Float
        switch leg {
        case .bolt: full = 1.2
        case .loop: full = 0.9
        case .clean: full = hovering ? 0.35 : 0.6
        case .feed: full = 0.8
        default: full = 1
        }
        // measured on mantas (Aerospace 3:20, 2016): 0.19 Hz and 0.22 more for each body length a second, a body
        // length being 0.53 of the span
        let lengths = speed / max(size, 1e-3) / 0.53
        var hz = (0.19 + 0.22 * lengths) * clampf(pow(born / max(size, 1e-3), 0.35), 0.6, 1.8)
        if gliding { hz *= 0.3 }
        flap += ((gliding ? 0.05 : full) - flap) * min(1, dt * (gliding ? 0.9 : 1.2))
        let before = beat, top: Float = 2.2
        beat += TAU * hz * dt
        if !gliding, before < top, beat >= top {
            beatsLeft -= 1
            if beatsLeft <= 0 {
                let slow = leg == .clean || leg == .feed
                beatsLeft = 2 + dice.int(slow ? 2 : 4)
                if leg != .bolt && leg != .loop && abs(yawRate) < 0.3 && pitch < 0.15 { glideLeft = dice.range(2.5, 5) }
            }
        }
        if beat >= TAU { beat -= TAU }
        if gliding {
            glideLeft -= dt
            if leg == .bolt || leg == .loop || abs(yawRate) > 0.4 { glideLeft = 0 }
        }
        lean += (clampf(yawRate, -1, 1) - lean) * min(1, dt * 2)

        // feeding, the lobes are opened before the mouth, which shuts while it turns round
        let feeding = leg == .feed || leg == .loop
        furl += ((feeding ? 0 : 1) - furl) * min(1, dt * 0.9)
        let open: Float = feeding ? (abs(yawRate) > 0.55 && leg == .feed ? 0.25 : 1) : (leg == .clean ? 0.55 : 0.2)
        gape += (open - gape) * min(1, dt * 1.3)
        // the body goes up as the wings come down
        bob = -0.008 * flap * sin(beat - 0.5)
        pose()
    }

    /// Where each line of the two wings is now. The wing bends and does not stretch; the upstroke takes longer than
    /// the downstroke, the tip follows the root and swings the furthest, and in a turn the outer wing beats wider.
    private func pose() {
        let n = Manta.across.count
        let still = clamp01(1 - flap)
        for side in 0..<2 {
            let amp = flap * (1 + (side == 1 ? -0.26 : 0.26) * lean)
            func wave(_ e: Float) -> Float { beat - 1.5 * e - 0.22 * sin(beat - 1.5 * e) }
            func roll(_ e: Float) -> Float {
                0.04 + (0.1 + 0.14 * still) * e + amp * 0.8 * (0.2 + 0.8 * pow(e, 1.15)) * sin(wave(e))
            }
            var y: Float = 0, z = Manta.across[Manta.root]
            for j in (Manta.root + 1)..<n {
                let e0 = (Manta.across[j - 1] - 0.105) / 0.395, e1 = (Manta.across[j] - 0.105) / 0.395
                let mid = roll((e0 + e1) / 2), ds = Manta.across[j] - Manta.across[j - 1]
                y += sin(mid) * ds
                z += cos(mid) * ds
                // the front edge leads: nose up on the way up, nose down on the way down
                wings[side][j] = Line(y: y, z: z, roll: roll(e1), twist: amp * 0.28 * pow(e1, 0.8) * cos(wave(e1)))
            }
        }
    }

    /// How fast to rise or sink to pass over or under whoever swims in the way of its wings.
    private func giveWay(_ others: [Body]) -> Float {
        var up: Float = 0
        let right = norm(V3(-F.z, 0, F.x), S)
        for o in others where !o.onFloor {
            let r = o.pos - pos
            let girth = o.species == Manta.species.key ? 0.5 * o.size : o.radius + o.reach
            let ahead = simd_dot(r, F)
            guard ahead > -0.3 * size - girth, ahead < 1.3 * size + girth, abs(simd_dot(r, right)) < 0.55 * size + girth else { continue }
            let need = 0.8 * (o.radius + o.reach) + 0.16 * size
            let over = -r.y
            guard abs(over) < need else { continue }
            let near = 1 - clamp01((ahead - 0.3 * size) / size)
            up += (over >= -0.02 * size ? 1 : -1) * (1 - abs(over) / need) * (0.4 + 0.6 * near)
        }
        return clampf(up, -1, 1) * 0.22 * size
    }

    private func fly(_ dt: Float, _ world: World, _ w: Waters, _ others: [Body]) {
        var cruise: Float
        switch leg {
        case .cruise: cruise = 0.26
        case .clean: cruise = hovering ? 0.04 : 0.14
        case .feed: cruise = 0.15
        case .loop: cruise = 0.22
        case .follow: cruise = tow
        case .bolt: cruise = 0.6
        }
        cruise *= pace
        if glideLeft > 0 { cruise *= 0.8 }
        speed += (cruise * size - speed) * min(1, dt * (leg == .bolt ? 1.5 : 0.5))
        var lift = giveWay(others)

        if leg == .loop {
            // backwards, belly out, 41 degrees a second as mantas were filmed to
            let turn = 0.72 * pace * dt
            (F, U) = (norm(F * cos(turn) + U * sin(turn), F), norm(U * cos(turn) - F * sin(turn), U))
            let c = cos(loopSpin * dt), s = sin(loopSpin * dt)
            F = V3(F.x * c + F.z * s, F.y, F.z * c - F.x * s)
            U = V3(U.x * c + U.z * s, U.y, U.z * c - U.x * s)
            S = norm(simd_cross(F, U), S)
            U = simd_cross(S, F)
            looped += turn
            if looped >= Float(loopsDue) * TAU {
                level()
                leg = .feed
                loopsDue = 0
            }
        } else {
            let to = goal - pos
            let flat = max((to.x * to.x + to.z * to.z).squareRoot(), 1e-4)
            var wantPitch = clampf(atan2(to.y, flat), -0.45, 0.45) * 0.8
            let before = pos + F * (0.5 * size)
            let floor = max(w.low(pos.x, pos.z), w.low(before.x, before.z))
            if pos.y < floor && leg != .bolt {
                let short = clamp01((floor - pos.y) / (0.3 * size))
                wantPitch = max(wantPitch, 0.35 * short)
                lift += 0.2 * size * short
            }
            let roof = w.high(pos.z)
            if pos.y > roof { wantPitch = min(wantPitch, -0.3 * clamp01((pos.y - roof) / (0.3 * size))) }
            let off = wrapAngle(atan2(to.z, to.x) - yaw)
            // a wing tip down in a turn stays clear of what is under it
            let under = pos.y - w.ground(pos.x, pos.z) - 0.1 * size
            let tilt = asin(clampf(under / (0.45 * size), 0.1, 0.94))
            // mantas turn at 11 degrees a second, half the time less, and 67 at the most (J Exp Biol 221, 2018)
            let wide: Float = w.tank ? 0.6 : 0.22 + 0.25 * smooth(0.5, 2, abs(off))
            let most = (leg == .bolt ? 1 : wide) * (0.5 + 0.5 * min(tilt, 1))
            yawRate += (clampf(off * 0.6, -most, most) - yawRate) * min(1, dt * 1.2)
            yaw = wrapAngle(yaw + yawRate * dt)
            pitch += (wantPitch - pitch) * min(1, dt * 0.8)
            bank += (clampf(yawRate * 1.3, -tilt, tilt) - bank) * min(1, dt * 1.2)
            frame()
        }
        // each stroke drives it on
        let surge = 1 + 0.03 * flap * sin(2 * beat - 0.9)
        vel = F * (speed * surge) + V3(0, lift, 0) + world.current
        pos += vel * dt
    }

    /// Its snout, the root of its tail and the tips of its wings stay inside the glass and out of the sand.
    private func hold(_ room: Room) {
        let n = Manta.across.count - 1
        var ends = [place(0.2, 0, 0), place(-0.25, 0, 0)]
        for side in 0..<2 {
            let t = wings[side][n]
            ends.append(place(-0.11, t.y, (side == 1 ? 1 : -1) * t.z))
        }
        if room.enclosed {
            for end in ends {
                let held = room.contain(end, radius: 0.03 * size, solids: false)
                pos += held - end
            }
        } else {
            var rise: Float = 0
            for end in ends + [pos - U * (0.06 * size)] { rise = max(rise, room.over(end.x, end.z) + 0.03 * size - end.y) }
            pos.y += rise
            pos = room.contain(pos, radius: radius)
            pos.z = max(pos.z, room.depth.lowerBound - 0.5)
        }
    }

    /// The tail: each link follows the one before it, and near its root still points the way the body does.
    private func trail(_ dt: Float, _ room: Room) {
        let n = tail.count
        guard n > 1 else { return }
        let link = 0.55 * size / Float(n - 1)
        tail[0] = place(-0.245, 0.004, 0)
        var way = -F
        for k in 1..<n {
            let u = Float(k) / Float(n - 1)
            var p = tail[k]
            let stiff: Float = 14 * (1 - u) * (1 - u) + 0.6
            let straight: V3 = tail[k - 1] + way * link
            p += (straight - p) * min(1, stiff * dt)
            way = norm(p - tail[k - 1], way)
            p = tail[k - 1] + way * link
            if room.enclosed {
                p = room.contain(p, radius: 0.01 * size, solids: false)
            } else {
                p.y = max(p.y, room.sand(p.x, p.z) + 0.01 * size)
            }
            tail[k] = p
        }
    }

    /// A point in the disc goes out through its back or its belly, whichever is nearer: the wings as they are now.
    func pushOut(_ p: V3, margin: Float) -> V3? {
        let d = p - pos
        let far = 0.56 * size + margin
        guard size > 1e-4, simd_length_squared(d) < far * far else { return nil }
        let m = margin / size
        let x = simd_dot(d, F) / size, y = simd_dot(d, U) / size - bob, z = simd_dot(d, S) / size
        let line = wings[z < 0 ? 0 : 1], a = abs(z), n = line.count
        var j = 1
        while j < n - 1 && line[j].z < a { j += 1 }
        guard a <= line[j].z + m else { return nil }
        let l0 = line[j - 1], l1 = line[j]
        let t = clamp01((a - l0.z) / max(l1.z - l0.z, 1e-5))
        let out = lerp(Manta.across[j - 1], Manta.across[j], t)
        let fx = Manta.front(out), bx = Manta.back(out)
        guard fx - bx > 1e-4, x < fx + m, x > bx - m else { return nil }
        let c = clamp01((fx - x) / (fx - bx))
        var skin = Manta.skin(c, out)
        let lip = Manta.lip(c, out)
        skin.x += (0.006 + 0.026 * gape) * lip
        skin.y += (0.012 + 0.058 * gape) * lip
        let over = y - lerp(l0.y, l1.y, t) - (x - lerp(fx, bx, 0.35)) * sin(lerp(l0.twist, l1.twist, t))
        guard over < skin.x + m, over > -skin.y - m else { return nil }
        let up = skin.x + m - over, down = over + skin.y + m
        return p + U * ((up < down ? up : -down) * size)
    }

    // MARK: drawing

    /// The light of a point of its skin. `mass`, 0...1, is how thick it is there: the thin of a wing is drawn lighter
    /// than the trunk, as its edge is in the water.
    private func lit(_ p: V3, _ n: V3, _ s: V3, _ cam: Camera, _ world: World, mass: Float = 0.6) -> Float {
        let sun = max(0, simd_dot(n, world.light)), eye = max(0, simd_dot(n, norm(cam.pos - p)))
        // light rippling down from the surface, on what faces it
        let ripple = 0.74 + 0.52 * vnoise(p.x * 2.8 + world.time * 0.8, p.z * 2.8 + p.y * 1.5 - world.time * 0.5)
        let l = (0.2 + 0.5 * sun * ripple + 0.3 * eye + 0.12 * max(0, -n.y)) * (0.7 + 0.45 * mass)
        return min(l, 1) * (0.45 + 0.55 * cam.fog(s.z))
    }

    func draw(_ pen: Pen, world: World) {
        let cam = pen.cam
        let n = Manta.across.count, lines = 2 * n - 1, M = Manta.along, W = M + 1
        var top = [V3](repeating: .zero, count: lines * W)
        var under = top, par = top
        var lean = [V3](repeating: .zero, count: lines)
        for s in 0..<lines {
            let j = abs(s - (n - 1)), side: Float = s < n - 1 ? -1 : 1
            let l = wings[side > 0 ? 1 : 0][j]
            let out = Manta.across[j]
            let fx = Manta.front(out), bx = Manta.back(out), pivot = lerp(fx, bx, 0.35)
            let sr = sin(l.roll), cr = cos(l.roll), st = sin(l.twist), ct = cos(l.twist)
            let nrm = F * -st + U * (ct * cr) + S * (-side * ct * sr)
            lean[s] = nrm
            for i in 0...M {
                let c = Manta.chord[i], dx = lerp(fx, bx, c) - pivot
                let mid = place(pivot + dx * ct, l.y + dx * st * cr, side * (l.z - dx * st * sr))
                var skin = Manta.hull[j * W + i]
                let lip = Manta.lips[j * W + i]
                skin.x += (0.006 + 0.026 * gape) * lip
                skin.y += (0.012 + 0.058 * gape) * lip
                let k = s * W + i
                top[k] = mid + nrm * (skin.x * size)
                under[k] = mid - nrm * (skin.y * size)
                par[k] = V3(pivot + dx, side * out, c)
            }
        }
        let blank = Vtx(s: .zero, lum: 0, p: .zero)
        var T = [Vtx](repeating: blank, count: lines * W), B = T
        for s in 0..<lines {
            let sa = max(s - 1, 0), sb = min(s + 1, lines - 1)
            for i in 0...M {
                let ia = max(i - 1, 0), ib = min(i + 1, M), k = s * W + i
                let up = norm(simd_cross(top[s * W + ib] - top[s * W + ia], top[sb * W + i] - top[sa * W + i]), lean[s])
                let down = norm(simd_cross(under[sb * W + i] - under[sa * W + i], under[s * W + ib] - under[s * W + ia]), -lean[s])
                let st = cam.project(top[k]), sd = cam.project(under[k])
                let mass = clamp01(simd_length(top[k] - under[k]) / (0.1 * size)).squareRoot()
                T[k] = Vtx(s: st, lum: lit(top[k], up, st, cam, world, mass: mass), p: par[k])
                B[k] = Vtx(s: sd, lum: lit(under[k], down, sd, cam, world, mass: mass), p: par[k])
            }
        }
        for s in 0..<(lines - 1) {
            for i in 0..<M {
                let a = s * W + i, b = a + 1, c = a + W, d = c + 1
                pen.surface(T[a], T[b], T[c], part: Manta.backPart)
                pen.surface(T[c], T[b], T[d], part: Manta.backPart)
                pen.surface(B[a], B[c], B[b], part: Manta.bellyPart)
                pen.surface(B[c], B[d], B[b], part: Manta.bellyPart)
            }
        }

        // the mouth: the lips are the front ends of the back and the belly, and the dark of it lies between them
        var roof: [Vtx] = [], deep: [Vtx] = [], jaw: [Vtx] = []
        for s in (n - 4)...(n + 2) {
            let k = s * W, out = par[k].y, open = Manta.lip(0, out)
            let inner = (top[k] + under[k]) * 0.5 - F * ((0.012 + 0.045 * gape) * open * size)
            let dim = 0.45 + 0.55 * cam.fog(T[k].s.z)
            roof.append(Vtx(s: T[k].s, lum: 0.3 * dim, p: V3(out, 0, gape)))
            deep.append(Vtx(s: cam.project(inner), lum: 0.12 * dim, p: V3(out, 0.5, gape)))
            jaw.append(Vtx(s: B[k].s, lum: 0.3 * dim, p: V3(out, 1, gape)))
        }
        for q in 0..<(roof.count - 1) {
            pen.surface(roof[q], deep[q], roof[q + 1], part: Manta.mouthPart)
            pen.surface(roof[q + 1], deep[q], deep[q + 1], part: Manta.mouthPart)
            pen.surface(deep[q], jaw[q], deep[q + 1], part: Manta.mouthPart)
            pen.surface(deep[q + 1], jaw[q], jaw[q + 1], part: Manta.mouthPart)
        }

        lobe(pen, world, side: -1, part: Manta.lobePart)
        lobe(pen, world, side: 1, part: Manta.lobePart + 1)
        fin(pen, world)
        whip(pen, world)
        marks(pen)

        // the eyes, at the sides of the head behind the lobes
        for side in [Float(-1), 1] {
            let s = cam.project(place(0.168, 0.004, side * 0.109))
            pen.dot(s, lum: 0.45 + 0.55 * cam.fog(s.z), par: .zero, part: Manta.eyePart)
        }
    }

    /// A lobe at the side of the mouth: a horn rolled up, pointing ahead, or a flat scoop opened ahead of the mouth and
    /// down, its end turned in towards the other.
    private func lobe(_ pen: Pen, _ world: World, side: Float, part: Int) {
        let cam = pen.cam, N = 5, K = 6
        var mid = [V3](repeating: .zero, count: N + 1)
        for k in 0...N {
            let t = Float(k) / Float(N)
            let rolled = V3(0.105 * t, -0.014 * t, side * 0.012 * t)
            let open = V3(0.1 * t, -0.07 * t - 0.03 * t * t, side * (0.012 * t - 0.058 * t * t))
            mid[k] = V3(0.184, -0.012, side * 0.094) + lerp(open, rolled, furl)
        }
        var ringV = [Vtx](repeating: Vtx(s: .zero, lum: 0, p: .zero), count: (N + 1) * K)
        for k in 0...N {
            let t = Float(k) / Float(N)
            let along = norm(mid[min(k + 1, N)] - mid[max(k - 1, 0)], V3(1, 0, 0))
            let down = norm(V3(0, -1, 0) + along * along.y, V3(0, -1, 0))
            let out = simd_cross(along, down)
            let cap = max(1 - pow(t, 6), 0).squareRoot()
            let round = 0.024 * (1 - 0.4 * t) * cap
            let tall = lerp(0.04 * (1 - 0.3 * t) * cap, round, furl), thin = lerp(0.011 * cap, round, furl)
            for q in 0..<K {
                let a = Float(q) / Float(K) * TAU
                let local = mid[k] + down * (tall * cos(a)) + out * (thin * sin(a))
                let nl = norm(down * (thin * cos(a)) + out * (tall * sin(a)), down)
                let p = place(local.x, local.y, local.z)
                let nrm = F * nl.x + U * nl.y + S * nl.z
                let s = cam.project(p)
                // pale on the side that is turned to the mouth
                ringV[k * K + q] = Vtx(s: s, lum: lit(p, nrm, s, cam, world), p: V3(clamp01(0.5 - 0.6 * side * nl.z), t, 0))
            }
        }
        for k in 0..<N {
            for q in 0..<K {
                let qb = (q + 1) % K
                pen.surface(ringV[k * K + q], ringV[(k + 1) * K + q], ringV[k * K + qb], part: part)
                pen.surface(ringV[k * K + qb], ringV[(k + 1) * K + q], ringV[(k + 1) * K + qb], part: part)
            }
        }
    }

    /// A point just under its belly, given in spans ahead and out along a wing, the wings as they are now.
    private func underBelly(_ x: Float, _ z: Float) -> V3 {
        let side: Float = z < 0 ? -1 : 1, a = min(abs(z), 0.5)
        let line = wings[side > 0 ? 1 : 0]
        var j = 1
        while j < Manta.across.count - 1 && Manta.across[j] < a { j += 1 }
        let t = clamp01((a - Manta.across[j - 1]) / max(Manta.across[j] - Manta.across[j - 1], 1e-5))
        let l0 = line[j - 1], l1 = line[j]
        let roll = lerp(l0.roll, l1.roll, t), twist = lerp(l0.twist, l1.twist, t)
        let fx = Manta.front(a), bx = Manta.back(a), pivot = lerp(fx, bx, 0.35)
        let sr = sin(roll), cr = cos(roll), st = sin(twist), ct = cos(twist)
        let nrm = F * -st + U * (ct * cr) + S * (-side * ct * sr)
        let dx = x - pivot, c = clamp01((fx - x) / max(fx - bx, 1e-4))
        let skin = Manta.skin(c, a).y + (0.012 + 0.058 * gape) * Manta.lip(c, a)
        // far enough under the skin to show on it however the belly is turned to the eye
        return place(pivot + dx * ct, lerp(l0.y, l1.y, t) + dx * st * cr, side * (lerp(l0.z, l1.z, t) - dx * st * sr))
            - nrm * ((skin + 0.03) * size)
    }

    /// What is on its belly and thinner than a character: five gill slits a side, each a thread, and its spots, each a
    /// dot. Worked out a cell at a time they came and went as it turned.
    private func marks(_ pen: Pen) {
        let cam = pen.cam
        for side in [Float(-1), 1] {
            for k in 0..<5 {
                let n = Float(k), inner = 0.054 - 0.006 * n, long = 0.085 - 0.006 * n, x = 0.118 - 0.0265 * n
                let a = cam.project(underBelly(x, side * inner)), b = cam.project(underBelly(x - 0.12 * long, side * (inner + long)))
                let dx = b.x - a.x, dy = b.y - a.y, len = max((dx * dx + dy * dy).squareRoot(), 1e-4)
                let dim = 0.45 + 0.55 * cam.fog(a.z)
                pen.thread(a, b, lumA: dim, lumB: dim, par: V3(dx / len, dy / len, 0), part: Manta.gillPart)
            }
        }
        for s in spots {
            let p = cam.project(underBelly(s.x, s.y))
            pen.dot(p, lum: 0.45 + 0.55 * cam.fog(p.z), par: .zero, part: Manta.spotPart)
        }
    }

    /// The small fin on its back, where the tail begins.
    private func fin(_ pen: Pen, _ world: World) {
        let cam = pen.cam
        func on(_ x: Float) -> Float { Manta.skin((0.2 - x) / (0.2 - Manta.back(0)), 0).x }
        func vtx(_ x: Float, _ y: Float, _ z: Float, _ n: V3) -> Vtx {
            let p = place(x, y, z), s = cam.project(p)
            return Vtx(s: s, lum: lit(p, n, s, cam, world), p: V3(x, z, 0.5))
        }
        for side in [Float(-1), 1] {
            let n = norm(S * side + U * 0.35)
            let a = vtx(-0.185, on(-0.185) - 0.004, 0, n), b = vtx(-0.222, on(-0.222) - 0.004, side * 0.011, n)
            let c = vtx(-0.238, on(-0.238) + 0.046, 0, n), d = vtx(-0.256, 0.006, 0, n)
            pen.surface(a, b, c, part: Manta.finPart)
            pen.surface(b, d, c, part: Manta.finPart)
        }
    }

    /// The tail: a thin round whip, and a thread through it where it is thinner than a character.
    private func whip(_ pen: Pen, _ world: World) {
        let cam = pen.cam, n = tail.count, K = 4
        guard n > 1 else { return }
        var ringS = [(s: V3, lum: Float)](repeating: (.zero, 0), count: n * K)
        var sc = [V3](repeating: .zero, count: n)
        var mid = [Float](repeating: 0, count: n)
        for k in 0..<n {
            let u = Float(k) / Float(n - 1)
            let along = norm(tail[min(k + 1, n - 1)] - tail[max(k - 1, 0)], -F)
            let view = norm(cam.pos - tail[k])
            let e1 = norm(simd_cross(along, view), V3(1, 0, 0)), e2 = simd_cross(e1, along)
            let rad = size * lerp(0.011, 0.003, u)
            sc[k] = cam.project(tail[k])
            mid[k] = lit(tail[k], view, sc[k], cam, world)
            for q in 0..<K {
                let a = Float(q) / Float(K) * TAU
                let nrm = e1 * cos(a) + e2 * sin(a)
                let p = tail[k] + nrm * rad, s = cam.project(p)
                ringS[k * K + q] = (s, lit(p, nrm, s, cam, world))
            }
        }
        for k in 0..<(n - 1) {
            let ax = sc[k + 1].x - sc[k].x, ay = sc[k + 1].y - sc[k].y
            let al = max((ax * ax + ay * ay).squareRoot(), 1e-4)
            let pa = V3(Float(k) / Float(n - 1), ax / al, ay / al), pb = V3(Float(k + 1) / Float(n - 1), ax / al, ay / al)
            for q in 0..<K {
                let qb = (q + 1) % K
                let v0 = Vtx(s: ringS[k * K + q].s, lum: ringS[k * K + q].lum, p: pa)
                let v1 = Vtx(s: ringS[(k + 1) * K + q].s, lum: ringS[(k + 1) * K + q].lum, p: pb)
                let v2 = Vtx(s: ringS[k * K + qb].s, lum: ringS[k * K + qb].lum, p: pa)
                let v3 = Vtx(s: ringS[(k + 1) * K + qb].s, lum: ringS[(k + 1) * K + qb].lum, p: pb)
                pen.surface(v0, v1, v2, part: Manta.tailPart)
                pen.surface(v2, v1, v3, part: Manta.tailPart)
            }
            var p0 = sc[k], p1 = sc[k + 1]
            p0.z += 0.006
            p1.z += 0.006
            pen.thread(p0, p1, lumA: mid[k], lumB: mid[k + 1], par: (pa + pb) / 2, part: Manta.tailPart)
        }
    }

    // MARK: characters

    func cell(_ patch: Patch) -> (glyph: UInt8, color: V3) {
        let l = patch.lum.isFinite ? clamp01(patch.lum) : 0
        switch patch.part {
        case Manta.backPart, Manta.finPart: return back(patch, l)
        case Manta.bellyPart: return belly(patch, l)
        case Manta.mouthPart:
            let p = patch.par
            let e = patch.rim()
            if e.edge && p.z > 0.4 { return (rimGlyph(e.gx, e.gy, round: true), Manta.rake * (0.5 + 0.5 * l)) }
            // the plates the food is sieved on, seen in the open mouth
            let plate = p.z > 0.5 && Int((p.x * 110).rounded(.down)) & 1 == 0
            return (plate ? ch("|") : ch("-"), (plate ? Manta.rake : Manta.maw) * (0.55 + 1.2 * l))
        case Manta.tailPart:
            let p = patch.par
            return (strokeGlyph(p.y, p.z), lerp(Manta.slate, Manta.ink, clamp01(p.x)) * (0.6 + 0.5 * l))
        case Manta.eyePart:
            return (ch("o"), Manta.pale * (0.5 + 0.5 * l))
        case Manta.gillPart:
            // two slits to a row where they run level
            let p = patch.par
            return (abs(p.y) < 0.42 * abs(p.x) ? ch("=") : strokeGlyph(p.x, p.y), Manta.soot * (0.6 + 0.5 * l))
        case Manta.spotPart:
            return (ch("o"), Manta.soot * (0.6 + 0.5 * l))
        default:
            // a lobe: dark outside, pale where it is turned to the mouth
            let tint = lerp(lerp(Manta.ink, Manta.slate, smooth(0.1, 0.75, l)), black ? Manta.ash : Manta.pale, 0.8 * clamp01(patch.par.x))
            let e = patch.rim()
            if e.edge { return (rimGlyph(e.gx, e.gy, round: true), lerp(tint, Manta.steel, 0.4) * (0.55 + 0.5 * l)) }
            return (fill(l), tint * (0.5 + 0.62 * l))
        }
    }

    @inline(__always) private func fill(_ l: Float) -> UInt8 {
        Manta.ramp[min(Int(clamp01((l - 0.1) / 0.62) * Float(Manta.ramp.count)), Manta.ramp.count - 1)]
    }

    /// The back: dark, with the pale shoulder patches that leave a black Y behind the head, and a pale chevron before
    /// the fin.
    private func back(_ patch: Patch, _ l: Float) -> (UInt8, V3) {
        let x = patch.par.x, a = abs(patch.par.y)
        var tint = lerp(Manta.ink, Manta.slate, smooth(0.1, 0.75, l))
        if !black && patch.part == Manta.backPart {
            // the front of a patch runs back from behind the eye and turns in towards the middle
            let edge = a < 0.1 ? lerp(0.03, 0.085, smooth(0.015, 0.1, a)) : min(0.085 + (a - 0.1) * 1.5, Manta.front(a) - 0.03)
            let shoulder = smooth(0.012, 0.035, a) * smooth(0.31, 0.2, a) * smooth(0, 0.012, edge - x) * smooth(0.12, 0.035, edge - x)
            let chevron = smooth(0.014, 0.004, abs(x + 0.19 - 0.9 * a)) * smooth(0.075, 0.05, a)
            tint = lerp(tint, Manta.pale, 0.85 * max(shoulder, 0.6 * chevron))
        }
        let e = patch.rim()
        // a black one is known by its outline
        if e.edge { return (rimGlyph(e.gx, e.gy, round: true), lerp(tint, black ? Manta.pale : Manta.steel, 0.6) * (0.6 + 0.5 * l)) }
        return (fill(l), tint * ((black ? 0.62 : 0.5) + 0.62 * l))
    }

    /// The belly: white, a charcoal band along the trailing edge of each wing; its gill slits and spots are `marks`.
    private func belly(_ patch: Patch, _ l: Float) -> (UInt8, V3) {
        let x = patch.par.x, z = patch.par.y, a = abs(z), c = patch.par.z
        var tint = lerp(Manta.ash, Manta.white, smooth(0.05, 0.6, l))
        if black {
            // a black one keeps a white blaze down the middle
            tint = lerp(lerp(Manta.ink, Manta.slate, smooth(0.05, 0.6, l)), tint, smooth(0.15, 0.09, a + 0.45 * abs(x + 0.03)))
        }
        tint = lerp(tint, Manta.soot, 0.6 * smooth(0.78, 0.97, c) * smooth(0.1, 0.25, a))
        tint = lerp(tint, Manta.ash, 0.5 * smooth(0.4, 0.5, a))
        let e = patch.rim()
        if e.edge { return (rimGlyph(e.gx, e.gy, round: true), lerp(tint, Manta.pale, black ? 0.6 : 0) * (0.6 + 0.45 * l)) }
        return (fill(l), tint * ((black ? 0.62 : 0.5) + 0.6 * l))
    }
}

/// Where a manta flies, from the room and its own size.
private struct Waters {
    let room: Room
    let size: Float
    let scene: SceneKind
    /// those on the floor, which mind something large close over them
    let walkers: [V3]

    init(_ world: World, size: Float) {
        room = world.room
        self.size = size
        scene = world.scene
        walkers = world.bodies.filter { $0.onFloor }.map(\.pos)
    }

    var tank: Bool { room.enclosed }

    /// where it is cleaned: over the anemone's mound and over the sea fans
    var stations: [Landmark] { room.landmarks.filter { $0.kind == .shelter || $0.kind == .post } }

    /// The top of what is under a place: the sand, what stands on it and what grows there.
    func ground(_ x: Float, _ z: Float) -> Float {
        var y = room.over(x, z)
        if let low = room.bottom(z) { y = max(y, low) }
        // the sand of the close-up lies under the bottom of its picture
        if scene == .water { y += 0.3 }
        for m in room.landmarks {
            switch m.kind {
            case .shelter:
                y = max(y, m.at.y + m.high + 0.75 * smooth(1.6, 0.8, m.spread(x, z)))
            case .post:
                let dx = x - m.at.x, dz = z - m.at.z
                y = max(y, m.at.y + 0.72 * smooth(1.0, 0.45, (dx * dx + dz * dz).squareRoot()))
            case .block:
                y = max(y, room.sand(m.at.x, m.at.z) + 0.32 * smooth(1.3, 0.8, m.spread(x, z)))
            default:
                break
            }
        }
        return y
    }

    /// As low as its middle goes: its belly and its wing tips on the downstroke clear of what is under it, and far
    /// enough from those that walk on the floor for them not to mind it.
    func low(_ x: Float, _ z: Float) -> Float {
        let clear = ground(x, z) + 0.24 * size, far = 0.78 * size
        var y = clear
        for c in walkers {
            let dx = x - c.x, dz = z - c.z, d2 = dx * dx + dz * dz
            if d2 < far * far { y = max(y, c.y + (far * far - d2).squareRoot()) }
        }
        if let m = room.landmarks(.shelter).first, z < m.at.z {
            // behind the anemone, where the eye sees it over the arms
            let k = max(room.eye.z - z, 1) / room.eye.z
            let behind = smooth(1.75, 1.25, abs(x - m.at.x) / max(m.across.x * k, 1e-3))
            y = max(y, lerp(y, room.eye.y + (m.at.y + m.high + 1.1 - room.eye.y) * k + 0.1 * size, behind))
        }
        return min(y, max(high(z) - 0.05 * size, clear))
    }

    func high(_ z: Float) -> Float { room.ceiling(z) - (tank ? 0.24 : 0.3) * size }

    /// How far to either side its middle goes and all of it is still in the picture, or in the tank.
    func side(_ z: Float) -> Float {
        tank ? max(room.halfWidth(z) - 0.52 * size, 0.04) : max(room.halfWidth(z) - 0.25 * size, 0.2)
    }

    /// And how far when it leaves the picture: in open water out of it, wings and all.
    func far(_ z: Float) -> Float { tank ? side(z) : room.halfWidth(z) + min(0.7 * size, Room.leeway - 0.35) }

    var depths: ClosedRange<Float> {
        let d = room.depth
        // seen from below its wings lie across the picture's height: both tips in it, or all but
        let front: Float = room.fromBelow ? 0.35 : 0.3, back: Float = room.fromBelow ? 0.35 : 0.1
        let lo = d.lowerBound + (tank ? 0.42 : back) * size, hi = d.upperBound - (tank ? 0.42 : front) * size
        let mid = (d.lowerBound + d.upperBound) / 2
        return lo <= hi ? lo...hi : mid...mid
    }

    func fit(_ p: V3) -> V3 {
        let zs = depths
        let z = clampf(p.z, zs.lowerBound, zs.upperBound), w = far(z)
        let x = clampf(p.x, -w, w), lo = low(x, z)
        return V3(x, clampf(p.y, lo, max(high(z), lo)), z)
    }

    /// Anywhere in its water that is in the picture.
    func anywhere(_ dice: inout RNG) -> V3 {
        let zs = depths
        let z = dice.range(zs.lowerBound, zs.upperBound)
        let w = tank ? side(z) : max(room.halfWidth(z) - 0.3 * size, 0.1)
        let x = dice.range(-w, w), lo = low(x, z)
        return V3(x, lerp(lo, max(high(z), lo), dice.uni()), z)
    }

    /// Somewhere across the picture from `p`, more often towards the back, where there is the most room; now and
    /// then out of the picture.
    func across(from p: V3, _ dice: inout RNG) -> V3 {
        let zs = depths
        let deep = dice.uni()
        let z = lerp(zs.lowerBound, zs.upperBound, room.fromBelow ? deep : pow(deep, 2))
        let out = scene != .water && abs(p.x) < side(p.z) && dice.uni() < 0.15
        let x = (p.x > 0 ? -1 : 1) * (out ? far(z) : dice.range(0.25, 1) * side(z)), lo = low(x, z)
        return V3(x, lerp(lo, max(high(z), lo), dice.uni()), z)
    }

    /// In a tank: further round it, `way` 1 or -1.
    func around(from p: V3, _ way: Float, _ dice: inout RNG) -> V3 {
        let zs = depths
        let zc = (zs.lowerBound + zs.upperBound) / 2, zr = max((zs.upperBound - zs.lowerBound) / 2, 0.01)
        let xr = max(side(zc), 0.01)
        let a = atan2((p.z - zc) / zr, p.x / xr) + way * dice.range(0.9, 1.7), share = dice.range(0.7, 1)
        let x = xr * share * cos(a), z = zc + zr * share * sin(a), lo = low(x, z)
        return V3(x, lerp(lo, max(high(z), lo), dice.uni()), z)
    }
}
