import Foundation
#if canImport(simd)
import simd
#endif

/// Open water seen from its floor: the eye lies on the sand and looks up. Whoever swims passes over it, and over them
/// is the surface: the sky and the sun seen through its waves, and the sun's light coming down in rays.
final class Surface: Habitat {
    static let place = Place(
        key: "surface", title: "Surface",
        about: "Open water seen from its floor, looking up: the sun through the waves, its light coming down in rays.",
        hasFloor: false,
        knobs: [
            Place.Knob(key: "tilt", title: "Camera angle",
                       about: "How far from straight up the eye looks: at 0° it lies on its back under the surface.",
                       range: 0...55, usual: 25, step: 1, unit: .degrees),
            Place.Knob(key: "sunside", title: "Sun side",
                       about: "How far from straight overhead the sun stands to the right of where the eye looks, or below "
                           + "0° to the left: past 90° it has set.",
                       range: -95...95, usual: 44.4, step: 0.1, unit: .degrees),
            Place.Knob(key: "sunahead", title: "Sun ahead",
                       about: "How far from straight overhead the sun stands ahead, the way the eye looks, or below 0° "
                           + "behind it: past 90° it has set.",
                       range: -95...95, usual: 15.7, step: 0.1, unit: .degrees),
            Place.Knob(key: "waves", title: "Waves",
                       about: "How rough the sea is next to the usual: at the least it is all but flat.",
                       range: -1...2, usual: -0.45, step: 0.05, unit: .percent),
            Place.Knob(key: "style", title: "Drawn as",
                       about: "How the surface is drawn: in half-tones with no lines, its humps outlined, only their rims "
                           + "that face the sun, or with white caps on the tops of the waves.",
                       choice: [("halftones", "Half-tones"), ("outlines", "Outlines"), ("crests", "Crests"),
                                ("whitecaps", "White caps")]),
            Place.Knob(key: "hue", title: "Water hue",
                       about: "Which way the water's blues are turned: towards turquoise and green below 0°, towards violet above it. "
                           + "The sun keeps its own colour.",
                       range: -70...50, usual: -2, step: 1, unit: .degrees),
            Place.Knob(key: "vivid", title: "Colour",
                       about: "How strong the colours of the water and the sun are next to the usual: at the least it is all "
                           + "greys, as by moonlight.",
                       range: -1...0.5, usual: 0.4, step: 0.05, unit: .percent),
            Place.Knob(key: "bright", title: "Brightness",
                       about: "How bright the water, its glints and the sun are next to the usual; the animals keep theirs.",
                       range: -0.8...0.3, usual: -0.15, step: 0.05, unit: .percent),
        ])

    let seabed: Seabed
    var cam = Camera()
    var firstEye = Camera()
    var flight = Flight()
    var movers: [Mover] = []
    /// the floor is behind the eye
    let walkable = false
    private static let backdrop = (top: V3(0.006, 0.046, 0.104), deep: V3(0.014, 0.018, 0.080))
    private(set) var water = Surface.backdrop
    /// the sun as it is under the water, its rays bent towards straight down
    private(set) var light: Light

    /// One train of waves on the surface: how many radians a unit across and a unit of depth, how fast it runs, how
    /// steep it is each way, how much it humps the surface, and where in its run it began.
    private struct Wave {
        var kx: Float, kz: Float
        var speed: Float
        var sx: Float, sz: Float
        var hump: Float
        var phase: Float
    }

    private struct Speck { var p: V3; var ph: Float; var sp: Float }

    private let grid: Grid
    /// how far over the floor the lowest and the highest of the animals swim, and the surface lies
    private static let low: Float = 3.0, high: Float = 5.2, top: Float = 7.6
    /// the height the room is measured at, and the point the eye looks at however it is tilted: the middle of the room
    private static let middle: Float = low + 0.25 * (high - low)
    private static let centre = V3(0, middle, 0)
    /// how far the picture goes to either side and up or down, a unit before the eye
    private let tanH: Float, tanV: Float
    /// half the room, across and in depth
    private let wide: Float, deep: Float
    private let waves: [Wave]
    /// water to air
    private static let eta: Float = 1.333

