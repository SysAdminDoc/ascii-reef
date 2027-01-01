// Prints frames of the original Swift scene in the same format as
// examples/dump.rs. Built by parity/run.ps1 together with the unchanged
// upstream sources in parity/swift (common/Engine, common/Creatures and the
// Kit files they need).
//
//   reef-dump COLSxROWS ASPECT SEED T1,T2,... [SCENE [KEY=VALUE,...]]
//   reef-dump keys SCENE
//
// SCENE is reef, aquarium, forest or surface (reef when left out). Each
// KEY=VALUE sets one of the scene's options by the key upstream's settings
// file uses (`reef-dump keys SCENE` lists them): true/false, a number, a word,
// or words joined with +. The scene starts with the animals where the scene
// puts them, not scattered, and without the status line.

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

func sceneKind(_ name: String) -> SceneKind {
    guard let choice = SceneChoice(rawValue: name), let kind = choice.kind, SceneKind.shown.contains(kind) else {
        fail("SCENE is reef, aquarium, forest or surface, not \(name)")
    }
    return kind
}

/// The value a KEY=VALUE gives, as the field keeps it.
func stored(_ text: String, for kind: Field<SceneOptions>.Kind) -> Stored? {
    switch kind {
    case .flag: return text == "true" ? .flag(true) : text == "false" ? .flag(false) : nil
    case .whole, .wholes: return Int(text).map { .whole($0) }
    case .number: return Double(text).map { .number($0) }
    case .word: return .word(text)
    case .words: return .words(text.isEmpty ? [] : text.split(separator: "+").map(String.init))
    }
}

let args = Array(CommandLine.arguments.dropFirst())
if args.first == "keys" {
    guard args.count == 2 else { fail("usage: reef-dump keys SCENE") }
    for f in SceneOptions.fields(for: sceneKind(args[1])) { print("\(f.key) = \(f.get(sceneKind(args[1]).defaults).any)") }
    exit(0)
}
guard args.count >= 4 else { fail("usage: reef-dump COLSxROWS ASPECT SEED T1,T2,... [SCENE [KEY=VALUE,...]]") }
let size = args[0].split(separator: "x").compactMap { Int($0) }
guard size.count == 2, let aspect = Float(args[1]), let seed = UInt64(args[2]) else { fail("bad COLSxROWS, ASPECT or SEED") }
var times: [Float] = []
for t in args[3].split(separator: ",") {
    guard let v = Float(t) else { fail("bad time \(t)") }
    times.append(v)
}
times.sort()
let kind = sceneKind(args.count > 4 ? args[4] : "reef")

var options = kind.defaults
let fields = SceneOptions.fields(for: kind)
for pair in args.count > 5 ? args[5].split(separator: ",").map(String.init) : [] {
    guard let eq = pair.firstIndex(of: "=") else { fail("options are KEY=VALUE, not \(pair)") }
    let key = String(pair[..<eq]), text = String(pair[pair.index(after: eq)...])
    guard let f = fields.first(where: { $0.key == key }) else { fail("the \(kind) has no option \(key)") }
    guard let v = stored(text, for: f.kind), f.accepts(v) else { fail("\(key) doesn't take \(text)") }
    f.put(&options, v)
}

let scene = ReefScene(cols: size[0], rows: size[1], cellAspect: aspect, seed: seed, kind: kind, hidden: options.hidden)
options.apply(to: scene)
scene.showHUD = false

var out = "grid \(scene.cols)x\(scene.rows) seed \(seed) scene \(kind.rawValue)\n"
var now: Float = 0
for (i, t) in times.enumerated() {
    while now < t {
        scene.advance(1 / 30)
        now += 1 / 30
        scene.render()
    }
    scene.render()
    out += "frame \(i) time \(hex(scene.time)) silt \(scene.siltCount)\n"
    for troupe in scene.troupes {
        for (k, a) in troupe.active.enumerated() {
            let p = a.pos, v = a.vel
            out += "\(troupe.species.key) \(k) \(hex(p.x)) \(hex(p.y)) \(hex(p.z)) vel \(hex(v.x)) \(hex(v.y)) \(hex(v.z))\n"
        }
    }
    out += "chars \(scene.charCount) cells \(String(fnv(scene.cells), radix: 16)) glow \(String(fnv(scene.glow), radix: 16))"
        + " backdrop \(String(fnv(scene.backdrop), radix: 16))\n"
    out += scene.text()
}
FileHandle.standardOutput.write(out.data(using: .utf8)!)
