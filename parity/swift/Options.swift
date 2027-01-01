import Foundation

/// Which scene the saver shows: one of them every time, or any of them at random.
enum SceneChoice: String, CaseIterable {
    case reef, aquarium, forest, surface, random
}

/// A value as it is stored: in the macOS property list or the Linux settings file.
enum Stored: Equatable {
    case flag(Bool)
    case whole(Int)
    case number(Double)
    case word(String)
    case words([String])

    /// what a property list or a parser hands over
    init?(_ any: Any?) {
        #if canImport(ObjectiveC)
        // a property list's numbers and booleans are all NSNumber, and 1 would pass for a Bool
        if let n = any as? NSNumber {
            if CFGetTypeID(n) == CFBooleanGetTypeID() { self = .flag(n.boolValue) }
            else if CFNumberIsFloatType(n) { self = .number(n.doubleValue) }
            else { self = .whole(n.intValue) }
            return
        }
        #endif
        switch any {
        case let v as Bool: self = .flag(v)
        case let v as Int: self = .whole(v)
        case let v as Double: self = .number(v)
        case let v as Float: self = .number(Double(v))
        case let v as String: self = .word(v)
        case let v as [String]: self = .words(v)
        default: return nil
        }
    }

    var any: Any {
        switch self {
        case .flag(let v): return v
        case .whole(let v): return v
        case .number(let v): return Float(v)
        case .word(let v): return v
        case .words(let v): return v
        }
    }

    var double: Double? {
        switch self {
        case .whole(let v): return Double(v)
        case .number(let v): return v
        default: return nil
        }
    }
}

/// One setting: its name where it is stored, what it means and what it can be.
struct Field<Root> {
    enum Kind {
        case flag
        case whole(ClosedRange<Int>)
        /// one of these numbers
        case wholes([Int])
        case number(ClosedRange<Double>)
        /// one of these words
        case word([String])
        /// some of these words
        case words([String])
    }

    let key: String
    let doc: String
    let kind: Kind
    let get: (Root) -> Stored
    let put: (inout Root, Stored) -> Void

    static func flag(_ key: String, _ doc: String, _ at: WritableKeyPath<Root, Bool>) -> Field {
        Field(key: key, doc: doc, kind: .flag, get: { .flag($0[keyPath: at]) }) { root, v in
            if case .flag(let b) = v { root[keyPath: at] = b }
        }
    }

    static func whole(_ key: String, _ doc: String, _ range: ClosedRange<Int>, _ at: WritableKeyPath<Root, Int>) -> Field {
        Field(key: key, doc: doc, kind: .whole(range), get: { .whole($0[keyPath: at]) }) { root, v in
            // clamped before it is made whole: a number too large for an Int would stop the program
            if let d = v.double, d.isFinite {
                root[keyPath: at] = Int(min(max(d.rounded(), Double(range.lowerBound)), Double(range.upperBound)))
            }
        }
    }

    static func number(_ key: String, _ doc: String, _ range: ClosedRange<Float>, _ at: WritableKeyPath<Root, Float>) -> Field {
        Field(key: key, doc: doc, kind: .number(Double(range.lowerBound)...Double(range.upperBound)),
              get: { .number(Double($0[keyPath: at])) }) { root, v in
            if let d = v.double, !d.isNaN { root[keyPath: at] = min(max(Float(d), range.lowerBound), range.upperBound) }
        }
    }

    /// Whether `value` is of the kind this field holds and within its range.
    func accepts(_ value: Stored) -> Bool {
        switch (kind, value) {
        case (.flag, .flag): return true
        case (.whole(let r), .whole(let v)): return r.contains(v)
        case (.wholes(let all), .whole(let v)): return all.contains(v)
        // in Float, as it is kept: -0.95 read from the file is a hair below Float(-0.95)
        case (.number(let r), _): return value.double.map { r.contains(Double(Float($0))) } ?? false
        case (.word(let all), .word(let v)): return all.contains(v)
        case (.words(let all), .words(let v)): return v.allSatisfy(all.contains)
        default: return false
        }
    }
}

