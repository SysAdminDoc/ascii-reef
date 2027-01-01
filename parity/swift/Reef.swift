import Foundation
#if canImport(simd)
import simd
#endif

/// The open reef: an anemone on a rise in the sand, sea fans beside it, shafts of light in dark water.
final class Reef: Habitat {
    static let place = Place(key: "reef", title: "Reef", about: "The open reef: a clownfish's anemone on a rise in the sand, sea fans "
                                 + "beside it, shafts of light in dark water.", prefix: "")
    let seabed: Seabed
    let anemone: Anemone
    var cam = Camera()
    var firstEye = Camera()
    var flight = Flight()
    /// how far the lanes of light have moved on screen since the first frame
    private var lanes = SIMD2<Float>.zero
    var movers: [Mover] = []
    /// what the room is made of: half the width of the picture and its top at the anemone's depth, the eye there, the
    /// nearest the floor a walker has comes, and where each realm begins
    private let halfW: Float, top: Float, eye: V3, zFront: Float
    private let starts: (water: V3, floor: V3)
    /// the feet of the sea fans
    private var posts: [V3] = []
    /// set to keep the crab to a small patch around this place, for looking at it
    private let stage: V3?

    private struct Snow { var p: V3; var ph: Float; var sp: Float; var drift: Float }
    private struct Bubble { var p: V3; var v: Float; var ph: Float; var size: Float; var delay: Float }
    /// A sea fan: its branches and knobs as they rest, and for each end of a branch and each knob, in that order, how
    /// far those that came through it have bent it; `mid` and `span` the ball round it.
    private struct Coral {
        var segs: [(a: V3, b: V3)]; var tips: [V3]; var ph: Float; var tint: V3; var foot: Float
        var bend: [V3] = [], mid = V3.zero, span: Float = 0
        /// those near enough this tick for their wake or their body to reach it
        var near: [Mover] = []
    }

    private let grid: Grid
    private var snow: [Snow] = []
    private var bubbles: [Bubble] = []
    private var corals: [Coral] = []
    private var nextBurst: Float = 5
    private let visW: Float
    private let visH: Float
    private let topY: Float
    /// the eye kept still, close to the sand or up in the water
    private let still: Bool
    /// how deep what the picture is about is: the anemone, or the crab or the jellyfish close up
    private let middle: Float
    /// how far the flight takes the eye down, no nearer the dunes in front of it than 0.06, and up
    private let sink: Float
    static let rise: Float = 0.3
    /// up in the water, the sand under the bottom of the picture: no floor in it
    private let open: Bool
    /// what the anemone and the sea fans keep of the light from the sand, worked out when it is first drawn
    private(set) lazy var shade = bake()
    /// how much of its light the sand keeps in full shadow, and how many times over the anemone and the fans count
    static let shadowed: Float = 0.2
    static let deep: Float = 2
    /// how far from the eye the sand goes into the haze, and the light coming down through the water is seen
    static let far: Float = 12.5
    /// how far the sand is drawn on at a time from this far off
    @inline(__always) static func step(_ d: Float) -> Float { max(0.03, d * 0.015) }
    /// the object id of the first sea fan; the others follow
    static let fanOid = 90

