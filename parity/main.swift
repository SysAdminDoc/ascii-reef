// Prints frames of the original Swift scene in the same format as
// examples/dump.rs. Built by parity/run.ps1 together with the unchanged
// Core, CellBuffer, Seabed, Fish, Crab, Anemone and Scene sources.
//
//   reef-dump 190x62 2 7 1,5,14.5 [LOWEST [FLAGS]]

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

let args = Array(CommandLine.arguments.dropFirst())
guard args.count >= 4 else {
    FileHandle.standardError.write("usage: reef-dump COLSxROWS ASPECT SEED T1,T2,... [LOWEST [FLAGS]]\n".data(using: .utf8)!)
    exit(2)
}
let size = args[0].split(separator: "x").compactMap { Int($0) }
let aspect = Float(args[1])!
let seed = UInt64(args[2])!
let times = args[3].split(separator: ",").compactMap { Float($0) }.sorted()

let scene = ReefScene(cols: size[0], rows: size[1], cellAspect: aspect, seed: seed)
if args.count > 4 { scene.lowest = Float(args[4])! }
if args.count > 5 {
    for flag in args[5].split(separator: ",") {
        switch flag {
        case "nofish": scene.showFish = false
        case "nocrab": scene.showCrab = false
        case "strokes": scene.crab.outlinedLegs = false
        default:
            FileHandle.standardError.write("FLAGS takes nofish, nocrab and strokes, not \(flag)\n".data(using: .utf8)!)
            exit(2)
        }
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
    let f = scene.fish
    out += "frame \(i) time \(hex(scene.time))\n"
    out += "fish \(hex(f.pos.x)) \(hex(f.pos.y)) \(hex(f.pos.z)) yaw \(hex(f.yaw)) speed \(hex(f.speed)) hz \(hex(f.hz))\n"
    let c = scene.crab
    out += "crab \(hex(c.pos.x)) \(hex(c.pos.y)) \(hex(c.pos.z)) yaw \(hex(c.yaw)) rear \(hex(c.rear))\n"
    out += "chars \(scene.charCount) cells \(String(fnv(scene.cells), radix: 16)) glow \(String(fnv(scene.glow), radix: 16))\n"
    out += scene.text()
}
FileHandle.standardOutput.write(out.data(using: .utf8)!)
