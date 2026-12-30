import Foundation
import KannaMachines
import KannaPerf

@MainActor
final class DaemonLink: TerminalLink {
    private var connection: DaemonConnection!
    private let commands: Commands
    private var terminals: [String: ExternalTerminal] = [:]
    private var sizes: [String: JSON] = [:]
    private var offsets: [String: Double] = [:]
    private var more: Set<String> = []
    private var run: String?
    private(set) var attached = false
    let machine: String?
    var client: String?
    private(set) var refusal: JSON?
    private(set) var daemonInfo: JSON?
    var onAttach: ((JSON) -> Void)?
    var onView: ((JSON) -> Void)?
    var onStart: ((JSON) -> Void)?
    var onStop: ((String) -> Void)?
    var onPane: ((JSON) -> Void)?
    var onExited: ((String, Int32) -> Void)?
    var onSnapshot: ((String) -> Void)?
    var onStatus: ((String, String?) -> Void)?
    var onFolder: ((String, String, JSON?) -> Void)?
    var onShelf: (([JSON], [JSON]?) -> Void)?
    var onDiff: ((String, JSON) -> Void)?
    var onDiffPiece: ((String, JSON) -> Void)?
    var onLog: ((String, JSON) -> Void)?
    var onToast: ((JSON) -> Void)?
    var onQuit: (() -> Void)?
    var onRefused: ((String) -> Void)?
    var onFile: ((String, JSON) -> Void)?
    var onImages: ((JSON) -> Void)?
    var onMarkup: ((String, JSON) -> Void)?
    var onSerial: ((String, JSON) -> Void)?
    var onRun: ((String, JSON) -> Void)?
    var onSchedules: (() -> Void)?
    var onAgents: (() -> Void)?
    var onStats: ((String) -> Void)?
    var onLost: (() -> Void)?
    private var requests = 0
    private var replies: [Int: (JSON) -> Void] = [:]
    private let starter: DaemonStarter?

    var socketPath: String { connection.path }

    static let remoteScrollback = 1000
    static let localOnly: Set<String> = ["app.machine.confirm"]

    init(socketPath: String, commands: Commands, starter: DaemonStarter? = nil, machine: String? = nil, dial: (@Sendable () -> Int32?)? = nil) {
        self.commands = commands
        self.starter = starter
        self.machine = machine
        connection = DaemonConnection(
            path: socketPath,
            dial: dial,
            hello: { [weak self] in
                var args: [String: JSON] = ["pid": .number(Double(ProcessInfo.processInfo.processIdentifier)), "protocol": .number(Double(Protocols.mine)), "commit": .string(KannaBuild.commit)]
                if machine == nil, let build = KannaBuild.daemonBuild { args["build"] = .string(build) }
                if machine == nil {
                    if let bundle = Bundle.main.bundleIdentifier { args["bundle"] = .string(bundle) }
                    args["name"] = .string(KannaBuild.name)
                    args["version"] = .string(KannaBuild.version)
                }
                if let client = self?.client { args["client"] = .string(client) }
                if machine == nil { args["relaunch"] = Self.relaunch }
                if machine == nil { args["keepsSocket"] = true }
                return ["id": 0, "cmd": "app.hello", "args": .object(args)]
            },
            connected: { [weak self] in self?.connected() },
            received: { [weak self] message, delivery in self?.received(message, delivery) },
            disconnected: { [weak self] in self?.disconnected() },
            unreachable: { starter?.unreachable() },
            descriptor: { fd in
                if let starter { starter.keep(fd) } else { close(fd) }
            })
    }

    static var relaunch: JSON {
        let environment = ProcessInfo.processInfo.environment.filter { $0.key.hasPrefix("KANNA_") && $0.key != "KANNA_FRESH" }
        return ["path": .string(Bundle.main.executablePath ?? CommandLine.arguments[0]),
                "args": .array(CommandLine.arguments.dropFirst().filter { $0 != "--fresh" }.map { .string($0) }),
                "env": .object(environment.mapValues { .string($0) })]
    }

    func goodbye() {
        guard attached else { return }
        connection.sendNow(["cmd": "app.goodbye", "args": [:]])
    }

    func start() { connection.start() }
    func stop() { connection.stop() }

    func quit() {
        starter?.quitting()
        connection.stop()
        onQuit?()
    }

    private func outbound(_ message: JSON) -> JSON {
        machine.map { MachineIDs.local(message, on: $0) } ?? message
    }

    private func send(_ cmd: String, _ args: [String: JSON]) {
        connection.send(outbound(["cmd": .string(cmd), "args": .object(args)]))
    }

    private func connected() {
        if let settings = GhosttyRuntime.shared?.settings { send("settings", settings.objectFields) }
        for terminal in terminals.keys.sorted() {
            attach(terminal)
            if case .object(let size)? = sizes[terminal] { send("resize", size) }
        }
    }

