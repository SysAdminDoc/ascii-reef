import Foundation
#if canImport(simd)
import simd
#endif

/// A moon jellyfish, Aurelia aurita. Its bell is a sheet the ring muscle pulls in and the jelly springs back;
/// the water its walls sweep aside is what moves and turns it. The tentacles round its edge and the four
/// arms round its mouth are chains the water takes along.
final class Jellyfish: Creature {
    static let species = Species(
        key: "jelly", name: "jellyfish", names: "jellyfish", about: "The moon jellyfish.",
        realm: .water, home: [.reef, .forest, .stage, .water], size: 0.7, sizes: [.aquarium: 0.36], most: 9, parts: 40,
        heft: 0.4,
        knobs: [
            Species.Knob(key: "tentacles", title: "Tentacles",
                         about: "How long the tentacles round the edge of a jellyfish's bell are, next to a moon jellyfish's "
                             + "own short ones.",
                         kind: .amount(-0.9...3), storedKey: "tentacles"),
            Species.Knob(key: "arms", title: "Mouth arms",
                         about: "How large the four frilled arms that hang from the middle of a jellyfish are.",
                         kind: .amount(-0.9...2), storedKey: "arms"),
            Species.Knob(key: "weight", title: "Weight",
                         about: "How much heavier than the water a jellyfish is. A lighter one hangs in the water between "
                             + "beats and swims gently; a heavier one sinks sooner and has to beat harder and more often.",
                         kind: .amount(-0.8...1), step: 0.05, storedKey: "weight"),
        ],
        // three in the kelp forest, not quite of one size
        crowds: [.forest: Species.Crowd(count: 3, spread: 0.25)])
    static let tentacleCount = 12
    static let fill: [UInt8] = Array(".:;~=oO0".utf8)
    static let dense: [UInt8] = Array("o08@".utf8)

    struct Look {
        var bell: V3
        var deep: V3
        var gonad: V3
        var canal: V3
        var arm: V3
        var thread: V3
    }

    /// they take the colour of what they eat
    static let looks = [
        Look(bell: rgb(206, 208, 255), deep: rgb(92, 96, 196), gonad: rgb(255, 112, 206), canal: rgb(176, 156, 255),
             arm: rgb(255, 200, 238), thread: rgb(196, 176, 255)),
        Look(bell: rgb(255, 212, 226), deep: rgb(176, 84, 146), gonad: rgb(255, 104, 132), canal: rgb(255, 156, 190),
             arm: rgb(255, 226, 232), thread: rgb(255, 176, 204)),
        Look(bell: rgb(186, 238, 255), deep: rgb(52, 124, 196), gonad: rgb(170, 132, 255), canal: rgb(120, 200, 255),
             arm: rgb(214, 244, 255), thread: rgb(150, 214, 255)),
    ]

    private static let rings = 12
    private static let sectors = 8
    /// how far a wall leans from level along the bell, apex to edge, at rest: a lens, level on top and
    /// running out to a thin edge
    private static let flat: [Float] = (0...rings).map {
        let s = Float($0) / Float(rings)
        return 1.12 * s * smooth(0, 0.3, s) - 0.22 * smooth(0.7, 1, s)
    }
    /// How much further when pulled in. The middle of the bell is thick and keeps its shape: the ring
    /// muscle folds the outer part down round a shoulder and draws the edge in under it.
    private static let curl: [Float] = (0...rings).map {
        let s = Float($0) / Float(rings)
        return 1.4 * smooth(0.4, 0.78, s) + 0.57 * smooth(0.68, 0.95, s)
    }
    /// the thin edge beyond the muscle, which the water holds back: it follows the wall late and leans less
    private static let brim: [Float] = (0...rings).map { smooth(0.8, 1, Float($0) / Float(rings)) }
    /// the push of water on a wall that meets it hollow side first, and round side first
    private static let cupDrag: Float = 1.4
    private static let domeDrag: Float = 0.6
    private static let sideDrag: Float = 1.1
    /// How hard the wall takes hold of the water when it swings in, and when it springs back out. Set so
    /// that a beat takes it as far as moon jellyfish have been measured to go: about half a bell.
    private static let powerStroke: Float = 18
    private static let recoveryStroke: Float = 6
    private static let massShare: Float = 0.3
    /// how far it is still pulled in when the quick part of springing back is over
    private static let slack: Float = 0.14

    /// One line down the bell from its top to its edge: how far out, how high, how steep, how far pulled in.
    private struct Profile {
        var r = [Float](repeating: 0, count: Jellyfish.rings + 1)
        var y = [Float](repeating: 0, count: Jellyfish.rings + 1)
        var phi = [Float](repeating: 0, count: Jellyfish.rings + 1)
        var c = [Float](repeating: 0, count: Jellyfish.rings + 1)
    }

    private struct Strand {
        let az: Float
        var link: Float
        var p: [V3]
        var v: [V3]
        let phase: Float
        /// no two alike: 0...1, from which each has its own length, weight and way with the water
        var temper: Float { phase / TAU }
    }

    private struct Bone {
        var a: V3
        var b: V3
        var r: Float
    }

    let look: Look
    /// where it may be: the same room for its whole life
    private let space: Room
    var size: Float {
        didSet {
            guard size != oldValue else { return }
            // made smaller it goes no faster for its size than it did, made larger no faster than it did; and of the water
            // still turning under the bell, a volume, it keeps as much as fits
            let k = oldValue > 0 ? size / oldValue : 1
            if k.isFinite {
                if k < 1 { vel *= k }
                eddy *= k * k * k
                // and what it felt at its old size it has not felt at this one
                felt = false
                if rising {
                    rising = false
                    goal = pos
                }
            }
            rig()
        }
    }
    /// how long the tentacles are next to the usual
    var tentacleScale: Float = 1 { didSet { if tentacleScale != oldValue { rig() } } }
    /// how large the arms round the mouth are next to the usual
    var armScale: Float = 1 { didSet { if armScale != oldValue { rig() } } }
    /// how much heavier than the water it is next to the usual
    var weight: Float = 1

    var pos: V3
    var vel = V3.zero
    private(set) var axis = V3(0, 1, 0)
    private var e1 = V3(1, 0, 0)
    private var e2 = V3(0, 0, 1)
    private var spin = V3.zero
    private var rng: RNG

