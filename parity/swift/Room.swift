import Foundation
#if canImport(simd)
import simd
#endif

/// Where an animal may be, asked for a body of a given radius, whatever the place is.
struct Room {
    /// whether there is a floor in the picture to stand on: not in the kelp forest, nor in the close-up up in the water
    let hasFloor: Bool
    /// whether the water has glass round it and a surface, where the edge of the picture is not a wall
    var enclosed: Bool { glass != nil }
    /// the depths (z) animals swim at; the eye looks towards lower z
    let depth: ClosedRange<Float>
    /// the depths a walker has on the floor
    let floorDepth: ClosedRange<Float>
    /// where the eye is, at rest
    let eye: V3
    /// what there is to go to, hide in or keep out of
    let landmarks: [Landmark]
    private let seabed: Seabed
    private let solids: Solids
    private let top: Float
    private let halfW: Float
    /// in a tank: how far to either side the glass is, and how far back and forward
    private let glass: (side: Float, depth: ClosedRange<Float>)?
    var tank: (side: Float, depth: ClosedRange<Float>)? { glass }
    private let deep: Float?
    /// seen from below: the lowest height animals have there, and the water's surface
    private let below: (low: Float, surface: Float)?
    /// whether the eye lies on the bottom and looks up from under the animals: the room is then a box of water over
    /// it, as wide at every depth, and what is higher is further from the eye
    var fromBelow: Bool { below != nil }
    private let walkHalfW: Float
    private let walkEyeZ: Float

    /// `halfWidth`: across the picture at the depth of the scene's middle; `glass`: in a tank, where its glass is;
    /// `deep`: open water with no floor in sight, how far below the eye the picture ends there; `walkHalfWidth` and
    /// `walkEye`: the floor a walker has, as wide as the picture at the depth of the eye there; `below`: seen from the
    /// floor looking up, the lowest height animals have and the water's surface, `top` being the highest they have and
    /// `halfWidth` and `depth` the box they have between the two.
    init(hasFloor: Bool, depth: ClosedRange<Float>, floorDepth: ClosedRange<Float>, eye: V3, seabed: Seabed, top: Float,
         halfWidth: Float, glass: (side: Float, depth: ClosedRange<Float>)? = nil, deep: Float? = nil,
         below: (low: Float, surface: Float)? = nil, walkHalfWidth: Float, walkEye: V3, landmarks: [Landmark] = [],
         solids: Solids = Solids()) {
        self.hasFloor = hasFloor
        self.depth = depth
        self.floorDepth = floorDepth
        self.eye = eye
        self.seabed = seabed
        self.top = top
        halfW = halfWidth
        self.glass = glass
        self.deep = deep
        self.below = below
        walkHalfW = walkHalfWidth
        walkEyeZ = walkEye.z
        self.landmarks = landmarks
        self.solids = solids
    }

    /// how much of the width at the scene's middle the picture has at this depth
    private func near(_ z: Float) -> Float { below != nil ? 1 : max(eye.z - z, 1) / eye.z }

    /// The height of the sand here; where the floor is out of sight, the lowest height still in the picture.
    func floor(_ x: Float, _ z: Float) -> Float {
        let sand = seabed.height(x, z)
        if let b = below { return max(sand, b.low) }
        guard let d = deep else { return sand }
        return max(sand, eye.y - d * near(z))
    }

    /// The height of the sand here, whether the picture shows it or not.
    func sand(_ x: Float, _ z: Float) -> Float { seabed.height(x, z) }

    /// Where the floor is out of sight, the lowest height in the picture at this depth; nil where the floor is in sight.
    func bottom(_ z: Float) -> Float? { below?.low ?? deep.map { eye.y - $0 * max(eye.z - z, 1) / eye.z } }

    /// The highest solid surface here: the sand, or the top of something that stands on it.
    func over(_ x: Float, _ z: Float) -> Float { max(sand(x, z), solids.top(x, z) ?? -.greatestFiniteMagnitude) }