    /// `bare`: no anemone and no sea fans, the eye close to the sand; `open`: or up in the water over it.
    init(grid: Grid, seed: UInt64, rng: inout RNG, bare: Bool, open: Bool = false, hidden: Set<Scenery> = []) {
        self.grid = grid
        still = bare
        self.open = open
        // Fit the view: a landscape screen shows more water to the sides,
        // a portrait one more water above.
        let gridAspect = grid.aspect
        let landscape = gridAspect >= 2.5 / 2.35
        let zoom: Float = open ? 1.25 : (bare ? 2.0 : 1)
        if landscape {
            visH = 2.35 / zoom
            visW = visH * gridAspect
        } else {
            visW = 2.5 / zoom
            visH = visW / gridAspect
        }
        let horizon: Float = open ? 0.9 : bare ? (landscape ? 0.3 : 0.42) : (landscape ? 0.69 : 0.74)
        cam.aspect = grid.cellAspect
        cam.focal = Float(grid.rows) * cam.pos.z / visH
        cam.cx = Float(grid.cols) / 2
        cam.cy = Float(grid.rows) * horizon
        topY = cam.pos.y + horizon * visH

        let rx = clampf(visW * 0.24, 0.7, 1.1)
        let alone = bare || hidden.contains(.anemone)
        seabed = Seabed(rx: rx, rz: 0.7, seed: seed, bare: alone, level: bare)
        anemone = Anemone(on: seabed, count: alone ? 0 : Int(36 * rx / 0.9), rng: &rng)
        let halfW = min(visW * 0.5, 3.8)
        self.halfW = halfW
        top = min(topY, 3.6)
        eye = cam.pos

        // as near as it comes, its feet are on the bottom row of the grid
        let rowsBelow = max(Float(grid.rows) - cam.cy - 0.5, 1)
        zFront = clampf(cam.pos.z - 0.48 * cam.focal / rowsBelow - 0.05, 1.1, 2.0)
        stage = bare ? V3(0, 0, 1.3) : nil
        // behind the anemone, as far to the side as the whole crab is in view there
        let z: Float = -1.1, reach = max(halfW * (cam.pos.z - z) / cam.pos.z - 0.42, 0.3)
        starts = (V3(rx * 0.9, 1.5, 0.6), bare ? V3(0, 0, 1.3) : V3(-0.8 * reach, 0, z))
        middle = open ? starts.water.z : bare ? starts.floor.z : 0
        var ahead = -Float.greatestFiniteMagnitude
        for z in stride(from: eye.z - 3.5, through: eye.z - 0.5, by: 0.1) {
            for x in stride(from: Float(-1.5), through: 1.5, by: 0.1) { ahead = max(ahead, seabed.laid(x, z)) }
        }
        sink = clampf(eye.y - 0.03 - ahead - 0.06, 0, 0.1)

        for _ in 0..<Int(70 * max(visW, visH) / 2.7) {
            snow.append(Snow(
                p: V3(rng.range(-visW, visW), rng.range(0.05, topY + 0.3), rng.range(-3, 3.2)),
                ph: rng.range(0, TAU), sp: rng.range(0.4, 1.6), drift: rng.range(0.6, 1.4)))
        }

        // a few sea fans beside the anemone
        let spots: [Float] = bare || hidden.contains(.fans) ? [] : (landscape ? [-1.0, 1.0, -1.75] : [-1.0, 1.0])
        for side in spots {
            let x = side * (rx + rng.range(0.45, 0.8))
            if abs(x) > visW * 0.5 + 0.2 { continue }
            let footZ = rng.range(-0.3, 0.3)
            let foot = V3(x, seabed.height(x, footZ), footZ)
            corals.append(makeCoral(at: foot, height: rng.range(0.42, 0.66), rng: &rng))
            posts.append(foot)
        }
    }

    private(set) lazy var room: Room = {
        var marks = [Landmark(.start(.water), at: starts.water), Landmark(.start(.floor), at: starts.floor)]
        if !seabed.bare {
            marks.append(Landmark(.shelter, at: .zero, across: SIMD2(seabed.rx, seabed.rz), high: seabed.height(0, 0)))
        }
        marks += posts.map { Landmark(.post, at: $0) }
        if let s = stage { marks.append(Landmark(.stage, at: s)) }
        let zLo: Float = -0.7, zHi: Float = 1.1
        return Room(hasFloor: walkable && !open, depth: (zLo - 1.6)...(zHi + 0.3), floorDepth: -1.7...zFront, eye: eye,
                    seabed: seabed, top: top, halfWidth: halfW, walkHalfWidth: halfW, walkEye: eye, landmarks: marks)
    }()

    private func makeCoral(at base: V3, height: Float, rng: inout RNG) -> Coral {
        var c = Coral(segs: [], tips: [], ph: rng.range(0, TAU),
                      tint: lerp(rgb(226, 62, 84), rgb(236, 96, 60), rng.uni()), foot: base.y)
        func grow(_ p: V3, _ ang: Float, _ len: Float, _ depth: Int) {
            let q = p + V3(sin(ang), cos(ang), rng.range(-0.12, 0.12)) * len
            c.segs.append((p, q))
            if depth == 0 {
                c.tips.append(q)
                return
            }
            let kids = rng.uni() < 0.25 ? 3 : 2
            for k in 0..<kids {
                let spread = (Float(k) / Float(kids - 1) - 0.5) * 1.1
                grow(q, ang * 0.75 + spread + rng.range(-0.2, 0.2), len * rng.range(0.62, 0.8), depth - 1)
            }
        }
        grow(base, rng.range(-0.15, 0.15), height * 0.3, 3)
        let all = c.segs.flatMap { [$0.a, $0.b] } + c.tips
        let lo = all.reduce(V3(repeating: .greatestFiniteMagnitude)) { pointwiseMin($0, $1) }
        let hi = all.reduce(V3(repeating: -.greatestFiniteMagnitude)) { pointwiseMax($0, $1) }
        c.mid = (lo + hi) / 2
        c.span = simd_length(hi - lo) / 2
        c.bend = [V3](repeating: .zero, count: all.count)
        return c
    }

