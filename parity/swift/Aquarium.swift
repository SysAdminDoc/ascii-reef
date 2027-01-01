import Foundation
#if canImport(simd)
import simd
#endif

/// A small sea-water tank seen through its front glass: sand banked up to the back, a few stones,
/// a lamp over the water. The tank is far wider than the glass shows: its ends are out of sight.
final class Aquarium: Habitat {
    static let place = Place(key: "aquarium", title: "Aquarium", about: "A small sea-water tank seen through its front glass: sand, "
                                 + "stones, sea grass and a giant clam under a lamp.", prefix: "tank")
    let seabed: Seabed
    var cam = Camera()
    var firstEye = Camera()
    var flight = Flight()
    var movers: [Mover] = []
    /// a fish here is 0.52 long, where on the reef it is 1.2
    let scale: Float = 0.52 / 1.2
    /// what the room is made of: the eye, the floor a walker has, and the landmarks
    private let eye: V3, walkHalfW: Float, walkEye: V3
    private let places: [Landmark]
    /// everything is said in characters on dark water, as on the reef: no light behind them
    let water = (top: V3(0.006, 0.016, 0.044), deep: V3(0.002, 0.005, 0.014))
    /// the lamp a little over the water, aimed at `lampAt`: what stands to one side of it throws its shadow outwards
    let light: Light

    static let stoneRamp: [UInt8] = Array(".:;=+*#".utf8)

    private struct Stone {
        var x: Float, z: Float
        var ax: Float, az: Float
        var h: Float
        var turn: Float
        var tint: V3
    }

    private let grid: Grid
    /// half the width of the tank, its front and back glass, and the water's surface
    private let wide: Float
    private let zF: Float = 1.2
    private let zB: Float
    private let top: Float
    /// the gravel at the front glass, and how much of the tank's height the front glass shows
    private let y0: Float = 0.05
    private let visH: Float
    private let eyeAway: Float
    private let eyeY: Float
    private var stones: [Stone] = []
    private let weed: Weed
    let clam: Clam?
    private struct Bubble { var p: V3; var v: Float; var ph: Float; var r: Float }
    private struct Speck { var p: V3; var ph: Float }
    private var bubbles: [Bubble] = []
    private var specks: [Speck] = []
    private let airStone: V3
    private var owed: Float = 0
    /// where on the floor the lamp is aimed
    private var lampAt = V3.zero
    private var marks: [(c: Int, r: Int, z: Float, g: UInt8, color: V3)] = []
    private var gust: Float = 0
    /// what the stones, the grass and the clam keep of the lamp's light from the floor, worked out when it is first drawn
    private(set) lazy var shade = bake()
    /// how many times over the stones, the grass and the clam count in the shade they throw
    static let deep: Float = 2
    /// how far the floor is drawn on at a time, from the front glass to the back
    static let step: Float = 0.012

