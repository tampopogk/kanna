import Foundation

enum LinkPath { case lan, net, relay, connecting, off }

extension LinkPath {
    var up: Bool { self != .off && self != .connecting }
}

struct LinkState: Decodable, Equatable {
    var state: String
    var path: String?
    var why: String?
    var since: Double
    var until: Double?
    var seen: Double?

    var connected: Bool { state == "connected" }
    var connecting: Bool { state == "connecting" }
    var offline: Bool { state == "offline" }

    var linkPath: LinkPath {
        switch state {
        case "connected": ["lan": LinkPath.lan, "net": .net][path ?? ""] ?? .relay
        case "connecting": .connecting
        default: .off
        }
    }

    static func word(_ path: LinkPath) -> String? {
        switch path {
        case .lan: "lan"
        case .net: "net"
        case .relay: "relay"
        case .connecting, .off: nil
        }
    }
}

enum LinkEvent {
    case start(seen: Date?)
    case dial, retry, failed, tick, networkDown, networkUp
    case answered(LinkPath)

    var wire: [String: Any] {
        let at = Int((Date().timeIntervalSince1970 * 1000).rounded())
        switch self {
        case .start(let seen):
            guard let seen else { return ["event": "start", "at": at] }
            return ["event": "start", "at": at, "seen": Int((seen.timeIntervalSince1970 * 1000).rounded())]
        case .dial: return ["event": "dial", "at": at]
        case .retry: return ["event": "retry", "at": at]
        case .failed: return ["event": "failed", "at": at]
        case .tick: return ["event": "tick", "at": at]
        case .networkDown: return ["event": "network_down", "at": at]
        case .networkUp: return ["event": "network_up", "at": at]
        case .answered(let path): return ["event": "answered", "at": at, "path": LinkState.word(path) ?? "relay"]
        }
    }
}

enum Planner: Equatable {
    case idle, asks, stopped, starting
    case working(Date)
    case elsewhere(Date)
    case blocked

    init(status: String, since: Double) {
        let date = since > 0 ? Date(timeIntervalSince1970: since) : Date()
        switch status {
        case "working": self = .working(date)
        case "elsewhere": self = .elsewhere(date)
        case "asks": self = .asks
        case "blocked": self = .blocked
        case "starting": self = .starting
        case "idle": self = .idle
        default: self = .stopped
        }
    }
}

enum Receipt: Equatable {
    case none, sent, read
    case waitingTurn, waitingQuestion, waitingPlanner, waitingStart, dayOld
    case waitingMachine(String)
    case waitingLink
}

struct CodeLine: Identifiable {
    let id = UUID()
    let n: Int
    let text: String
    var hot = false
    var spans: [TextSpan] = []
    init(_ n: Int, _ text: String, hot: Bool = false, spans: [TextSpan] = []) { self.n = n; self.text = text; self.hot = hot; self.spans = spans }
}

struct TextSpan: Equatable {
    let start: Int
    let end: Int
    let capture: String
}

struct Snippet: Identifiable {
    let id: String
    let file: String
    let lines: [CodeLine]
    let commit: String
    var task: String?
    var first: Int { lines.first?.n ?? 0 }
    var base: String { file.components(separatedBy: "/").last ?? file }
    var folder: String { String(file.dropLast(base.count)) }
}

enum Block: Identifiable {
    case p(String)
    case list([String])
    case code(Snippet)
    var id: String {
        switch self {
        case .p(let t): "p" + t
        case .list(let l): "l" + l.joined()
        case .code(let c): c.id
        }
    }
}

struct AskOption: Identifiable {
    var id: String { label }
    let label: String
    let why: String
}

enum ChatKind {
    case when(String)
    case me(String, Receipt)
    case planner([Block])
    case ask([AskOption])
    case answered(String)
    case dialog(Dialog)
    case sys(String)
    case round(String, String)
}

struct ChatItem: Identifiable {
    let id: String
    var kind: ChatKind
    var seq = 0
    var task: String?
}

enum Status {
    case working, needs, idle, ready, conflicts, stale, stopped, waiting, blocked, merging, failed

    init(wire: String) {
        switch wire {
        case "working": self = .working
        case "needs": self = .needs
        case "idle": self = .idle
        case "ready": self = .ready
        case "conflicts": self = .conflicts
        case "stale": self = .stale
        case "waiting": self = .waiting
        case "blocked": self = .blocked
        case "merging": self = .merging
        case "failed": self = .failed
        default: self = .stopped
        }
    }
}

struct Message: Identifiable {
    let id: String
    let from: String
    let time: String
    let text: String
    var you = false
    var receipt: Receipt = .none
    var at = 0.0
    var said: [ChatItem] = []
}

struct WorkItem: Identifiable {
    let id: String
    var name: String
    var status: Status
    var desk = false
    var machine: String?
    var agent = "claude"
    var asksInTerminal = false
    var age = ""
    var after = ""
    var branch: String?
    var firstMessage: String?
    var thread: [Message] = []
    var away = false
    var starts = false
    var why: String?
    var picking = false
    var queue: QueueSpot?
    var failed: String?
}

enum AppTab { case chat, shelf, quiz, stats, machines }

enum PairStep { case start, scan, refused, confirm, done }

struct Repo: Identifiable {
    let id: String
    var name: String
    var plannerMachine: String
    var plannerKey = ""
    var planner: Planner
    var lastLine = ""
    var chat: [ChatItem] = []
    var tasks: [WorkItem] = []
    var machines = 1
    var deskLimit = 3
    var done: [String] = []
    var landed: [String] = []
    var down = false
    var lastSeen = ""
    var map: [SubsystemTile] = []
    var rounds: [QuizRound] = []
    var writing: Writing?
    var queued: [String] = []
    var failed: String?
}

struct FullCode: Identifiable {
    let id = UUID()
    let snippet: Snippet
}