    /// how far from straight up the eye looks, and from straight overhead the sun stands in the sky; how rough the
    /// sea is, 1 the usual: the place's knobs, turned while it runs
    private var tilt: Float
    private var sunSide: Float
    private var sunAhead: Float
    /// how much of the day is left, 1 until the sun is low and 0 once it has set, and how low it stands, 0 to 1
    private var day: Float = 1
    private var low: Float = 0
    /// What the air leaves of the sun's light on its way down, next to what it leaves at noon: its colour, and how
    /// strong it still looks; the colour of the glow round it; and what the sky's own light is tinted with at dusk.
    private var sunTint = V3(repeating: 1), sunPower: Float = 1
    private var glowTint = V3(repeating: 1)
    private var duskTint = V3(repeating: 1)
    /// for each cell, how much of its light is the sun's and its glow's, not the sky's
    private var warmth: [Float]
    private var rough: Float = 1
    /// which of its styles the surface is drawn as: 0 outlines, 1 crests, 2 half-tones, 3 white caps
    private var style = 2
    /// how bright all the place draws is, 1 the usual
    private var gain: Float = 1
    /// how far the water's hues are turned, and how strong every colour is, 1 the usual: two more of its knobs
    private var turn: Float = 0
    private var vivid: Float = 1
    /// the colours as those two leave them: the water's by its light, the sun's edge and core, what some of the
    /// scattered light leans to, a ray near the sun, further off and far from it, and a speck
    private var inks: [(light: Float, tint: V3)] = Surface.shades
    private var sunInk = (edge: Surface.sunEdge, core: Surface.sunCore)
    private var scatterInk = Surface.scatterTint
    private var rayInk = (near: Surface.rayNear, mid: Surface.rayMid, far: Surface.rayFar)
    private var speckInk = Surface.speck
    /// the eye has been tilted since the first frame: what is laid out by its cells is laid out anew
    private var tilted = false
    /// the way to the sun over the water, where its rays have not been bent yet
    private var sunAir = V3(0, 1, 0)

    private var specks: [Speck] = []
    /// for each cell, worked out once a frame: the light that comes through the surface there; how the surface is
    /// bent there, over 0 a hump, which gathers the light under it; and how much of the light the humps gathered lies
    /// along the cell's ray through the water
    private var shine: [Float]
    private var bent: [Float]
    private var beam: [Float]
    /// how far along the eye's way the surface is in each row; no surface in a row that looks below it
    private var reach: [Float]
    /// how much of the waves' slope the picture of the sky is bent by: in full, a calm sea already pulls the sun into
    /// streaks from one side of the picture to the other
    private static let lens: Float = 0.62
    /// how much of the sun's light the water takes from a ray in a unit
    private static let murk: Float = 0.16
    /// where in the picture the sun stands, in cells
    private var sun = SIMD2<Float>.zero
    /// what the animals keep of the sun's light from the water under them: how far from the sun each cell of it is
    /// reached, seen from the sun
    private let shade: CellBuffer
    private var sunEye = Camera()
    private static let shadeCells = 192