    private func disconnected() {
        let waiting = replies
        replies.removeAll()
        for reply in waiting.values { reply(["ok": false, "error": ["code": "no_daemon", "message": "lost the daemon"]]) }
        if attached { FileHandle.standardError.write(Data("kanna: lost the daemon at \(socketPath)\n".utf8)) }
        onLost?()
        attached = false
        starter?.lost()
    }

    private func received(_ raw: JSON, _ delivery: DaemonConnection.Delivery) {
        let message = machine.map { MachineIDs.qualified(raw, on: $0) } ?? raw
        let span = Perf.begin(.daemon, "message", message["cmd"]?.string ?? (message["ok"] != nil ? "reply" : "unknown"))
        defer { Perf.end(span) }
        let connection = connection!
        var consumed = true
        defer { if consumed { connection.consumed(delivery) } }
        if let ok = message["ok"]?.bool {
            guard message["id"]?.number == 0 else {
                if let id = message["id"]?.number.map(Int.init), let reply = replies.removeValue(forKey: id) { return reply(message) }
                if !ok { FileHandle.standardError.write(Data("kanna: the daemon refused a request: \(message["error"]?["message"]?.string ?? "")\n".utf8)) }
                return
            }
            attached = ok
            if ok {
                starter?.attached()
                refusal = nil
                daemonInfo = message["daemon"]
                let fresh = message["daemon"]?["run"]?.string
                if fresh != run { offsets.removeAll() }
                run = fresh
                connection.accepted()
                onAttach?(message)
            } else if message["error"]?["code"]?.string == "other_protocol" {
                refusal = message
                connection.refused()
                FileHandle.standardError.write(Data("kanna: \(machine ?? "the daemon") speaks another protocol: \(message["error"]?["message"]?.string ?? "")\n".utf8))
            } else if machine == nil, let code = message["error"]?["code"]?.string, ["other_kanna", "older_build"].contains(code) {
                refusal = message
                starter?.quitting()
                connection.stop()
                onRefused?(message["error"]?["message"]?.string ?? code)
            } else if message["error"]?["code"]?.string == "other_build" {
                connection.accepted()
                starter?.lost()
                FileHandle.standardError.write(Data("kanna: the daemon is from another build and is stopping; starting this build's\n".utf8))
            } else {
                refusal = message
                connection.refused()
                FileHandle.standardError.write(Data("kanna: the daemon refused this app: \(message["error"]?["message"]?.string ?? "")\n".utf8))
            }
            return
        }
        guard let cmd = message["cmd"]?.string else { return }
        if message["id"] != nil, machine != nil, Self.localOnly.contains(cmd) {
            connection.send(["id": message["id"] ?? .null, "ok": false, "error": ["code": "local_only", "message": .string("\(cmd) is answered only for this Mac's own daemon")]], generation: delivery.generation)
            return
        }
        if message["id"] != nil {
            var request = message
            if let machine, case .object(var fields) = request, case .object(var args) = fields["args"] ?? .object([:]) {
                args["machine"] = .string(machine)
                fields["args"] = .object(args)
                request = .object(fields)
            }
            Task { [commands, machine] in
                let reply = await commands.handle(request)
                connection.send(machine.map { MachineIDs.local(reply, on: $0) } ?? reply, generation: delivery.generation)
            }
            return
        }
        let args = message["args"] ?? [:]
        let terminal = args["terminal"]?.string.flatMap { terminals[$0] }
        switch cmd {
        case "start":
            if let pane = args["pane"] { onStart?(pane) }
        case "stop":
            if let pane = args["pane"]?.string { onStop?(pane) }
        case "pane":
            if let pane = args["pane"] { onPane?(pane) }
        case "output":
            let ack: () -> Void = { [weak self] in
                guard let id = args["terminal"]?.string else { return }
                self?.send("taken", ["terminal": .string(id)])
            }
            if let terminal, let data = args["data"]?.string.flatMap({ Data(base64Encoded: $0) }) {
                offsets[terminal.id] = args["offset"]?.number
                consumed = false
                let echo = Keys.echoing(terminal.id)
                terminal.output(data) {
                    connection.consumed(delivery)
                    ack()
                }
                if let echo { Keys.echoed(echo) }
            } else {
                ack()
            }
        case "snapshot":
            if let id = args["terminal"]?.string { onSnapshot?(id) }
            if let terminal, let data = args["data"]?.string.flatMap({ Data(base64Encoded: $0) }) {
                offsets[terminal.id] = args["offset"]?.number
                if args["more"]?.bool == true { more.insert(terminal.id) } else { more.remove(terminal.id) }
                consumed = false
                terminal.loadSnapshot(data) { connection.consumed(delivery) }
            }
        case "grid":
            if let cols = args["cols"]?.number.flatMap({ UInt16(exactly: $0) }), let rows = args["rows"]?.number.flatMap({ UInt16(exactly: $0) }) {
                terminal?.setGrid(cols: cols, rows: rows)
            }
        case "exited":
            if let code = args["code"]?.number.flatMap({ Int32(exactly: $0) }) {
                terminal?.exited(status: code)
                if let id = args["terminal"]?.string { onExited?(id, code) }
            }
        case "status":
            if let pane = args["pane"]?.string { onStatus?(pane, args["status"]?.string) }
        case "layout":
            onView?(args)
        case "diff":
            if let content = args["content"]?.string { onDiff?(content, args) }
        case "diff.piece":
            if let content = args["content"]?.string { onDiffPiece?(content, args) }
        case "log":
            if let content = args["content"]?.string { onLog?(content, args) }
        case "file":
            if let content = args["content"]?.string { onFile?(content, args) }
        case "images":
            onImages?(args)
        case "markup":
            if let content = args["content"]?.string { onMarkup?(content, args) }
        case "serial":
            if let content = args["content"]?.string { onSerial?(content, args) }
        case "run":
            if let content = args["content"]?.string { onRun?(content, args) }
        case "schedules":
            onSchedules?()
        case "agents":
            onAgents?()
        case "stats":
            if let repo = args["repo"]?.string { onStats?(repo) }
        case "tasks":
            if case .array(let tasks)? = args["shelf"] { onShelf?(tasks, args["projects"]?.array) }
        case "toast":
            onToast?(args)
        case "quit":
            if machine == nil { quit() }
        case "folder":
            if let pane = args["pane"]?.string, let cwd = args["cwd"]?.string { onFolder?(pane, cwd, args["place"]) }
        default: FileHandle.standardError.write(Data("kanna: unknown message from the daemon: \(cmd)\n".utf8))
        }
    }

