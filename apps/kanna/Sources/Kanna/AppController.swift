import AppKit
import GhosttyKit
import KannaMarkdown
import KannaOverview
import KannaPerf
import KannaStatus
import KannaWindows

@MainActor
final class AppController: NSObject, NSApplicationDelegate, NSMenuDelegate {
    var runtime: GhosttyRuntime!
    private var terminals: ExternalIOBackend!
    let commands = Commands()
    var daemon: DaemonLink?
    var daemonTrouble: DaemonTrouble?
    var links: Links?
    var views: [String: JSON] = [:]
    var shelves: [String: [JSON]] = [:]
    var projects: [DeskProject]?
    var taskWorkspaces: [String: String] = [:]
    var useClock = UseClock()
    var showing: [String: Set<String>] = [:]
    var paneSets: [String: Set<String>] = [:]
    private var contentRecords: [String: JSON] = [:]
    private(set) var blankSeen: Set<String> = []
    var places: [String: JSON] = [:]
    var identities: [String: String] = [:]
    var lastSeen: [String: Date] = [:]
    var cloudSummary = CloudSummary.none
    var cloudPasskeys: PasskeyAuthenticator?
    var cloudService: String?
    var cloudLinking: (code: String, page: URL)?
    var cloudLinkTimer: Timer?
    var cloudKnown: Set<String>?
    var cloudJoined: String?
    var cloudTimer: Timer?
    private var server: SocketServer?
    private var signalSources: [DispatchSourceSignal] = []
    private var ownerSource: DispatchSourceProcess?
    let background = CommandLine.arguments.contains("--bg") || ProcessInfo.processInfo.environment["KANNA_BG"] == "1"
    private let echo = ProcessInfo.processInfo.environment["KANNA_ECHO"] == "1"
    static let debugging = ProcessInfo.processInfo.environment["KANNA_DEBUG"] == "1"
    let debugCommands = AppController.debugging
    private var wantsFirstTerminal = ProcessInfo.processInfo.environment["KANNA_NO_INITIAL_WINDOW"] == nil
    let contents = Contents()
    var panes: PaneViews!
    var controllers: [String: WindowController] = [:]
    var arriving: (frame: NSRect, hidden: Bool)?
    private(set) var state: JSON = ["windows": []]
    private(set) var published: JSON = ["windows": []]
    private var plain: JSON = ["windows": []]
    private var restoring: [String]?
    var awaiting: [String: Origin] = [:]
    var windowOrder = WindowOrder()
    var closingPlanners: Set<String> = []
    var givenPlanners: Set<String> = []
    var sentDesks: JSON?
    var recentProjects: [RecentProject] = []
    var recentBy: [String: [RecentProject]] = [:]
    var recentMenu: NSMenu?
    let physical = Physical(path: AppController.physicalPath, fresh: AppController.fresh)
    private var focusing: String?
    private var focusCalls = 0
    private var rendering = false
    private var refreshDue = false
    private var layoutDue = false
    var paneMenu: NSMenu?
    var testingDrag = false
    var agentStatuses = AgentStatuses()
    var folders: [String: String] = [:]
    private var terminalIDs: [String: String] = [:]
    private(set) var names: [String: String] = [:]
    var shelf: [JSON] = []
    var agentMenu: (pane: String, choices: [AgentChoice])?
    var starting: Set<String> = []
    let toasts = ToastStack()
    var updates: Updates?
    var skills: Skills?
    var toastShowing: (task: String, pane: String?, desk: String?)?
    var statsTimer: Timer?
    var buildsTimer: Timer?
    var queueTimer: Timer?

    static var daemonSocketPath: String {
        if let path = ProcessInfo.processInfo.environment["KANNA_SOCKET"], !path.isEmpty { return ownSocket(path) }
        return instanceSocket(KannaBuild.defaultInstance)
    }

    static func ownSocket(_ socket: String) -> String {
        let kind = (try? FileManager.default.attributesOfItem(atPath: socket))?[.type] as? FileAttributeType
        return kind == .typeSymbolicLink ? ((socket as NSString).deletingLastPathComponent as NSString).appendingPathComponent("kanna.own.sock") : socket
    }

    static var physicalPath: String? {
        let environment = ProcessInfo.processInfo.environment
        if environment["KANNA_NO_STATE"] == "1" { return nil }
        let folder = environment["KANNA_STATE_DIR"].flatMap { $0.isEmpty ? nil : $0 } ?? (daemonSocketPath as NSString).deletingLastPathComponent
        return (folder as NSString).appendingPathComponent("app-state.json")
    }

    static var appKeyPath: String? {
        physicalPath.map { (($0 as NSString).deletingLastPathComponent as NSString).appendingPathComponent("app.key") }
    }

    static var fresh: Bool {
        CommandLine.arguments.contains("--fresh") || ProcessInfo.processInfo.environment["KANNA_FRESH"] == "1"
    }

    static var startFolder: String? {
        guard let folder = ProcessInfo.processInfo.environment["KANNA_START_DIR"], folder.hasPrefix("/") else { return nil }
        var isFolder: ObjCBool = false
        return FileManager.default.fileExists(atPath: folder, isDirectory: &isFolder) && isFolder.boolValue ? folder : nil
    }

    static var instanceName: String {
        KannaBuild.instance(ofFolder: ((daemonSocketPath as NSString).deletingLastPathComponent as NSString).lastPathComponent)
    }

    static func instanceSocket(_ name: String) -> String {
        let support = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        return ownSocket(support.appendingPathComponent(KannaBuild.instanceFolder(name)).appendingPathComponent("kanna.sock").path)
    }