    init(grid: Grid, seed: UInt64, rng: inout RNG, hidden: Set<Scenery> = []) {
        self.grid = grid
        // the front glass fills the picture: a wide screen gets a long tank, a tall one a deep column of water
        let aspect = grid.aspect
        visH = aspect >= 1.2 ? 1.15 : 1.5 / aspect
        wide = visH * aspect / 2
        let deep: Float = 2.4
        zB = zF - deep
        top = y0 + visH + 0.015
        eyeAway = 4.2
        eyeY = y0 + min(0.76 * visH, 1.3)

        let wide = self.wide, zF = self.zF, zB = self.zB, y0 = self.y0
        let ox = Float(seed % 977) * 0.37, oz = Float(seed % 613) * 0.41
        let side: Float = seed & 2 == 0 ? 1 : -1

        var stones: [Stone] = []
        let mauve = rgb(128, 124, 170), rust = rgb(150, 128, 150), slate = rgb(112, 132, 172)
        // a slab to stand on, off to one side of the middle
        stones.append(Stone(x: side * 0.34 * wide, z: zF - 1.05, ax: 0.46, az: 0.3, h: 0.115, turn: side * 0.2,
                            tint: mauve))
        // boulders heaped in the corner behind it
        let corner = V3(side * (wide - 0.3), 0, zB + 0.3)
        let heap: [(dx: Float, dz: Float, r: Float, h: Float)] = [
            (0, 0, 0.36, 0.3), (-0.45, 0.08, 0.27, 0.2), (-0.1, 0.4, 0.2, 0.13),
        ]
        for (k, b) in heap.enumerated() {
            stones.append(Stone(x: corner.x + side * b.dx, z: corner.z + b.dz, ax: b.r * rng.range(1, 1.25), az: b.r,
                                h: b.h * rng.range(0.9, 1.1), turn: rng.range(0, 3),
                                tint: [slate, rust, mauve][k]))
        }
        let heaped = stones.count
        stones.append(Stone(x: side * 0.12 * wide, z: zB + 0.32, ax: 0.09, az: 0.07, h: 0.07, turn: 0, tint: rgb(150, 170, 200)))
        for k in 0..<5 {
            let x = rng.range(-1, 1) * (wide - 0.12), z = rng.range(zB + 0.2, zF - 0.2)
            // small ones by the front glass, where everything is large
            let r = rng.range(0.035, 0.07) * (1 - 0.35 * smooth(zB, zF, z))
            stones.append(Stone(x: x, z: z, ax: r * rng.range(1.1, 1.6), az: r, h: r * rng.range(0.9, 1.2),
                                turn: rng.range(0, 3),
                                tint: [mauve, rust, slate][k % 3] * rng.range(0.85, 1.1)))
        }
        self.stones = stones
        // where they would be still counts for where the crab likes to be and the lamp is aimed
        if hidden.contains(.stones) { stones = [] }

        func gravel(_ x: Float, _ z: Float) -> Float {
            let back = smooth(zF - 0.25, zB, z)
            var h = y0 + 0.17 * back
            // level along the front glass
            h += 0.06 * (vnoise(x * 1.7 + ox, z * 1.9 + oz) - 0.5) * smooth(zF - 0.08, zF - 0.5, z)
            h += 0.1 * back * smooth(0.35, 1.6, abs(x) / wide)
            return h
        }
        let span = 1.7 * wide + 0.4
        seabed = Seabed(x: -span...span, z: zB...zF, cell: 0.02) { x, z in
            var h = gravel(x, z)
            var id: UInt8 = 0
            for (k, s) in stones.enumerated() {
                let dx = x - s.x, dz = z - s.z
                let u = (dx * cos(s.turn) + dz * sin(s.turn)) / s.ax, v = (dz * cos(s.turn) - dx * sin(s.turn)) / s.az
                let q = u * u + v * v
                guard q < 1 else { continue }
                // a little of it is buried
                let up = s.h * ((1 - q).squareRoot() - 0.06)
                let on = gravel(s.x, s.z) + up
                if on > h {
                    h = on
                    id = UInt8(k + 1)
                }
            }
            return (h, id)
        }

        weed = Weed(on: seabed)
        // the grass leans in from its corner
        let drift = side
        // in a tall tank it grows tall
        let tall = clampf(visH * 0.72, 1.0, 2.3)
        let grass = !hidden.contains(.grass)
        if grass {
            weed.plant(at: -side * (wide - 0.42), zB + 0.36, count: 10, height: 0.55 * tall...tall, spread: 0.2,
                       drift: drift, kind: 2, rng: &rng)
            weed.plant(at: -side * 0.1 * wide, zB + 0.22, count: 7, height: 0.35 * tall...0.7 * tall, spread: 0.14,
                       drift: drift, kind: 3, rng: &rng)
            weed.plant(at: side * 0.66 * wide, zB + 0.75, count: 6, height: 0.25...0.5, spread: 0.1, drift: drift, kind: 1,
                       rng: &rng)
            // and more of it further along the tank, at the edge of what the glass shows
            weed.plant(at: side * 1.42 * wide, zB + 0.4, count: 7, height: 0.45 * tall...0.85 * tall, spread: 0.18,
                       drift: -drift, kind: 2, rng: &rng)
            weed.plant(at: -side * 1.5 * wide, zB + 0.3, count: 6, height: 0.3 * tall...0.6 * tall, spread: 0.15,
                       drift: drift, kind: 3, rng: &rng)
            weed.plant(at: -side * (wide - 0.3), zF - 0.55, count: 5, height: 0.16...0.3, spread: 0.1, drift: drift, rng: &rng)
        }

        let cx = -side * 0.48 * wide, cz = zB + 0.7
        clam = hidden.contains(.clam) ? nil : Clam(at: V3(cx, seabed.height(cx, cz), cz), heading: side * 0.45, size: 0.33, rng: &rng)
        let ax = side * 0.12 * wide, az = zB + 0.32
        airStone = V3(ax, seabed.height(ax, az), az)
        for _ in 0..<Int(26 * wide) {
            specks.append(Speck(p: V3(rng.range(-span, span), rng.range(y0 + 0.1, top), rng.range(zB, zF)), ph: rng.range(0, TAU)))
        }

        cam.aspect = grid.cellAspect
        cam.focal = Float(grid.rows) * eyeAway / visH
        cam.pos = V3(0, eyeY, zF + eyeAway)
        // clear water: only the far end of the tank is a little dimmer
        cam.hazeFrom = eyeAway + 1.4

        eye = cam.pos
        walkHalfW = wide * cam.pos.z / eyeAway
        walkEye = V3(0, eyeY, cam.pos.z)
        let nooks = grass ? [V3(-side * (wide - 0.75), y0 + 0.6, zB + 0.5), V3(-side * 0.1 * wide, y0 + 0.5, zB + 0.45)] : []
        let slab = self.stones[0]
        lampAt = V3(0.5 * slab.x, 0, zF - 0.85)
        var over = Light(lamp: lampAt + V3(0, top + 0.5, 0), aim: V3(lampAt.x, seabed.height(lampAt.x, lampAt.z), lampAt.z))
        // the crab is as large here as on the reef, and twice as close
        over.grain = 0.02
        light = over
        var haunts: [(at: V3, spread: Float, liking: Float)] = [
            (V3(-side * 0.15 * wide, 0, zF - 0.5), 0.45, 3),
            (V3(slab.x, 0, slab.z), 0.1, 3),
            (V3(-side * (wide - 0.44), 0, zF - 0.7), 0.08, 1.2),
            (V3(side * (wide - 0.44), 0, zF - 0.48), 0.08, 1),
            (V3(-side * 0.04 * wide, 0, zB + 1.15), 0.1, 1.2),
        ]
        // as near as it gets to something it cannot climb, its legs all but touch it
        var blocks: [(at: V3, r: Float)] = stones.isEmpty ? [] : stones[1..<heaped].map { (V3($0.x, 0, $0.z), max($0.ax, $0.az) + 0.3) }
        if let clam = clam { blocks.append((clam.at, clam.reach + 0.3)) }
        // nowhere it wants to go is a place it cannot stand
        haunts.removeAll { h in blocks.contains { simd_length(V3(h.at.x - $0.at.x, 0, h.at.z - $0.at.z)) < $0.r + h.spread } }
        var places = [Landmark(.start(.water), at: V3(-side * 0.5 * wide, y0 + 0.75, zB + 0.6)),
                      Landmark(.start(.floor), at: V3(-side * 0.2 * wide, 0, zF - 0.6))]
        places += nooks.map { Landmark(.nook, at: $0) }
        places += haunts.map { Landmark(.haunt, at: $0.at, across: SIMD2($0.spread, 0.5 * $0.spread), liking: $0.liking) }
        places += blocks.map { Landmark(.block, at: $0.at, across: SIMD2($0.r, $0.r)) }
        self.places = places
        look(0)
    }