    init(grid: Grid, seed: UInt64, rng: inout RNG) {
        self.grid = grid
        let aspect = grid.aspect
        var across: Float = aspect >= 1 ? 0.46 * aspect : 0.46
        // on a very wide screen the sides would be pulled out of shape
        across = min(across, 1.05)
        tanH = across
        tanV = across / aspect
        seabed = Seabed(x: -24...24, z: -24...24, cell: 1) { _, _ in (-0.25, 0) }
        let cells = grid.cols * grid.rows
        shine = [Float](repeating: 0, count: cells)
        bent = shine
        beam = shine
        warmth = shine
        reach = [Float](repeating: 1, count: grid.rows)
        shade = CellBuffer(depths: Surface.shadeCells, rows: Surface.shadeCells)

        let knobs = Surface.place.knobs
        let usual = knobs[0].usual * .pi / 180
        tilt = usual
        sunSide = knobs[1].usual * .pi / 180
        sunAhead = knobs[2].usual * .pi / 180
        // the room is the picture at the usual tilt, at the height it is measured at
        wide = 0.95 * tanH * Surface.middle / cos(usual)
        deep = clampf(Surface.middle * (tan(usual) - tan(usual - atan(tanV))), 1.6, 4)

        cam.aspect = grid.cellAspect
        cam.focal = Float(grid.rows) / (2 * tanV)
        cam.cx = Float(grid.cols) / 2
        cam.cy = Float(grid.rows) / 2
        cam.hazeFrom = 4.8

        light = Light(sun: V3(0, 1, 0))

        // a swell that runs with the wind, and the chop on it, which runs every way
        let wind = rng.range(0, TAU)
        // many trains, no length a simple share of another: a few of them come round together and show as a pattern
        let lengths: [Float] = [7.3, 5.6, 4.37, 3.8, 3.07, 2.6, 2.13, 1.8, 1.43, 1.25, 0.9, 0.62]
        let steep: [Float] = [0.045, 0.055, 0.06, 0.065, 0.065, 0.07, 0.065, 0.065, 0.06, 0.055, 0.05, 0.045]
        // the humps are those of the longer waves: the short ones would break their edges into crumbs
        let humps: [Float] = [0.4, 0.6, 0.8, 0.9, 1, 1, 0.9, 0.8, 0.6, 0.4, 0.12, 0]
        var sum: Float = 0
        for k in lengths.indices { sum += pow(steep[k] * TAU / lengths[k] * humps[k], 2) / 2 }
        var all: [Wave] = []
        for (k, length) in lengths.enumerated() {
            let a = k < 3 ? wind + rng.range(-1.1, 1.1) : rng.range(0, TAU), n = TAU / length
            all.append(Wave(kx: n * cos(a), kz: n * sin(a), speed: (0.3 * n).squareRoot(), sx: steep[k] * cos(a),
                            sz: steep[k] * sin(a), hump: steep[k] * n * humps[k] / sum.squareRoot(), phase: rng.range(0, TAU)))
        }
        waves = all

        for _ in 0..<Int(clampf(7 * (wide + 2) * 7, 60, 420)) {
            specks.append(Speck(p: V3(rng.range(-wide - 2, wide + 2), rng.range(1.0, Surface.top - 0.4), rng.range(-9, 5)),
                                ph: rng.range(0, TAU), sp: rng.range(0.4, 1.6)))
        }
        aim()
        // as its knobs are until anyone turns them
        for k in knobs {
            if let word = k.words.first { set(k.key, to: word) } else { set(k.key, to: k.usual) }
        }
        look(0)
    }

    func set(_ knob: String, to value: Float) {
        guard value.isFinite else { return }
        switch knob {
        case "tilt":
            let a = clampf(value, 0, 55) * .pi / 180
            if a != tilt {
                tilt = a
                tilted = true
            }
        case "sunside", "sunahead":
            let a = clampf(value, -95, 95) * .pi / 180
            if knob == "sunside" ? a != sunSide : a != sunAhead {
                if knob == "sunside" { sunSide = a } else { sunAhead = a }
                aim()
            }
        case "waves":
            rough = max(1 + value, 0.04)
        case "hue":
            let a = clampf(value, -70, 50) * .pi / 180
            if a != turn {
                turn = a
                mix()
            }
        case "bright":
            gain = clampf(1 + value, 0.2, 1.3)
        case "vivid":
            let v = clampf(1 + value, 0, 1.5)
            if v != vivid {
                vivid = v
                mix()
            }
        default:
            break
        }
    }

    func set(_ knob: String, to word: String) {
        if knob == "style" { style = ["outlines", "crests", "halftones", "whitecaps"].firstIndex(of: word) ?? 2 }
    }

    /// The colours as the hue and colour knobs leave them. A hue is turned round the greys and kept half way to as
    /// light as it was: blue turned to green would else come out far brighter. The sun, the rays by it and the specks
    /// keep their hue.
    private func mix() {
        let grey = V3(0.3, 0.59, 0.11), axis = V3(repeating: 1 / Float(3).squareRoot())
        let c = cos(turn), s = sin(turn), strong = vivid
        func strength(_ v: V3) -> V3 {
            let l = simd_dot(v, grey)
            return pointwiseMax(lerp(V3(repeating: l), v, strong), .zero)
        }
        func turned(_ v: V3) -> V3 {
            let r = pointwiseMax(v * c + simd_cross(axis, v) * s + axis * (simd_dot(axis, v) * (1 - c)), .zero)
            let was = simd_dot(v, grey), now = simd_dot(r, grey)
            return strength(now > 1e-4 ? r * min((was / now).squareRoot(), 2) : r)
        }
        inks = Surface.shades.map { ($0.light, turned($0.tint)) }
        scatterInk = turned(Surface.scatterTint)
        // the sun, its edge more than its core, and the ray by it are of the colour the air has left the sun
        rayInk = (strength(Surface.rayNear * lerp(V3(repeating: 1), sunTint, 0.8)), turned(Surface.rayMid), turned(Surface.rayFar))
        sunInk = (strength(Surface.sunEdge * sunTint * sunTint), strength(Surface.sunCore * sunTint))
        speckInk = strength(Surface.speck)
        water = (turned(Surface.backdrop.top), turned(Surface.backdrop.deep))
    }

