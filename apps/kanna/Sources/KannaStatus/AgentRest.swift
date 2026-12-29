public struct AgentRest: Equatable, Sendable {
    public let status: String?
    public let lasted: String?

    public init(status: String?, since: Double?, now: Double) {
        self.status = status
        lasted = status == "working" ? nil : since.map { Self.lasting(now - $0) }
    }

    public var short: String {
        switch status {
        case "working": "working"
        case "needs-you": with("needs you")
        case "idle": with("idle")
        case "exited": lasted.map { "idle \($0)" } ?? "stopped"
        default: lasted.map { "idle \($0)" } ?? ""
        }
    }

    public var long: String? {
        guard status == "exited" else { return short.isEmpty ? nil : short }
        return ["stopped", lasted.map { "idle \($0)" }].compactMap { $0 }.joined(separator: ", ")
    }

    private func with(_ word: String) -> String { [word, lasted].compactMap { $0 }.joined(separator: " ") }

    public static func lasting(_ seconds: Double) -> String {
        let minutes = Int(max(0, seconds) / 60)
        return minutes < 1 ? "<1m" : minutes < 60 ? "\(minutes)m" : minutes < 60 * 24 ? "\(minutes / 60)h" : "\(minutes / 60 / 24)d"
    }
}