    /// The cell of the first eye where this cell shows the world at this depth.
    @inline(__always) private func laid(_ c: Int, _ r: Int, _ d: Float) -> (c: Int, r: Int) {
        cam.laid(c, r, depth: d, by: firstEye)
    }

    /// The same for the floor: where the cell's ray meets it, not the step it was drawn at.
    @inline(__always) private func laid(floor c: Int, _ r: Int, _ i: Int, _ buf: CellBuffer,
                                        slope: (x: Float, z: Float) = (0, 0)) -> (c: Int, r: Int) {
        laid(c, r, cam.depth(c, r, ground: buf.par[i], slope: slope, drawn: buf.depth[i], step: Aquarium.step))
    }

    private(set) lazy var room: Room = {
        let solids = Solids(clam.map { c in
            let box = c.bounds
            return [((box.lo + box.hi) / 2, (box.hi - box.lo) / 2)]
        } ?? [])
        let zLo = zB + 0.45, zHi = zF - 0.4
        return Room(hasFloor: walkable, depth: (zLo - 0.35)...(zHi + 0.3), floorDepth: (zB + 0.42)...(zF - 0.42), eye: eye,
                    seabed: seabed, top: top, halfWidth: wide, glass: (wide, zB...zF), walkHalfWidth: walkHalfW, walkEye: walkEye,
                    landmarks: places, solids: solids)
    }()

