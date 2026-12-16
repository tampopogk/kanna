import Foundation

public enum SkillsKind: String, Equatable, Sendable {
    case setup
    case update
}

public struct SkillsOffer: Equatable, Sendable {
    public let kind: SkillsKind
    public let changes: [String: String]

    public init(kind: SkillsKind, changes: [String: String] = [:]) {
        self.kind = kind
        self.changes = changes
    }
}

public enum SkillsPhase: Equatable, Sendable {
    case idle
    case asking(SkillsOffer)
    case waiting(SkillsOffer)
    case working(SkillsOffer)
}

public enum SkillsAnswer: Equatable, Sendable {
    case ask
    case keep
    case close
}

public struct SkillsState: Sendable {
    public private(set) var phase: SkillsPhase = .idle
    public private(set) var declined = false

    public init() {}

    public var offer: SkillsOffer? {
        switch phase {
        case .idle: return nil
        case .asking(let offer), .waiting(let offer), .working(let offer): return offer
        }
    }

    public var menuTitle: String? {
        switch offer?.kind {
        case .setup: return "Install Kanna's Skills…"
        case .update: return "Update Kanna's Skills"
        case nil: return declined ? "Install Kanna's Skills…" : nil
        }
    }

    public var menuEnabled: Bool {
        if case .working = phase { return false }
        return true
    }

    public mutating func offered(_ offer: SkillsOffer?, declined: Bool) -> SkillsAnswer {
        self.declined = declined
        guard let offer else {
            if case .working = phase { return .keep }
            let asking = if case .asking = phase { true } else { false }
            phase = .idle
            return asking ? .close : .keep
        }
        switch phase {
        case .working: return .keep
        case .asking(let shown) where shown == offer: return .keep
        case .waiting(let shown) where shown == offer: return .keep
        default:
            phase = .asking(offer)
            return .ask
        }
    }

    public mutating func later() {
        if case .asking(let offer) = phase { phase = .waiting(offer) }
    }

    public mutating func accepted() -> SkillsKind? {
        switch phase {
        case .asking(let offer), .waiting(let offer):
            phase = .working(offer)
            return offer.kind
        case .idle where declined:
            phase = .working(SkillsOffer(kind: .setup))
            return .setup
        case .idle, .working: return nil
        }
    }

    public mutating func finished() {
        phase = .idle
    }
}

public enum SkillsText {
    public static let install = "Install Kanna's skills?"
    public static let needed = "Claude and Codex need them to plan with you and name their tasks."
    public static let sandbox = "Lets sandboxed Claude agents control Kanna's terminals."
    public static let whatItInstalls = "What it installs"
    public static let installs = """
    Kanna's skills are how Claude and Codex, in any repo, know to name their task, plan with you and answer your review comments.

    ~/.agents/skills/kanna-*
    The skills, where Codex reads them.

    ~/.claude/skills/kanna-*
    Links to them, for Claude.

    ~/.claude/settings.json
    Kanna's socket in Claude's sandbox, which lets sandboxed agents control Kanna's terminals, and a deny on reading Kanna's device keys.

    Kanna offers each update of them and never changes a file you've edited. Undo it any time with kanna agents remove.
    """
    public static let installed = "Installed Kanna's skills"
    public static let fromNowOn = "Agents started from now on use them. Undo it: kanna agents remove"
    public static let declined = "Kanna's skills aren't installed"
    public static let anyTime = "Install them any time from the Kanna menu, or: kanna agents setup"
    public static let newer = "This Kanna has newer skills"
    public static let updated = "Updated Kanna's skills"
    public static let nextAgents = "Agents started from now on use them."
    public static let upToDate = "Kanna's skills are up to date"
    public static let skipped = "Kanna won't offer these skills again"
    public static let updateAnyTime = "Update any time: kanna agents update"

    public static func failed(_ kind: SkillsKind) -> String {
        kind == .setup ? "Kanna's skills weren't installed" : "Kanna's skills weren't updated"
    }

    public static func names(_ skills: [String]) -> String {
        let skills = skills.sorted()
        switch skills.count {
        case 0: return ""
        case 1: return skills[0]
        case 2, 3: return skills.dropLast().joined(separator: ", ") + " and " + skills[skills.count - 1]
        default: return "\(skills[0]), \(skills[1]) and \(skills.count - 2) more"
        }
    }

    public static func changed(_ changes: [String: String]) -> String? {
        changes.isEmpty ? nil : "\(names(Array(changes.keys))) changed."
    }

    public static func conflicts(_ changes: [String: String]) -> String? {
        let skills = changes.filter { $0.value == "conflict" }.keys.sorted()
        switch skills.count {
        case 0: return nil
        case 1: return "Your changes to \(skills[0]) conflict, so it stays as it is."
        default: return "Your changes to \(skills.count) skills conflict, so they stay as they are."
        }
    }
}