/// What one scene has of its own; each scene keeps its own.
struct SceneOptions: Equatable {
    /// what stands or grows there that is left out
    var hidden: Set<Scenery> = []
    /// the species in common/Creatures, by key: only those not as `SpeciesOptions()` has them
    private(set) var cast: [String: SpeciesOptions] = [:]
    /// the place's own knobs, by key: only those not at their usual
    private(set) var turned: [String: Float] = [:]
    /// and those that are a choice, by key: the word chosen, where it is not the first
    private(set) var chosen: [String: String] = [:]

    private static let spread = "How far they are from one another in this, either way: 0 all alike, 0.5 the most."
    private static let size = "Next to the size the scene gives: 0 the usual, -0.5 half, 1 twice."
    static let sizes: ClosedRange<Float> = -0.95...2
    static let spreads: ClosedRange<Float> = 0...0.5

    func options(for species: Species) -> SpeciesOptions { cast[species.key] ?? SpeciesOptions() }

    /// Kept as the species allows, and not at all when it is all as by default.
    mutating func set(_ options: SpeciesOptions, for species: Species) {
        let o = options.allowed(for: species)
        cast[species.key] = o == SpeciesOptions() ? nil : o
    }

    /// One species' options changed in place.
    mutating func change(_ species: Species, _ edit: (inout SpeciesOptions) -> Void) {
        var o = options(for: species)
        edit(&o)
        set(o, for: species)
    }

    /// What one of a place's knobs that is a number is set to.
    func value(of knob: Place.Knob) -> Float { turned[knob.key] ?? knob.usual }

    /// Kept within the knob's range, and not at all when it is the usual; what is not a number is the usual.
    mutating func set(_ value: Float, for knob: Place.Knob) {
        guard case .number(let range, let usual, _, _) = knob.kind else { return }
        let v = value.isFinite ? min(max(value, range.lowerBound), range.upperBound) : usual
        turned[knob.key] = v == usual ? nil : v
    }

    /// The word one of a place's knobs that is a choice is set to.
    func word(of knob: Place.Knob) -> String { chosen[knob.key] ?? knob.words.first ?? "" }

    /// Kept if it is one of the knob's words, and not at all when it is the first of them; any other changes nothing.
    mutating func set(_ word: String, for knob: Place.Knob) {
        guard knob.words.contains(word) else { return }
        chosen[knob.key] = word == knob.words.first ? nil : word
    }

    /// The options every scene has, then those of each added species.
    static var fields: [Field<SceneOptions>] { builtIn + Creatures.added.flatMap { fields(of: $0.species) } }

    /// The options of one scene: what every scene has, then the knobs of the place itself.
    static func fields(for kind: SceneKind) -> [Field<SceneOptions>] { fields + kind.place.knobs.map(field(of:)) }

    private static func field(of k: Place.Knob) -> Field<SceneOptions> {
        switch k.kind {
        case .number(let range, _, _, _):
            return Field(key: k.key, doc: k.about, kind: .number(Double(range.lowerBound)...Double(range.upperBound)),
                         get: { .number(Double($0.value(of: k))) }) { o, v in
                if let d = v.double { o.set(Float(d), for: k) }
            }
        case .choice:
            return Field(key: k.key, doc: k.about, kind: .word(k.words), get: { .word($0.word(of: k)) }) { o, v in
                if case .word(let w) = v { o.set(w, for: k) }
            }
        }
    }

    /// What every scene has whatever has been added: the options of the animals that came with the project, and
    /// what stands or grows there.
    private static var builtIn: [Field<SceneOptions>] {
        Creatures.cameWith.flatMap { fields(of: $0.species) } + scenery
    }

    private static let scenery: [Field<SceneOptions>] = [
        Field(key: "hidden", doc: "What stands or grows there that is left out.",
              kind: .words(Scenery.allCases.map(\.rawValue)),
              get: { .words($0.hidden.map(\.rawValue).sorted()) }) { o, v in
            if case .words(let all) = v { o.hidden = Set(all.compactMap(Scenery.init)) }
        },
    ]

