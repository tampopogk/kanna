import Foundation

public struct DeskCount: Equatable, Sendable {
    public let count: Int
    public let limit: Int

    public init(_ count: Int, of limit: Int) {
        self.count = count
        self.limit = limit
    }

    public var text: String { "\(count) of \(limit) tasks" }
    public var over: Bool { count > limit }
    public var full: Bool { count >= limit }
}

public struct DeskRowText: Equatable, Sendable {
    public enum Tone: Sendable { case plain, warn, bad }

    public let lead: String
    public let tone: Tone
    public let rest: String

    public var text: String { DeskText.join([lead, rest]) }
}

public enum DeskText {
    public static let full = "The Desk is full: move a task to the Shelf first (drag it, or ⇧⌘⌫ on its row)."

    public static func join(_ parts: [String?]) -> String {
        parts.compactMap { $0 }.filter { !$0.isEmpty }.joined(separator: " · ")
    }

    public static func word(_ state: String) -> String {
        switch state {
        case "needs-you": "needs you"
        case "merge-failed": "merge failed"
        case "exited": "stopped"
        default: state
        }
    }

    public static func on(_ machine: String?) -> String? { machine.map { "on \($0)" } }

    public static func offline(since at: Double?, now: Date = Date(), calendar: Calendar = .current) -> String {
        guard let at else { return "offline" }
        let date = Date(timeIntervalSince1970: at)
        let format = DateFormatter()
        format.locale = Locale(identifier: "en_US_POSIX")
        format.calendar = calendar
        format.timeZone = calendar.timeZone
        format.dateFormat = calendar.isDate(date, inSameDayAs: now) ? "HH:mm" : "d MMM HH:mm"
        return "offline since \(format.string(from: date))"
    }

    public static func away(_ offline: String, was state: String?, machine: String?) -> DeskRowText {
        DeskRowText(lead: offline, tone: .bad, rest: join([state.map { "was \(word($0))" }, on(machine)]))
    }

    public static func row(state: String?, idle: String?, machine: String?, why: String? = nil, stack: String? = nil, agent: String?, branch: String?) -> DeskRowText {
        DeskRowText(lead: lead(state, idle: idle), tone: state == "needs-you" ? .warn : .plain, rest: join([why, on(machine), stack, agent, branch]))
    }

    static func lead(_ state: String?, idle: String?) -> String {
        guard let idle, state != "working" else { return state.map(word) ?? "" }
        switch state {
        case "idle", "needs-you": return "\(word(state ?? "")) \(idle)"
        default: return [state.map(word), "idle \(idle)"].compactMap { $0 }.joined(separator: ", ")
        }
    }

    public static func header(branch: String, machine: String) -> String { join([branch, machine]) }

    public static func left(_ name: String, how: String, on machine: String) -> String? {
        let what: String? = switch how {
        case "shelved": "was moved to the Shelf"
        case "done": "was marked done"
        case "queued": "went to the merge queue"
        case "landed": "was merged"
        default: nil
        }
        return what.map { "“\(name)” \($0) on \(machine)." }
    }

    public static func starts(_ name: String, when machine: String) -> String { "“\(name)” starts when \(machine) is back." }

    public static func opens(_ name: String, when machine: String) -> String { "“\(name)” opens when \(machine) is back." }
}

public struct UseClock: Equatable, Sendable {
    public static let interval: Double = 1

    public private(set) var used: Double?
    private var sent: Double?
    private var due = false

    public enum Step: Equatable, Sendable { case send, wait(Double), nothing }

    public init() {}

    public mutating func use(at now: Double) -> Step {
        used = now
        if due { return .nothing }
        guard let sent, now - sent < Self.interval else {
            self.sent = now
            return .send
        }
        due = true
        return .wait(sent + Self.interval - now)
    }

    public mutating func fire(at now: Double) {
        due = false
        sent = now
    }

    public func ago(at now: Double) -> Double? { used.map { max(0, now - $0) } }
}