    /// The sun where the knob has it: over the water, and bent towards straight down under it; and the eye the
    /// animals' shadows are worked out with, which looks down along its light.
    private func aim() {
        // the two angles are how far from overhead it is and which way, as on a map of the sky with the zenith in its middle
        let zenith = min((sunSide * sunSide + sunAhead * sunAhead).squareRoot(), 1.75)
        let ahead = norm(V3(sunSide, 0, -sunAhead), V3(0, 0, -1))
        sunAir = ahead * sin(zenith) + V3(0, cos(zenith), 0)
        // once it has set its last light still comes down the way it did from the horizon, and fades
        let under = sin(min(zenith, .pi / 2)) / Surface.eta
        day = smooth(1.68, 1.43, zenith)
        low = smooth(0.95, 1.6, zenith)
        // How much air its light crosses, next to straight down (Kasten and Young, 1989), and what is left of red,
        // green and blue after the air's own scattering (as wavelength to the power -4.08), its haze and its ozone,
        // which takes orange: at noon all but white, then straw, orange, and a dull red on the horizon.
        let high = max(90 - zenith * 180 / .pi, 0)
        let air = 1 / (sin(high * .pi / 180) + 0.50572 * pow(high + 6.07995, -1.6364))
        let thick = V3(0.26, 0.30, 0.42)
        let left = V3(exp(-thick.x * (air - 1)), exp(-thick.y * (air - 1)), exp(-thick.z * (air - 1)))
        sunTint = left / max(left.x, 1e-6)
        // the eye makes much of little light: a sun a thousand times weaker is still a sun
        sunPower = pow(max(simd_dot(left, V3(0.3, 0.59, 0.11)), 1e-6), 0.22) * (0.25 + 0.75 * day)
        // the glow round it is the same light scattered once more by the haze: less red than the sun itself
        glowTint = V3(1, pow(sunTint.y, 0.6), pow(sunTint.z, 0.6))
        // after it has set the sky's own light is what the ozone leaves: blue, with a little violet
        duskTint = lerp(V3(repeating: 1), V3(0.62, 0.66, 1.0), 1 - day) * (0.45 + 0.55 * day)
        mix()
        light = Light(sun: ahead * under + V3(0, (1 - under * under).squareRoot(), 0))
        let fwd = -light.toward
        let right = norm(V3(1, 0, 0) - fwd * fwd.x, V3(0, 0, 1))
        let far: Float = 60, n = Float(Surface.shadeCells)
        // a cell of it for each sixteenth of a unit or so: everywhere an animal may be, and a little more
        let grain = (2 * max(wide, deep) + 2 * Room.leeway + 3) / n
        sunEye = Camera(pos: Surface.centre + light.toward * far, right: right, up: simd_cross(right, fwd), fwd: fwd,
                        focal: far / grain, aspect: 1, cx: n / 2, cy: n / 2)
    }

    func current(_ t: Float) -> V3 { V3(0.01 + 0.006 * sin(t * 0.17), 0, 0.004 * sin(t * 0.11)) }

    /// Where the eye lies on the floor to look at the middle of the room, tilted this far from straight up.
    private static func eye(_ tilt: Float) -> V3 { V3(0, 0, middle * tan(tilt)) }

    private(set) lazy var room: Room = {
        let depth = (-deep)...deep
        let rest = Surface.eye(Surface.place.knobs[0].usual * .pi / 180)
        return Room(hasFloor: false, depth: depth, floorDepth: depth, eye: rest, seabed: seabed, top: Surface.high,
                    halfWidth: wide, below: (Surface.low, Surface.top), walkHalfWidth: wide, walkEye: rest,
                    landmarks: [Landmark(.start(.water), at: V3(0.3 * wide, Surface.middle, 0))])
    }()

    func step(dt: Float, t: Float, rng: inout RNG) {
        let side = wide + 2
        let drift = current(t)
        for i in specks.indices {
            var p = specks[i].p
            p.x += (drift.x + 0.008 * sin(t * 0.2 + specks[i].ph)) * dt
            p.z += drift.z * dt
            // what is in the water sinks, slowly
            p.y -= (0.012 + 0.006 * sin(t * 0.31 + specks[i].ph * 2)) * dt
            if p.x > side { p.x -= 2 * side }
            if p.y < 1.0 { p.y = Surface.top - 0.4 }
            if p.z > 5 { p.z -= 14 } else if p.z < -9 { p.z += 14 }
            specks[i].p = p
        }
    }