    /// seconds since this beat began, how long until the next, and how long a beat is for its size
    private var since: Float = 0
    private var period: Float = 2.8
    private var periodBefore: Float = 2.8
    /// how far in the bell still was when this beat began, and the one before
    private var left: Float = 0
    private var leftBefore: Float = 0
    private var tempo: Float = 2.6
    private var power: Float = 1
    /// what the beats before have left in the muscle: one soon after another pulls harder
    private var tone: Float = 0.7
    /// where on the edge this beat starts, and the next: the far side follows a moment later
    private var first = SIMD2<Float>(0, 0)
    private var next = SIMD2<Float>(0, 0)
    private var rests = false
    /// the side it turns to, which pulls in less and a moment later than the other: in the bell's own frame
    private var lean = SIMD2<Float>(0, 0)

    private var goal: V3
    /// the others of its kind while it decides where to go: where each is, and where it will be by the next beat as it goes
    private var kin: [(at: V3, soon: V3)] = []
    private var want = V3(0, 1, 0)
    private var beatsLeft = 0
    private var hush = false
    /// the sand touched since the last beat; a moon jellyfish swims up from a touch and keeps on a while (Albert 2011)
    private var felt = false
    private var rising = false

    private var wallR = [Float](repeating: 0, count: Jellyfish.sectors * (Jellyfish.rings + 1))
    private var wallY = [Float](repeating: 0, count: Jellyfish.sectors * (Jellyfish.rings + 1))
    private var hasWalls = false
    private var around = Profile()
    private var scratch = Profile()
    private var rimWas = SIMD2<Float>(0, 0)
    private var rimVel = SIMD2<Float>(0, 0)
    private var cavity: Float = 0
    /// the water going out through the mouth of the bell, and the ring of it left turning under the bell after a refill
    private var jet: Float = 0
    private var eddy: Float = 0

    private var tentacles: [Strand] = []
    private var arms: [Strand] = []
    private var bones: [Bone] = []
    private var span: Float = 1
    private var flutter: Float = 0
    private var age: Float = 0

    var mood: String { hush ? "hush" : "swim" }
    var facing: V3 { axis }
    var radius: Float { 0.5 * size }
    var beatHz: Float { 1 / period }
    var pulledIn: Float { around.c[Jellyfish.rings / 2] }

    private let id: Int

    init(_ birth: Birth) {
        id = birth.id
        space = birth.world.room
        look = Jellyfish.looks[birth.index % Jellyfish.looks.count]
        size = birth.size
        pos = space.eye
        goal = space.eye
        rng = birth.dice
        since = rng.range(0, 2)
        pos = start(birth.index)
        goal = pos
        rig()
        if birth.scattered { scatter(kin: birth.kin.map { ($0.pos, $0.pos) }) }
    }

    /// Each begins in a part of the water of its own, further back than the fish, between its lowest and its highest.
    private func start(_ index: Int) -> V3 {
        let spots: [V3] = [V3(-0.55, 0.8, -0.5), V3(0.6, 0.55, -1.5), V3(0.1, 0.9, -1.0), V3(-0.8, 0.5, -1.9), V3(0.85, 0.85, 0.2)]
        let at = spots[index % spots.count]
        let zs = depth()
        // a tank, and water seen from below, give their own depths and widths; elsewhere the picture narrows to the eye
        let boxed = space.enclosed || space.fromBelow
        let z = boxed ? lerp(zs.lowerBound, zs.upperBound, 0.5 + 0.25 * at.z) : at.z
        let wide = boxed ? space.halfWidth(z) : space.halfWidth(0) * max(space.eye.z - z, 1) / space.eye.z
        let x = at.x * wide
        return V3(x, lerp(low(x, z), high(z), at.y), z)
    }

    func set(_ knob: String, to value: Float) {
        switch knob {
        case "tentacles": tentacleScale = value
        case "arms": armScale = value
        case "weight": weight = value
        default: break
        }
    }

    /// What hangs from it comes to hang the way it is going.
    func wake(world: World) {
        for _ in 0..<120 { update(dt: 1 / 60, current: .zero, bodies: []) }
    }

    func step(dt: Float, world: World) {
        update(dt: dt, current: world.current, bodies: world.others(than: id))
    }

    private var tentacleLength: Float { 0.5 * size * tentacleScale }
    private var armLength: Float { 0.35 * size * armScale }

    /// Chains of the right length for its size. Ones it already has keep the way they hang.
    private func rig() {
        tempo = clampf(2.6 * pow(size / 0.7, 0.4), 1.5, 4.2)
        hasWalls = false
        shape(0, into: &around)
        // links of one length whatever the strand's: a longer one has more of them, and bends as finely
        func strand(_ old: Strand?, az: Float, link: Float, length: Float, from root: V3, phase: Float) -> Strand {
            let nodes = min(max(Int((length / link).rounded()), 2), 40) + 1
            let step = length / Float(nodes - 1)
            var p = [root]
            for k in 1..<nodes {
                var way = -axis
                if let o = old {
                    let at = min(Int(Float(k) / Float(nodes - 1) * Float(o.p.count - 1) + 0.5), o.p.count - 1)
                    way = norm(o.p[max(at, 1)] - o.p[max(at, 1) - 1], -axis)
                }
                p.append(p[k - 1] + way * step)
            }
            return Strand(az: az, link: step, p: p, v: [V3](repeating: vel, count: nodes), phase: phase)
        }
        let n = Jellyfish.tentacleCount
        tentacles = (0..<n).map { j in
            let az = (Float(j) + 0.5) / Float(n) * TAU
            let old = tentacles.isEmpty ? nil : tentacles[j]
            let phase = old?.phase ?? rng.range(0, TAU)
            return strand(old, az: az, link: 0.07 * size, length: tentacleLength * (0.75 + 0.5 * phase / TAU),
                          from: old?.p[0] ?? pos, phase: phase)
        }
        arms = (0..<4).map { k in
            let old = arms.isEmpty ? nil : arms[k]
            return strand(old, az: Float(k) * .pi / 2, link: 0.075 * size, length: armLength,
                          from: old?.p[0] ?? pos, phase: old?.phase ?? rng.range(0, TAU))
        }
        span = 0.6 * size + max(1.25 * tentacleLength, armLength)
    }

    /// Put anywhere in its water, at any moment of a beat, tipped a little any way.
    private func scatter(kin: [(at: V3, soon: V3)]) {
        self.kin = kin
        pickGoal()
        pos = goal
        pickGoal()
        self.kin = []
        let tip = V3(rng.range(-0.5, 0.5), 1, rng.range(-0.3, 0.3))
        axis = norm(tip)
        frame()
        since = rng.range(0, period)
        rig()
    }

