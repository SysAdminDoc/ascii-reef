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

    let fish = Fish()
    let anemone: Anemone
    private(set) var charCount = 0

    /// rgb + glyph index (0 = nothing, otherwise ASCII code - 32), one per cell
    private(set) var cells: [UInt8]
    /// soft light around the characters, rgba per cell
    private(set) var glow: [UInt8]

    private struct Snow { var p: V3; var ph: Float; var sp: Float; var drift: Float }
    private struct Bubble { var p: V3; var v: Float; var ph: Float; var size: Float; var delay: Float }
    private struct Coral { var segs: [(a: V3, b: V3)]; var tips: [V3]; var ph: Float; var tint: V3 }

    private var rng: RNG
    private var snow: [Snow] = []
    private var bubbles: [Bubble] = []
    private var corals: [Coral] = []
    private var nextBurst: Float = 5
    private var acc: Float = 0
    private let visW: Float
    private let visH: Float
    private let topY: Float
    private var bounds: SwimBounds
    private var glowA: [V3]
    private var glowB: [V3]

    init(cols: Int, rows: Int, cellAspect: Float, seed: UInt64) {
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
        if landscape {
            visH = 2.35
            visW = visH * gridAspect
        } else {
            visW = 2.5
            visH = visW / gridAspect
        }
        let horizon: Float = landscape ? 0.69 : 0.74
        cam.aspect = cellAspect
        cam.focal = Float(self.rows) * cam.pos.z / visH
        cam.cx = Float(self.cols) / 2
        cam.cy = Float(self.rows) * horizon
        topY = cam.pos.y + horizon * visH

        let rx = clampf(visW * 0.24, 0.7, 1.1)
        anemone = Anemone(rx: rx, rz: 0.7, count: Int(36 * rx / 0.9), rng: &rng)
        bounds = SwimBounds(
            halfW: min(visW * 0.5, 3.8), top: min(topY, 3.6), eye: cam.pos,
            yLo: 0.30, zLo: -0.7, zHi: 1.1, home: rx, homeZ: anemone.rz)

        for _ in 0..<Int(70 * max(visW, visH) / 2.7) {
            snow.append(Snow(
                p: V3(rng.range(-visW, visW), rng.range(0.05, topY + 0.3), rng.range(-3, 3.2)),
                ph: rng.range(0, TAU), sp: rng.range(0.4, 1.6), drift: rng.range(0.6, 1.4)))
        }

        // a few sea fans beside the anemone
        let spots: [Float] = landscape ? [-1.0, 1.0, -1.75] : [-1.0, 1.0]
        for side in spots {
            let x = side * (rx + rng.range(0.45, 0.8))
            if abs(x) > visW * 0.5 + 0.2 { continue }
            corals.append(makeCoral(at: V3(x, 0, rng.range(-0.3, 0.3)), height: rng.range(0.42, 0.66)))
        }

        fish.pos = V3(rx * 0.9, 1.5, 0.6)
        // let the arms settle before the first frame
        for _ in 0..<90 { tick(1 / 60) }
    }

    private func makeCoral(at base: V3, height: Float) -> Coral {
        var c = Coral(segs: [], tips: [], ph: rng.range(0, TAU),
                      tint: lerp(rgb(226, 62, 84), rgb(236, 96, 60), rng.uni()))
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
        fish.update(dt: h, t: time, rng: &rng, bounds: bounds)
        anemone.step(dt: h, t: time, fish: fish)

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
            let o = V3(rng.range(-bounds.halfW, bounds.halfW) * 0.9, 0.05, rng.range(-0.6, 1.4))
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

    // MARK: drawing

    func render() {
        // the eye drifts a little, enough for the layers to slide over each other
        cam.pos.x = 0.22 * sin(time * 0.045)
        cam.pos.y = 0.45 + 0.03 * sin(time * 0.037)

        buf.clear()
        anemone.draw(buf, cam)
        fish.draw(buf, cam, time: time)
        drawCorals()
        drawParticles()
        resolve()
        if showHUD { drawHUD() }
        pack()
    }

    /// Where a point of a sea fan is now. It sways with the water and, like
    /// the arms of the anemone, goes along with the water the fish drags
    /// past. The higher up the fan, the more it gives; the foot stays put.
    @inline(__always) private func swayed(_ p: V3, _ ph: Float) -> V3 {
        let near = exp(-simd_length_squared(p - fish.pos) / 0.2)
        return p + V3(0.05 * p.y * sin(time * 0.6 + ph + p.y * 2), 0, 0) + fish.vel * (near * 0.5 * p.y)
    }

    private func drawCorals() {
        for c in corals {
            for s in c.segs {
                let a = cam.project(swayed(s.a, c.ph))
                let b = cam.project(swayed(s.b, c.ph))
                let lit = (0.35 + 0.9 * s.b.y) * fog(b.z)
                buf.stroke(a, b, c.tint * min(lit, 0.85))
            }
            for (i, t) in c.tips.enumerated() {
                let p = cam.project(swayed(t, c.ph) + V3(0, 0.02, 0))
                let lit = min((0.5 + 0.9 * t.y) * fog(p.z), 1)
                buf.plot(V3(p.x, p.y, p.z - 0.01), i % 3 == 0 ? ch("o") : ch("*"), c.tint * lit)
            }
        }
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
        let pale = rgb(170, 214, 255)
        for b in bubbles where b.delay <= 0 {
            let p = cam.project(b.p)
            if p.z < 0.6 { continue }
            let g: UInt8 = b.size < 0.4 ? ch(".") : (b.size < 0.75 ? ch("o") : ch("O"))
            buf.plot(p, g, pale * (0.85 * fog(p.z)))
        }
    }

    /// What shows through where nothing was drawn: shafts of light and the
    /// dotted sand.
    @inline(__always) private func background(_ c: Int, _ r: Int) -> (UInt8, V3) {
        let dr = Float(r) + 0.5 - cam.cy
        if dr > 0.6 && c & 1 == 0 {
            let zd = cam.focal * cam.pos.y / dr
            if zd < 24 {
                let wx = cam.pos.x + (Float(c) + 0.5 - cam.cx) / (cam.focal * cam.aspect) * zd
                let wz = cam.pos.z - zd
                var b = 0.2 + 0.8 * vnoise(wx * 1.25 + time * 0.07, wz * 1.25 - time * 0.05)
                b *= smooth(24, 8, zd)
                // it is dark under the anemone
                let ex = wx / (anemone.rx * 1.25), ez = wz / 1.0
                b *= 0.15 + 0.85 * smooth(0.45, 1.25, (ex * ex + ez * ez).squareRoot())
                if b > 0.1 {
                    let g: UInt8 = b > 0.52 ? ch(":") : ch(".")
                    return (g, V3(0.56, 0.58, 0.68) * (0.3 + 0.55 * b))
                }
            }
        }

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

    private func drawHUD() {
        guard rows > 24, cols > 60 else { return }
        let text = String(format: "tail %.1f Hz   speed %.2f   chars %d", fish.hz, fish.speed, charCount)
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
