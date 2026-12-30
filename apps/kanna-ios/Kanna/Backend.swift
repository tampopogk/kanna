import Foundation

struct Choice: Codable, Equatable {
    var label: String
    var why: String?
}

struct Doc: Codable, Equatable {
    var text: String?
    var choices: [Choice]?
    var chosen: String?
    var choice: Int?
    var file: String?
    var line: Int?
    var commit: String?
    var hot: [Int]?
    var lines: [String]?
    var round: String?
    var title: String?
    var about: String?
    var questions: [DialogQuestion]?
    var state: String?
    var by: String?
    var answers: [[String]]?
    var ended: Double?
}

struct Item: Codable, Equatable {
    var seq: Int
    var at: Double
    var kind: String
    var client: String?
    var read: Double?
    var doc: Doc
    var machine: String?
    var waits: String?
}

struct Page: Codable {
    var items: [Item]
    var status: String
    var since: Double
}

struct Project: Codable, Equatable {
    var repo: String
    var name: String
    var planner: String?
    var plannerKey: String?
    var status: String?
    var since: Double?
}

struct Reach: Codable, Equatable {
    var name: String
    var key: String
    var addrs: [String]
    var good: String?
}

struct Hello: Codable {
    var name: String
    var key: String
    var addrs: [String]
    var relay: String?
    var relay_token: String?
    var projects: [Project]
    var machines: [Reach]?
    var stream: Int?

    static let oneDesk = 2

    func spoken() throws -> Hello {
        let theirs = stream ?? 1
        guard theirs < Self.oneDesk else { return self }
        throw Refused(code: "other_phone_version", message: "\(name) speaks phone stream \(theirs): update Kanna on \(name)")
    }
}

struct Paired: Codable {
    var name: String
    var machine: String
    var key: String
    var addrs: [String]
    var good: String?
    var known: [Reach]?
    var relay: String?
    var cloud: Bool?
}

struct MachineInfo: Codable, Equatable, Identifiable {
    var id: String { key }
    var name: String
    var key: String
    var me: Bool?
    var os: String?
    var arch: String?
    var cores: Int?
    var version: String?
    var has: Bool
    var planner: Bool
    var up: Bool
    var path: String?
    var lan: Bool?
    var ms: Double?
    var since: Double?
    var seen: Double?
}

struct Busy: Codable, Equatable {
    var repo: String
    var machine: String
    var working: Int
    var needs: Int
}

struct BusyPage: Codable, Equatable {
    var projects: [Busy]
}

struct MachinesPage: Codable, Equatable {
    var from: String
    var machines: [MachineInfo]
}

struct Moved: Codable, Equatable {
    var planner: String
    var plannerKey: String
}

struct StatsPoint: Codable, Equatable {
    var day: Int
    var value: Double?
    var label: String?
}

struct StatsRow: Codable, Equatable {
    var label: String
    var value: Double?
    var note: String?
    var detail: String?
    var figure: String?
}

struct StatsChart: Codable, Equatable {
    var kind: String
    var values: [Double?]?
    var max: Double?
    var made: [Double?]?
    var done: [Double?]?
    var what: String?
    var points: [StatsPoint]?
    var line: [Double?]?
    var rows: [StatsRow]?
    var empty: String?
}

struct StatsTile: Codable, Equatable, Identifiable {
    var id: String
    var label: String
    var value: Double?
    var unit: String?
    var note: String?
    var span: Int?
    var chart: StatsChart?
}

struct StatsSection: Codable, Equatable, Identifiable {
    var id: String
    var title: String
    var note: String?
    var tiles: [StatsTile]?
    var empty: String?
    var placeholder: String?
}

struct StatsPage: Codable, Equatable {
    var days: [String]
    var sections: [StatsSection]
    var status: String?

    func keeping(_ shown: StatsPage?) -> StatsPage {
        guard sections.isEmpty, let shown, !shown.sections.isEmpty else { return self }
        return StatsPage(days: shown.days, sections: shown.sections, status: status)
    }
}

struct Named: Codable, Equatable {
    var id: String
    var name: String?
}

struct ShelfTask: Codable, Equatable {
    var id: String
    var name: String
    var status: String
    var since: Double
    var desk: Bool
    var machine: String?
    var agent: String?
    var branch: String?
    var after: [Named]?
    var message: String?
    var awaySince: Double?
    var starts: Bool?
    var why: String?
    var queue: QueueSpot?
    var failed: String?
}

struct QueueSpot: Codable, Equatable {
    var stage: String
    var position: Int?
    var after: String?
    var why: String?
}

struct ShelfPage: Codable, Equatable {
    var tasks: [ShelfTask]
    var machines: Int?
    var limit: Int?
    var done: [String]
    var landed: [String]?
}

struct ThreadLine: Codable, Equatable {
    var at: Double
    var from: String
    var you: Bool
    var text: String
    var read: Double?
    var client: String?
    var waits: String?
}

struct Said: Codable, Equatable {
    var at: Double
    var asking: Bool
    var text: String
}

struct TaskPage: Codable, Equatable {
    var task: ShelfTask
    var thread: [ThreadLine]
    var said: [Said]
    var items: [Item]
}

enum Notice {
    case chat(repo: String, item: Item)
    case planner(repo: String, status: String, since: Double)
    case tasks(repo: String)
    case quiz(repo: String)
    case stats(repo: String)
    case projects
}

struct Link {
    var path: LinkPath
    var milliseconds: Int
}

struct Refused: Error, LocalizedError {
    static let final: Set<String> = ["revoked", "other_phone_version"]
    var code: String
    var message: String
    var errorDescription: String? { message }
}

@MainActor
protocol Backend: AnyObject {
    var onNotice: ((Notice) -> Void)? { get set }
    var onLost: (() -> Void)? { get set }
    var phoneName: String { get }
    var paired: Paired? { get }
    func pair(scanned: String) async throws -> Paired
    func adopt(_ machine: Paired)
    func leave()
    func connect(to machine: Reach?) async throws -> Hello
    func networkChanged()
    func askLocalNetwork()
    func hello() async throws -> Hello
    func reaches(_ machine: Reach) async -> Bool
    func read(repo: String, after: Int) async throws -> Page
    func send(repo: String, id: String, text: String) async throws -> Item
    func choose(repo: String, id: String, seq: Int, choice: String) async throws -> Item
    func answer(repo: String, id: String, seq: Int, answers: [DialogAnswer]) async throws -> Item
    func tasks(repo: String) async throws -> ShelfPage
    func task(_ id: String) async throws -> TaskPage
    func tell(task: String, id: String, text: String) async throws
    func choose(task: String, id: String, seq: Int, choice: String) async throws
    func answer(task: String, id: String, seq: Int, answers: [DialogAnswer]) async throws
    func pick(task: String, room: String?) async throws
    func quizMap(repo: String) async throws -> MapPage
    func quizRounds(repo: String) async throws -> RoundsPage
    func quizAnswer(round: String, n: Int, pick: Int, again: String?) async throws
    func quizAhead(repo: String, about: String?, again: Bool) async throws
    func machines(repo: String) async throws -> MachinesPage
    func busy() async throws -> BusyPage
    func stats(repo: String) async throws -> StatsPage
    func move(repo: String, machine: String) async throws -> Moved
    func close()
    func unlink()
    func forget()
    func link() async -> Link
    func highlight(file: String, text: String) -> [TextSpan]
    func drawing(_ source: String) -> DrawingScene?
}
