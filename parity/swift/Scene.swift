import Foundation
import simd

/// Everything in the water, and the pass that turns it into characters.
final class ReefScene {
    let cols: Int
    let rows: Int
    let buf: CellBuffer
    private(set) var cam = Camera()
    private(set) var time: Float = 0
    var showHUD = true
    /// How far down the fish swims, 0...1: 0 is all the way to the sand,
    /// 1 keeps it at the top of its range.
    var lowest: Float {
        get { bounds.lowest }
        set { bounds.lowest = clampf(newValue, 0, 1) }
    }

    var showFish = true
    var showCrab = true
    /// shown in place of the status line
    var hudText: String?
    /// Set to keep a list of what could be heard, for putting sound to a recording: when, what,
    /// how hard and where across the screen (-1...1).
    var keepsCues = false
    private(set) var cues: [(time: Float, kind: Crab.Stir.Kind, force: Float, pan: Float)] = []

    let fish = Fish()
    let crab: Crab
    let anemone: Anemone
    let seabed: Seabed
    private(set) var charCount = 0

    /// rgb + glyph index (0 = nothing, otherwise ASCII code - 32), one per cell
    private(set) var cells: [UInt8]
    /// soft light around the characters, rgba per cell
    private(set) var glow: [UInt8]

    private struct Snow { var p: V3; var ph: Float; var sp: Float; var drift: Float }
    private struct Bubble { var p: V3; var v: Float; var ph: Float; var size: Float; var delay: Float }
    /// Sand off the bottom: fine silt that hangs in the water, and grains that drop straight back.
    private struct Silt { var p: V3; var v: V3; var age: Float; var life: Float; var grain: Bool }
    private struct Coral { var segs: [(a: V3, b: V3)]; var tips: [V3]; var ph: Float; var tint: V3; var foot: Float }

    private var rng: RNG
    private var snow: [Snow] = []
    private var bubbles: [Bubble] = []
    private var silt: [Silt] = []
    private var corals: [Coral] = []
    private var nextBurst: Float = 5
    private var acc: Float = 0
    private let visW: Float
    private let visH: Float
    private let topY: Float
    private var bounds: SwimBounds
    private var ground: CrabGround
    private var crabRng: RNG
    private var glowA: [V3]
    private var glowB: [V3]