    // MARK: the bell

    /// How far the ring muscle has the bell pulled in, `t` seconds into a beat that began with it at
    /// `from`: a squeeze that gathers speed, held a moment, the jelly springing most of the way back
    /// fast, and the rest of the way for as long as it is left alone.
    private func pull(_ t: Float, from: Float) -> Float {
        let squeeze = 0.27 * tempo, hold = 0.14 * tempo, spring = 0.3 * tempo
        if t < squeeze {
            let x = pow(max(t, 0) / squeeze, 1.4)
            return lerp(from, 1, x * x * (3 - 2 * x))
        }
        if t < squeeze + hold { return 1 }
        if t < squeeze + hold + spring {
            let x = pow(max(t - squeeze - hold, 0) / spring, 0.75)
            return lerp(1, Jellyfish.slack, x * x * (3 - 2 * x))
        }
        return Jellyfish.slack * exp(-(t - squeeze - hold - spring) / (0.45 * tempo))
    }

    /// The line down the bell on the side where `lean` comes to `k` and where this beat began to `w`.
    /// The edge follows the top a moment late.
    private func shape(_ k: Float, _ w: Float = 0, into f: inout Profile) {
        let M = Jellyfish.rings
        let turning = simd_length(lean)
        let late = tempo * (0.04 * (turning + k) + 0.015 * (1 - w))
        let hard = power * (1 - 0.5 * k) / (1 + 0.5 * turning)
        // the bell bends and does not stretch
        let step = 0.6 * size / Float(M)
        var r: Float = 0, y = 0.12 * size, before: Float = 0
        for i in 0...M {
            let t = since - late - tempo * (0.08 * Float(i) / Float(M) + 0.1 * Jellyfish.brim[i])
            // what is late is still at the beat before
            let c = hard * (t < 0 ? pull(t + periodBefore, from: leftBefore) : pull(t, from: left))
            // the further in, the harder the jelly is to fold
            let phi = Jellyfish.flat[i] + c * (1.25 - 0.45 * c) * Jellyfish.curl[i] - Jellyfish.brim[i] * 0.4 * c
            if i > 0 {
                let mid = (phi + before) / 2
                r += cos(mid) * step
                y -= sin(mid) * step
            }
            before = phi
            f.r[i] = r
            f.y[i] = y
            f.phi[i] = phi
            f.c[i] = c
        }
    }

    @inline(__always) private func thick(_ i: Int, _ c: Float) -> Float {
        let s = Float(i) / Float(Jellyfish.rings)
        return size * (0.07 * (1 - s * s) + 0.012) * (1 + 0.3 * c)
    }

    /// The water the bell holds, and the opening it leaves by.
    private func hollow(_ f: Profile) -> (volume: Float, mouth: Float) {
        let M = Jellyfish.rings
        var v: Float = 0
        var r0 = f.r[0] - thick(0, f.c[0]) * sin(f.phi[0]), y0 = f.y[0] - thick(0, f.c[0]) * cos(f.phi[0])
        for i in 1...M {
            let t = thick(i, f.c[i])
            let r1 = f.r[i] - t * sin(f.phi[i]), y1 = f.y[i] - t * cos(f.phi[i])
            let r = (r0 + r1) / 2
            v += .pi * r * r * (y0 - y1)
            r0 = r1
            y0 = y1
        }
        return (v, .pi * f.r[M] * f.r[M])
    }

    private func frame() {
        e1 = norm(e1 - axis * simd_dot(e1, axis), V3(1, 0, 0))
        e2 = simd_cross(axis, e1)
    }

    // MARK: where it goes

    /// As low as it keeps: what hangs from it clear of the sand or the clam, and where there is an anemone, over its
    /// arms or, further back, over where the eye sees them.
    func low(_ x: Float, _ z: Float) -> Float {
        let hang = 0.3 * size + 0.35 * max(tentacleLength, armLength)
        var floor = space.over(x, z)
        if let anemone = space.landmarks(.shelter).first {
            let eye = space.eye
            let k = max(eye.z - z, 1) / eye.z
            let behind = smooth(1.75, 1.25, abs(x) / (anemone.across.x * k)) * (z < 0 ? 1 : 0)
            let over = max(smooth(1.7, 0.7, anemone.spread(x, z)), behind)
            floor = max(floor, lerp(floor, eye.y + (1.2 - eye.y) * max(k, 1), over))
        }
        if let bottom = space.bottom(z) { floor = max(floor, bottom) }
        return min(floor + hang, high(z) - 0.2)
    }

    func high(_ z: Float) -> Float { space.ceiling(z) - (space.enclosed ? 0.45 : 0.4) * size }

    func side(_ z: Float) -> Float {
        if space.enclosed { return max(space.halfWidth(z) - 0.6 * size, 0.1) }
        if space.fromBelow { return max(space.halfWidth(z) - 0.6 * size, 0.3) }
        // the width at the scene's middle, as much narrower as the picture is here
        return max(space.halfWidth(0) * max(space.eye.z - z, 1) / space.eye.z - 0.6 * size, 0.3)
    }

    func depth() -> ClosedRange<Float> {
        let d = space.depth
        return space.enclosed ? (d.lowerBound + 0.35)...(d.upperBound - 0.3) : d
    }

    private func pickGoal() {
        hush = rng.uni() < 0.3
        rests = hush
        beatsLeft = hush ? 2 + rng.int(3) : 6 + rng.int(12)
        let zs = depth()
        // somewhere across the picture from here, and of a few such places the one with the most room to itself
        var room: Float = -1
        for _ in 0..<6 {
            let z = rng.range(zs.lowerBound, zs.upperBound)
            let w = side(z)
            let x = rng.range(-w, w)
            let lo = low(x, z)
            let at = V3(x, lerp(lo, max(high(z) - 0.2 * size, lo), rng.uni()), z)
            var clear = min(abs(at.x - pos.x), 2 * size)
            for o in kin { clear = min(clear, simd_length(at - o.at), simd_length(at - o.soon)) }
            if clear > room {
                room = clear
                goal = at
            }
        }
    }