    func step(dt: Float, t: Float, rng: inout RNG) {
        weed.step(dt: dt, t: t, movers: movers)
        seabed.relax(dt)
        if let clam = clam, clam.step(dt: dt, t: t, near: movers.map { $0.pos }, rng: &rng) {
            for _ in 0..<(7 + rng.int(6)) {
                let r = rng.range(0.006, 0.022)
                bubbles.append(Bubble(p: clam.mouth + V3(rng.range(-0.1, 0.1), rng.range(-0.03, 0.03), rng.range(-0.05, 0.05)),
                                      v: 0.16 + 9 * r + rng.range(0, 0.1), ph: rng.range(0, TAU), r: r))
            }
        }

        // air comes up from between the stones: a steady thread of small bubbles, in gusts a few big ones
        gust = max(gust - dt, 0)
        if rng.uni() < dt / 7 { gust = rng.range(0.6, 1.6) }
        owed += dt * (gust > 0 ? 12 : 5)
        while owed >= 1 {
            owed -= 1
            let big = rng.uni() < (gust > 0 ? 0.4 : 0.12)
            let r = big ? rng.range(0.014, 0.03) : rng.range(0.004, 0.011)
            bubbles.append(Bubble(p: airStone + V3(rng.range(-0.07, 0.07), 0.01, rng.range(-0.06, 0.06)),
                                  v: 0.16 + 9 * r + rng.range(0, 0.06), ph: rng.range(0, TAU), r: r))
        }
        var k = 0
        while k < bubbles.count {
            var b = bubbles[k]
            b.p.y += b.v * dt
            // the bigger it is, the more it wanders on the way up
            b.p.x += (0.5 + 14 * b.r) * 0.1 * sin(t * (5 - 40 * b.r) + b.ph) * dt
            b.p.z += 0.03 * cos(t * 3.3 + b.ph * 2) * dt
            b.r *= 1 + 0.05 * dt
            if b.p.y >= top - b.r {
                bubbles.remove(at: k)
                continue
            }
            bubbles[k] = b
            k += 1
        }
        for i in specks.indices {
            var p = specks[i].p
            p.x += (0.012 + 0.01 * sin(t * 0.21 + specks[i].ph)) * dt
            p.y += 0.008 * sin(t * 0.33 + specks[i].ph * 2) * dt
            if p.x > 1.7 * wide { p.x -= 3.4 * wide }
            specks[i].p = p
        }
    }

    /// the water goes to and fro along the tank, as the grass shows
    func current(_ t: Float) -> V3 { V3(0.012 * sin(0.21 * t), 0, 0) }

    // MARK: the eye

    /// The eye sways a little in front of the glass. The glass itself stays where the screen is,
    /// so what is behind it slides the way things do behind a window.
    func look(_ t: Float) {
        cam.pos.x = 0.24 * sin(t * 0.045)
        cam.pos.y = eyeY + 0.035 * sin(t * 0.037)
        // the glass stays put, so the middle of the tank moves less than the eye; to the side the back glass seen past
        // the front one's end stays within the shade of the floor, 0.4 past what the eye at rest sees there
        let mid = eyeAway + (zF - zB) / 2
        cam.pos += flight.offset(t, perUnit: cam.focal * cam.aspect * (1 / eyeAway - 1 / mid),
                                 across: 0.4 * eyeAway / (zF - zB) - 0.24, down: eyeY - 0.035 - (y0 + 0.4), up: .infinity)
        let k = cam.focal / eyeAway
        cam.cx = Float(grid.cols) / 2 + cam.pos.x * k * cam.aspect
        cam.cy = (y0 + visH - cam.pos.y) * k
    }

