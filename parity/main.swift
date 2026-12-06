// Prints frames of the original Swift scene in the same format as
// examples/dump.rs. Built by parity/run.ps1 together with the unchanged
// scene sources in parity/swift.
//
//   reef-dump 190x62 2 7 1,5,14.5 [LOWEST [FLAGS]]
//
// FLAGS is a comma list of `aquarium`, `nofish`, `nocrab`, `outlined`,
// `strokes`, `count=N`, `fishsize=X`, `spread=X` and `crabsize=X` (sizes as
// upstream's options: 0 is the size the scene gives).

import Foundation

func fnv(_ bytes: [UInt8]) -> UInt64 {
    var h: UInt64 = 0xcbf2_9ce4_8422_2325
    for b in bytes {
        h ^= UInt64(b)
        h = h &* 0x0000_0100_0000_01b3
    }
    return h
}

func hex(_ f: Float) -> String { String(f.bitPattern, radix: 16) }

func fail(_ text: String) -> Never {
    FileHandle.standardError.write((text + "\n").data(using: .utf8)!)
    exit(2)
}

let args = Array(CommandLine.arguments.dropFirst())
guard args.count >= 4 else { fail("usage: reef-dump COLSxROWS ASPECT SEED T1,T2,... [LOWEST [FLAGS]]") }
let size = args[0].split(separator: "x").compactMap { Int($0) }
let aspect = Float(args[1])!
let seed = UInt64(args[2])!
let times = args[3].split(separator: ",").compactMap { Float($0) }.sorted()
let flags = args.count > 5 ? args[5].split(separator: ",").map(String.init) : []

let scene = ReefScene(cols: size[0], rows: size[1], cellAspect: aspect, seed: seed,
                      kind: flags.contains("aquarium") ? .aquarium : .reef)
if args.count > 4 { scene.lowest = Float(args[4])! }
for flag in flags {
    let parts = flag.split(separator: "=", maxSplits: 1).map(String.init)
    switch (parts[0], parts.count == 2 ? Float(parts[1]) : nil) {
    case ("aquarium", nil): break
    case ("nofish", nil): scene.showFish = false
    case ("nocrab", nil): scene.showCrab = false
    case ("outlined", nil): scene.crab.outlinedLegs = true
    case ("strokes", nil): scene.crab.outlinedLegs = false
    case ("count", let v?): scene.fishCount = Int(v)
    case ("fishsize", let v?): scene.fishScale = 1 + v
    case ("spread", let v?): scene.fishSpread = v
    case ("crabsize", let v?): scene.crabScale = 1 + v
    default: fail("FLAGS takes aquarium, nofish, nocrab, outlined, strokes, count=, fishsize=, spread= and crabsize=, not \(flag)")
    }
}
var out = "grid \(scene.cols)x\(scene.rows) seed \(seed)\n"
var now: Float = 0
for (i, t) in times.enumerated() {
    while now < t {
        scene.advance(1 / 30)
        now += 1 / 30
        scene.render()
    }
    scene.render()
    out += "frame \(i) time \(hex(scene.time))\n"
    for f in scene.school.prefix(scene.fishCount) {
        out += "fish \(hex(f.pos.x)) \(hex(f.pos.y)) \(hex(f.pos.z)) yaw \(hex(f.yaw)) speed \(hex(f.speed)) hz \(hex(f.hz))\n"
    }
    let c = scene.crab
    out += "crab \(hex(c.pos.x)) \(hex(c.pos.y)) \(hex(c.pos.z)) yaw \(hex(c.yaw)) rear \(hex(c.rear))\n"
    out += "chars \(scene.charCount) cells \(String(fnv(scene.cells), radix: 16)) glow \(String(fnv(scene.glow), radix: 16))\n"
    out += scene.text()
}
FileHandle.standardOutput.write(out.data(using: .utf8)!)