    /// The eye lies where it sees the middle of the room at its tilt, looking up and towards lower z; it sways a
    /// little, and flies over the floor as far as it is asked to.
    func look(_ t: Float) {
        cam.right = V3(1, 0, 0)
        cam.up = V3(0, sin(tilt), cos(tilt))
        cam.fwd = V3(0, cos(tilt), -sin(tilt))
        let away = Surface.middle / cos(tilt)
        let by = flight.offset(t, perUnit: cam.focal * cam.aspect / away, down: .infinity, up: .infinity)
        cam.pos = Surface.eye(tilt) + cam.right * (0.22 * sin(t * 0.045) + by.x) + cam.up * (0.16 * sin(t * 0.037) + by.y)
        if tilted {
            firstEye = cam
            tilted = false
        }
    }

    func draw(_ buf: CellBuffer, t: Float, cast: (CellBuffer, Camera) -> Void, silt: (Camera) -> Void) {
        let ahead = max(simd_dot(light.toward, cam.fwd), 0.05)
        sun = SIMD2(cam.cx + simd_dot(light.toward, cam.right) / ahead * cam.focal * cam.aspect,
                    cam.cy - simd_dot(light.toward, cam.up) / ahead * cam.focal)
        lightUp(t)
        for i in 0..<shade.count { shade.depth[i] = .greatestFiniteMagnitude }
        cast(shade, sunEye)
        cast(buf, cam)
        let pale = speckInk
        for s in specks {
            let p = cam.project(s.p)
            if p.z < 0.9 { continue }
            let w = 0.5 + 0.5 * sin(t * s.sp + s.ph)
            let b = (0.25 + 0.75 * w * w) * (0.35 + 0.65 * cam.fog(p.z))
            buf.plot(p, b < 0.6 ? ch(".") : (b < 0.86 ? ch(":") : ch("+")), pale * (0.6 * b))
        }
    }

    // MARK: the surface

    /// For every cell, what its ray from the eye meets. It goes up to the surface, is bent by the wave it meets there,
    /// and what it then points at is what the cell shows: the sky, the glare round the sun, or the sun itself; where
    /// the wave is too steep for it to leave the water, the deep. And on its way up it crosses the sun's light, which
    /// each hump of the surface has gathered and each hollow spread: every point of the ray is lit through the place
    /// on the surface its own sunbeam came down through, and those places lie on one straight line, from over the eye
    /// to where the ray ends. The light along that line, weighed by how much of it the water lets back to the eye, is
    /// summed in one step for each train of waves, since along a straight line a wave is a sine.
    private func lightUp(_ t: Float) {
        let cols = grid.cols, rows = grid.rows, n = waves.count
        let du = 1 / (cam.focal * cam.aspect), dv = 1 / cam.focal
        let st = sin(tilt), ct = cos(tilt)
        let high = Surface.top - cam.pos.y
        let sunward = light.toward
        // where on the surface the sunbeam that reaches the eye came down through
        let overX = cam.pos.x + sunward.x * high / sunward.y, overZ = cam.pos.z + sunward.z * high / sunward.y
        var co0 = [Float](repeating: 0, count: n), si0 = co0
        for (k, w) in waves.enumerated() {
            let a = w.kx * overX + w.kz * overZ - w.speed * t + w.phase
            co0[k] = cos(a)
            si0[k] = sin(a)
        }
        var co = co0, si = co0, stepCos = co0, stepSin = co0
        for r in 0..<rows {
            let v = (cam.cy - Float(r) - 0.5) * dv
            // the ray of a cell is a unit along the eye's way, `u` across and `v` up: this high and this deep for it
            let up = ct + v * st, back = -st + v * ct
            let row = r * cols
            guard up > 0.06 else {
                reach[r] = 0
                for c in 0..<cols {
                    shine[row + c] = 0.035
                    warmth[row + c] = 0
                    bent[row + c] = -100
                    beam[row + c] = 0
                }
                continue
            }
            let far = high / up
            reach[r] = far
            let z = cam.pos.z + back * far, x0 = cam.pos.x + far * (0.5 - cam.cx) * du
            // a wave's run goes on by the same angle from each column to the next: it is turned, not worked out again
            for (k, w) in waves.enumerated() {
                let a = w.kx * x0 + w.kz * z - w.speed * t + w.phase
                co[k] = cos(a)
                si[k] = sin(a)
                let turn = w.kx * far * du
                stepCos[k] = cos(turn)
                stepSin[k] = sin(turn)
            }
            // how far the place its sunbeam came through moves for each unit along the ray
            let alongZ = back - sunward.z * up / sunward.y, alongX0 = -sunward.x * up / sunward.y
            for c in 0..<cols {
                let u = (Float(c) + 0.5 - cam.cx) * du
                let long = (u * u + up * up + back * back).squareRoot()
                let fade = Surface.murk * long, left = exp(-fade * far)
                let alongX = u + alongX0
                var hx: Float = 0, hz: Float = 0, hump: Float = 0, lit: Float = 0
                for k in 0..<n {
                    let w = waves[k]
                    hx += w.sx * co[k]
                    hz += w.sz * co[k]
                    hump += w.hump * si[k]
                    let b = w.kx * alongX + w.kz * alongZ
                    lit += w.hump * (left * (-fade * si[k] - b * co[k]) + fade * si0[k] + b * co0[k]) / (fade * fade + b * b)
                    let turned = si[k] * stepCos[k] + co[k] * stepSin[k]
                    co[k] = co[k] * stepCos[k] - si[k] * stepSin[k]
                    si[k] = turned
                }
                let bend = Surface.lens * rough
                (shine[row + c], warmth[row + c]) = through(V3(u, up, back) / long, hx * bend, hz * bend, far: far * long / high)
                bent[row + c] = hump
                beam[row + c] = lit * fade * rough * day
            }
        }
    }