    func draw(_ buf: CellBuffer, t: Float, cast: (CellBuffer, Camera) -> Void, silt: (Camera) -> Void) {
        marks.removeAll(keepingCapacity: true)
        drawTank(buf)
        weed.draw(buf, cam, lamp: top)
        clam?.draw(buf, cam) { self.caustic($0.x, $0.z, t) }
        cast(buf, cam)
        silt(cam)
        drawBubbles(buf, cam)
    }

    /// Bubbles and specks: things the light goes through, so they are put on top of what is lit behind them.
    private func drawBubbles(_ buf: CellBuffer, _ eye: Camera) {
        let haze = rgb(120, 170, 240)
        for s in specks {
            let p = eye.project(s.p)
            marks.append((Int(p.x), Int(p.y), p.z, ch("."), haze * (0.25 + 0.3 * (0.5 + 0.5 * sin(s.ph * 3 + s.p.x * 9)))))
        }
        let pale = rgb(196, 236, 255)
        for b in bubbles {
            let p = eye.project(b.p)
            let lit = 0.55 + 0.45 * smooth(y0, top, b.p.y)
            // half its width in columns
            let w = b.r * eye.focal * eye.aspect / p.z
            if w < 0.9 {
                marks.append((Int(p.x), Int(p.y), p.z, w < 0.35 ? ch(".") : (w < 0.62 ? ch("o") : ch("O")), pale * (0.8 * lit)))
                continue
            }
            // big enough to be seen through: its rim, lit from above
            let rim: [(dc: Int, dr: Int, g: UInt8)]
            if w < 1.5 {
                rim = [(-1, 0, ch("(")), (0, 0, ch(")"))]
            } else if w < 2.2 {
                rim = [(-1, 0, ch("(")), (1, 0, ch(")")), (0, -1, ch("_"))]
            } else {
                rim = [(-2, 0, ch("(")), (2, 0, ch(")")), (-1, -1, ch(".")), (0, -1, ch("-")), (1, -1, ch(".")),
                       (-1, 1, ch("`")), (0, 1, ch("-")), (1, 1, ch("'"))]
            }
            for m in rim {
                marks.append((Int(p.x) + m.dc, Int(p.y) + m.dr, p.z, m.g, pale * (lit * (m.dr < 0 ? 1 : 0.7))))
            }
        }
    }

    /// The floor column by column from the front glass to the back one, then the back glass above it.
    private func drawTank(_ buf: CellBuffer) {
        let cols = grid.cols, rows = grid.rows
        let k = 1 / (cam.focal * cam.aspect)
        let dB = cam.pos.z - zB, dF = cam.pos.z - zF
        for c in 0..<cols {
            let dx = (Float(c) + 0.5 - cam.cx) * k
            let dEnd = dB
            var low = rows
            var d = dF
            while low > 0 {
                let wx = cam.pos.x + dx * d, wz = cam.pos.z - d
                let h = seabed.height(wx, wz)
                let row = cam.cy - (h - cam.pos.y) * cam.focal / d
                let first = max(Int((row - 0.5).rounded(.up)), 0)
                if first < low {
                    let stone = seabed.stone(wx, wz)
                    for r in first..<low {
                        let i = r * cols + c
                        buf.depth[i] = d
                        buf.mat[i] = stone == 0 ? Mat.sand : Mat.stone
                        buf.oid[i] = stone == 0 ? 0 : 200 + UInt16(stone)
                        buf.par[i] = V3(wx, h, wz)
                    }
                    low = first
                }
                if d >= dEnd { break }
                d = min(d + Aquarium.step, dEnd)
            }
            let wx = cam.pos.x + dx * dEnd
            for r in 0..<low {
                let i = r * cols + c
                buf.depth[i] = dEnd
                buf.mat[i] = Mat.wall
                buf.par[i] = V3(wx, cam.pos.y + (cam.cy - Float(r) - 0.5) * dEnd / cam.focal, cam.pos.z - dEnd)
            }
        }
    }

    // MARK: light

    /// The bright net the ripples of the surface throw on whatever is under them, 0...1.
    private func caustic(_ x: Float, _ z: Float, _ t: Float) -> Float {
        let wx = x + 0.12 * sin(z * 2.3 + t * 0.31), wz = z + 0.12 * cos(x * 2.1 - t * 0.27)
        let a = vnoise(wx * 2.9 + t * 0.11, wz * 2.9 - t * 0.07)
        let b = vnoise(wx * 4.7 - t * 0.09 + 7.7, wz * 4.7 + t * 0.13 + 3.1)
        let ridge = 1 - abs(a + b - 1) * 2.6
        return ridge > 0 ? ridge * ridge : 0
    }