    /// The highest a point may be at this depth: the top of the picture, or the water's surface in a tank.
    func ceiling(_ z: Float) -> Float {
        if glass != nil || below != nil { return top }
        return eye.y + (top - eye.y) * near(z)
    }

    /// How far to either side the picture, or the glass, goes at this depth.
    func halfWidth(_ z: Float) -> Float { glass?.side ?? halfW * near(z) }

    /// How far to either side the floor goes at this depth, as much of it as the picture shows.
    func walkWidth(_ z: Float) -> Float { walkHalfW * max(walkEyeZ - z, 1e-3) / walkEyeZ }

    /// The landmarks of a kind.
    func landmarks(_ kind: Landmark.Kind) -> [Landmark] { landmarks.filter { $0.kind == kind } }

    /// The nearest point to `p` where a ball of this radius is wholly in the room.
    func fit(_ p: V3, radius: Float) -> V3 {
        let radius = Room.measure(radius)
        let zLo = depth.lowerBound + radius, zHi = depth.upperBound - radius
        let z = zLo <= zHi ? clampf(p.z, zLo, zHi) : (depth.lowerBound + depth.upperBound) / 2
        let w = max(halfWidth(z) - radius, 0)
        let x = clampf(p.x, -w, w)
        let low = floor(x, z) + radius
        let high = ceiling(z) - radius
        return V3(x, p.y.isNaN ? low : max(min(p.y, high), low), z)
    }

    /// How far inside each edge of the room, as `fit` has it, something is: up to its radius, below 0 past that edge.
    struct Leash {
        var floor: Float, ceiling: Float, side: Float, back: Float, front: Float
        /// how far its lowest end is under its middle: the floor's edge holds that end
        var drop: Float = 0
    }

    /// How far inside each edge a ball of this radius at `p` is, its lowest end `drop` under it.
    func leash(_ p: V3, radius: Float, drop: Float = 0) -> Leash {
        let radius = Room.measure(radius), drop = Room.measure(drop)
        return Leash(floor: min(p.y - drop - floor(p.x, p.z), radius), ceiling: min(ceiling(p.z) - p.y, radius),
                     side: min(halfWidth(p.z) - abs(p.x), radius), back: min(p.z - depth.lowerBound, radius),
                     front: min(depth.upperBound - p.z, radius), drop: drop)
    }

    /// The nearest point to `p` that is no nearer to any edge, or further past it, than the leash lets it be.
    func keep(_ p: V3, _ l: Leash) -> V3 {
        guard p.x.isFinite, p.y.isFinite, p.z.isFinite else { return p }
        let zLo = depth.lowerBound + l.back, zHi = depth.upperBound - l.front
        let z = zLo <= zHi ? clampf(p.z, zLo, zHi) : p.z
        let w = max(halfWidth(z) - l.side, 0)
        let x = clampf(p.x, -w, w)
        let low = floor(x, z) + l.floor + l.drop, high = ceiling(z) - l.ceiling
        return V3(x, low <= high ? clampf(p.y, low, high) : max(p.y, low), z)
    }