    /// Whatever `source` has a value for replaces what is here: the options of the scene `kind`.
    mutating func take(in kind: SceneKind, _ source: (String) -> Any?) {
        for f in SceneOptions.fields(for: kind) { if let v = Stored(source(f.key)) { f.put(&self, v) } }
    }

    /// Every option of the scene `kind` as `key = value`, a line each, as a front end's `--print-options` shows what
    /// its flags made.
    func listing(in kind: SceneKind) -> String {
        SceneOptions.fields(for: kind).map { "\($0.key) = \($0.get(self).any)" }.joined(separator: "\n")
    }

    func saved(in kind: SceneKind) -> [String: Any] {
        var all: [String: Any] = [:]
        for f in SceneOptions.fields(for: kind) { all[f.key] = f.get(self).any }
        return all
    }

    func apply(to scene: ReefScene) {
        for k in scene.kind.place.knobs {
            if case .choice = k.kind { scene.set(k.key, to: word(of: k)) } else { scene.set(k.key, to: value(of: k)) }
        }
        for type in Creatures.all {
            let s = type.species
            guard let t = scene.troupe(s.key) else { continue }
            let o = options(for: s)
            t.shown = o.on
            t.count = o.count
            if t.scale != 1 + o.size { t.scale = 1 + o.size }
            if t.spread != o.spread { t.spread = o.spread }
            for k in s.knobs {
                switch k.kind {
                case .amount:
                    t.set(k.key, to: o.amounts[k.key] ?? 0)
                    t.set(k.key, spread: o.spreads[k.key] ?? 0)
                case .level(_, let usual):
                    t.set(k.key, to: o.amounts[k.key] ?? usual)
                    t.set(k.key, spread: o.spreads[k.key] ?? 0)
                case .choice(let words): t.set(k.key, choice: o.choices[k.key] ?? words.first ?? "")
                }
            }
        }
    }
}

/// What one scene has of a species: as the user has set it, 0 being the usual in each amount.
struct SpeciesOptions: Equatable {
    var on = false
    var count = 1
    var size: Float = 0
    var spread: Float = 0
    /// by the knob's key: an amount knob next to the usual, a level knob as it is
    var amounts: [String: Float] = [:]
    var spreads: [String: Float] = [:]
    var choices: [String: String] = [:]

    /// Within the ranges the species gives, with nothing kept that is as by default.
    func allowed(for s: Species) -> SpeciesOptions {
        func within(_ x: Float, _ r: ClosedRange<Float>, or usual: Float = 0) -> Float {
            x.isFinite ? min(max(x, r.lowerBound), r.upperBound) : usual
        }
        var o = SpeciesOptions(on: on, count: min(max(count, 1), max(s.most, 1)), size: within(size, SceneOptions.sizes),
                               spread: within(spread, SceneOptions.spreads))
        for k in s.knobs {
            switch k.kind {
            case .amount(let r):
                if let v = amounts[k.key].map({ within($0, r) }), v != 0 { o.amounts[k.key] = v }
                if let v = spreads[k.key].map({ within($0, SceneOptions.spreads) }), v != 0 { o.spreads[k.key] = v }
            case .level(let r, let usual):
                if let v = amounts[k.key].map({ within($0, r, or: usual) }), v != usual { o.amounts[k.key] = v }
                if let v = spreads[k.key].map({ within($0, SceneOptions.spreads) }), v != 0 { o.spreads[k.key] = v }
            case .choice(let words):
                if let w = choices[k.key], words.contains(w), w != words.first { o.choices[k.key] = w }
            }
        }
        return o
    }
}

extension SceneOptions {
    /// What a species' options are called where they are kept: its key, then the option's name with a capital.
    static func key(_ species: Species, _ what: String = "") -> String {
        species.key + what.prefix(1).uppercased() + what.dropFirst()
    }