    /// What it decides between one beat and the next: where to head, how soon to beat again and how hard.
    private func beginBeat() {
        leftBefore = left
        left = pull(period, from: left)
        periodBefore = period
        since -= period
        beatsLeft -= 1
        // carried out of its water, it thinks again
        let astray = abs(pos.x) > side(pos.z) + 0.5 * size && abs(goal.x) > abs(pos.x)
        if felt {
            felt = false
            rise()
        } else if beatsLeft <= 0 || astray || simd_length(goal - pos) < 0.6 * size {
            rising = false
            pickGoal()
        }
        // It leans the way it is going and no further: bell up, it holds its height by how hard and how
        // often it beats, and sinks when it eases off.
        let to = goal - pos
        let across = (to.x * to.x + to.z * to.z).squareRoot()
        let lo = low(pos.x, pos.z), hi = high(pos.z)
        let aim = clampf(goal.y, lo, max(hi - 0.2 * size, lo))
        var eager = rising ? 1 : clampf(0.4 + 1.3 * (aim - pos.y) / size - 2.5 * vel.y / size, 0.05, 1)
        if hush { eager *= 0.6 }
        // near as low as it goes, it does not wait
        eager = max(eager, min(1 - (pos.y - lo) / (0.6 * size), 1))
        // with height to spare it leans further over and goes across, not up
        let over = 0.8 * (1 + 2.5 * (1 - eager))
        let heading = norm(V3(to.x, 0, to.z) * (over * min(across / (2 * size), 1) / max(across, 1e-3)) + V3(0, 1, 0))
        want = heading
        // from where the bell will be pointing in a moment, as it is turning now
        let soon = norm(axis + simd_cross(spin, axis) * 1.2)
        let off = want - soon * simd_dot(want, soon)
        var l = SIMD2<Float>(simd_dot(off, e1), simd_dot(off, e2)) * 1.1
        let n = simd_length(l)
        if n > 1 { l /= n }
        lean = l

        // Eight organs round the edge each count to the next beat on their own. The first there starts
        // it, on its side of the bell, and sets the others back: no two beats are quite as far apart.
        first = next
        var soonest = Float.infinity
        for k in 0..<8 {
            let t = rng.range(0.9, lerp(2.9, 2.3, eager))
            if t < soonest {
                soonest = t
                let az = Float(k) / 8 * TAU
                next = SIMD2<Float>(cos(az), sin(az))
            }
        }
        // a rested muscle pulls weakly, and the beats that follow build on each other
        let left = tone * exp(-periodBefore / (1.5 * tempo))
        tone = left + (1 - left) * 0.55
        power = lerp(0.85, 1, eager) * min(0.72 + 0.7 * left, 1) * rng.range(0.72, 1)
        period = tempo * soonest * lerp(1.3, 0.95, eager)
        // as high as it wants to be and water under it to spare, it lets itself sink for a while
        if (rests || eager < 0.2) && pos.y - lo > 1.2 * size {
            rests = false
            period += tempo * rng.range(0.7, 1.8)
        }
        // but no longer than it takes to sink to where it should not be
        period = max(min(period, 0.85 * tempo + max(pos.y - lo, 0) / (0.2 * size * weight.squareRoot())), 0.85 * tempo)
    }

    /// Straight up from where it was touched, a few body lengths, beating hard all the way.
    private func rise() {
        rising = true
        hush = false
        rests = false
        beatsLeft = 3 + rng.int(3)
        let lo = low(pos.x, pos.z), top = max(high(pos.z) - 0.2 * size, lo)
        goal = V3(pos.x, clampf(max(pos.y, lo) + size * rng.range(1.5, 3), lo, top), pos.z)
    }

    /// `bodies`: everyone else.
    private func update(dt: Float, current: V3, bodies: [Body]) {
        since += dt
        if since >= period {
            kin = bodies.filter { $0.species == Jellyfish.species.key }.map { ($0.pos, $0.pos + $0.vel * period) }
            beginBeat()
            kin = []
        }

        // the water those of other kinds drag along
        var water = current
        for o in bodies where o.species != Jellyfish.species.key {
            water += o.vel * (0.5 * exp(-simd_length_squared(pos - o.pos) / 0.2))
        }

        // The bell as a whole is held back by the water it goes through: little, dome first; more, hollow
        // side first or sideways.
        let M = Jellyfish.rings, S = Jellyfish.sectors
        let rel = vel - water
        let ahead = simd_dot(rel, axis)
        let aside = rel - axis * ahead
        let girth = around.r.max() ?? 0.5 * size
        var force = axis * (-0.5 * (ahead < 0 ? Jellyfish.cupDrag : Jellyfish.domeDrag) * .pi * girth * girth * abs(ahead) * ahead)
        let sideRate = 0.5 * Jellyfish.sideDrag * 0.6 * size * girth * simd_length(aside)
        force -= aside * sideRate
        var torque = V3.zero
        // what the strokes alone would do in water going along with the bell
        var still: Float = 0
        var stillTorque = V3.zero
        // a heavier one has the muscle to carry itself
        let gripIn = Jellyfish.powerStroke * pow(weight, 1.15)

        // Its own stroke: every patch of the wall pushes on the water squarely, as hard as the square of
        // how much faster it swings than the water it is in already. The edge swinging in drives the bell,
        // and one side swinging before the other turns it.
        for j in 0..<S {
            let az = (Float(j) + 0.5) / Float(S) * TAU, ca = cos(az), sa = sin(az)
            let out = e1 * ca + e2 * sa
            let turnOut = simd_cross(out, axis)
            shape(lean.x * ca + lean.y * sa, first.x * ca + first.y * sa, into: &scratch)
            let o = j * (M + 1)
            for i in 1...M where hasWalls {
                let r = (scratch.r[i] + scratch.r[i - 1]) / 2
                let phi = (scratch.phi[i] + scratch.phi[i - 1]) / 2
                let ur = (scratch.r[i] - wallR[o + i]) / dt, uy = (scratch.y[i] - wallY[o + i]) / dt
                let stroke = ur * sin(phi) + uy * cos(phi)
                let slip = stroke + ahead * cos(phi)
                let dr = scratch.r[i] - scratch.r[i - 1], dy = scratch.y[i] - scratch.y[i - 1]
                let patch = TAU / Float(S) * r * (dr * dr + dy * dy).squareRoot()
                let grip = stroke < 0 ? gripIn : Jellyfish.recoveryStroke
                let push = cos(phi) * -0.5 * grip * abs(stroke) * stroke * patch
                still += push
                stillTorque += turnOut * (r * push)
                guard slip * stroke > 0 else { continue }
                // across the bell the water inside presses on both walls alike: what is left is along the axis
                let f = axis * (cos(phi) * -0.5 * grip * abs(slip) * slip * patch)
                force += f
                torque += simd_cross(out * r, f)
            }
            for i in 0...M {
                wallR[o + i] = scratch.r[i]
                wallY[o + i] = scratch.y[i]
            }
        }

        shape(0, into: &around)
        let (volume, mouth) = hollow(around)
        let rimNow = SIMD2<Float>(around.r[M], around.y[M])
        var flux: Float = 0
        if hasWalls {
            flux = (volume - cavity) / dt
            rimVel = (rimNow - rimWas) / dt
        }
        cavity = volume
        rimWas = rimNow
        hasWalls = true
        jet = -flux / max(mouth, 1e-5)
        // the ring of water a refill leaves turning under the bell goes on pushing it for a while
        if flux > 0 { eddy += flux * dt }
        eddy *= exp(-dt / (0.22 * tempo))

        let mass = Jellyfish.massShare * size * size * size
        // What the water gives back for the bell's own way through it can at most stop that within a step. A step
        // that turned it round would, for the smallest bells, send them back faster each time.
        let back = simd_dot(force, axis) - still
        let along = abs(back) * dt > max(abs(ahead), 1e-3 * size) * mass
        if along || sideRate * dt > mass {
            let keep = along ? max(-ahead * mass / (back * dt), 0) : 1
            force = axis * (still + back * keep) - aside * min(sideRate, mass / dt)
            torque = stillTorque + (torque - stillTorque) * keep
        }
        var acc = force / mass
        acc += axis * (5 * eddy / mass * size / (tempo * tempo))
        acc -= rel * 0.1
        // a very little heavier than the water
        acc.y -= 0.04 * size * weight
        vel += acc * dt
        pos += vel * dt

        // what hangs under the bell weighs it upright
        var turn = torque / (0.05 * mass * size * size)
        turn += simd_cross(axis, V3(0, 1, 0)) * (0.1 * weight)
        // and the water stops a turn at most
        let resist = 0.15 + 2 * simd_length(spin)
        turn -= spin * min(resist, 1 / dt)
        spin += turn * dt
        axis = norm(axis + simd_cross(spin, axis) * dt)
        frame()

        let floor = space.sand(pos.x, pos.z) + 0.3 * size
        if pos.y < floor {
            felt = true
            pos.y = floor
            vel.y = max(vel.y, 0)
        }
        if space.enclosed {
            // the glass does not give, and neither does the surface
            let room = space.halfWidth(pos.z) - 0.5 * size
            if abs(pos.x) > room {
                pos.x = clampf(pos.x, -room, room)
                vel.x = 0
            }
            let front = space.depth.upperBound - 0.5 * size, back = space.depth.lowerBound + 0.5 * size
            if pos.z > front || pos.z < back {
                pos.z = clampf(pos.z, back, front)
                vel.z = 0
            }
            let top = space.ceiling(pos.z)
            if pos.y > top - 0.3 * size {
                pos.y = top - 0.3 * size
                vel.y = min(vel.y, 0)
            }
        }

        trail(dt, current, bodies)
        // a touch sets the beat off early
        if felt { period = max(min(period, since + 0.05 * tempo), 0.85 * tempo) }
    }

