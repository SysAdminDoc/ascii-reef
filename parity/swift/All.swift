/// Every species in the scenes. A new one is a file in this folder and a line in `listed`.
enum Creatures {
    private static let listed: [Creature.Type] = [Fish.self, Crab.self, Jellyfish.self, Manta.self]
    private static var trial: [Creature.Type] = []

    static var all: [Creature.Type] { trial.isEmpty ? listed : listed + trial }
    /// the keys of those that came with the project: their options are older than the scheme, and every scene has them
    private static let original: Set<String> = ["fish", "crab", "jelly"]
    /// those that came with the project, in the order of `all`
    static var cameWith: [Creature.Type] { all.filter { original.contains($0.species.key) } }
    /// and those added since
    static var added: [Creature.Type] { all.filter { !original.contains($0.species.key) } }

    /// For the checks: `body` run with these species after the others, and the list as it was once it is done.
    static func with<T>(_ extra: [Creature.Type], _ body: () throws -> T) rethrows -> T {
        let before = trial
        trial += extra
        defer { trial = before }
        return try body()
    }
}