    func step(dt h: Float, t time: Float, rng: inout RNG) {
        anemone.step(dt: h, t: time, movers: movers)
        bendCorals(h, time)
        seabed.relax(h)

        for i in 0..<snow.count {
            var s = snow[i]
            s.p.x += (0.03 * s.drift + 0.015 * sin(time * 0.2 + s.ph)) * h
            s.p.y += (-0.012 + 0.01 * sin(time * 0.31 + s.ph * 2)) * h
            if s.p.x > visW { s.p.x -= 2 * visW }
            if s.p.y < 0.03 { s.p.y = topY + 0.3 }
            snow[i] = s
        }

        if time >= nextBurst {
            nextBurst = time + rng.range(6, 15)
            var o = V3(rng.range(-halfW, halfW) * 0.9, 0.05, rng.range(-0.6, 1.4))
            o.y += seabed.height(o.x, o.z)
            var delay: Float = 0
            for _ in 0..<(4 + rng.int(6)) {
                bubbles.append(Bubble(
                    p: o + V3(rng.range(-0.05, 0.05), 0, rng.range(-0.05, 0.05)),
                    v: rng.range(0.28, 0.5), ph: rng.range(0, TAU), size: rng.range(0.15, 0.8), delay: delay))
                delay += rng.range(0.1, 0.45)
            }
        }
        var k = 0
        while k < bubbles.count {
            if bubbles[k].delay > 0 {
                bubbles[k].delay -= h
            } else {
                bubbles[k].p.y += bubbles[k].v * h
                bubbles[k].p.x += 0.07 * sin(time * 3.1 + bubbles[k].ph) * h
                bubbles[k].size += 0.06 * h
            }
            if bubbles[k].p.y > topY + 0.3 {
                bubbles.remove(at: k)
            } else {
                k += 1
            }
        }
    }

    /// the drift the specks in the water show
    func current(_ t: Float) -> V3 { V3(0.008 + 0.005 * sin(t * 0.2), 0, 0) }

    // MARK: drawing

    func look(_ time: Float) {
        // the eye drifts a little, enough for the layers to slide over each other
        cam.pos.x = still ? 0 : 0.22 * sin(time * 0.045)
        cam.pos.y = 0.45 + 0.03 * sin(time * 0.037)
        cam.pos += flight.offset(time, perUnit: cam.focal * cam.aspect / (eye.z - middle), down: sink, up: Reef.rise)
    }

    func draw(_ buf: CellBuffer, t time: Float, cast: (CellBuffer, Camera) -> Void, silt: (Camera) -> Void) {
        lanes = cam.shift(depth: Reef.far, by: firstEye)
        drawSeabed(buf)
        anemone.draw(buf, cam)
        cast(buf, cam)
        drawCorals(buf, time, cam)
        drawSnow(buf, time)
        silt(cam)
        drawBubbles(buf)
    }

    /// Where a point of a sea fan is now. It sways with the water and, like
    /// the arms of the anemone, goes along with the water anyone drags
    /// past. The higher up the fan, the more it gives; the foot stays put.
    @inline(__always) private func swayed(_ p: V3, _ c: Coral, _ time: Float) -> V3 {
        let up = p.y - c.foot
        let q = p + V3(0.05 * up * sin(time * 0.6 + c.ph + up * 2), 0, 0)
        var drag = V3.zero
        for m in c.near { drag += m.vel * exp(-simd_length_squared(p - m.pos) / 0.2) }
        return q + drag * (0.5 * up)
    }

    /// Who is near each fan, and how far those who came through it have bent it: a point of it inside a body is pushed
    /// out, the more the higher up it is, and the bend eases back over about a second. Nobody is stopped by a fan.
    private func bendCorals(_ dt: Float, _ time: Float) {
        let ease = exp(-dt)
        for k in corals.indices {
            // beyond this their wake is less than a thousandth of what it is at them
            let reach = corals[k].span + 1.2, mid = corals[k].mid
            corals[k].near = movers.filter { simd_length_squared($0.pos - mid) < reach * reach }
            let c = corals[k], ends = 2 * c.segs.count
            if c.near.isEmpty {
                for n in c.bend.indices { corals[k].bend[n] *= ease }
                continue
            }
            for n in c.bend.indices {
                let rest = n >= ends ? c.tips[n - ends] : n % 2 == 0 ? c.segs[n / 2].a : c.segs[n / 2].b
                corals[k].bend[n] = bent(rest, c.bend[n] * ease, c, time)
            }
        }
    }