    /// `crabOnly`: bare sand and the crab close up, to look at it.
    init(cols: Int, rows: Int, cellAspect: Float, seed: UInt64, crabOnly: Bool = false) {
        self.cols = max(cols, 8)
        self.rows = max(rows, 4)
        buf = CellBuffer(cols: self.cols, rows: self.rows)
        rng = RNG(seed)
        cells = [UInt8](repeating: 0, count: self.cols * self.rows * 4)
        glow = [UInt8](repeating: 0, count: self.cols * self.rows * 4)
        glowA = [V3](repeating: .zero, count: self.cols * self.rows)
        glowB = glowA

        // Fit the view: a landscape screen shows more water to the sides,
        // a portrait one more water above.
        let gridAspect = Float(self.cols) / (Float(self.rows) * cellAspect)
        let landscape = gridAspect >= 2.5 / 2.35
        let zoom: Float = crabOnly ? 2.0 : 1
        if landscape {
            visH = 2.35 / zoom
            visW = visH * gridAspect
        } else {
            visW = 2.5 / zoom
            visH = visW / gridAspect
        }
        let horizon: Float = crabOnly ? (landscape ? 0.3 : 0.42) : (landscape ? 0.69 : 0.74)
        cam.aspect = cellAspect
        cam.focal = Float(self.rows) * cam.pos.z / visH
        cam.cx = Float(self.cols) / 2
        cam.cy = Float(self.rows) * horizon
        topY = cam.pos.y + horizon * visH

        let rx = clampf(visW * 0.24, 0.7, 1.1)
        seabed = Seabed(rx: rx, rz: 0.7, seed: seed, bare: crabOnly)
        anemone = Anemone(on: seabed, count: crabOnly ? 0 : Int(36 * rx / 0.9), rng: &rng)
        bounds = SwimBounds(
            seabed: seabed,
            halfW: min(visW * 0.5, 3.8), top: min(topY, 3.6), eye: cam.pos,
            yLo: 0.30, zLo: -0.7, zHi: 1.1, home: rx, homeZ: anemone.rz)

        // as near as it comes, its feet are on the bottom row of the grid
        let rowsBelow = max(Float(self.rows) - cam.cy - 0.5, 1)
        let zFront = clampf(cam.pos.z - 0.48 * cam.focal / rowsBelow - 0.05, 1.1, 2.0)
        ground = CrabGround(
            seabed: seabed, halfW: min(visW * 0.5, 3.8), eye: cam.pos, zBack: -1.7, zFront: zFront, home: rx, homeZ: anemone.rz)
        // its own dice, so the fish swims the way it did before there was a crab
        crabRng = RNG(seed ^ 0xC4AB)
        if crabOnly {
            ground.stage = V3(0, 0, 1.3)
            showFish = false
        }
        crab = Crab(at: crabOnly ? ground.stage! : V3(-0.8 * ground.reach(-1.1), 0, -1.1), ground: ground)

        for _ in 0..<Int(70 * max(visW, visH) / 2.7) {
            snow.append(Snow(
                p: V3(rng.range(-visW, visW), rng.range(0.05, topY + 0.3), rng.range(-3, 3.2)),
                ph: rng.range(0, TAU), sp: rng.range(0.4, 1.6), drift: rng.range(0.6, 1.4)))
        }

        // a few sea fans beside the anemone
        let spots: [Float] = crabOnly ? [] : (landscape ? [-1.0, 1.0, -1.75] : [-1.0, 1.0])
        for side in spots {
            let x = side * (rx + rng.range(0.45, 0.8))
            if abs(x) > visW * 0.5 + 0.2 { continue }
            let footZ = rng.range(-0.3, 0.3)
            let foot = V3(x, seabed.height(x, footZ), footZ)
            corals.append(makeCoral(at: foot, height: rng.range(0.42, 0.66)))
            ground.posts.append(foot)
        }

        fish.pos = V3(rx * 0.9, 1.5, 0.6)
        // let the arms settle before the first frame
        for _ in 0..<90 { tick(1 / 60) }
    }

    private func makeCoral(at base: V3, height: Float) -> Coral {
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
        return c
    }

    // MARK: simulation

    func advance(_ dt: Float) {
        acc += min(max(dt, 0), 0.1)
        let h: Float = 1 / 60
        while acc >= h {
            acc -= h
            tick(h)
        }
    }