    private static func field(_ key: String, _ doc: String, _ kind: Field<SceneOptions>.Kind, _ s: Species,
                              get: @escaping (SpeciesOptions) -> Stored,
                              put: @escaping (inout SpeciesOptions, Stored) -> Void) -> Field<SceneOptions> {
        Field(key: key, doc: doc, kind: kind, get: { get($0.options(for: s)) }) { root, v in
            var o = root.options(for: s)
            put(&o, v)
            root.set(o, for: s)
        }
    }

    private static func range(_ r: ClosedRange<Float>) -> Field<SceneOptions>.Kind {
        .number(Double(r.lowerBound)...Double(r.upperBound))
    }

    /// Every option of a species, made from what it says about itself.
    static func fields(of s: Species) -> [Field<SceneOptions>] {
        var all: [Field<SceneOptions>] = [
            field(key(s), s.about, .flag, s, get: { .flag($0.on) }) { o, v in
                if case .flag(let b) = v { o.on = b }
            },
            field(key(s, "count"), "How many \(s.names).", .whole(1...max(s.most, 1)), s, get: { .whole($0.count) }) { o, v in
                if let d = v.double, d.isFinite { o.count = Int(min(max(d.rounded(), 0), 99)) }
            },
            field(key(s, "size"), size, range(sizes), s, get: { .number(Double($0.size)) }) { o, v in
                if let d = v.double { o.size = Float(d) }
            },
            field(key(s, "spread"), spread, range(spreads), s, get: { .number(Double($0.spread)) }) { o, v in
                if let d = v.double { o.spread = Float(d) }
            },
        ]
        for k in s.knobs where !k.tool {
            let stem = k.storedKey ?? key(s, k.key)
            func value(_ r: ClosedRange<Float>, usual: Float) {
                all.append(field(stem, k.about, range(r), s, get: { .number(Double($0.amounts[k.key] ?? usual)) }) { o, v in
                    if let d = v.double { o.amounts[k.key] = Float(d) }
                })
                all.append(field(stem + "Spread", spread, range(spreads), s, get: { .number(Double($0.spreads[k.key] ?? 0)) }) { o, v in
                    if let d = v.double { o.spreads[k.key] = Float(d) }
                })
            }
            switch k.kind {
            case .amount(let r): value(r, usual: 0)
            case .level(let r, let usual): value(r, usual: usual)
            case .choice(let words) where k.storedAsFlag && words.count == 2:
                all.append(field(stem, k.about, .flag, s, get: { .flag($0.choices[k.key] == words[1]) }) { o, v in
                    if case .flag(let b) = v { o.choices[k.key] = words[b ? 1 : 0] }
                })
            case .choice(let words):
                all.append(field(stem, k.about, .word(words), s, get: { .word($0.choices[k.key] ?? words.first ?? "") }) { o, v in
                    if case .word(let w) = v { o.choices[k.key] = w }
                })
            }
        }
        return all
    }
}

/// A slider of the saver as a whole: what the options windows call it, its range and step, the values it stops at and
/// how its value reads.
struct Dial {
    let title: String
    let range: ClosedRange<Float>
    let step: Float
    let tip: String
    let snap: (Float) -> Float
    let shows: (Float) -> String

    /// One step from `from` towards `to`, as an arrow next to the slider takes it: past whatever the snap holds it to.
    func move(from: Float, towards to: Float) -> Float {
        var x = to, v = snap(to)
        while v == from && x != from && range.contains(x) {
            x += to > from ? step : -step
            v = snap(min(max(x, range.lowerBound), range.upperBound))
        }
        return v
    }
}

/// Everything the user can choose, with its defaults: what "Options…" shows on
/// macOS and what the settings file holds elsewhere.
struct Preferences: Equatable {
    var scene = SceneChoice.random
    var music = true
    var volume: Float = 0.6
    var hud = false
    /// The size of the characters, as a share of the default: smaller
    /// characters make a finer grid, with more columns and rows.
    var charSize: Float = 1
    var fps = 30
    /// how many characters the eye flies over the scene either way, for OLED screens; 0 off
    var oledDrift: Float = 0
    /// Linux: how long nothing is touched before the idle service starts the saver, 0 never;
    /// macOS has its own setting for it in System Settings
    var idleMinutes = 2
    /// each scene's own options, from `SceneKind.defaults`
    private var perScene = Dictionary(uniqueKeysWithValues: SceneKind.shown.map { ($0, $0.defaults) })