    /// The light along one ray from the eye, where the surface slopes by `hx` and `hz`; `far`: how many times as far
    /// through the water as straight up.
    @inline(__always) private func through(_ ray: V3, _ hx: Float, _ hz: Float, far: Float) -> (Float, Float) {
        let face = V3(-hx, 1, -hz) / (1 + hx * hx + hz * hz).squareRoot()
        let ci = simd_dot(ray, face)
        let k = 1 - Surface.eta * Surface.eta * (1 - ci * ci)
        // it does not leave the water: the surface is a mirror there, and shows the deep
        guard k > 0 else { return (0.035, 0) }
        let out = ray * Surface.eta + face * (k.squareRoot() - Surface.eta * ci)
        let near = simd_dot(out, sunAir) - 1
        // the sky dims as the sun goes down, the glare round it less
        let sky = (0.15 + 0.2 * max(out.y, 0)) * (0.35 + 0.65 * day)
        // a low sun's glow lies wide along the horizon; the sun itself is as strong as the air has left it
        let glare = 0.95 * (1 + 0.9 * low) * exp(near / (0.16 + 0.2 * low)) * (0.7 + 0.3 * day) + 3.4 * exp(near / 0.0048) * sunPower
        // less of it comes through where it all but stays in the water, and the longer way down dims it
        let through = min(1, 2.6 * k.squareRoot()) * exp(-0.55 * (far - 1))
        return ((sky + glare) * through, glare / (sky + glare))
    }

    func resolve(_ buf: CellBuffer, _ c: Int, _ r: Int, t: Float, lit: ShadowMap) -> Bool {
        let i = r * grid.cols + c
        guard buf.mat[i] == Mat.empty else {
            (buf.glyph[i], buf.color[i]) = (0, .zero)
            return false
        }
        var (g, tint) = sky(c, r, i)
        if g != 0 {
            // what shows the sun's glow takes its colour, the more the lower the sun; the rest the sky's at dusk
            let most = max(tint.x, tint.y, tint.z)
            tint = lerp(tint * duskTint, glowTint * max(most * 1.15, 0.5 * warmth[i] * low), min(warmth[i] * (0.25 + 0.75 * low), 1) * min(vivid, 1))
        }
        (buf.glyph[i], buf.color[i]) = (g, tint * gain)
        return false
    }

    /// The water's colours by how much light a cell shows, from the deep the surface mirrors, through indigo, blue and
    /// cyan, to the pale water by the sun: not one ink in many strengths, but a hue of its own for each.
    private static let shades: [(light: Float, tint: V3)] = [
        (0.035, V3(0.39, 0.35, 1.00)),
        (0.10, V3(0.28, 0.35, 1.00)),
        (0.18, V3(0.16, 0.41, 1.00)),
        (0.28, V3(0.12, 0.52, 0.98)),
        (0.42, V3(0.15, 0.64, 0.97)),
        (0.65, V3(0.28, 0.80, 0.96)),
        (1.10, V3(0.66, 0.88, 0.99)),
        (1.80, V3(0.90, 0.96, 1.00)),
    ]
    /// the sun, the one warm thing in the picture, at its ragged edge and in its middle
    private static let sunEdge = V3(1.00, 0.93, 0.74), sunCore = V3(1.00, 0.98, 0.90)
    private static let speck = rgb(232, 224, 196)
    /// what one dot in five of a patch is turned towards, the blue of the animals; and a ray by the sun, on its way and
    /// far from it
    private static let scatterTint = V3(0.58, 0.62, 1.00)
    private static let rayNear = V3(0.96, 0.94, 0.84), rayMid = V3(0.36, 0.74, 0.96), rayFar = V3(0.20, 0.44, 0.95)