    /// The nearest point to `p` where a ball of this radius is within what nothing may pass: not in the sand or in
    /// anything solid, and in a tank not through the glass or out of the water. In open water it may go out of the
    /// picture, only not far: `Room.leeway` past its sides and its top, and no nearer the eye than a unit; seen from
    /// below that is past any of its four sides, and never under the lowest height or out of the water. Unlike `fit` it leaves an
    /// animal its own way of keeping in view. `solids` false leaves out what stands on the floor.
    func contain(_ p: V3, radius: Float, solids: Bool = true) -> V3 {
        let radius = Room.measure(radius)
        guard p.x.isFinite, p.y.isFinite, p.z.isFinite else { return fit(p, radius: radius) }
        var q = p
        if let g = glass {
            let zLo = g.depth.lowerBound + radius, zHi = g.depth.upperBound - radius
            q.z = zLo <= zHi ? clampf(q.z, zLo, zHi) : (g.depth.lowerBound + g.depth.upperBound) / 2
            let w = max(g.side - radius, 0)
            q.x = clampf(q.x, -w, w)
            q.y = min(q.y, top - radius)
        } else if let b = below {
            let zLo = depth.lowerBound - Room.leeway + radius, zHi = depth.upperBound + Room.leeway - radius
            q.z = clampf(q.z, zLo, max(zHi, zLo))
            let w = halfW + Room.leeway - radius
            q.x = clampf(q.x, -w, w)
            q.y = max(min(q.y, b.surface - radius), min(b.low + radius, b.surface - radius))
        } else {
            q.z = min(q.z, eye.z - 1 - radius)
            let w = halfWidth(q.z) + Room.leeway - radius
            q.x = clampf(q.x, -w, w)
            q.y = min(q.y, ceiling(q.z) + Room.leeway - radius)
        }
        q.y = max(q.y, seabed.height(q.x, q.z) + radius)
        return solids ? clear(q, radius: radius) ?? q : q
    }

    /// how far past the edge of open water's picture `contain` lets anyone go: the fish goes 0.8 past its side and 1.3
    /// over its top as it is, a jellyfish 0.6 and 1.2
    static let leeway: Float = 1.5

    /// Where a ball of this radius at `p` is pushed to, out of what stands on the floor and is not part of it; nil if it
    /// is in none of it.
    func clear(_ p: V3, radius: Float) -> V3? { solids.clear(p, radius: Room.measure(radius)) }

    /// How far a trunk from `a` to `b`, this thick, is to be moved to be out of what stands on the floor: the way out
    /// nearest to hand but never down, and for one that walks across the floor only; nil if it is in none of it.
    func clear(_ a: V3, _ b: V3, radius: Float, walks: Bool) -> V3? {
        solids.clear(a, b, radius: Room.measure(radius), level: walks)
    }

    /// How deep a trunk from `a` to `b`, this thick, is in what stands on the floor; 0 or less where it is in none.
    func depth(_ a: V3, _ b: V3, radius: Float) -> Float { solids.depth(a, b, radius: Room.measure(radius)) }

    /// The point on the sand nearest to `p` where a walker of this radius is still in the picture.
    func stand(_ p: V3, radius: Float = 0) -> V3 {
        let q = onFloor(p, radius: radius)
        return V3(q.x, seabed.height(q.x, q.z), q.z)
    }

    /// The same across the floor only, at the height `p` is.
    func onFloor(_ p: V3, radius: Float = 0) -> V3 {
        let radius = Room.measure(radius)
        let z = clampf(p.z, floorDepth.lowerBound, floorDepth.upperBound)
        let w = max(walkWidth(z) - radius, 0)
        return V3(clampf(p.x, -w, w), p.y, z)
    }

    /// a radius that is not a number, below nothing or out of all measure is none
    private static func measure(_ r: Float) -> Float { r >= 0 && r < 100 ? r : 0 }

    /// Anywhere a ball of this radius may be.
    func somewhere(radius: Float, _ dice: inout RNG) -> V3 {
        let z = dice.range(depth.lowerBound, depth.upperBound)
        let x = dice.range(-1, 1) * halfWidth(z)
        let low = floor(x, z)
        let y = dice.range(low, max(ceiling(z), low))
        return fit(V3(x, y, z), radius: radius)
    }

    /// Anywhere on the sand a walker may stand, in the picture and in a tank inside the glass. A swimmer that wants a
    /// place on the floor passes it through `fit`: the floor's depths are not the water's.
    func somewhereOnFloor(_ dice: inout RNG) -> V3 {
        let z = dice.range(floorDepth.lowerBound, floorDepth.upperBound)
        return stand(V3(dice.range(-1, 1) * min(walkWidth(z), glass?.side ?? .greatestFiniteMagnitude), 0, z))
    }
}