    /// The lamp lights a pool in the middle of the tank; towards its ends and its back the light falls off.
    private func lamp(_ x: Float, _ z: Float) -> Float {
        let dx = (x - lampAt.x) / (1.05 * wide), dz = (z - lampAt.z) / 1.7
        return 0.68 + 0.5 * exp(-dx * dx - dz * dz)
    }

    /// The light the stones, the grass and the clam keep from the floor, over as much of it as the glass shows.
    func bake() -> FloorShade {
        var lo = V3(repeating: .greatestFiniteMagnitude), hi = -lo
        for b in weed.blades {
            for p in b.rest {
                lo = pointwiseMin(lo, p - V3(repeating: b.width))
                hi = pointwiseMax(hi, p + V3(repeating: b.width))
            }
        }
        if let box = clam?.bounds {
            lo = pointwiseMin(lo, box.lo)
            hi = pointwiseMax(hi, box.hi)
        }
        // from the eye, the back glass is this much wider than the front one
        let seen = wide * (eyeAway + zF - zB) / eyeAway + 0.4
        return FloorShade(light, x: -seen...seen, z: zB...zF, cell: 0.02, deep: Aquarium.deep, things: lo.x <= hi.x ? (lo, hi) : nil,
                          floor: seabed.laid, stone: seabed.stone) { map, eye in
            self.weed.draw(map, eye, lamp: self.top, rest: true)
            self.clam?.draw(map, eye, rest: true) { _ in 0 }
        }
    }

    func resolve(_ buf: CellBuffer, _ c: Int, _ r: Int, t: Float, lit: ShadowMap) -> Bool {
        let i = r * grid.cols + c
        let p = buf.par[i]
        let x = p.x
        switch buf.mat[i] {
        case Mat.wall:
            (buf.glyph[i], buf.color[i]) = shafts(laid(c, r, buf.depth[i]), p, t)
            return false

        case Mat.sand:
            // coral sand: grains close together by the glass and thinning out to the back
            let shone = (0.3 + 0.7 * lit.reaches(p) * shade.at(x, p.z)) * lamp(x, p.z)
            let light = caustic(x, p.z, t) * shone
            let at = laid(floor: c, r, i, buf)
            let grain = hash01(at.c, at.r)
            let near = smooth(zB, zF, p.z)
            (buf.glyph[i], buf.color[i]) = sand(light: light, lit: shone, grain: grain, near: near, at: p, depth: buf.depth[i])
            return false

        case Mat.stone:
            let stone = stones[Int(buf.oid[i]) - 201]
            let (sx, sz) = seabed.slope(x, p.z)
            let n = norm(V3(-sx, 1, -sz))
            // lit from above and from one side, so it is round
            var l = 0.05 + 0.8 * max(0, simd_dot(n, sideLight)) + 0.1 * n.y
            l += 0.5 * caustic(x, p.z, t) * n.y * n.y
            l = min(l * (0.3 + 0.7 * lit.reaches(p) * shade.at(x, p.z)) * (0.6 + 0.4 * cam.fog(buf.depth[i])), 1)
            buf.lum[i] = l
            // a pink crust in patches where it faces the lamp
            var tint = stone.tint
            if n.y > 0.7 { tint = lerp(tint, rgb(214, 130, 176), 0.5 * smooth(0.6, 0.72, vnoise(x * 6 + 31, p.z * 6))) }
            // all dots, close together, each of its own shade: lighter where the lamp is, with grains of other stone in it
            let at = laid(floor: c, r, i, buf, slope: (sx, sz))
            let speck = hash01(at.c * 7 + 3, at.r * 13 + 1), vein = hash01(at.c * 3 + 11, at.r * 5 + 7)
            if vein < 0.12 { tint = lerp(tint, rgb(214, 196, 170), 0.6) } else if vein > 0.9 { tint = tint * 0.6 }
            buf.glyph[i] = l > 0.5 && speck < 0.4 ? ch(":") : (speck < 0.85 ? ch(".") : ch(","))
            buf.color[i] = tint * ((0.34 + 1.0 * l) * (0.75 + 0.5 * speck))
            return true

        case Mat.weed:
            (buf.glyph[i], buf.color[i]) = Weed.cell(buf, c, r, laid: laid(c, r, buf.depth[i]))
            return true

        case Mat.clam:
            (buf.glyph[i], buf.color[i]) = Clam.cell(buf, c, r, laid: laid(c, r, buf.depth[i]), t: t)
            return true

        default:
            buf.glyph[i] = 0
            buf.color[i] = .zero
            return false
        }
    }

