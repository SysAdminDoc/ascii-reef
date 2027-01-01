/// The scenes a screen saver shows, and what the front-ends need to know about
/// each: the one list every menu, tab, settings file and property list is built
/// from. A new scene is added here (and as a case of `SceneChoice`); `make check`
/// says what else does not match.
extension SceneKind {
    /// in the order every menu has them
    static let shown: [SceneKind] = [.reef, .aquarium, .forest, .surface]

    /// its name in a menu
    var title: String { place.title }

    /// its name on a tab, where room is short
    var tab: String { place.tab }

    /// what its options' keys have in front of them in the macOS property list;
    /// the reef's came first and have nothing
    var plistPrefix: String { place.prefix }

    /// An option of this scene as the macOS property list keeps it: the reef's name with the scene's prefix in front.
    func plistKey(_ key: String) -> String {
        plistPrefix.isEmpty ? key : plistPrefix + key.prefix(1).uppercased() + String(key.dropFirst())
    }

    /// whether there is a floor to walk on: without one nothing that walks is there
    var hasFloor: Bool { place.hasFloor }

    /// who is there until the user says otherwise
    var defaults: SceneOptions {
        var o = SceneOptions()
        for type in Creatures.all {
            o.set(type.species.defaults(in: self), for: type.species)
        }
        return o
    }
}

extension SceneChoice {
    /// the scene this choice is, or nil for any of them
    var kind: SceneKind? { SceneKind(rawValue: rawValue) }

    /// its name in a menu
    var title: String { kind?.title ?? "Random" }
}