    // MARK: what hangs from it

    /// The water at a place near the bell: what it drags along, what it squirts out or draws in, and what
    /// its edge sweeps with it.
    private func flow(_ p: V3, _ still: V3) -> V3 {
        var w = still
        let d = p - pos
        let h = simd_dot(d, axis)
        guard h < 0.14 * size else { return w }
        let M = Jellyfish.rings
        let off = d - axis * h
        let rho = simd_length(off)
        let mouthR = around.r[M], mouthY = around.y[M]
        let g = exp(-rho * rho / (1.3 * mouthR * mouthR + 1e-6)) * exp(-max(mouthY - h, 0) / (1.2 * size))
        w += (vel - still) * (0.6 * g) - axis * (0.9 * jet * g)
        let dr = rho - mouthR, dy = h - mouthY
        let near = exp(-(dr * dr + dy * dy) / (0.07 * size * size))
        let out = rho > 1e-5 ? off / rho : e1
        w += (out * rimVel.x + axis * rimVel.y) * (0.8 * near)
        return w
    }

    /// A point that is in the jelly of the bell goes out under it.
    private func clearOfBell(_ p: V3, margin: Float) -> V3 {
        let d = p - pos
        let h = simd_dot(d, axis)
        let off = d - axis * h
        let rho = simd_length(off)
        let M = Jellyfish.rings
        var i = 1
        while i < M && around.r[i] < rho && around.r[i + 1] > around.r[i] { i += 1 }
        guard around.r[i] >= rho else { return p }
        let t = clamp01((rho - around.r[i - 1]) / max(around.r[i] - around.r[i - 1], 1e-5))
        let top = lerp(around.y[i - 1], around.y[i], t)
        let below = top - lerp(thick(i - 1, around.c[i - 1]), thick(i, around.c[i]), t)
        guard h > below - margin, h < top + margin else { return p }
        return pos + off + axis * (below - margin)
    }