    private func bent(_ rest: V3, _ was: V3, _ c: Coral, _ time: Float) -> V3 {
        let give = clampf((rest.y - c.foot) / 0.5, 0, 1)
        guard give > 0 else { return .zero }
        var bend = was
        let at = swayed(rest, c, time)
        for m in c.near {
            if let q = m.pushOut(at + bend, margin: 0.02) { bend += (q - at - bend) * (0.6 * give) }
        }
        let l = simd_length(bend), most = 0.3 * give
        return l > most ? bend * (most / l) : bend
    }

    /// `rest`: every fan where it rests, as the light the sand keeps sees it. A branch is a thread that carries which
    /// way it runs on screen; a knob at a tip is a dot that carries which knob it is, 1 or 2.
    private func drawCorals(_ buf: CellBuffer, _ time: Float, _ eye: Camera, rest: Bool = false) {
        for (k, c) in corals.enumerated() {
            let oid = UInt16(Reef.fanOid + k)
            for (n, s) in c.segs.enumerated() {
                let a = eye.project(rest ? s.a : swayed(s.a, c, time) + c.bend[2 * n])
                let b = eye.project(rest ? s.b : swayed(s.b, c, time) + c.bend[2 * n + 1])
                let lit = min((0.35 + 0.9 * (s.b.y - c.foot)) * eye.fog(b.z), 0.85)
                buf.thread(a, b, mat: Mat.fan, oid: oid, lumA: lit, lumB: lit, par: V3(b.x - a.x, b.y - a.y, 0))
            }
            for (i, t) in c.tips.enumerated() {
                let p = eye.project((rest ? t : swayed(t, c, time) + c.bend[2 * c.segs.count + i]) + V3(0, 0.02, 0))
                let lit = min((0.5 + 0.9 * (t.y - c.foot)) * eye.fog(p.z), 1)
                buf.dot(p, mat: Mat.fan, oid: oid, lum: lit, par: V3(0, 0, i % 3 == 0 ? 1 : 2))
            }
        }
    }

    /// A cell of a sea fan: the stroke along its branch, or the knob at a tip, in the fan's own colour.
    @inline(__always) private func fan(_ buf: CellBuffer, _ i: Int) -> Bool {
        let k = Int(buf.oid[i]) - Reef.fanOid
        guard k >= 0 && k < corals.count else { return false }
        let p = buf.par[i]
        buf.glyph[i] = p.z == 0 ? strokeGlyph(p.x, p.y) : p.z == 1 ? ch("o") : ch("*")
        buf.color[i] = corals[k].tint * buf.lum[i]
        return true
    }

    /// The light the anemone and the sea fans keep from the sand, over as much of it as their shadows can reach.
    func bake() -> FloorShade {
        var lo = V3(repeating: .greatestFiniteMagnitude), hi = -lo
        for a in anemone.arms {
            for p in a.rest {
                lo = pointwiseMin(lo, p - V3(repeating: a.rad))
                hi = pointwiseMax(hi, p + V3(repeating: a.rad))
            }
        }
        for c in corals {
            for s in c.segs {
                lo = pointwiseMin(lo, pointwiseMin(s.a, s.b))
                hi = pointwiseMax(hi, pointwiseMax(s.a, s.b))
            }
        }
        guard lo.x <= hi.x else { return FloorShade() }
        let area = FloorShade.reach(of: (lo, hi), light, floor: lo.y - 0.1, margin: 0.3)
        return FloorShade(light, x: area.x, z: area.z, cell: 0.04, deep: Reef.deep, things: (lo, hi), floor: seabed.laid,
                          stone: { _, _ in 0 }) { map, eye in
            self.anemone.draw(map, eye, rest: true)
            self.drawCorals(map, 0, eye, rest: true)
        }
    }