    private func tick(_ h: Float) {
        time += h
        var movers: [Mover] = []
        if showFish {
            bounds.crab = showCrab ? crab.pos : nil
            bounds.crabClawsUp = showCrab && crab.rear > 0.5
            fish.update(dt: h, t: time, rng: &rng, bounds: bounds)
            movers.append(fish)
        }
        if showCrab {
            crab.update(dt: h, t: time, rng: &crabRng, ground: ground, fish: showFish ? fish : nil)
            movers.append(crab)
            for s in crab.takeStirs() {
                if keepsCues {
                    cues.append((time, s.kind, s.force, clampf(cam.project(s.at).x / Float(cols) * 2 - 1, -1, 1)))
                }
                stir(s)
            }
        }
        anemone.step(dt: h, t: time, movers: movers)
        seabed.relax(h)
        settleSilt(h)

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
            var o = V3(rng.range(-bounds.halfW, bounds.halfW) * 0.9, 0.05, rng.range(-0.6, 1.4))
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

    /// The sand gives where it is dug into, and what was lying loose on it goes up into the water.
    private func stir(_ s: Crab.Stir) {
        guard s.kind != .snap, seabed.bare || seabed.spread(s.at.x, s.at.z) > 1.05 else { return }
        var force = s.force
        if s.kind == .step {
            // only a foot coming down at a run raises anything, and not every one
            guard force > 0.33, crabRng.uni() < 0.35 else { return }
            force = 0.15 + 0.3 * force
        }
        let dig = s.kind == .dig
        if dig { seabed.press(s.at.x, s.at.z, radius: 0.055, depth: 0.014) }
        func fling(_ up: Float, _ out: Float, life: Float, grain: Bool) {
            guard silt.count < 400 else { return }
            let a = crabRng.range(0, TAU), away = V3(cos(a), 0, sin(a))
            silt.append(Silt(p: s.at + away * crabRng.range(0, 0.03) + V3(0, 0.012, 0),
                             v: away * out + V3(0, up, 0), age: 0, life: life, grain: grain))
        }
        let much = 0.4 + 0.6 * force
        for _ in 0..<Int(3 + 13 * force) {
            fling(crabRng.range(0.02, 0.12) * much, crabRng.range(0.04, 0.22) * much,
                  life: crabRng.range(2, 4.5), grain: false)
        }
        if dig {
            for _ in 0..<5 { fling(crabRng.range(0.15, 0.3), crabRng.range(0.04, 0.16), life: 3, grain: true) }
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

    func render() {
        // the eye drifts a little, enough for the layers to slide over each other
        cam.pos.x = seabed.bare ? 0 : 0.22 * sin(time * 0.045)
        cam.pos.y = 0.45 + 0.03 * sin(time * 0.037)

        buf.clear()
        drawSeabed()
        anemone.draw(buf, cam)
        if showFish { fish.draw(buf, cam, time: time) }
        if showCrab { crab.draw(buf, cam, time: time) }
        drawCorals()
        drawParticles()
        resolve()
        if showHUD { drawHUD() }
        pack()
    }

    /// Where a point of a sea fan is now. It sways with the water and, like
    /// the arms of the anemone, goes along with the water the fish drags
    /// past. The higher up the fan, the more it gives; the foot stays put.
    @inline(__always) private func swayed(_ p: V3, _ c: Coral) -> V3 {
        let up = p.y - c.foot
        let q = p + V3(0.05 * up * sin(time * 0.6 + c.ph + up * 2), 0, 0)
        guard showFish else { return q }
        let near = exp(-simd_length_squared(p - fish.pos) / 0.2)
        return q + fish.vel * (near * 0.5 * up)
    }

    private func drawCorals() {
        for c in corals {
            for s in c.segs {
                let a = cam.project(swayed(s.a, c))
                let b = cam.project(swayed(s.b, c))
                let lit = (0.35 + 0.9 * (s.b.y - c.foot)) * fog(b.z)
                buf.stroke(a, b, c.tint * min(lit, 0.85))
            }
            for (i, t) in c.tips.enumerated() {
                let p = cam.project(swayed(t, c) + V3(0, 0.02, 0))
                let lit = min((0.5 + 0.9 * (t.y - c.foot)) * fog(p.z), 1)
                buf.plot(V3(p.x, p.y, p.z - 0.01), i % 3 == 0 ? ch("o") : ch("*"), c.tint * lit)
            }
        }
    }

    /// The seabed, column by column from the eye outwards: each step fills the rows it rises above the last.
    private func drawSeabed() {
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
                d += max(0.03, d * 0.015)
            }
        }
    }

    /// Sand at a cell of the seabed: light drifting over it, slopes lit from the left, ripple marks up close.
    private func sand(_ c: Int, _ r: Int, _ i: Int) -> (UInt8, V3) {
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
        let fade = smooth(12.5, 7.5, zd)
        if fade <= 0 { return (0, .zero) }
        // the lit lip of a dune, where the sand behind it is a good way further off
        // (on level ground the row above is `down / (down - 1)` times as far away)
        let down = Float(r) + 0.5 - cam.cy
        let lip = r > 0 && down > 1.6 && zd < 7 && buf.mat[i - cols] == Mat.sand
            && buf.depth[i - cols] > zd * down / (down - 1) * 1.25 + 0.3
        guard c & 1 == 0 || lip else { return (0, .zero) }
        var b = 0.4 + 0.6 * vnoise(p.x * 1.25 + time * 0.07, p.z * 1.25 - time * 0.05)
        b *= clampf(0.62 + 4.5 * (0.7 * sx - 0.45 * sz), 0.12, 1.5)
        if lip { b = max(b, 0.7) * 1.25 }
        b *= 1 + 0.35 * sin(p.z * 11 + 4 * vnoise(p.x * 0.7, p.z * 0.7)) * smooth(6.5, 3.5, zd)
        b *= fade
        // it is dark under the anemone
        if !seabed.bare {
            let ex = p.x / (anemone.rx * 1.25), ez = p.z / 1.0
            b *= 0.15 + 0.85 * smooth(0.45, 1.25, (ex * ex + ez * ez).squareRoot())
        }
        if showCrab {
            let dx = p.x - crab.pos.x, dz = (p.z - crab.pos.z) * 1.3
            b *= 0.2 + 0.8 * smooth(0.12, 0.42, (dx * dx + dz * dz).squareRoot())
        }
        if b <= 0.1 { return (0, .zero) }
        return (b > 0.52 ? ch(":") : ch("."), V3(0.56, 0.58, 0.68) * (0.3 + 0.55 * min(b, 1.3)))
    }

    private func drawParticles() {
        let blue = rgb(104, 160, 250)
        for s in snow {
            let p = cam.project(s.p)
            if p.z < 0.6 { continue }
            let w = 0.5 + 0.5 * sin(time * s.sp + s.ph)
            let b = 0.3 + 0.7 * w * w
            let g: UInt8 = b < 0.5 ? ch(".") : (b < 0.8 ? ch("+") : ch("*"))
            buf.plot(p, g, blue * (b * (0.45 + 0.55 * fog(p.z))))
        }
        let dust = rgb(226, 204, 164)
        for s in silt {
            let p = cam.project(s.p)
            if p.z < 0.6 { continue }
            if s.grain {
                buf.plot(p, s.v.y > 0 ? ch("'") : ch(","), dust * (0.9 * fog(p.z)))
                continue
            }
            // thick at first and hiding what is behind it; thinned out, it only shows against the sand and the water
            let f = 1 - s.age / s.life
            if f < 0.5 {
                guard p.x >= 0, p.y >= 0, p.x < Float(cols), p.y < Float(rows) else { continue }
                let m = buf.mat[Int(p.y) * cols + Int(p.x)]
                if m != Mat.empty && m != Mat.sand && m != Mat.direct { continue }
            }
            buf.plot(p, f > 0.5 ? ch(":") : ch("."), dust * ((0.4 + 0.6 * f) * fog(p.z)))
        }
        let pale = rgb(170, 214, 255)
        for b in bubbles where b.delay <= 0 {
            let p = cam.project(b.p)
            if p.z < 0.6 { continue }
            let g: UInt8 = b.size < 0.4 ? ch(".") : (b.size < 0.75 ? ch("o") : ch("O"))
            buf.plot(p, g, pale * (0.85 * fog(p.z)))
        }
    }

    /// What shows through where nothing was drawn: shafts of light.
    @inline(__always) private func background(_ c: Int, _ r: Int) -> (UInt8, V3) {
        // light falls in slanted lanes; the dashes on a lane creep downwards
        let lane = c + r
        if lane % 3 == 0 {
            let band = vnoise(Float(lane) * 0.042 + time * 0.025, 3.7)
            var inten = max(0, band - 0.56) / 0.44
            inten *= smooth(cam.cy + 8, cam.cy - 14, Float(r))
            if inten > 0.04 {
                let shift = Int(time * 1.3)
                if hash01(lane, (r - shift) >> 2) < 0.5 {
                    return (ch("/"), V3(0.30, 0.37, 0.52) * (0.22 + 0.7 * inten))
                }
            }
        }
        return (0, .zero)
    }

    private func resolve() {
        var n = 0
        let armN = Float(Anemone.ramp.count)
        let bodyN = Float(Fish.ramp.count)
        for r in 0..<rows {
            for c in 0..<cols {
                let i = r * cols + c
                switch buf.mat[i] {
                case Mat.empty:
                    let (g, col) = background(c, r)
                    buf.glyph[i] = g
                    buf.color[i] = col

                case Mat.sand:
                    var (g, col) = sand(c, r, i)
                    if g == 0 { (g, col) = background(c, r) }
                    buf.glyph[i] = g
                    buf.color[i] = col

                case Mat.direct:
                    n += 1

                case Mat.body:
                    n += 1
                    let l = buf.lum[i]
                    let (base, mark) = Fish.skin(buf.par[i])
                    if mark == 3 {
                        // the dark edge of a bar
                        buf.glyph[i] = ch("|")
                        buf.color[i] = base * (0.45 + 0.5 * l)
                        continue
                    }
                    if mark == 4 {
                        buf.glyph[i] = ch("_")
                        buf.color[i] = base * (0.5 + 0.5 * l)
                        continue
                    }
                    if mark == 2 {
                        buf.glyph[i] = ch("@")
                        buf.color[i] = base
                        continue
                    }
                    if mark == 1 {
                        buf.glyph[i] = ch("0")
                        buf.color[i] = base * min(1, 0.6 + 0.6 * l)
                        continue
                    }
                    let e = buf.rim(c, r)
                    if e.edge && l < 0.5 {
                        buf.glyph[i] = rimGlyph(e.gx, e.gy, round: true)
                        buf.color[i] = base * (0.3 + 0.6 * l)
                    } else {
                        let k = min(Int(pow(l, 0.85) * bodyN), Fish.ramp.count - 1)
                        buf.glyph[i] = Fish.ramp[k]
                        buf.color[i] = base * (0.36 + 0.7 * l)
                    }

                case Mat.shell, Mat.limb:
                    n += 1
                    (buf.glyph[i], buf.color[i]) = crabCell(c, r)

                case Mat.arm:
                    let l = buf.lum[i]
                    let e = buf.rim(c, r)
                    if e.edge {
                        n += 1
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
                    } else if l < 0.09 {
                        buf.glyph[i] = 0
                        buf.color[i] = .zero
                    } else {
                        n += 1
                        let k = min(Int(pow(l, 0.8) * armN), Anemone.ramp.count - 1)
                        buf.glyph[i] = Anemone.ramp[k]
                        buf.color[i] = lerp(Anemone.dimTint, Anemone.tipTint, smooth(0.1, 0.65, l)) * (0.3 + 0.72 * l)
                    }

                default:
                    break
                }
            }
        }
        charCount = n
    }

    private func crabCell(_ c: Int, _ r: Int) -> (UInt8, V3) {
        let b = buf
        let i = r * cols + c
        let l = b.lum[i], p = b.par[i]
        let fill = Crab.ramp[min(Int(pow(l, 0.85) * Float(Crab.ramp.count)), Crab.ramp.count - 1)]
        if b.mat[i] == Mat.limb {
            let base = Crab.limbColor(p.x)
            let e = b.rim(c, r)
            if p.x < 2 && !crab.outlinedLegs {
                // a leg is a bundle of strokes that run along it, darker at its edges
                return (strokeGlyph(p.y, p.z), base * ((0.42 + 0.58 * l) * (e.edge ? 0.5 : 1)))
            }
            if e.edge { return (rimGlyph(e.gx, e.gy, round: true), base * (0.42 + 0.58 * l)) }
            return (fill, base * (0.4 + 0.66 * l))
        }
        let eye = b.oid[i] != Crab.shellOid
        let (base, mark) = crab.skin(p, eye: eye)
        if mark == 2 { return (ch("@"), base) }
        if eye { return (ch("0"), base * min(1, 0.55 + 0.6 * l)) }
        let e = b.rim(c, r)
        // only the sides get an outline: the shell is a few rows high
        if e.edge && abs(e.gx) > abs(e.gy) { return (e.gx > 0 ? ch("(") : ch(")"), base * (0.4 + 0.6 * l)) }
        return (fill, base * (0.4 + 0.66 * l))
    }

    private func drawHUD() {
        guard rows > 24, cols > 60 else { return }
        let text = hudText ?? (showFish
            ? String(format: "tail %.1f Hz   speed %.2f   chars %d", fish.hz, fish.speed, charCount)
            : "chars \(charCount)")
        let row = 2
        var col = 4
        let tint = V3(0.50, 0.55, 0.63)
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
        blurH(&glowA, &glowB, 3)
        blurH(&glowB, &glowA, 2)
        blurV(&glowA, &glowB, 1)
        blurV(&glowB, &glowA, 1)
        for i in 0..<n {
            let c = glowA[i]
            glow[i * 4] = UInt8(clamp01(c.x) * 255)
            glow[i * 4 + 1] = UInt8(clamp01(c.y) * 255)
            glow[i * 4 + 2] = UInt8(clamp01(c.z) * 255)
            glow[i * 4 + 3] = 255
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
                sum += src[o + min(c + rad + 1, cols - 1)] - src[o + max(c - rad, 0)]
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
                sum += src[min(r + rad + 1, rows - 1) * cols + c] - src[max(r - rad, 0) * cols + c]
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