    /// The net of light on the sand is drawn in its characters: close-set and bright along its threads,
    /// a thin scatter of dim grains between.
    private func sand(light: Float, lit: Float, grain: Float, near: Float, at p: V3, depth: Float) -> (UInt8, V3) {
        let fade = (0.6 + 0.4 * cam.fog(depth)) * smooth(zB - 0.1, zB + 0.9, p.z)
        let tone = 0.55 + 0.45 * vnoise(p.x * 2.3 + 11, p.z * 2.3)
        let thread = smooth(0.18, 0.6, light)
        if grain > 0.2 + 0.14 * near + 0.62 * thread { return (0, .zero) }
        let b = (0.3 + 0.85 * light) * tone * lit * fade
        if b < 0.07 { return (0, .zero) }
        let g: UInt8
        if thread > 0.5 { g = grain < 0.5 * thread ? ch(":") : ch(".") }
        else { g = grain < 0.05 ? ch(":") : (grain < 0.11 ? ch(",") : ch(".")) }
        return (g, lerp(rgb(196, 184, 170), rgb(190, 236, 255), min(light * 1.3, 1)) * min(b, 1))
    }

    /// The water behind everything, in characters: the lamp's light comes down through it in slanted lanes of dashes.
    private func shafts(_ at: (c: Int, r: Int), _ p: V3, _ t: Float) -> (UInt8, V3) {
        let r = at.r, lane = at.c + r
        guard lane % 3 == 0 else { return (0, .zero) }
        let up = clamp01((p.y - y0) / (top - y0))
        let off = (p.x - lampAt.x) / (1.25 * wide)
        let density = grid.density
        let band = vnoise(Float(lane) * 0.05 / density + t * 0.02, 5.1)
        let inten = max(0, band - 0.45) / 0.55 * up * (0.45 + 0.55 * exp(-off * off))
        guard inten > 0.04, hash01(lane, floorDiv(r - Int(t * 1.1 * density), max(Int((4 * density).rounded()), 1))) < 0.5 else { return (0, .zero) }
        return (ch("/"), V3(0.16, 0.36, 0.78) * (0.2 + 0.8 * inten))
    }

    /// Whoever lives here, lit by the lamp; then the bubbles and the silt.
    func finish(_ buf: CellBuffer, backdrop: inout [V3], t: Float) {
        let cols = grid.cols, rows = grid.rows
        for r in 0..<rows {
            for c in 0..<cols {
                let i = r * cols + c
                // what stands in the tank: lit by the lamp where it stands, and paler and bluer the further back it is
                let m = buf.mat[i]
                if m != Mat.wall && m != Mat.sand && m != Mat.empty && buf.glyph[i] != 0 {
                    let d = buf.depth[i]
                    let wx = cam.pos.x + (Float(c) + 0.5 - cam.cx) * d / (cam.focal * cam.aspect), wz = cam.pos.z - d
                    let cast = m == Mat.direct || m == Mat.creature
                    let far = smooth(zF - 0.6, zB, wz) * (cast ? 0.3 : 1)
                    var col = cast ? buf.color[i] : buf.color[i] * (0.86 + 0.6 * (lamp(wx, wz) - 0.68))
                    let grey = (col.x + col.y + col.z) / 3
                    col = lerp(col, V3(0.3, 0.62, 0.95) * (0.2 + grey), 0.38 * far)
                    buf.color[i] = col
                }
            }
        }
        for m in marks where m.c >= 0 && m.r >= 0 && m.c < cols && m.r < rows {
            let i = m.r * cols + m.c
            guard m.z < buf.depth[i] else { continue }
            buf.glyph[i] = m.g
            buf.color[i] = m.color
        }
    }
}