    /// Wide on purpose, to play with: the renderer stops at characters 2 pixels
    /// wide, and a scene needs a few dozen columns to be one.
    static let charSizes: ClosedRange<Float> = 0.05...2
    /// how many frames a second there are to choose from; 0 is as many as the display shows
    static let rates = [30, 60, 0]

    static func rateTitle(_ rate: Int) -> String { rate == 0 ? "Unlimited" : "\(rate) fps" }

    /// The OLED drift's slider: off, or from half a character to ten in tenths. What lies between 0 and 0.5 goes to the
    /// nearer of them, wherever a value is read or set.
    static let drift = Dial(
        title: "OLED drift", range: 0...10, step: 0.1,
        tip: "Against burn-in on OLED screens: the eye flies slowly over the scene, about this many characters either way "
            + "at the middle of it, so that nothing stays on the same pixels. Off keeps it where it is.",
        snap: { x in
            guard x.isFinite else { return 0 }
            if x < 0.5 { return x < 0.25 ? 0 : 0.5 }
            return min((x * 10).rounded() / 10, 10)
        },
        shows: { $0 == 0 ? "Off" : String(format: "%.1f characters", $0) })

    static let fields: [Field<Preferences>] = [
        Field(key: "scene", doc: "Which scene: " + SceneChoice.allCases.map(\.rawValue).joined(separator: ", ")
                + "; random is any of them each time.",
              kind: .word(SceneChoice.allCases.map(\.rawValue)), get: { .word($0.scene.rawValue) }) { p, v in
            if case .word(let w) = v, let c = SceneChoice(rawValue: w) { p.scene = c }
        },
        .flag("music", "Play the ambient music.", \.music),
        .number("volume", "How loud the music is: 0 to 1.", 0...1, \.volume),
        .flag("hud", "Show the status line in the corner.", \.hud),
        .number("charSize", "The size of the characters next to the default: 0.5 half as large, for a finer grid; 2 twice.",
                charSizes, \.charSize),
        Field(key: "fps", doc: "Frames a second: 30 or 60, or 0 for as many as the display shows.", kind: .wholes(rates), get: { .whole($0.fps) }) { p, v in
            if let d = v.double, d.isFinite, rates.contains(Int(min(max(d, -1e6), 1e6))) { p.fps = Int(d) }
        },
        Field(key: "oledDrift", doc: "OLED drift: how many characters the eye flies slowly over the scene either way, against "
                + "burn-in; 0 is off, then 0.5 to 10 in steps of 0.1.",
              kind: .number(0...10), get: { .number(Double($0.oledDrift)) }) { p, v in
            if let d = v.double, !d.isNaN { p.oledDrift = drift.snap(Float(min(max(d, -1), 11))) }
        },
        .whole("idleMinutes", "Linux: minutes with nothing touched before the screen saver starts, 0 never (macOS sets this in System Settings).",
               0...60, \.idleMinutes),
    ]

    func options(for kind: SceneKind) -> SceneOptions { perScene[kind] ?? kind.defaults }

    mutating func set(_ options: SceneOptions, for kind: SceneKind) { perScene[kind] = options }

    /// Whatever `source` has a value for replaces what is here; `source` takes
    /// a scene (nil for the settings of all of them) and a key.
    mutating func take(_ source: (SceneKind?, String) -> Any?) {
        for f in Preferences.fields { if let v = Stored(source(nil, f.key)) { f.put(&self, v) } }
        for kind in SceneKind.shown {
            var o = options(for: kind)
            o.take(in: kind) { source(kind, $0) }
            set(o, for: kind)
        }
    }
}