    /// The seabed, column by column from the eye outwards: each step fills the rows it rises above the last.
    private func drawSeabed(_ buf: CellBuffer) {
        let cols = grid.cols, rows = grid.rows
        let k = 1 / (cam.focal * cam.aspect)
        for c in 0..<cols {
            let dx = (Float(c) + 0.5 - cam.cx) * k
            var top = rows
            var d: Float = 1.2
            while d < 13 && top > 0 {
                let wx = cam.pos.x + dx * d, wz = cam.pos.z - d
                let h = seabed.height(wx, wz)
                let row = cam.cy - (h - cam.pos.y) * cam.focal / d
                let first = max(Int((row - 0.5).rounded(.up)), 0)
                if first < top {
                    for r in first..<top {
                        let i = r * cols + c
                        buf.depth[i] = d
                        buf.mat[i] = Mat.sand
                        buf.par[i] = V3(wx, h, wz)
                    }
                    top = first
                }
                d += Reef.step(d)
            }
        }
    }

    /// Sand at a cell of the seabed: light drifting over it, slopes lit from the left, ripple marks up close.
    private func sand(_ buf: CellBuffer, _ c: Int, _ r: Int, _ i: Int, _ time: Float, _ lit: ShadowMap) -> (UInt8, V3) {
        let cols = grid.cols
        let p = buf.par[i], zd = buf.depth[i]
        let e = seabed.spread(p.x, p.z)
        let (sx, sz) = seabed.slope(p.x, p.z)
        if e < 1 && !seabed.bare {
            // the body of the anemone: a dim grain that fades out into the sand
            let nrm = norm(V3(-sx, 1, -sz))
            let l = (0.08 + 0.16 * max(0, simd_dot(nrm, sideLight))) * smooth(1.1, 0.75, e) * armFog(zd)
            if l < 0.07 { return (0, .zero) }
            return (l > 0.15 ? ch(":") : ch("."), Anemone.dimTint * (0.22 + l))
        }
        // past about as far behind the anemone as the eye is in front of it, haze
        let fade = smooth(Reef.far, 7.5, zd)
        if fade <= 0 { return (0, .zero) }
        // the lit lip of a dune, where the sand behind it is a good way further off
        // (on level ground the row above is `down / (down - 1)` times as far away)
        let down = Float(r) + 0.5 - cam.cy
        let lip = r > 0 && down > 1.6 && zd < 7 && buf.mat[i - cols] == Mat.sand
            && buf.depth[i - cols] > zd * down / (down - 1) * 1.25 + 0.3
        // grains in every other column of the first frame, carried along with the sand as the eye moves; where the sand
        // seen from here stretches and two would come side by side, the second gives way
        let grain = laidColumn(buf, c, r, slope: (sx, sz)) & 1 == 0
            && !(c > 0 && buf.mat[i - 1] == Mat.sand && laidColumn(buf, c - 1, r) & 1 == 0)
        guard lip || grain else { return (0, .zero) }
        var b = 0.4 + 0.6 * vnoise(p.x * 1.25 + time * 0.07, p.z * 1.25 - time * 0.05)
        b *= clampf(0.62 + 4.5 * (0.7 * sx - 0.45 * sz), 0.12, 1.5)
        if lip { b = max(b, 0.7) * 1.25 }
        b *= 1 + 0.35 * sin(p.z * 11 + 4 * vnoise(p.x * 0.7, p.z * 0.7)) * smooth(6.5, 3.5, zd)
        b *= fade
        // what stands here and whoever is low over the sand keep the light from it
        var l = shade.at(p.x, p.z)
        if lit.near(p) { l *= lit.reaches(onFloor(c, r, from: zd)) }
        if l < 1 { b *= Reef.shadowed + (1 - Reef.shadowed) * l }
        if b <= 0.1 { return (0, .zero) }
        return (b > 0.52 ? ch(":") : ch("."), V3(0.56, 0.58, 0.68) * (0.3 + 0.55 * min(b, 1.3)))
    }

    /// The column of the first frame the sand a cell shows was in.
    private func laidColumn(_ buf: CellBuffer, _ c: Int, _ r: Int, slope: (x: Float, z: Float)? = nil) -> Int {
        let i = r * grid.cols + c
        let p = buf.par[i], d = buf.depth[i]
        let at = cam.depth(c, r, ground: p, slope: slope ?? seabed.slope(p.x, p.z), drawn: d, step: Reef.step(d))
        return cam.laid(c, r, depth: at, by: firstEye).c
    }