    /// The colour of this much light.
    @inline(__always) private func shade(_ l: Float) -> V3 {
        var a = inks[0]
        for b in inks.dropFirst() {
            if l < b.light { return lerp(a.tint, b.tint, clamp01((l - a.light) / (b.light - a.light))) }
            a = b
        }
        return a.tint
    }

    /// The character of a cell of open water: the sun; the edges of the humps of the surface, each of which gathers
    /// the light under it into a patch, bright by as much light as comes through there; a scatter of that light
    /// within the patch; and in the hollows between them the rays that come down from the sun.
    private func sky(_ c: Int, _ r: Int, _ i: Int) -> (UInt8, V3) {
        let cols = grid.cols, rows = grid.rows
        guard reach[r] > 0 else { return (0, .zero) }
        // a rougher sea humps more of its surface far enough to gather the light
        let level = 0.5 * (1 / rough - 1)
        let l = shine[i], h = bent[i] - level
        let right = c + 1 < cols ? i + 1 : i, under = r + 1 < rows ? i + cols : i
        let left = c > 0 ? i - 1 : i, above = r > 0 ? i - cols : i
        // the grain is the picture's own, not laid on the surface: each row sees the surface at its own distance, and
        // laid there the grain of one row after another would jump a cell as the eye sways, in bands across the picture
        let at = (c: c, r: r)
        if l > 1.25 {
            // ragged at its edge, whole in its middle, and brightest under a hump
            let much = l * (0.85 + 0.3 * smooth(-0.5, 1, h))
            if hash01(at.c, at.r) < 0.12 + 0.76 * smooth(1.25, 3.0, much) {
                let g: UInt8 = much > 3.1 ? ch("@") : (much > 2.5 ? ch("#") : (much > 1.9 ? ch("*") : ch("+")))
                return (g, lerp(sunInk.edge, sunInk.core, smooth(1.25, 3.0, much)) * min(0.72 + 0.1 * much, 1))
            }
        }
        var edge = (h > 0) != (bent[right] > level) || (h > 0) != (bent[under] > level)
        if style >= 2 { edge = false }
        guard edge || h > 0 || style == 2 else { return ray(c, r, i) }
        let lit = smooth(0.12, 0.95, l)
        // the water is not of one kind all over: here a little lighter, there a little deeper
        let x = Float(at.c) / Float(cols), y = Float(at.r) / Float(rows)
        let water = l * (1 + 0.45 * sin(7 * x + 2.2 * sin(4 * y + 1.3)))
        if style == 2 {
            // half-tones: the light and the humps together as heavier and lighter characters, no lines; the rays in
            // the hollows, where there is least of it
            let much = lit * (0.55 + 0.45 * smooth(-0.8, 1.4, h)) + 0.22 * smooth(0.2, 1.6, h)
            let grain = hash01(at.c * 5 + 2, at.r * 3 + 7)
            guard grain < 0.25 + 0.75 * much, much > 0.1 else { return h > 0 ? (0, .zero) : ray(c, r, i) }
            let tones: [UInt8] = Array(".:-=+*".utf8)
            let g = tones[min(Int(much * 1.15 * Float(tones.count)), tones.count - 1)]
            return (g, shade(water * (0.75 + 0.5 * smooth(-0.5, 1.5, h))) * (0.62 + 0.38 * lit))
        }
        if style == 3 {
            // white caps: the top of each wave as a few pale strokes, the rest of its hump as a thin scatter
            let top = h - 0.6
            // along the line where the wave is highest between the cell over it and the one under it
            if top > 0, bent[i] >= bent[above], bent[i] > bent[under] {
                let g: UInt8 = top > 0.7 ? ch("^") : (hash01(at.c, at.r * 3 + 1) < 0.5 ? ch("~") : ch("-"))
                return (g, lerp(shade(water + 0.4), sunInk.core, 0.5) * (0.55 + 0.45 * lit))
            }
        }
        if edge {
            var g = strokeGlyph(bent[above] - bent[under], bent[right] - bent[left])
            // an edge that runs level lies through the middle of its cell or along the foot of it
            if g == ch("-"), (h > 0) != (bent[under] > level), h / (bent[i] - bent[under]) > 0.3 { g = ch("_") }
            // the rim of a patch that faces the sun is of a lighter water than the rim that faces away
            let gx = bent[right] - bent[left], gy = (bent[above] - bent[under]) / cam.aspect
            let sx = sun.x - Float(c) - 0.5, sy = (Float(r) + 0.5 - sun.y) * cam.aspect
            let facing = -(gx * sx + gy * sy) / ((gx * gx + gy * gy) * (sx * sx + sy * sy) + 1e-9).squareRoot()
            // crests: only the rim that faces the sun is drawn, so no patch is closed
            if style == 1, facing < 0.15 { return h > 0 ? (0, .zero) : ray(c, r, i) }
            return (g, shade(water * (1 + 0.45 * facing) + 0.07 * facing) * (0.7 + 0.3 * lit))
        }
        let grain = hash01(at.c * 5 + 2, at.r * 3 + 7)
        let dense = (0.14 + 0.62 * lit) * smooth(0, 1.1, h)
        guard grain < dense else { return (0, .zero) }
        // each dot of a water of its own, a little lighter or deeper than the patch
        let pick = hash01(at.c * 3 + 11, at.r * 7 + 5)
        let own = shade(min(water * (0.6 + pick), 1.1))
        return (grain < 0.3 * dense ? ch(":") : ch("."),
                (pick < 0.22 ? lerp(own, scatterInk, 0.5) : own) * (0.6 + 0.4 * lit))
    }