    private func trail(_ dt: Float, _ still: V3, _ bodies: [Body]) {
        let M = Jellyfish.rings
        // only those near enough to be in the way of what hangs from it
        let near = bodies.filter { simd_length($0.pos - pos) < 2 * span + $0.reach + $0.radius }
        let dragging = bodies.filter { $0.species != Jellyfish.species.key }.map { (at: $0.pos, vel: $0.vel) }
        age += dt
        if age > 4000 { age -= 4000 }
        flutter += dt * (0.12 + 0.5 * simd_length(vel) / size)
        if flutter > 1000 * TAU { flutter -= 1000 * TAU }

        // A strand is points a link apart. Each is carried by the water where it is and sinks a little;
        // for a short way from its root it still points the way it grows; then the links are pulled back
        // to their length, a few times over, and what each point did in the end is how fast it goes on.
        func step(_ s: inout Strand, root: V3, lead: V3, rad: Float, firm: Float, sink: Float, drag: (Float, Float)) {
            let n = s.p.count
            let from = s.p
            s.p[0] = root
            for k in 1..<n {
                let u = Float(k) / Float(n - 1)
                var w = flow(from[k], still)
                for o in dragging { w += o.vel * (0.6 * exp(-simd_length_squared(from[k] - o.at) / 0.15)) }
                // the water is never quite still, and each strand is in a little of it that is its own
                let q = from[k] * (5 / size)
                let ph = s.phase
                w += V3(sin(q.y + 0.7 * age + ph) + 0.5 * sin(2.3 * q.y - 1.1 * age + 2 * ph), 0.4 * sin(q.x - 0.5 * age + 3 * ph),
                        cos(0.8 * q.y - 0.6 * age + 5 * ph)) * (0.05 * size * (0.3 + u))
                // the thinner it is, the less it does but go where the water goes
                var v = s.v[k]
                v += (w - V3(0, sink * (0.7 + 0.6 * s.temper), 0) - v) * min(1, lerp(drag.0, drag.1, u) * (1.2 - 0.4 * s.temper) * dt)
                // and it does not shake: a point goes with the ones beside it
                let beside = k + 1 < n ? (s.v[k - 1] + s.v[k + 1]) / 2 : s.v[k - 1]
                v += (beside - v) * min(1, 5 * dt)
                var p = from[k] + v * dt
                let along = Float(k) * s.link
                let stiff = firm * exp(-along / (0.1 * size))
                if stiff > 0.02 {
                    let straight = k == 1 ? lead : norm(s.p[k - 1] - s.p[k - 2], lead)
                    p += (s.p[k - 1] + straight * s.link - p) * min(1, stiff * dt)
                }
                s.p[k] = p
            }
            for _ in 0..<4 {
                for k in 1..<n {
                    let d = s.p[k] - s.p[k - 1]
                    let len = simd_length(d)
                    guard len > 1e-6 else { continue }
                    let fix = d * ((len - s.link) / len)
                    // the root is held; further out, the thicker end of a link gives less
                    let give: Float = k == 1 ? 0 : 0.4
                    s.p[k - 1] += fix * give
                    s.p[k] -= fix * (1 - give)
                }
            }
            for k in 1..<n {
                var p = clearOfBell(s.p[k], margin: rad)
                for o in near { if let q = o.clear(p, margin: rad) { p = q } }
                let ground = space.sand(p.x, p.z) + rad
                if p.y < ground {
                    p.y = ground
                    felt = true
                }
                s.p[k] = p
                var v = (p - from[k]) / dt
                let fast = simd_length(v), most = 2.5 * size
                if fast > most { v *= most / fast }
                s.v[k] = v
            }
            s.v[0] = (root - from[0]) / dt
        }

        for j in tentacles.indices {
            let az = tentacles[j].az, ca = cos(az), sa = sin(az)
            let out = e1 * ca + e2 * sa
            shape(lean.x * ca + lean.y * sa, first.x * ca + first.y * sa, into: &scratch)
            let root = pos + out * scratch.r[M] + axis * scratch.y[M]
            let lead = out * cos(scratch.phi[M]) - axis * sin(scratch.phi[M])
            step(&tentacles[j], root: root, lead: norm(lead * 0.35 - axis), rad: 0.02 * size, firm: 5, sink: 0.26 * size, drag: (4, 9))
        }
        let mouth = pos + axis * (around.y[0] - thick(0, around.c[0]) - 0.07 * size)
        for k in arms.indices {
            let out = e1 * cos(arms[k].az) + e2 * sin(arms[k].az)
            step(&arms[k], root: mouth + out * (0.1 * size), lead: norm(out * 0.7 - axis), rad: 0.035 * size,
                 firm: 4, sink: 0.16 * size, drag: (2.2, 4.5))
        }

        bones.removeAll(keepingCapacity: true)
        for t in tentacles {
            let stride = max((t.p.count - 1) / 4, 1)
            var k = 0
            while k < t.p.count - 1 {
                let to = min(k + stride, t.p.count - 1)
                bones.append(Bone(a: t.p[k], b: t.p[to], r: 0.02 * size))
                k = to
            }
        }
        for a in arms {
            for k in 1..<a.p.count { bones.append(Bone(a: a.p[k - 1], b: a.p[k], r: 0.05 * size)) }
        }
    }

    private func pushOutOfBell(_ p: V3, margin: Float) -> V3? {
        let M = Jellyfish.rings
        let top = 0.12 * size, bottom = around.y[M]
        let centre = pos + axis * ((top + bottom) / 2)
        let d = p - centre
        let a = 0.5 * size + margin, b = (top - bottom) / 2 + margin
        if simd_length_squared(d) > a * a { return nil }
        let h = simd_dot(d, axis)
        let off = d - axis * h
        let q = simd_length_squared(off) / (a * a) + h * h / (b * b)
        if q >= 1 || q < 1e-6 { return nil }
        return centre + d / q.squareRoot()
    }

    func pushOut(_ p: V3, margin: Float) -> V3? {
        let far = span + margin
        if simd_length_squared(p - pos) > far * far { return nil }
        if let q = pushOutOfBell(p, margin: margin) { return q }
        for bone in bones {
            let ab = bone.b - bone.a
            let t = clamp01(simd_dot(p - bone.a, ab) / max(simd_length_squared(ab), 1e-8))
            let nearest = bone.a + ab * t
            let off = p - nearest, len = simd_length(off), reach = bone.r + margin
            if len < reach && len > 1e-5 { return nearest + off * (reach / len) }
        }
        return nil
    }

    // MARK: drawing

    func draw(_ pen: Pen, world: World) { draw(pen, time: world.time) }