    static var appSocketPath: String {
        let support = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        return support.appendingPathComponent("kanna/kanna.sock").path
    }

    static func isAppSocket(_ path: String) -> Bool {
        (path as NSString).standardizingPath.lowercased() == (appSocketPath as NSString).standardizingPath.lowercased()
    }

    static var echoSocketPath: String {
        if let path = ProcessInfo.processInfo.environment["KANNA_APP_SOCKET"], !path.isEmpty { return path }
        let support = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        return support.appendingPathComponent(KannaBuild.instanceFolder(KannaBuild.defaultInstance)).appendingPathComponent("kanna-app.sock").path
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        KannaBuild.badgeIcon()
        restoring = physical.order
        HangWatch.start { hang in FileHandle.standardError.write(Data("kanna: \(HangWatch.line(hang))\n".utf8)) }
        do {
            runtime = try GhosttyRuntime()
        } catch {
            fatal("kanna: \(error.localizedDescription)")
        }
        TerminalSurfaceView.isKey = { [weak self] window in
            guard let self, let id = keyWindow?["id"]?.string else { return false }
            return controllers[id]?.window === window
        }
        if echo {
            terminals = ExternalIOBackend(runtime: runtime, link: EchoLink())
            let server = SocketServer(path: Self.echoSocketPath) { [weak self] request in await self?.commands.handle(request) ?? nil }
            do {
                try server.start()
                self.server = server
            } catch let error as KannaError {
                fatal("kanna: \(error.message)")
            } catch {
                fatal("kanna: \(error)")
            }
        } else {
            if Self.isAppSocket(Self.daemonSocketPath) { fatal("kanna: \(Self.daemonSocketPath) belongs to Kanna.app; use another KANNA_SOCKET") }
            let starter = DaemonStarter(socketPath: Self.daemonSocketPath)
            let trouble = DaemonTrouble(log: starter.logPath)
            let background = background
            starter.onStuck = { tries, reason in DispatchQueue.main.async { trouble.show(tries: tries, reason: reason, background: background) } }
            starter.onRecovered = { DispatchQueue.main.async { trouble.close() } }
            daemonTrouble = trouble
            let daemon = DaemonLink(socketPath: Self.daemonSocketPath, commands: commands, starter: starter)
            let links = Links(local: daemon, commands: commands, keyPath: Self.appKeyPath)
            links.configure = { [weak self] link in self?.wire(link) }
            links.onGone = { [weak self] machine in self?.machineGone(machine) }
            links.onPeers = { [weak self] in self?.peersChanged() }
            wire(daemon)
            daemon.onRefused = { message in DispatchQueue.main.async { KannaBuild.refuse("kanna: \(message)") } }
            daemon.onQuit = {
                FileHandle.standardError.write(Data("kanna: the daemon is shutting down; quitting\n".utf8))
                NSApp.terminate(nil)
            }
            contents.onUpdate = { [weak self, weak links] pane, fields in
                if fields["state"] != nil { self?.panes.report(pane, state: fields["state"]?.string, error: fields["error"]?.string) }
                links?.link(for: pane)?.update(pane, fields)
            }
            contents.onRequest = { [weak self] cmd, args in self?.request(cmd, args) }
            contents.portOpen = { [weak links] port, machine in links?.portOpen(port, on: machine) ?? .failure(KannaError("unavailable", "\(machine) isn't linked")) }
            contents.onNotice = { [weak links] cmd, args in links?.link(MachineIDs.machine(in: .object(args)))?.notice(cmd, args) }
            contents.onCall = { [weak self] cmd, args, reply in
                guard let self else { return reply(["ok": false, "error": ["message": "not connected to the daemon"]]) }
                var sent = false
                route(cmd, args) { answer in
                    if sent { reply(answer) } else { DispatchQueue.main.async { reply(answer) } }
                }
                sent = true
            }
            links.replay.read = { [weak self] path, machine, from, done in
                self?.route("file.read", ["path": .string(path), "data": true, "from": .number(Double(from)), "bytes": .number(Double(Replay.page))], on: .some(machine)) { answer in
                    DispatchQueue.main.async { done(answer["data"]?.string.flatMap { Data(base64Encoded: $0) }, Int(answer["size"]?.number ?? 0)) }
                }
            }
            terminals = ExternalIOBackend(runtime: runtime, link: links)
            self.daemon = daemon
            self.links = links
        }
        panes = PaneViews(contents: contents, terminals: terminals)
        panes.terminalOf = { [weak self] pane in self?.terminalIDs[pane] }
        panes.onFocus = { [weak self] pane in self?.userFocused(pane) }
        panes.onDrag = { [weak self] pane in self?.dragPane(pane) }
        panes.contextMenu = { [weak self] in
            guard let menu = self?.paneMenu?.copy() as? NSMenu else { return nil }
            menu.insertItem(.separator(), at: 0)
            menu.insertItem(withTitle: "Paste", action: #selector(NSText.paste(_:)), keyEquivalent: "", at: 0)
            menu.insertItem(withTitle: "Copy", action: #selector(NSText.copy(_:)), keyEquivalent: "", at: 0)
            return menu
        }
        contents.onFocus = { [weak self] pane in self?.userFocused(pane) }
        contents.onBadge = { [weak self] in self?.refresh() }
        contents.textSize = { [weak self] pane in self?.physical.textSize(pane) }
        contents.onTextSize = { [weak self] pane, size in self?.physical.setTextSize(pane, size) }
        contents.pageZoom = { [weak self] pane in self?.physical.pageZoom(pane) }
        contents.onPageZoom = { [weak self] pane, zoom in self?.physical.setPageZoom(pane, zoom) }
        OverviewSetting.enabled = physical.overview
        contents.agentStatus = { [weak self] pane in self?.agentStatuses.statuses[pane] }
        contents.agentName = { [weak self] pane in self?.agentName(pane) ?? pane }
        contents.onComments = { [weak self] pane, button in self?.turnOnComments(pane, under: button) }
        contents.contextMenu = { [weak self] in self?.paneMenu?.copy() as? NSMenu }
        runtime.onAction = { [weak self] view, action in
            guard let self, let id = panes.id(of: view) else { return false }
            return ghosttyAction(id, action)
        }
        runtime.onClose = { [weak self] view in
            guard let self, let id = panes.id(of: view) else { return }
            closePane(id)
        }
        commands.prepare = { [weak self] in self?.refreshIfDue() }
        let due = CFRunLoopObserverCreateWithHandler(nil, CFRunLoopActivity.beforeWaiting.rawValue, true, 0) { [weak self] _, _ in
            MainActor.assumeIsolated { self?.refreshIfDue() }
        }
        CFRunLoopAddObserver(CFRunLoopGetMain(), due, .commonModes)
        installAppCommands()
        installCommands()
        installScreenshot()
        installAgentStatus()
        installDesk()
        installUse()
        installToasts()
        installCrashCommands()
        Darwin.signal(SIGALRM, SIG_DFL)
        for signal in [SIGTERM, SIGINT, SIGHUP] {
            Darwin.signal(signal) { _ in alarm(5) }
            let source = DispatchSource.makeSignalSource(signal: signal, queue: .main)
            source.setEventHandler { NSApp.terminate(nil) }
            source.resume()
            signalSources.append(source)
        }
        watchOwner()
        if !echo, Updates.enabled { updates = Updates(self) }
        if !echo { skills = Skills(self) }
        installMenu()
        if echo {
            render(["windows": [["id": "win-1", "tabs": [["id": "tab-1", "title": "Tab 1", "panes": ["term-1"]]], "tab": "tab-1", "title": "Tab 1",
                                               "focused": "term-1", "root": ["pane": "term-1", "type": "term"]]]])
        }
        daemon?.start()
        updates?.start()
    }

    private func watchOwner() {
        guard let owner = ProcessInfo.processInfo.environment["KANNA_E2E_OWNER"].flatMap({ pid_t($0) }), owner > 0 else { return }
        if kill(owner, 0) != 0 && errno == ESRCH {
            FileHandle.standardError.write(Data("kanna: its owner (pid \(owner)) is gone; quitting\n".utf8))
            return ownerGone()
        }
        let source = DispatchSource.makeProcessSource(identifier: owner, eventMask: .exit, queue: .main)
        source.setEventHandler { [weak self] in
            FileHandle.standardError.write(Data("kanna: its owner (pid \(owner)) exited; quitting\n".utf8))
            self?.ownerGone()
        }
        source.resume()
        ownerSource = source
    }

    private func ownerGone() {
        guard let daemon else { return NSApp.terminate(nil) }
        daemon.quit()
    }

    func applicationWillTerminate(_ notification: Notification) {
        for id in controllers.keys { recordFrame(id) }
        physical.save()
        daemon?.goodbye()
        panes?.stopAll()
        links?.stop()
        daemon?.stop()
        server?.stop()
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool { false }

    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows: Bool) -> Bool {
        openTerminalIfEmpty(.app)
        return true
    }

    private func wire(_ link: DaemonLink) {
        let machine = link.machine
        link.onAttach = { [weak self] in self?.attached($0, on: machine) }
        link.onView = { [weak self] view in self?.viewArrived(view, on: machine) }
        link.onStart = { [weak self] pane in self?.startContent(pane) }
        link.onStop = { [weak self] pane in
            self?.contentRecords.removeValue(forKey: pane)
            self?.contents.stop(pane)
        }
        link.onDiff = { [weak self] content, message in self?.contents.received(diff: message, content: content) }
        link.onDiffPiece = { [weak self] content, message in self?.contents.received(diffPiece: message, content: content) }
        link.onLog = { [weak self] content, message in self?.contents.received(log: message, content: content) }
        link.onFile = { [weak self] content, message in self?.contents.received(file: message, content: content) }
        link.onImages = { [weak self] message in self?.contents.received(images: message, on: machine) }
        link.onMarkup = { [weak self] content, message in self?.contents.received(markup: message, content: content) }
        link.onSerial = { [weak self] content, message in self?.contents.received(serial: message, content: content) }
        link.onRun = { [weak self] content, message in self?.contents.received(run: message, content: content) }
        link.onSchedules = { [weak self] in self?.schedulesChanged(on: machine) }
        link.onAgents = { [weak self] in if machine == nil { self?.skills?.refresh() } }
        link.onStats = { [weak self] repo in self?.statsChanged(repo, on: machine) }
        link.onPane = { [weak self] pane in
            self?.learn(pane)
            self?.record(pane)
            self?.contents.update(pane)
        }
        link.onExited = { [weak self] terminal, code in
            if let pane = self?.panes.pane(showing: terminal) { self?.panes.exited(pane, code: code) }
        }
        link.onSnapshot = { [weak self] terminal in
            if let pane = self?.panes.pane(showing: terminal) { self?.panes.restarted(pane) }
        }
        link.onStatus = { [weak self] pane, status in self?.statusChanged(pane, status) }
        link.onFolder = { [weak self] pane, cwd, place in self?.folderChanged(pane, cwd, place) }
        link.onShelf = { [weak self] tasks, projects in
            self?.shelfChanged(tasks, on: machine)
            if machine == nil, let projects { self?.projectsChanged(projects) }
        }
        link.onToast = { [weak self] record in self?.toastArrived(record) }
        link.onLost = { [weak self] in self?.linkLost(machine) }
    }

    private func viewArrived(_ view: JSON, on machine: String?) {
        views[machine ?? ""] = view
        published = merged()
        restate()
        layoutDue = true
    }

    func merged() -> JSON {
        var windows: [JSON] = []
        var workspaces: [JSON] = []
        for machine in views.keys.sorted() {
            guard let view = views[machine] else { continue }
            let tag: JSON = machine.isEmpty ? .null : .string(machine)
            windows += (view["windows"]?.array ?? []).map { Self.tagged($0, tag) }
            workspaces += (view["workspaces"]?.array ?? []).map { Self.tagged($0, tag) }
        }
        return ["windows": .array(windows), "workspaces": .array(workspaces)]
    }

    private static func tagged(_ item: JSON, _ machine: JSON) -> JSON {
        guard case .object(var fields) = item else { return item }
        fields["machine"] = machine
        return .object(fields)
    }

    private func attached(_ hello: JSON, on machine: String?) {
        if machine == nil { sentDesks = nil }
        showing.removeValue(forKey: machine ?? "")
        let panes = hello["panes"] ?? []
        if case .array(let list) = panes { learn(records: list) }
        if let view = hello["layout"] {
            views[machine ?? ""] = view
            published = merged()
            restate()
        }
        if case .array(let list) = panes {
            let ids = Set(list.compactMap { $0["id"]?.string })
            paneSets[machine ?? ""] = ids
            physical.keep(panes: ids, in: plain, on: machine)
        }
        if case .array(let list) = panes {
            contentRecords = contentRecords.filter { MachineIDs.machine(of: $0.key) != machine }
            for pane in list {
                record(pane)
                guard let id = pane["id"]?.string, contents.started.contains(id) else { continue }
                if contents.shows(id) { contents.resend(id) } else { contents.start(pane, restoring: true) }
            }
        }
        contents.subscribeDiffs(on: machine)
        contents.subscribeLogs(on: machine)
        contents.subscribeFiles(on: machine)
        contents.subscribeSerials(on: machine)
        contents.subscribeRuns(on: machine)
        schedulesChanged(on: machine)
        loadRecent()
        layoutChanged()
        if machine == nil {
            links?.start()
            skills?.refresh()
            if wantsFirstTerminal {
                wantsFirstTerminal = false
                openTerminalIfEmpty(.agent)
            }
        } else {
            seen(machine)
            refresh()
        }
        tellUse(on: machine)
    }

    private func linkLost(_ machine: String?) {
        guard machine != nil else { return }
        seen(machine)
        refresh()
    }

    private func machineGone(_ machine: String) {
        views.removeValue(forKey: machine)
        shelves.removeValue(forKey: machine)
        contentRecords = contentRecords.filter { MachineIDs.machine(of: $0.key) != machine }
        mergeShelves()
        published = merged()
        restate()
        layoutChanged()
    }

    func peersChanged() {
        refresh()
        updates?.machinesChanged()
    }

    func claimName(_ machine: String?) -> String {
        machine == nil ? Self.app : links?.name ?? Self.app
    }

    func planned(_ workspace: JSON) -> Bool {
        workspace["where"]?["planner"]?.string == claimName(workspace["machine"]?.string)
    }

    var windows: [JSON] {
        guard case .array(let list)? = state["windows"] else { return [] }
        return list
    }

    func window(_ id: String?) -> JSON? { windows.first { $0["id"]?.string == id } }
    var keyWindow: JSON? { window(KeyWindow.resolve(appKit: appKitKey, front: physical.order, windows: windows.compactMap { $0["id"]?.string })) }
    var appKitKey: String? { NSApp.keyWindow.flatMap { key in controllers.first { $0.value.window === key }?.key } }
    var focusedPane: String? { keyWindow?["focused"]?.string }

    func windowOf(tab: String) -> JSON? {
        windows.first { window in
            guard case .array(let tabs)? = window["tabs"] else { return false }
            return tabs.contains { $0["id"]?.string == tab }
        }
    }

    func docked(_ pane: String) -> Bool {
        windows.contains { $0["dock"]?["pane"]?.string == pane }
    }

    func frozen(_ pane: String) -> Bool {
        windows.contains { $0["dock"]?["pane"]?.string == pane && $0["dock"]?["frozen"]?.bool == true }
    }

    func windowOf(pane: String) -> JSON? {
        windows.first { window in
            if window["dock"]?["pane"]?.string == pane { return true }
            guard case .array(let tabs)? = window["tabs"] else { return false }
            return tabs.contains { tab in
                guard case .array(let ids)? = tab["panes"] else { return false }
                return ids.contains(.string(pane))
            }
        }
    }

    func tabOf(pane: String) -> String? {
        for window in windows {
            guard case .array(let tabs)? = window["tabs"] else { continue }
            if let tab = tabs.first(where: { tab in
                guard case .array(let ids)? = tab["panes"] else { return false }
                return ids.contains(.string(pane))
            }) { return tab["id"]?.string }
        }
        return nil
    }

    var deskEntries: [JSON] {
        guard case .array(let list)? = state["deskTasks"] else { return [] }
        return list
    }

    private func windowTitles() -> [String: String] {
        let folders = windows.compactMap { window in window["id"]?.string.flatMap { id in physical.desk(id).flatMap(deskProject).map { (id, $0) } } }
        let names = WindowTitles.projectNames(folders.map(\.1), home: NSHomeDirectory())
        var titles: [String: String] = [:]
        var tasks: [String: String] = [:]
        let projects = Dictionary(folders.compactMap { id, folder in names[folder].map { (id, $0) } }, uniquingKeysWith: { first, _ in first })
        for window in windows where window["desk"]?.bool == true {
            guard let id = window["id"]?.string else { continue }
            let project = projects[id]
            let task = window["dock"]?["pane"]?.string.map { taskTitle($0, name: window["dock"]?["name"]?.string) }
            titles[id] = WindowTitles.title(project, task ?? "Desk")
            if let project, let task, let workspace = window["shows"]?.string { tasks[workspace] = WindowTitles.title(project, task) }
        }
        for window in windows where window["desk"]?.bool != true {
            guard let id = window["id"]?.string, let workspace = window["workspace"]?.string, let prefix = tasks[workspace] else { continue }
            titles[id] = prefix
        }
        return titles
    }

    func taskTitle(_ id: String, name: String?) -> String {
        if let name { return name }
        if let title = panes[id]?.terminal?.title, !title.isEmpty { return title }
        return "New task"
    }

    private var placed: Set<String> {
        var ids = Set(runningOnShelf(projects ?? []).compactMap { $0["task"]?.string })
        ids.formUnion(controllers.values.flatMap { $0.queuePanes?.ids ?? [] })
        if case .array(let held)? = state["held"] { ids.formUnion(held.compactMap(\.string)) }
        for entry in deskEntries {
            guard case .array(let list)? = entry["panes"] else { continue }
            ids.formUnion(list.compactMap(\.string))
        }
        let planners = Set(windows.compactMap { $0["planner"]?.string })
        for workspace in state["workspaces"]?.array ?? [] where workspace["id"]?.string.map(planners.contains) == true {
            ids.formUnion(workspace["panes"]?.array?.compactMap(\.string) ?? [])
        }
        for window in windows {
            if let pane = window["dock"]?["pane"]?.string { ids.insert(pane) }
            if let pane = window["lead"]?["pane"]?.string { ids.insert(pane) }
            guard case .array(let tabs)? = window["tabs"] else { continue }
            for tab in tabs {
                guard case .array(let list)? = tab["panes"] else { continue }
                ids.formUnion(list.compactMap(\.string))
            }
        }
        return ids
    }

    func openTerminalIfEmpty(_ origin: Origin) {
        guard windows.isEmpty, daemon?.attached == true else { return }
        _ = openDesk(project: Self.startFolder, fresh: Self.startFolder == nil, origin: origin)
    }

    private func record(_ pane: JSON) {
        guard let id = pane["id"]?.string, pane["type"]?.string != "term" else { return }
        contentRecords[id] = pane
    }

    private func startMissing(in placed: Set<String>) {
        let missing = placed.subtracting(contents.started).sorted().compactMap { contentRecords[$0] }
        guard !missing.isEmpty else { return }
        for pane in missing { contents.start(pane, restoring: true) }
        refreshSoon()
    }

    private func startContent(_ pane: JSON) {
        learn(pane)
        record(pane)
        if let id = pane["id"]?.string { panes.restarted(id) }
        contents.start(pane)
        refreshSoon()
    }

    private func learn(_ pane: JSON) {
        if learn(records: [pane]) { refreshSoon() }
    }

    @discardableResult
    private func learn(records: [JSON]) -> Bool {
        var changed = false
        for pane in records {
            guard let id = pane["id"]?.string else { continue }
            names = names.filter { $0.value != id }
            if let name = pane["name"]?.string { names[name] = id }
            guard pane["type"]?.string == "term", let terminal = pane["terminal"]?.string, terminalIDs[id] != terminal else { continue }
            terminalIDs[id] = terminal
            changed = true
        }
        return changed
    }

    func layoutCommand(_ cmd: String, _ args: [String: JSON], reply: ((JSON) -> Void)? = nil) {
        request(cmd, args, reply: reply)
    }

    func paneID(named name: String) -> String? { names[name] }

    func request(_ cmd: String, _ args: [String: JSON], on machine: String?? = nil, reply: ((JSON) -> Void)? = nil, sent: (@Sendable () -> Void)? = nil) {
        var args = args
        if ["focus", "open", "move", "move-tab"].contains(cmd) { args["user"] = true }
        route(cmd, args, on: machine, reply: { answer in
            if answer["ok"]?.bool != true {
                FileHandle.standardError.write(Data("kanna: \(cmd): \(answer["error"]?["message"]?.string ?? "failed")\n".utf8))
            }
            reply?(answer)
        }, sent: sent)
    }

    func route(_ cmd: String, _ args: [String: JSON], on given: String?? = nil, reply: ((JSON) -> Void)? = nil, sent: (@Sendable () -> Void)? = nil) {
        guard let links else { return }
        let machine = given ?? MachineIDs.machine(in: .object(args))
        guard let link = links.link(machine) else {
            reply?(["ok": false, "error": ["code": "offline", "message": .string("\(machine ?? "this machine") isn't connected")]])
            return
        }
        var args = args
        if machine != nil, cmd == "tasks", args["action"]?.string == "plan", args["app"] == nil {
            args["app"] = .string(claimName(machine))
        }
        link.request(cmd, args, reply: reply, sent: sent)
    }

    func shows(_ terminal: String, in pane: String) { terminalIDs[pane] = terminal }

    func userFocused(_ pane: String) {
        guard !rendering else { return }
        if let (controller, role) = queuePanes(holding: pane) {
            guard controller.queueFocus != role else { return }
            controller.queueFocus = role
            restate()
            return refresh()
        }
        controllers.values.first { $0.leadShown == pane }?.queueFocus = nil
        focusing = pane
        focusCalls += 1
        restate()
        refresh()
        request("focus", ["pane": .string(pane)]) { [weak self] _ in
            guard let self else { return }
            focusCalls -= 1
            guard focusCalls == 0 else { return }
            focusing = nil
            restate()
            refresh()
        }
    }

    func giveKeyboard(_ pane: String) {
        guard let view = panes.keyView(pane), let window = view.window, window.firstResponder !== view else { return }
        window.makeFirstResponder(view)
    }

    func restate() {
        let view = composed(published)
        plain = focusing.map { Self.view(view, focusing: $0) } ?? view
        state = queued(physical.applied(plain))
        publishDesks()
        tellShowing()
    }

    func redraw(_ controller: WindowController) {
        guard let window = window(controller.id) else { return }
        rendering = true
        draw(controller, window)
        rendering = false
    }

    private static func view(_ view: JSON, focusing pane: String) -> JSON {
        guard case .object(var fields) = view, case .array(let windows)? = fields["windows"] else { return view }
        fields["windows"] = .array(windows.map { window in
            guard case .object(var shown) = window, WindowController.shownPanes(window).contains(pane) else { return window }
            shown["focused"] = .string(pane)
            return .object(shown)
        })
        return .object(fields)
    }

    func refreshSoon() {
        refreshDue = true
    }

    func relayoutSoon() {
        layoutDue = true
    }

    func refreshIfDue() {
        if layoutDue {
            layoutChanged()
        } else if refreshDue {
            refresh()
        }
    }

    func layoutChanged() {
        layoutDue = false
        guard daemon != nil else { return }
        refresh()
        showToastPane()
        let known = placed
        for id in contents.started where !known.contains(id) { contents.forget(id) }
        startMissing(in: known)
        agentStatuses.keep(known)
        if Self.debugging { watchBlanks() }
    }

    var blanks: Set<String> {
        let queue = Set(controllers.values.flatMap { $0.queuePanes?.ids ?? [] })
        return placed.subtracting(queue).filter { !$0.hasPrefix("term-") && !contents.shows($0) && contents.states[$0] != "failed" }
    }

    private func watchBlanks() {
        let now = blanks
        guard !now.isEmpty else { return }
        DispatchQueue.main.asyncAfter(deadline: .now() + 3) { [weak self] in
            guard let self else { return }
            blankSeen.formUnion(now.intersection(blanks))
        }
    }

    func refresh() {
        refreshDue = false
        guard daemon != nil else { return }
        Perf.measure(.render, "refresh") {
            rendering = true
            render(state)
            rendering = false
        }
    }

    private func render(_ view: JSON) {
        let span = Perf.begin(.render, "render")
        defer { Perf.end(span) }
        state = view
        defer {
            statusSeen()
            notePanes()
            placeToasts()
            GhosttyRuntime.shared?.syncFocus()
        }
        let ids = Set(windows.compactMap { $0["id"]?.string })
        for (id, controller) in controllers where !ids.contains(id) {
            controller.window.orderOut(nil)
            controllers[id] = nil
            windowOrder.forget(id)
        }
        panes.keep(placed)
        let rows = machineRows
        var held = Set<String>()
        for window in windows {
            if let id = window["id"]?.string, let root = window["lead"]?["pane"]?.string.flatMap(projectRoot) { deskMoved(id, to: root) }
        }
        let titles = windowTitles()
        for window in windows {
            guard let id = window["id"]?.string else { continue }
            let controller = controllers[id] ?? makeController(id, window)
            let docked = window["dock"]?["pane"]?.string
            let lead = window["lead"]?["pane"]?.string
            controller.projectRoot = physical.desk(id).flatMap(deskProject)
            if queueTimer == nil, controller.projectRoot != nil { loadQueue(controller) }
            let project = physical.desk(id).flatMap(oneDesk)
            if let key = project?.key { physical.setDeskKey(id, key) }
            let ones = controller.projectRoot == nil ? projects ?? [] : project.map { [$0] } ?? []
            let mine = deskRows(ones)
            controller.deskTasks = mine
            controller.active = docked == nil ? window["active"]?.string : nil
            let ours = Set(mine.map(\.id))
            let docks = window["desk"]?.bool == true
                ? (deskEntries.filter { $0["task"]?.string.map(ours.contains) == true } + runningOnShelf(ones)).filter { $0["task"]?.string.map(held.contains) == false }
                : []
            held.formUnion(docks.compactMap { $0["task"]?.string })
            controller.deskDocks = docks
            let shelved = shelfRows(ones)
            controller.shelf = shelved.filter { $0.queue == nil }
            controller.merging = shelved.filter { $0.queue != nil }.sorted { ($0.queue?.position ?? 0) < ($1.queue?.position ?? 0) }
            controller.tally = DeskCount(ones.map(\.count).reduce(0, +), of: ones.first?.limit ?? DeskPage.limit)
            controller.project = controller.projectRoot.map(displayName) ?? projectName(mine.map(\.id))
            controller.titlePrefix = titles[id]
            controller.headerText = docked.map(taskHeader) ?? leadHeader(window, controller.projectRoot)
            controller.machines = rows
            controller.phones = phoneNames
            controller.cloud = cloudSummary
            controller.cloudPasskeys = nativePasskeys
            controller.stale = staleText(docked ?? lead)
            controller.dimmed = Set(WindowController.shownPanes(window) + [docked ?? lead].compactMap { $0 }).filter { away(MachineIDs.machine(of: $0), since: nil) }
            controller.headerTip = (docked ?? lead).map(placeText)
            draw(controller, window)
            if wantsPlanner(window) { openPlanner(in: id) }
        }
        if views[""] != nil, let order = restoring {
            restoring = nil
            switch placement(.agent) {
            case .front, .behindApp:
                for id in order.reversed() {
                    if let controller = controllers[id] { present(controller.window, .agent) }
                }
            case .behindKanna:
                var above: NSWindow?
                for window in order.compactMap({ controllers[$0]?.window }) {
                    if let above { window.order(.below, relativeTo: above.windowNumber) } else { orderBehindFrontApp(window) }
                    above = window
                }
            case .waiting:
                break
            }
        }
    }

    private func makeController(_ id: String, _ initial: JSON) -> WindowController {
        let previous = controllers.values.map(\.window).max { $0.orderedIndex > $1.orderedIndex }
        let controller = WindowController(id: id, cascadeFrom: previous)
        if let saved = initial["frame"], let x = saved["x"]?.number, let y = saved["y"]?.number, let w = saved["w"]?.number, let h = saved["h"]?.number {
            let frame = NSRect(x: x, y: y, width: w, height: h)
            if NSScreen.screens.contains(where: { $0.visibleFrame.intersects(frame) }) { controller.window.setFrame(frame, display: false) }
        } else if let arriving {
            self.arriving = nil
            controller.window.setFrame(arriving.frame, display: false)
            if arriving.hidden { controller.window.alphaValue = 0 }
        }
        if let desk = physical.desk(id) {
            controller.page = desk.page
            controller.deskTab = desk.tab
        }
        controller.onDeskTab = { [weak self] page, tab in self?.physical.setDeskTab(id, page: page, tab: tab) }
        controller.machinesPage.pair = { [weak self, weak controller] in self?.pairPhone(over: controller?.window) }
        controller.machinesPage.revoke = { [weak self, weak controller] name in self?.revokePhone(name, over: controller?.window) }
        controller.machinesPage.signIn = { [weak self, weak controller] in self?.signInToCloud(over: controller?.window) }
        controller.machinesPage.signOut = { [weak self, weak controller] in self?.signOutOfCloud(over: controller?.window) }
        controller.machinesPage.remove = { [weak self, weak controller] device in self?.removeFromCloud(device, over: controller?.window) }
        controller.machinesPage.dismiss = { [weak self] in self?.dismissCloudNotice() }
        controller.machinesPage.addPasskey = { [weak self, weak controller] in self?.addCloudPasskey(over: controller?.window) }
        controller.machinesPage.cancelLink = { [weak self] in self?.cancelCloudLink() }
        controller.machinesPage.openLink = { [weak self] in self?.openCloudPage() }
        controller.machinesPage.passkey = { [weak self, weak controller] in self?.signInWithPasskey(over: controller?.window) }
        controller.machinesPage.newAccount = { [weak self, weak controller] in self?.newAccountWithPasskey(over: controller?.window) }
        controller.onFrameChange = { [weak self] in
            self?.recordFrame(id)
        }
        controller.relayout = { [weak self, weak controller] in
            guard let self, let controller else { return }
            redraw(controller)
        }
        controller.onDivider = { [weak self, weak controller] divider, share in
            if let self, divider.tab.hasPrefix("queue-tab-") {
                if divider.path.isEmpty { physical.setQueueShare(id, share) } else { controller?.queueEndedShare = share }
                restate()
                return refresh()
            }
            self?.layoutCommand("resize", ["tab": .string(divider.tab), "path": .array(divider.path.map { .number(Double($0)) }), "index": .number(Double(divider.index)), "share": .number(share)])
        }
        controller.onDockWidth = { [weak self] pane, width in
            guard let self else { return }
            physical.setDock(pane, width: width, in: plain)
            restate()
            refresh()
        }
        controller.tabBar.onSelect = { [weak self, weak controller] tab in
            if controller?.shownPage != nil {
                controller?.page = nil
                self?.refresh()
            }
            self?.layoutCommand("focus", ["tab": .string(tab)])
        }
        controller.buildsPage.onCancel = { [weak self] job in self?.cancelBuild(job) }
        controller.tabBar.onPage = { [weak self, weak controller] page in
            guard let self, let controller else { return }
            controller.page = page
            if page == WindowController.pages[1] {
                links?.refresh()
                loadCloud()
            }
            if page == WindowController.pages[2] { loadBuilds() }
            if page == WindowController.pages[3] { loadStats(controller) }
            if page == WindowController.pages[4] { loadSchedules(controller) }
            if page == WindowController.pages[5] { loadQueue(controller) }
            redraw(controller)
        }
        controller.tabBar.onCycle = { [weak self] step in self?.cycleTab(step) }
        controller.tabBar.badge = { [weak self] pane in self?.contents.badge(pane) }
        controller.tabBar.onClose = { [weak self] tab in self?.closeTab(tab) }
        controller.tabBar.onNew = { [weak self] in self?.newTab(in: id) }
        controller.tabBar.onDrag = { [weak self] tab, grab in self?.dragTab(tab, grab: grab) }
        controller.tabBar.onMoveToNewWindow = { [weak self] tab in self?.layoutCommand("move-tab", ["tab": .string(tab), "window": "new"]) }
        controller.tabBar.onEditEnded = { [weak self, weak controller] in
            guard let self, let controller else { return }
            redraw(controller)
        }
        controller.tabBar.onRename = { [weak self] tab, title in self?.layoutCommand("rename-tab", ["tab": .string(tab), "title": .string(title)]) }
        controller.onCloseRequest = { [weak self] in self?.close(window: id) }
        controller.deskStrip.onActivate = { [weak self] task in
            Clicks.activate(task)
            self?.openRow(task, from: id)
        }
        controller.agentHeader.onDeskView = { [weak self] in self?.showDeskView(desk: id) }
        controller.deskStrip.onDesk = { [weak self] in self?.showDeskView(desk: id) }
        controller.agentHeader.onNew = { [weak self] in self?.newTab(in: id) }
        controller.deskView.onActivate = { [weak self] task in
            Clicks.activate(task)
            self?.openRow(task, from: id)
        }
        controller.deskView.onStart = { [weak self] task in self?.startTask(task, from: id) }
        controller.deskView.onShelve = { [weak self] task in self?.shelveTask(task, from: id) }
        controller.deskView.onRun = { [weak self] task in self?.runTask(task, from: id) }
        controller.deskView.onKeyed = { [weak self] _ in self?.deskKeysChanged() }
        controller.deskView.onDismissNote = { [weak self, weak controller] in
            controller?.note = ""
            self?.refresh()
        }
        controller.deskView.onLog = { [weak self, weak controller] entry in
            guard let self, let controller else { return }
            showQueue(controller, at: entry)
        }
        controller.queuePage.onTakeOut = { [weak self] task in self?.takeOut(task, from: id) }
        controller.queuePage.onResume = { [weak self] run in self?.resumeQueued(run, from: id) }
        controller.queuePage.onRetry = { [weak self, weak controller] in controller.map { self?.retryOrigin($0) } }
        controller.queuePage.onPick = { [weak self, weak controller] in
            guard let self, let controller else { return }
            redraw(controller)
        }
        controller.queuePage.onFocus = { [weak self, weak controller] in
            guard let self, let pane = controller?.queuePanes?.entries else { return }
            userFocused(pane)
        }
        controller.queueNote.onFocus = { [weak self, weak controller] in
            guard let self, let pane = controller?.queuePanes?.entry else { return }
            userFocused(pane)
        }
        controller.deskView.onLeaveSearch = { [weak self, weak controller] in
            guard let self, let controller, let lead = controller.leadShown, let view = panes.keyView(lead) else { return }
            controller.window.makeFirstResponder(view)
        }
        controller.onBecomeKey = { [weak self, weak controller] in
            guard let self, let controller else { return }
            if controller.window.isKeyWindow { physical.setFront(id) }
            deskKeysChanged()
            redraw(controller)
            placeToasts()
            GhosttyRuntime.shared?.syncFocus()
        }
        controllers[id] = controller
        recordFrame(id)
        present(controller.window, awaiting.removeValue(forKey: id) ?? .agent)
        return controller
    }

    func recordFrame(_ id: String) {
        guard let rect = controllers[id]?.window.frame else { return }
        physical.setFrame(id, rect)
    }

    func placement(_ origin: Origin) -> Placement {
        Placement.of(origin, active: NSApp.isActive, background: background)
    }

    func present(_ window: NSWindow, _ origin: Origin) {
        guard let id = controllers.first(where: { $0.value.window === window })?.key else { return }
        let placement = windowOrder.place(id, origin, active: NSApp.isActive, background: background)
        if placement.recorded { physical.setFront(id) }
        switch placement {
        case .front:
            window.makeKeyAndOrderFront(nil)
        case .behindApp:
            window.makeKey()
            orderBehindFrontApp(window)
        case .behindKanna:
            let kanna = Set(controllers.values.map { ObjectIdentifier($0.window) })
            if let top = NSApp.orderedWindows.first(where: { $0 !== window && $0.isVisible && kanna.contains(ObjectIdentifier($0)) }) {
                window.order(.below, relativeTo: top.windowNumber)
            } else {
                orderBehindFrontApp(window)
            }
        case .waiting:
            break
        }
    }

    func releaseWaiting() {
        let kanna = Set(controllers.values.map { ObjectIdentifier($0.window) })
        var above = NSApp.orderedWindows.first { $0.isVisible && kanna.contains(ObjectIdentifier($0)) }
        for id in windowOrder.activated(front: physical.order) {
            guard let window = controllers[id]?.window, !window.isVisible else { continue }
            if let above {
                window.order(.below, relativeTo: above.windowNumber)
            } else {
                physical.setFront(id)
                window.makeKeyAndOrderFront(nil)
            }
            above = window
        }
    }

    func orderBehindFrontApp(_ window: NSWindow) {
        let pid = NSWorkspace.shared.frontmostApplication?.processIdentifier
        let windows = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID) as? [[String: Any]] ?? []
        let front = windows.first { ($0[kCGWindowOwnerPID as String] as? pid_t) == pid && ($0[kCGWindowLayer as String] as? Int) == 0 }
        if let number = front?[kCGWindowNumber as String] as? Int, pid != ProcessInfo.processInfo.processIdentifier {
            window.order(.below, relativeTo: number)
        } else {
            window.orderFront(nil)
        }
    }

    func fatal(_ message: String) -> Never {
        FileHandle.standardError.write(Data((message + "\n").utf8))
        exit(1)
    }
}