/// Something in a place an animal may go to, hide in or keep away from.
struct Landmark {
    enum Kind: Equatable {
        /// where the fish shelters and the crab keeps round: the anemone
        case shelter
        /// a quiet place to hang in
        case nook
        /// a place a walker goes to and stays a while, `liking` how much
        case haunt
        /// the foot of something a walker keeps clear of but can pass close by: a sea fan
        case post
        /// something too big to climb over: a walker keeps `across` from its middle
        case block
        /// a small patch a walker keeps to, for being looked at
        case stage
        /// where the first of a realm begins when the scene is not scattered
        case start(Realm)
    }

    let kind: Kind
    let at: V3
    /// half its width across and in depth
    let across: SIMD2<Float>
    /// how high it stands over the floor
    let high: Float
    let liking: Float

    init(_ kind: Kind, at: V3, across: SIMD2<Float> = .zero, high: Float = 0, liking: Float = 1) {
        self.kind = kind
        self.at = at
        self.across = across
        self.high = high
        self.liking = liking
    }

    /// How far a place is from its middle, as a share of its size: under 1 is inside, far for one of no size.
    func spread(_ x: Float, _ z: Float) -> Float {
        guard across.x > 0, across.y > 0 else { return .greatestFiniteMagnitude }
        let ex = (x - at.x) / across.x, ez = (z - at.z) / across.y
        return (ex * ex + ez * ez).squareRoot()
    }
}

/// What stands on the floor and is not part of it, as ellipsoids at rest: the place keeps the list.
final class Solids {
    private(set) var all: [(mid: V3, half: V3)] = []

    init(_ all: [(mid: V3, half: V3)] = []) { self.all = all }

    /// The top of whatever stands over this place, or nil.
    func top(_ x: Float, _ z: Float) -> Float? {
        var best: Float?
        for s in all {
            let ex = (x - s.mid.x) / s.half.x, ez = (z - s.mid.z) / s.half.z
            let q = ex * ex + ez * ez
            guard q < 1 else { continue }
            let y = s.mid.y + s.half.y * (1 - q).squareRoot()
            best = max(best ?? y, y)
        }
        return best
    }

    /// A ball in one of them is lifted straight up until it rests on it: never into the sand, nor out through the glass.
    func clear(_ p: V3, radius: Float) -> V3? {
        var q = p, moved = false
        for s in all where Solids.gap(q, s) < radius {
            // along a vertical the gap only falls and then rises: one height between where it is that much
            var lo = q.y, hi = max(q.y, s.mid.y + s.half.y + radius)
            for _ in 0..<24 {
                let m = (lo + hi) / 2
                if Solids.gap(V3(q.x, m, q.z), s) < radius { lo = m } else { hi = m }
            }
            q.y = hi + 1e-4
            moved = true
        }
        return moved ? q : nil
    }

    func clear(_ a: V3, _ b: V3, radius: Float, level: Bool) -> V3? {
        var by = V3.zero, moved = false
        for s in all where Solids.near(a, b, radius, s) {
            let (gap, u) = Solids.nearest(a + by, b + by, s)
            guard gap < radius else { continue }
            var out = (lerp(a, b, u) + by - s.mid) / (s.half * s.half)
            out.y = level ? 0 : max(out.y, 0)
            let way = simd_length_squared(out) > 1e-12 ? norm(out) : (level ? V3(1, 0, 0) : V3(0, 1, 0))
            // moved along one way the gap of a straight trunk only falls and then rises too
            var lo: Float = 0, hi = 2 * (max(s.half.x, s.half.y, s.half.z) + radius) + simd_length(b - a)
            for _ in 0..<20 {
                let m = (lo + hi) / 2
                if Solids.nearest(a + by + way * m, b + by + way * m, s).gap < radius { lo = m } else { hi = m }
            }
            by += way * (hi + 1e-4)
            moved = true
        }
        return moved ? by : nil
    }