    /// Where the eye's ray through the middle of a cell meets the floor, looked for from the depth the floor was drawn
    /// at: that depth goes in steps, and a shadow's edge would jump with them as the eye drifts.
    private func onFloor(_ c: Int, _ r: Int, from depth: Float) -> V3 {
        let dx = (Float(c) + 0.5 - cam.cx) / (cam.focal * cam.aspect), dy = (cam.cy - Float(r) - 0.5) / cam.focal
        @inline(__always) func above(_ d: Float) -> Float {
            cam.pos.y + dy * d - seabed.height(cam.pos.x + dx * d, cam.pos.z - d)
        }
        var d = depth
        for _ in 0..<2 {
            let g = above(d), slope = (above(d + 0.01) - g) / 0.01
            guard abs(slope) > 1e-4 else { break }
            d -= clampf(g / slope, -0.1, 0.1)
        }
        return V3(cam.pos.x + dx * d, seabed.height(cam.pos.x + dx * d, cam.pos.z - d), cam.pos.z - d)
    }

    private func drawSnow(_ buf: CellBuffer, _ time: Float) {
        let blue = rgb(104, 160, 250)
        for s in snow {
            let p = cam.project(s.p)
            if p.z < 0.6 { continue }
            let w = 0.5 + 0.5 * sin(time * s.sp + s.ph)
            let b = 0.3 + 0.7 * w * w
            let g: UInt8 = b < 0.5 ? ch(".") : (b < 0.8 ? ch("+") : ch("*"))
            buf.plot(p, g, blue * (b * (0.45 + 0.55 * cam.fog(p.z))))
        }
    }

    private func drawBubbles(_ buf: CellBuffer) {
        let pale = rgb(170, 214, 255)
        for b in bubbles where b.delay <= 0 {
            let p = cam.project(b.p)
            if p.z < 0.6 { continue }
            let g: UInt8 = b.size < 0.4 ? ch(".") : (b.size < 0.75 ? ch("o") : ch("O"))
            buf.plot(p, g, pale * (0.85 * cam.fog(p.z)))
        }
    }

    /// What shows through where nothing was drawn: shafts of light, in the water as far off as the sand goes.
    @inline(__always) private func background(_ col: Int, _ row: Int, _ time: Float) -> (UInt8, V3) {
        // light falls in slanted lanes; the dashes on a lane creep downwards
        // (lanes stay 3 cells apart: smaller characters draw finer lanes, while
        // the shafts they make keep their width, length and pace on screen)
        let (c, r) = Camera.laid(col, row, lanes)
        let lane = c + r
        if lane % 3 == 0 {
            let density = grid.density
            let band = vnoise(Float(lane) * 0.042 / density + time * 0.025, 3.7)
            var inten = max(0, band - 0.56) / 0.44
            inten *= smooth(firstEye.cy + 8 * density, firstEye.cy - 14 * density, Float(r))
            if inten > 0.04 {
                let shift = Int(time * 1.3 * density)
                if hash01(lane, floorDiv(r - shift, max(Int((4 * density).rounded()), 1))) < 0.5 {
                    return (ch("/"), V3(0.30, 0.37, 0.52) * (0.22 + 0.7 * inten))
                }
            }
        }
        return (0, .zero)
    }

    func resolve(_ buf: CellBuffer, _ c: Int, _ r: Int, t time: Float, lit: ShadowMap) -> Bool {
        let i = r * grid.cols + c
        switch buf.mat[i] {
        case Mat.empty:
            (buf.glyph[i], buf.color[i]) = background(c, r, time)
            return false

        case Mat.sand:
            var (g, col) = sand(buf, c, r, i, time, lit)
            if g == 0 { (g, col) = background(c, r, time) }
            buf.glyph[i] = g
            buf.color[i] = col
            return false

        case Mat.arm:
            let l = buf.lum[i]
            let e = buf.rim(c, r)
            if e.edge {
                let p = buf.par[i]
                let g: UInt8
                if abs(e.gx) + abs(e.gy) < 0.5 {
                    g = strokeGlyph(p.y, p.z)
                } else {
                    g = rimGlyph(e.gx, e.gy, round: false)
                }
                let lb = max(l, 0.17)
                buf.glyph[i] = g
                buf.color[i] = lerp(Anemone.dimTint, Anemone.tipTint, smooth(0.15, 0.7, lb)) * (0.3 + 0.7 * lb)
                return true
            }
            if l < 0.09 {
                buf.glyph[i] = 0
                buf.color[i] = .zero
                return false
            }
            let k = min(Int(pow(l, 0.8) * Float(Anemone.ramp.count)), Anemone.ramp.count - 1)
            buf.glyph[i] = Anemone.ramp[k]
            buf.color[i] = lerp(Anemone.dimTint, Anemone.tipTint, smooth(0.1, 0.65, l)) * (0.3 + 0.72 * l)
            return true

        case Mat.fan:
            return fan(buf, i)

        default:
            return false
        }
    }
}