    /// The sun's light in the water, where the ray of a cell crosses more of it than the water has of itself. All of
    /// it comes down one way, so it is seen as lanes that point away from where the sun stands; a lane is drawn one
    /// character wide. Whoever swims between the sun and the ray keeps its light from the part of it under them.
    private func ray(_ c: Int, _ r: Int, _ i: Int) -> (UInt8, V3) {
        let gathered = beam[i] - 0.18
        guard gathered > 0 else { return (0, .zero) }
        let density = grid.density
        let dx = Float(c) + 0.5 - sun.x, dy = Float(r) + 0.5 - sun.y
        // in columns either way
        let ay = dy * cam.aspect
        let off = (dx * dx + ay * ay).squareRoot()
        guard off > 4 * density else { return (0, .zero) }
        let lanes: Float = 132
        let turn = atan2(ay, dx) / TAU * lanes
        guard abs(turn - turn.rounded()) * TAU / lanes * off < 0.5 * (abs(ay) + 2 * abs(dx)) / off * density else { return (0, .zero) }
        // a lane that runs level is a row of dashes, which reads as a rule under a line of text: those are left out
        let steepness = smooth(0.2, 0.45, abs(ay) / off)
        let inten = gathered * steepness * unshaded(c, r)
        guard inten > 0.03 else { return (0, .zero) }
        let far = smooth(0, 0.55 * Float(grid.cols), off)
        let tint = far < 0.3 ? lerp(rayInk.near, rayInk.mid, far / 0.3) : lerp(rayInk.mid, rayInk.far, (far - 0.3) / 0.7)
        return (strokeGlyph(dx, dy), tint * min(0.38 + 1.1 * inten, 1.15))
    }

    /// How much of a cell's ray through the water the sun reaches: at a few places along it, whether an animal is
    /// between that place and the sun.
    private func unshaded(_ c: Int, _ r: Int) -> Float {
        let st = sin(tilt), ct = cos(tilt)
        let u = (Float(c) + 0.5 - cam.cx) / (cam.focal * cam.aspect), v = (cam.cy - Float(r) - 0.5) / cam.focal
        let way = V3(u, ct + v * st, -st + v * ct)
        let n = Surface.shadeCells, places = 6
        var reached = 0
        for k in 0..<places {
            let p = sunEye.project(cam.pos + way * (reach[r] * (Float(k) + 0.5) / Float(places)))
            let col = Int(p.x), row = Int(p.y)
            if p.x < 0 || p.y < 0 || col >= n || row >= n || shade.depth[row * n + col] > p.z - 0.05 { reached += 1 }
        }
        return Float(reached) / Float(places)
    }
}