    func depth(_ a: V3, _ b: V3, radius: Float) -> Float {
        var most = -Float.greatestFiniteMagnitude
        for s in all where Solids.near(a, b, radius, s) { most = max(most, radius - Solids.nearest(a, b, s).gap) }
        return most
    }

    /// whether a trunk is near enough to one to look closer
    private static func near(_ a: V3, _ b: V3, _ radius: Float, _ s: (mid: V3, half: V3)) -> Bool {
        let ab = b - a, l = simd_length_squared(ab)
        let u = l > 1e-12 ? clampf(simd_dot(s.mid - a, ab) / l, 0, 1) : 0
        let reach = max(s.half.x, s.half.y, s.half.z) + radius
        return simd_length_squared(a + ab * u - s.mid) < reach * reach
    }

    /// The point of a trunk nearest to one, as a share of the way from `a` to `b`, and how far that is from it: the gap
    /// along a straight line falls and then rises, so a golden section finds it.
    private static func nearest(_ a: V3, _ b: V3, _ s: (mid: V3, half: V3)) -> (gap: Float, u: Float) {
        let k: Float = 0.618034
        var lo: Float = 0, hi: Float = 1
        var u1 = hi - k, u2 = lo + k
        var g1 = gap(lerp(a, b, u1), s), g2 = gap(lerp(a, b, u2), s)
        for _ in 0..<18 {
            if g1 < g2 {
                hi = u2; u2 = u1; g2 = g1
                u1 = hi - k * (hi - lo); g1 = gap(lerp(a, b, u1), s)
            } else {
                lo = u1; u1 = u2; g1 = g2
                u2 = lo + k * (hi - lo); g2 = gap(lerp(a, b, u2), s)
            }
        }
        var best = g1 < g2 ? (g1, u1) : (g2, u2)
        for u: Float in [0, 1] {
            let g = gap(lerp(a, b, u), s)
            if g < best.0 { best = (g, u) }
        }
        return (best.0, best.1)
    }

    /// How far `p` is from the surface of one, below 0 inside it: the nearest point of the surface as David Eberly
    /// finds it, by halving the one root between two bounds.
    static func gap(_ p: V3, _ s: (mid: V3, half: V3)) -> Float {
        let d = p - s.mid
        // longest axis first
        var a = (Double(s.half.x), Double(abs(d.x))), b = (Double(s.half.y), Double(abs(d.y)))
        var c = (Double(s.half.z), Double(abs(d.z)))
        if a.0 < b.0 { swap(&a, &b) }
        if b.0 < c.0 { swap(&b, &c) }
        if a.0 < b.0 { swap(&a, &b) }
        let e0 = a.0, y0 = max(a.1, 1e-9), e1 = b.0, y1 = max(b.1, 1e-9), e2 = c.0, y2 = max(c.1, 1e-9)
        let z0 = y0 / e0, z1 = y1 / e1, z2 = y2 / e2
        let g = z0 * z0 + z1 * z1 + z2 * z2 - 1
        let r0 = (e0 / e2) * (e0 / e2), r1 = (e1 / e2) * (e1 / e2)
        let n0 = r0 * z0, n1 = r1 * z1
        var lo = z2 - 1, hi = g < 0 ? 0 : (n0 * n0 + n1 * n1 + z2 * z2).squareRoot() - 1
        var t = (lo + hi) / 2
        for _ in 0..<48 {
            t = (lo + hi) / 2
            let f0 = n0 / (t + r0), f1 = n1 / (t + r1), f2 = z2 / (t + 1)
            if f0 * f0 + f1 * f1 + f2 * f2 > 1 { lo = t } else { hi = t }
        }
        let x0 = r0 * y0 / (t + r0) - y0, x1 = r1 * y1 / (t + r1) - y1, x2 = y2 / (t + 1) - y2
        let gap = (x0 * x0 + x1 * x1 + x2 * x2).squareRoot()
        return Float(g < 0 ? -gap : gap)
    }
}