    func notice(_ cmd: String, _ args: [String: JSON]) {
        guard attached else { return }
        send(cmd, args)
    }

    func update(_ pane: String, _ fields: [String: JSON]) {
        guard attached else { return }
        var args = fields
        args["pane"] = .string(pane)
        send("update", args)
    }

    func request(_ cmd: String, _ args: [String: JSON], reply: ((JSON) -> Void)? = nil, sent: (@Sendable () -> Void)? = nil) {
        guard attached else {
            reply?(["ok": false, "error": ["code": "no_daemon", "message": "Kanna.app is not attached to its daemon"]])
            return
        }
        requests += 1
        if let reply { replies[requests] = reply }
        connection.send(outbound(["id": .number(Double(requests)), "cmd": .string(cmd), "args": .object(args)]), sent: sent)
    }

    func opened(_ terminal: ExternalTerminal) {
        terminals[terminal.id] = terminal
        offsets.removeValue(forKey: terminal.id)
        attach(terminal.id)
    }

    private func attach(_ terminal: String) {
        var args: [String: JSON] = ["terminal": .string(terminal)]
        if machine != nil { args["scrollback"] = .number(Double(Self.remoteScrollback)) }
        if let offset = offsets[terminal], let run {
            args["from"] = .number(offset)
            args["run"] = .string(run)
        }
        send("attach", args)
    }

    func scrolledToTop(_ terminal: ExternalTerminal) -> Bool {
        guard attached, more.remove(terminal.id) != nil else { return false }
        send("scrollback", ["terminal": .string(terminal.id)])
        return true
    }

    func used(_ terminal: ExternalTerminal) {
        guard attached else { return }
        send("used", ["terminal": .string(terminal.id)])
    }

    func input(_ bytes: Data, from terminal: ExternalTerminal) {
        let sent = terminal.view?.takeTyped().flatMap { Keys.typed(terminal.id, at: $0) }
        connection.send(outbound(["cmd": "input", "args": ["terminal": .string(terminal.id), "data": .string(bytes.base64EncodedString())]]), sent: sent)
    }

    func resizeRequested(_ terminal: ExternalTerminal, cols: UInt16, rows: UInt16, width: UInt32, height: UInt32) {
        let size: [String: JSON] = ["terminal": .string(terminal.id), "cols": .number(Double(cols)), "rows": .number(Double(rows)),
                                    "width": .number(Double(width)), "height": .number(Double(height))]
        sizes[terminal.id] = .object(size)
        send("resize", size)
    }

    func settingsChanged(_ settings: TerminalSettings) {
        send("settings", settings.objectFields)
    }

    func closed(_ terminal: ExternalTerminal) {
        terminals.removeValue(forKey: terminal.id)
        sizes.removeValue(forKey: terminal.id)
        offsets.removeValue(forKey: terminal.id)
        more.remove(terminal.id)
        Keys.forget(terminal.id)
        send("detach", ["terminal": .string(terminal.id)])
    }
}