    private func draw(_ pen: Pen, time: Float) {
        let cam = pen.cam
        let M = Jellyfish.rings, NT = 32
        let blank = Vtx(s: .zero, lum: 0, p: .zero)
        var outer = [Vtx](repeating: blank, count: (M + 1) * NT)
        var inner = outer
        var f = Profile()
        for j in 0..<NT {
            let az = Float(j) / Float(NT) * TAU, ca = cos(az), sa = sin(az)
            let out = e1 * ca + e2 * sa
            shape(lean.x * ca + lean.y * sa, first.x * ca + first.y * sa, into: &f)
            // eight shallow notches in the edge, a lobe between each two
            let lobe = 0.035 * size * (pow(abs(sin(4 * az)), 0.7) - 0.35)
            f.r[M] += cos(f.phi[M]) * lobe
            f.y[M] -= sin(f.phi[M]) * lobe
            for i in 0...M {
                let s = Float(i) / Float(M)
                let n = out * sin(f.phi[i]) + axis * cos(f.phi[i])
                let p = pos + out * f.r[i] + axis * f.y[i]
                let sp = cam.project(p)
                let dim = 0.5 + 0.5 * cam.fog(sp.z)
                // clear jelly: brightest where the eye looks along it, at its edges. Seen straight on, the dot
                // can round to a hair over 1, and pow of anything below 0 is NaN, which brings the saver down
                let along = max(0, 1 - abs(simd_dot(n, norm(cam.pos - p))))
                let ripple = 0.86 + 0.28 * vnoise(p.x * 3.1 + time * 0.9, p.y * 2.2 + p.z * 3.1 - time * 0.6)
                let l = (0.36 + 0.55 * pow(along, 1.4) + 0.3 * max(0, simd_dot(n, lightDir))) * ripple
                outer[i * NT + j] = Vtx(s: sp, lum: min(l, 1) * dim, p: V3(s, ca, sa))
                let q = p - n * thick(i, f.c[i])
                let li = (0.3 + 0.45 * pow(along, 1.4)) * ripple
                inner[i * NT + j] = Vtx(s: cam.project(q), lum: min(li, 1) * dim, p: V3(2 + s, ca, sa))
            }
        }
        for i in 0..<M {
            for j in 0..<NT {
                let jb = (j + 1) % NT
                pen.surface(outer[i * NT + j], outer[(i + 1) * NT + j], outer[i * NT + jb])
                pen.surface(outer[i * NT + jb], outer[(i + 1) * NT + j], outer[(i + 1) * NT + jb])
                pen.surface(inner[i * NT + j], inner[(i + 1) * NT + j], inner[i * NT + jb], part: 1)
                pen.surface(inner[i * NT + jb], inner[(i + 1) * NT + j], inner[(i + 1) * NT + jb], part: 1)
            }
        }
        // the lip joins the two faces
        for j in 0..<NT {
            let jb = (j + 1) % NT
            var a = inner[M * NT + j], b = inner[M * NT + jb]
            a.p.x = 1
            b.p.x = 1
            pen.surface(outer[M * NT + j], a, outer[M * NT + jb])
            pen.surface(outer[M * NT + jb], a, b)
        }

        // the short stalk the mouth is on, and the four arms round it
        let roof = pos + axis * (around.y[0] - thick(0, around.c[0]))
        tube(pen, [roof, roof - axis * (0.04 * size), roof - axis * (0.085 * size)],
             [0.07 * size, 0.055 * size, 0.05 * size], [2.0, 2.02, 2.05], part: 2, sides: 6, time: time)
        for (k, a) in arms.enumerated() { ribbon(pen, a, part: 3 + k, time: time) }

        for (j, t) in tentacles.enumerated() {
            let n = t.p.count
            var rad = [Float](), tone = [Float]()
            for k in 0..<n {
                let u = Float(k) / Float(n - 1)
                rad.append(size * lerp(0.022, 0.007, u))
                tone.append(u)
            }
            tube(pen, t.p, rad, tone, part: 8 + j, sides: 5, time: time)
        }
    }

    /// An arm round the mouth: a ribbon folded along its middle, its two edges frilled.
    private func ribbon(_ pen: Pen, _ a: Strand, part: Int, time: Float) {
        let cam = pen.cam
        let n = a.p.count
        let outward = e1 * cos(a.az) + e2 * sin(a.az)
        var edge = [Vtx](repeating: Vtx(s: .zero, lum: 0, p: .zero), count: n * 3)
        var sc = [V3](repeating: .zero, count: n)
        var mid = [Float](repeating: 0, count: n)
        for k in 0..<n { sc[k] = cam.project(a.p[k]) }
        for k in 0..<n {
            let u = Float(k) / Float(n - 1)
            let ka = max(k - 1, 0), kb = min(k + 1, n - 1)
            let T = norm(a.p[kb] - a.p[ka])
            let across = norm(simd_cross(T, outward), e1)
            let keel = simd_cross(across, T)
            let w = size * pow(0.7 * armScale, 0.6) * (0.05 * (1 - 0.5 * u) + 0.01) * (k == 0 ? 0.6 : 1)
            let ax = sc[kb].x - sc[ka].x, ay = sc[kb].y - sc[ka].y
            let al = max((ax * ax + ay * ay).squareRoot(), 1e-4)
            let dim = 0.5 + 0.5 * cam.fog(sc[k].z)
            let facing = abs(simd_dot(keel, norm(cam.pos - a.p[k])))
            let l = (0.5 + 0.4 * facing) * (1 - 0.3 * u) * dim
            mid[k] = l
            for (j, side) in [Float(-1), 0, 1].enumerated() {
                let wave = sin(22 * Float(k) * a.link / size + a.phase + side * 1.4 - flutter)
                let frill = 0.55 * w * smooth(0, 0.3, u) * wave
                let p = a.p[k] + across * (w * side) + keel * (side == 0 ? 0.4 * w : frill)
                edge[k * 3 + j] = Vtx(s: cam.project(p), lum: min(l * (side == 0 ? 1 : 0.78 + 0.2 * wave), 1),
                                      p: V3(2 + u, ax / al, ay / al))
            }
        }
        for k in 0..<(n - 1) {
            for j in 0..<2 {
                let v0 = edge[k * 3 + j], v1 = edge[k * 3 + j + 1], v2 = edge[k * 3 + 3 + j], v3 = edge[k * 3 + 4 + j]
                pen.surface(v0, v2, v1, part: part)
                pen.surface(v1, v2, v3, part: part)
            }
            var p0 = sc[k], p1 = sc[k + 1]
            p0.z += 0.004
            p1.z += 0.004
            pen.thread(p0, p1, lumA: mid[k] * 0.8, lumB: mid[k + 1] * 0.8, par: (edge[k * 3].p + edge[k * 3 + 3].p) / 2,
                       part: part)
        }
    }

    /// A round, soft limb through `pts`; `tone` says where along what it is.
    private func tube(_ pen: Pen, _ pts: [V3], _ rad: [Float], _ tone: [Float], part: Int, sides K: Int, time: Float) {
        let cam = pen.cam
        let n = pts.count
        var ring = [(s: V3, lum: Float)](repeating: (.zero, 0), count: n * K)
        var sc = [V3](repeating: .zero, count: n)
        var mid = [Float](repeating: 0, count: n)
        for k in 0..<n { sc[k] = cam.project(pts[k]) }
        for k in 0..<n {
            let T = norm(pts[min(k + 1, n - 1)] - pts[max(k - 1, 0)])
            let view = norm(cam.pos - pts[k])
            let e1 = norm(simd_cross(T, view), V3(1, 0, 0))
            let e2 = simd_cross(e1, T)
            let dim = 0.5 + 0.5 * cam.fog(sc[k].z)
            let ripple = 0.84 + 0.32 * vnoise(pts[k].x * 3.1 + time * 0.9, pts[k].y * 2.2 + pts[k].z * 3.1 - time * 0.6)
            mid[k] = 0.85 * ripple * dim
            for j in 0..<K {
                let ang = Float(j) / Float(K) * TAU
                let nrm = e1 * cos(ang) + e2 * sin(ang)
                let l = 0.45 + 0.3 * max(0, simd_dot(nrm, lightDir)) + 0.25 * max(0, simd_dot(nrm, view))
                ring[k * K + j] = (cam.project(pts[k] + nrm * rad[k]), min(l * ripple, 1) * dim)
            }
        }
        for k in 0..<(n - 1) {
            let ax = sc[k + 1].x - sc[k].x, ay = sc[k + 1].y - sc[k].y
            let al = max((ax * ax + ay * ay).squareRoot(), 1e-4)
            let pa = V3(tone[k], ax / al, ay / al), pb = V3(tone[k + 1], ax / al, ay / al)
            for j in 0..<K {
                let jb = (j + 1) % K
                let v0 = Vtx(s: ring[k * K + j].s, lum: ring[k * K + j].lum, p: pa)
                let v1 = Vtx(s: ring[(k + 1) * K + j].s, lum: ring[(k + 1) * K + j].lum, p: pb)
                let v2 = Vtx(s: ring[k * K + jb].s, lum: ring[k * K + jb].lum, p: pa)
                let v3 = Vtx(s: ring[(k + 1) * K + jb].s, lum: ring[(k + 1) * K + jb].lum, p: pb)
                pen.surface(v0, v1, v2, part: part)
                pen.surface(v2, v1, v3, part: part)
            }
            var p0 = sc[k], p1 = sc[k + 1]
            p0.z += 0.006
            p1.z += 0.006
            pen.thread(p0, p1, lumA: mid[k], lumB: mid[k + 1], par: (pa + pb) / 2, part: part)
        }
    }

    // MARK: characters

    /// The bell is its first two parts, what hangs from it the others.
    func cell(_ patch: Patch) -> (glyph: UInt8, color: V3) {
        patch.part < 2 ? bellCell(patch) : strandCell(patch)
    }

    /// The character and colour of a cell of the bell: its rim, the four rings of the gonads showing
    /// through, on top the canals that run out to the edge, and the jelly between them.
    private func bellCell(_ patch: Patch) -> (UInt8, V3) {
        let p = patch.par, l = patch.lum
        let under = p.x > 1.5
        let s = clamp01(under ? p.x - 2 : p.x)

        let e = patch.rim()
        if e.edge { return (rimGlyph(e.gx, e.gy, round: true), look.bell * min(0.72 + 0.4 * l, 1)) }

        let lf = patch.near(-1, 0), rt = patch.near(1, 0), up = patch.near(0, -1), dn = patch.near(0, 1)
        // how the angle round the bell and the way down it change from cell to cell
        let n2 = max(p.y * p.y + p.z * p.z, 1e-4)
        let azc = (lf.y * rt.z - lf.z * rt.y) / n2 / 2, azr = (up.y * dn.z - up.z * dn.y) / n2 / 2
        let sc = (rt.x - lf.x) / 2, sr = (dn.x - up.x) / 2
        let az = atan2(p.z, p.y)

        // four horseshoes round the stomach, open towards it
        let q = (0.5 + (az / (.pi / 2)).rounded(.down)) * .pi / 2
        let gx = s * cos(az) - 0.31 * cos(q), gz = s * sin(az) - 0.31 * sin(q)
        let gd = (gx * gx + gz * gz).squareRoot()
        let inward = -(gx * cos(q) + gz * sin(q)) / max(gd, 1e-4)
        if abs(gd - 0.115) < 0.055 && inward < 0.72 {
            let k = abs(gd - 0.115) < 0.025 ? 3 : 1
            return (Jellyfish.dense[k], look.gonad * min(0.7 + 0.6 * l, 1))
        }

        let fine = (azc * azc + azr * azr).squareRoot()
        if !under && s > 0.9 {
            // the band the tentacles hang from
            return (strokeGlyph(-sr, sc), look.bell * (0.55 + 0.5 * l))
        }
        if !under && s > 0.55 && fine > 1e-5 {
            // sixteen canals run out to the edge; fewer are drawn where they would run together
            var gap = Float.pi / 8
            while gap / fine < 3.5 && gap < 1 { gap *= 2 }
            if gap < 1 {
                let off = abs(az / gap - (az / gap).rounded()) * gap
                if off < 0.55 * fine { return (strokeGlyph(-azr, azc), look.canal * (0.5 + 0.6 * l)) }
            }
        }
        // the jelly between them, heavier where the eye looks along more of it
        let k = min(Int(pow(l, 0.9) * Float(Jellyfish.fill.count)), Jellyfish.fill.count - 1)
        let tint = lerp(lerp(look.deep, look.bell, smooth(0.25, 0.75, l)), look.gonad, gd < 0.06 ? 0.4 : 0)
        return (Jellyfish.fill[k], tint * ((under ? 0.42 : 0.5) + 0.55 * l))
    }

    /// The character and colour of a cell of a tentacle, or of an arm round the mouth.
    private func strandCell(_ patch: Patch) -> (UInt8, V3) {
        let p = patch.par, l = patch.lum
        if p.x < 1.5 {
            // a tentacle is strokes that run along it, fading towards its tip
            return (strokeGlyph(p.y, p.z), lerp(look.thread, look.deep, 0.5 * clamp01(p.x)) * (0.6 + 0.5 * l))
        }
        let u = clamp01(p.x - 2)
        let tint = lerp(look.arm, look.gonad, 0.35 * u)
        let e = patch.rim()
        if e.edge {
            let g: UInt8
            if abs(e.gx) > abs(e.gy) {
                let curly = hash01(patch.col / 2, patch.row) < 0.6
                g = e.gx > 0 ? (curly ? ch("{") : ch("(")) : (curly ? ch("}") : ch(")"))
            } else if abs(e.gx) + abs(e.gy) < 0.5 {
                g = strokeGlyph(p.y, p.z)
            } else {
                g = ch("~")
            }
            return (g, tint * min(0.7 + 0.45 * l, 1))
        }
        let k = min(Int(pow(l, 0.9) * Float(Jellyfish.fill.count)), Jellyfish.fill.count - 1)
        return (Jellyfish.fill[k], tint * (0.5 + 0.6 * l))
    }
}
