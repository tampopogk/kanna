import Foundation
import Network
import Observation
import SwiftUI
import os

private let quizLog = Logger(subsystem: "build.kanna.app", category: "quiz")

private func log(_ text: String) {
    quizLog.error("\(text, privacy: .public)")
}

@MainActor
@Observable
final class Store {
    private static let linkOutlives: TimeInterval = 25
    private static let reviveLimit = Duration.seconds(3)
    private static let slowAfter = Duration.milliseconds(1500)
    @ObservationIgnored let backend: Backend
    @ObservationIgnored let cloud: Cloud?
    @ObservationIgnored private let keep: Keep
    @ObservationIgnored private var items: [String: [Item]] = [:]
    @ObservationIgnored private var queued: [Queued] = []
    @ObservationIgnored private var snippets: [String: Snippet] = [:]
    @ObservationIgnored private var monitor: NWPathMonitor?
    @ObservationIgnored private var active = false
    @ObservationIgnored private var waking = false
    @ObservationIgnored private var leftAt: Date?
    @ObservationIgnored private var flushing = false
    @ObservationIgnored private var generation = 0
    @ObservationIgnored private var shelves: [String: ShelfPage] = [:]
    @ObservationIgnored private var pages: [String: TaskPage] = [:]
    @ObservationIgnored private var listing = false
    @ObservationIgnored private var relist = false
    @ObservationIgnored private var maps: [String: MapPage] = [:]
    @ObservationIgnored private var roundPages: [String: RoundsPage] = [:]
    @ObservationIgnored private var kept = QuizKept()
    @ObservationIgnored private var syncing = false
    @ObservationIgnored private var askedStats = Date.distantPast
    @ObservationIgnored private var asleep: Set<String> = []
    @ObservationIgnored private var triedPlanner: Date?
    @ObservationIgnored private var linkKey = ""

    let fixture: Bool
    var demo = false
    var paired: Bool
    var pairStep = PairStep.start
    var pairError: String?
    var repos: [Repo] = []
    var currentID = UserDefaults.standard.string(forKey: "repo") ?? ""
    var showRepos = false
    var busy: [String: [Busy]] = [:]
    var recent = UserDefaults.standard.stringArray(forKey: "recentRepos") ?? []
    var showChipPop = false
    var wrapByDefault = true
    var fullLine: Int?
    var link = LinkState(state: "offline", why: "unreachable", since: 0)
    var slow = false
    var linked: Reach?
    var linkPath = LinkPath.off
    var machinePages: [String: MachinesPage] = [:]
    var statsPages: [String: StatsPage] = [:]
    var moving = false
    var noNetwork = false
    var outdated: String?
    var roundTrip = 0
    var tab = AppTab.chat
    var toLatest = 0
    var shelfPath: [String] = []
    var pendingPick: String?
    var pickFull: String?
    var fullFor: String?
    var pickError: String?
    var drafts: [String: DialogDraft] = [:]
    var picking: Set<String> = []
    var quizPath: [String] = []
    var roundOpen = false
    var plays: [String: RoundPlay] = [:]

    var play: RoundPlay? {
        get { plays[currentID] }
        set { plays[currentID] = newValue }
    }

    static func launch() -> Store {
        let defaults = UserDefaults.standard
        if defaults.bool(forKey: "fixture") {
            let store = Store(backend: FixtureBackend(paired: defaults.bool(forKey: "paired"), planner: defaults.string(forKey: "planner") ?? "idle", paths: defaults.string(forKey: "link")), fixture: true)
            if defaults.bool(forKey: "noNetwork") { store.network(up: false, changed: false) }
            if let repo = defaults.string(forKey: "dayOld") { store.ageMessage(repo: repo, task: defaults.string(forKey: "dayOldTask")) }
            return store
        }
        return Store(backend: LiveBackend(), fixture: false)
    }

    static func demo() -> Store {
        let store = Store(backend: FixtureBackend(paired: true, planner: "idle"), fixture: true)
        store.demo = true
        return store
    }

    init(backend: Backend, fixture: Bool) {
        self.backend = backend
        self.fixture = fixture
        cloud = fixture ? nil : Cloud.configured.map { service in Cloud(service: service) { [weak backend] in backend?.phoneName ?? "iPhone" } }
        keep = Keep(memory: fixture)
        if fixture { recent = [] }
        paired = backend.paired != nil
        backend.onNotice = { [weak self] in self?.notice($0) }
        backend.onLost = { [weak self] in self?.lost() }
        queued = keep.queued()
        for kept in keep.repos() {
            items[kept.id] = keep.items(kept.id, machine: kept.machine)
            shelves[kept.id] = keep.page("shelf/\(kept.id)")
            maps[kept.id] = keep.page("quiz/map/\(kept.id)")
            roundPages[kept.id] = keep.page("quiz/rounds/\(kept.id)")
            for task in shelves[kept.id]?.tasks ?? [] { pages[task.id] = keep.page("task/\(task.id)") }
            machinePages[kept.id] = keep.page("machines/\(kept.id)")
            statsPages[kept.id] = keep.page("stats/\(kept.id)")
            repos.append(Repo(id: kept.id, name: kept.name, plannerMachine: kept.machine, plannerKey: kept.key, planner: Planner(status: kept.status, since: kept.since)))
            rebuild(kept.id)
        }
        kept = keep.page("quiz/kept") ?? QuizKept()
        plays = kept.plays
        if paired { step(.dial) }
        cloud?.onSignedIn = { [weak self] in await self?.joinFromCloud() }
        cloud?.onSignedOut = { [weak self] in self?.leftCloud() }
    }

    func joinFromCloud() async {
        guard backend.paired == nil, let cloud else { return }
        pairStep = .confirm
        do {
            let found = try await cloud.machines()
            let machines = found["machines"] as? [[String: Any]] ?? []
            guard let chosen = machines.first, let key = chosen["key"] as? String else {
                throw Refused(code: "no_machine", message: "None of your machines is signed in to Kanna Cloud yet. Sign in on your Mac too, or pair with a code.")
            }
            backend.adopt(Paired(name: backend.phoneName, machine: chosen["name"] as? String ?? "", key: key, addrs: chosen["addrs"] as? [String] ?? [], good: nil, known: nil, relay: chosen["relay"] as? String, cloud: true))
            let hello = try await backend.connect(to: nil)
            arrived(hello, on: hello.key)
            step(.answered(.lan))
            pairStep = .done
            await measure()
        } catch {
            backend.leave()
            pairError = error.localizedDescription
            pairStep = .start
        }
    }

    func leftCloud() {
        guard backend.paired?.cloud == true else { return }
        forgetPairing(keepingKey: true)
    }

    var repo: Repo {
        repos.first { $0.id == currentID } ?? repos.first ?? Repo(id: "", name: "Kanna", plannerMachine: machineName, planner: .stopped)
    }

    var plannerPath: LinkPath { link.linkPath }
    var offline: Bool { link.offline }
    var connecting: Bool { link.connecting }
    var live: Bool { link.connected }
    var lastSeen: Date? { link.seen.map { Date(timeIntervalSince1970: $0 / 1000) } }
    var timedOut: Bool { link.why == "timed_out" }
    var phoneName: String { backend.phoneName }
    var machineName: String { backend.paired?.machine ?? "the Mac" }
    var asOf: String { lastSeen.map { Self.clock.string(from: $0) } ?? "never" }

    static let clock: DateFormatter = {
        let format = DateFormatter()
        format.timeStyle = .short
        format.dateStyle = .none
        return format
    }()

    var machinesPage: MachinesPage? { machinePages[repo.id] }
    var statsPage: StatsPage? { statsPages[repo.id] }
    var onlyThroughOther: Bool { linked != nil && offline }

    func milliseconds(_ machine: String) -> Int {
        if machine == repo.plannerMachine { return roundTrip }
        return Int((machinesPage?.machines.first { $0.name == machine }?.ms ?? 0).rounded())
    }

    func path(_ machine: String) -> LinkPath {
        if machine == repo.plannerMachine { return plannerPath }
        if connecting { return .connecting }
        guard linked != nil else { return .off }
        if machine == linked?.name { return linkPath }
        guard let found = machinesPage?.machines.first(where: { $0.name == machine }), found.up else { return .off }
        switch (found.path, found.lan) {
        case ("direct", true): return .lan
        case ("direct", _): return .net
        case ("relay", _): return .relay
        default: return .off
        }
    }

    func foreground(_ on: Bool) {
        active = on
        if on {
            watchNetwork()
            guard linked != nil else { return wake() }
            let away = leftAt.map { Date().timeIntervalSince($0) } ?? 0
            leftAt = nil
            if away < Self.linkOutlives {
                revive()
            } else {
                backend.networkChanged()
                drop()
            }
        } else if linked != nil {
            leftAt = Date()
        } else {
            generation += 1
            waking = false
            unlinked()
        }
    }

    private func revive() {
        step(.dial)
        let mine = generation
        let watchdog = Task {
            try? await Task.sleep(for: Self.reviveLimit)
            if !Task.isCancelled, mine == generation { drop() }
        }
        Task {
            let hello = try? await backend.hello()
            watchdog.cancel()
            guard mine == generation else { return }
            guard let hello else { return drop() }
            arrived(hello, on: hello.key)
            await measure()
            try? await catchUp(currentID)
            flush()
        }
    }

    private func drop() {
        generation += 1
        waking = false
        backend.unlink()
        unlinked()
        wake()
    }

    private func unlinked() {
        linkPath = .off
        linked = nil
    }

    private func reach(_ key: String) -> Reach? {
        guard !key.isEmpty else { return nil }
        return backend.paired?.known?.first { $0.key == key }
    }

    private func others(than key: String) -> [Reach] {
        (backend.paired?.known ?? []).filter { $0.key != key }
    }

    private func watchNetwork() {
        guard monitor == nil, !fixture else { return }
        let monitor = NWPathMonitor()
        var first = true
        monitor.pathUpdateHandler = { [weak self] path in
            let up = path.status == .satisfied
            let changed = !first
            first = false
            DispatchQueue.main.async {
                MainActor.assumeIsolated {
                    self?.network(up: up, changed: changed)
                }
            }
        }
        monitor.start(queue: .global(qos: .utility))
        self.monitor = monitor
    }

    func network(up: Bool, changed: Bool) {
        noNetwork = !up
        if changed { backend.networkChanged() }
        if !up {
            step(.networkDown)
            linkPath = .off
        } else if link.why == "no_network" {
            step(.networkUp)
        }
        if up, linked != nil {
            Task { await measure() }
        }
        if up { triedPlanner = nil }
        wake()
    }

    private func wake(retrying: Bool = false) {
        guard active, backend.paired != nil, linked == nil, !waking else { return }
        step(retrying ? .retry : .dial)
        waking = true
        generation += 1
        let mine = generation
        Task {
            try? await Task.sleep(for: .seconds(40))
            guard mine == generation, waking, linked == nil else { return }
            generation += 1
            waking = false
            wake(retrying: true)
        }
        Task {
            defer { if mine == generation { waking = false } }
            do {
                let target = reach(repo.plannerKey)
                let hello = try await dial(target, mine)
                guard mine == generation else { return }
                outdated = nil
                arrived(hello, on: hello.key)
                if let target, hello.key != target.key, hello.key != repo.plannerKey { step(.failed) }
                await measure()
                try await catchUp(currentID)
                flush()
                poll(mine)
                if repo.plannerKey != hello.key, !onlyThroughOther { relink() }
            } catch let refused as Refused where refused.code == "revoked" {
                forgetPairing()
            } catch {
                guard mine == generation else { return }
                outdated = (error as? Refused).flatMap { $0.code == "other_phone_version" ? $0.message : nil }
                unlinked()
                step(.failed)
                retry()
            }
        }
    }

    private func dial(_ target: Reach?, _ mine: Int) async throws -> Hello {
        do {
            let hello = try await backend.connect(to: target)
            asleep.remove(hello.key)
            return hello
        } catch let refused as Refused where refused.code == "revoked" {
            throw refused
        } catch {
            asleep.insert(target?.key ?? backend.paired?.key ?? "")
            if mine == generation { step(.failed) }
            for other in others(than: target?.key ?? backend.paired?.key ?? "") {
                guard mine == generation else { throw error }
                if let hello = try? await backend.connect(to: other) { return hello }
            }
            throw error
        }
    }

    private func relink() {
        drop()
    }

    private func retry() {
        Task {
            try? await Task.sleep(for: .seconds(3))
            wake(retrying: true)
        }
    }

    private func poll(_ mine: Int) {
        Task {
            while mine == generation, linked != nil {
                try? await Task.sleep(for: .seconds(5))
                guard mine == generation else { return }
                await measure()
                if tab == .shelf { refreshShelf() }
                if tab == .quiz { await syncQuiz(currentID) }
                if tab == .machines { refreshMachines() }
                if tab == .stats { refreshStats() }
                if onlyThroughOther { await comeBack(mine) }
            }
        }
    }

    private func comeBack(_ mine: Int) async {
        let id = repo.id
        if let page = try? await backend.machines(repo: id), mine == generation { applyMachines(page, repo: id) }
        if let triedPlanner, Date().timeIntervalSince(triedPlanner) < 30 { return }
        guard mine == generation, let target = reach(repo.plannerKey) else { return }
        triedPlanner = Date()
        if await backend.reaches(target), mine == generation { relink() }
    }

    private func measure() async {
        let reached = await backend.link()
        guard reached.path != .off, reached.path != .connecting, !noNetwork else { return }
        linkPath = reached.path
        if linked?.key == repo.plannerKey || repo.plannerKey.isEmpty {
            roundTrip = reached.milliseconds
            step(.answered(reached.path))
        }
    }

    private func step(_ event: LinkEvent) {
        let was = link
        let key = repo.plannerKey
        if key != linkKey || link.since == 0 {
            linkKey = key
            let seen = (UserDefaults.standard.dictionary(forKey: "seen-by")?[key] as? Double).map { Date(timeIntervalSince1970: $0 / 1000) }
            if let started = Rust.link(nil, .start(seen: seen ?? (UserDefaults.standard.object(forKey: "seen") as? Date))) { link = started }
        }
        guard let next = Rust.link(link, event) else { return }
        link = next
        if next.connected, let seen = next.seen, seen != was.seen {
            var all = UserDefaults.standard.dictionary(forKey: "seen-by") ?? [:]
            all[linkKey] = seen
            UserDefaults.standard.set(all, forKey: "seen-by")
        }
        if next.connecting, !was.connecting || was.since != next.since { watchConnecting(next) }
        if !next.connecting { slow = false }
        if next.state != was.state, !currentID.isEmpty { rebuild(currentID) }
    }

    private func watchConnecting(_ state: LinkState) {
        slow = false
        let since = state.since
        Task {
            try? await Task.sleep(for: Self.slowAfter)
            if link.connecting, link.since == since { slow = true }
        }
        Task {
            let wait = max(0, (state.until ?? 0) - Date().timeIntervalSince1970 * 1000)
            try? await Task.sleep(for: .milliseconds(Int(wait) + 50))
            if link.connecting, link.since == since { step(.tick) }
        }
    }

    private func lost() {
        unlinked()
        wake()
    }

    private func arrived(_ hello: Hello, on key: String) {
        linked = Reach(name: hello.name, key: key, addrs: hello.addrs)
        let previous = repos
        repos = hello.projects.map { project in
            var repo = previous.first { $0.id == project.repo } ?? Repo(id: project.repo, name: project.name, plannerMachine: hello.name, planner: .stopped)
            repo.name = project.name
            repo.plannerMachine = project.planner ?? hello.name
            repo.plannerKey = project.plannerKey ?? key
            repo.down = asleep.contains(repo.plannerKey)
            repo.lastSeen = asOf
            if let status = project.status { repo.planner = Planner(status: status, since: project.since ?? 0) }
            return repo
        }
        if !repos.contains(where: { $0.id == currentID }) {
            closeRound()
            currentID = repos.first?.id ?? ""
        }
        for old in keep.repos() { keep.context.delete(old) }
        for (order, repo) in repos.enumerated() {
            let status: String
            switch repo.planner {
            case .working: status = "working"
            case .elsewhere: status = "elsewhere"
            case .asks: status = "asks"
            case .blocked: status = "blocked"
            case .starting: status = "starting"
            case .idle: status = "idle"
            case .stopped: status = "not_running"
            }
            keep.context.insert(KeptRepo(id: repo.id, name: repo.name, machine: repo.plannerMachine, key: repo.plannerKey, status: status, since: 0, order: order))
        }
        keep.save()
        repos.map(\.id).forEach(rebuild)
        pairError = nil
    }

    private func reread() {
        guard live || onlyThroughOther else { return }
        Task {
            guard let hello = try? await backend.hello(), let key = linked?.key else { return }
            arrived(hello, on: key)
            if repo.plannerKey != key { relink() }
        }
    }

    private func catchUp(_ id: String) async throws {
        guard !id.isEmpty else { return }
        let here = linked?.name
        let held = (items[id] ?? []).filter { $0.machine == here }
        let unread = held.first { ($0.kind == "me" && $0.read == nil) || Self.unsettled($0) }?.seq
        let after = max(0, (unread ?? (held.last?.seq ?? 0) + 1) - 1)
        let page = try await backend.read(repo: id, after: after)
        merge(page.items, repo: id)
        change(id) { $0.planner = Planner(status: page.status, since: page.since) }
        await list(id)
        await syncQuiz(id)
    }

    private func merge(_ fresh: [Item], repo id: String) {
        let era = fresh.first?.machine ?? linked?.name ?? repos.first { $0.id == id }?.plannerMachine ?? ""
        var held = Dictionary((items[id] ?? []).map { ("\($0.machine ?? "")/\($0.seq)", $0) }, uniquingKeysWith: { $1 })
        for var item in fresh {
            item.machine = era
            held["\(era)/\(item.seq)"] = item
            keep.put(item, repo: id)
            if let client = item.client, let done = queued.first(where: { $0.id == client }) {
                queued.removeAll { $0.id == client }
                keep.context.delete(done)
            }
        }
        keep.save()
        items[id] = held.values.sorted { ($0.at, $0.seq) < ($1.at, $1.seq) }
        rebuild(id)
    }

    private func change(_ id: String, _ apply: (inout Repo) -> Void) {
        guard let index = repos.firstIndex(where: { $0.id == id }) else { return }
        apply(&repos[index])
        rebuild(id)
    }

    private func notice(_ notice: Notice) {
        switch notice {
        case .chat(let repo, let item): merge([item], repo: repo)
        case .planner(let repo, let status, let since): change(repo) { $0.planner = Planner(status: status, since: since) }
        case .tasks(let repo): if repo == currentID { refreshShelf() }
        case .quiz(let repo): Task { await readRounds(repo) }
        case .stats(let repo):
            if repo == currentID, tab == .stats {
                askedStats = .distantPast
                refreshStats()
            }
        case .projects: reread()
        }
    }

    private func rebuild(_ id: String) {
        guard let index = repos.firstIndex(where: { $0.id == id }) else { return }
        let planner = repos[index].planner
        let machine = repos[index].plannerMachine
        var chat: [ChatItem] = []
        var last = ""
        var previous: Double?
        var era: String?
        func moved(to place: String, id key: String) {
            chat.append(ChatItem(id: key, kind: .sys("The planner is on \(place) now. It doesn't know this conversation.")))
        }
        for item in items[id] ?? [] {
            let from = item.machine ?? machine
            if let era, era != from { moved(to: from, id: "\(from)/\(item.seq)-moved") }
            era = from
            if previous == nil || item.at - (previous ?? 0) > 3600 {
                chat.append(ChatItem(id: "\(from)/\(item.seq)-when", kind: .when(Self.clock.string(from: Date(timeIntervalSince1970: item.at)))))
            }
            previous = item.at
            let key = "\(from)/\(item.seq)"
            switch item.kind {
            case "me":
                if item.doc.choice == nil { chat.append(ChatItem(id: key, kind: .me(item.doc.text ?? "", receipt(item, planner)), seq: item.seq)) }
            case "say":
                last = item.doc.text ?? last
                chat.append(ChatItem(id: key, kind: .planner(Self.blocks(item.doc.text ?? "")), seq: item.seq))
            case "ask":
                last = item.doc.text ?? last
                chat.append(ChatItem(id: key, kind: .planner(Self.blocks(item.doc.text ?? "")), seq: item.seq))
                if let chosen = item.doc.chosen {
                    chat.append(ChatItem(id: "\(key)-chosen", kind: .answered(chosen), seq: item.seq))
                } else if from == machine {
                    chat.append(ChatItem(id: "\(key)-ask", kind: .ask((item.doc.choices ?? []).map { AskOption(label: $0.label, why: $0.why ?? "") }), seq: item.seq))
                }
            case "dialog":
                if let dialog = Dialog(item, id: key, who: "\(repos[index].name)'s planner", machine: from, here: from == machine) {
                    last = dialog.questions.first?.question ?? last
                    chat.append(ChatItem(id: key, kind: .dialog(dialog), seq: item.seq))
                }
            case "show":
                chat.append(ChatItem(id: key, kind: .planner([.code(snippet(item, repo: id))]), seq: item.seq))
            case "sys":
                chat.append(ChatItem(id: key, kind: .sys(item.doc.text ?? ""), seq: item.seq))
            case "round":
                if let round = item.doc.round { chat.append(ChatItem(id: key, kind: .round(round, item.doc.title ?? "Your round"), seq: item.seq)) }
            default: break
            }
        }
        if let era, era != machine { moved(to: machine, id: "\(machine)-moved") }
        for message in queued where message.repo == id && message.task == nil {
            let old = Date().timeIntervalSince(message.at) > 86400
            chat.append(ChatItem(id: message.id, kind: .me(message.text, old ? .dayOld : offline ? .waitingMachine(machine) : live ? .sent : .waitingLink)))
        }
        repos[index].chat = chat
        repos[index].lastLine = last
        rebuildShelf(index)
    }

    private func rebuildShelf(_ index: Int) {
        let id = repos[index].id
        let shelf = shelves[id]
        repos[index].desks = shelf?.desks ?? []
        repos[index].done = shelf?.done ?? []
        repos[index].landed = shelf?.landed ?? []
        repos[index].tasks = (shelf?.tasks ?? []).map { work($0, repo: id, machine: repos[index].plannerMachine) }
        repos[index].map = maps[id]?.subsystems ?? []
        let page = roundPages[id]
        repos[index].rounds = page?.rounds ?? []
        repos[index].writing = page?.writing
        repos[index].queued = page?.queued ?? []
        repos[index].failed = page?.failed
    }

    private func work(_ task: ShelfTask, repo: String, machine: String) -> WorkItem {
        let page = pages[task.id]
        let status = Status(wire: task.status)
        var item = WorkItem(id: task.id, name: task.name, status: status, desk: task.desk, machine: task.machine)
        item.agent = task.agent ?? "claude"
        item.age = Self.age(task.since)
        item.after = (task.after ?? []).map { $0.name ?? $0.id }.joined(separator: ", ")
        item.branch = task.branch
        item.firstMessage = page?.task.message ?? task.message
        item.unreachable = task.unreachable == true
        item.queue = task.queue
        item.failed = task.failed
        item.picking = picking.contains(task.id)
        var thread: [Message] = (page?.thread ?? []).enumerated().map { index, line in
            let time = Self.clock.string(from: Date(timeIntervalSince1970: line.at))
            return Message(id: "\(task.id)/\(index)", from: line.from, time: time, text: line.text, you: line.you, receipt: line.you ? Self.receipt(line, status) : .none, at: line.at)
        }
        func reply(_ id: String, _ at: Double, _ said: [ChatItem]) {
            let message = Message(id: id, from: task.name, time: Self.clock.string(from: Date(timeIntervalSince1970: at)), text: "", at: at, said: said)
            thread.insert(message, at: thread.firstIndex { $0.at > at } ?? thread.count)
        }
        let dialogs = (page?.items ?? []).compactMap { Dialog($0, id: "\(task.id)/item/\($0.seq)", task: task.id, who: task.name, machine: task.machine ?? machine) }
        item.asksInTerminal = dialogs.contains { $0.state.unsettled }
        let asked = dialogs.flatMap(\.questions).map(\.question)
        for words in page?.said ?? [] where !(words.asking && asked.contains { words.text.contains($0) }) {
            let id = "\(task.id)/said/\(words.at)"
            reply(id, words.at, [ChatItem(id: id, kind: .planner(Self.blocks(words.text)))])
        }
        for entry in page?.items ?? [] {
            let id = "\(task.id)/item/\(entry.seq)"
            let answered = page?.thread.contains { $0.you && $0.at > entry.at } == true
            if entry.kind == "dialog" {
                if let dialog = dialogs.first(where: { $0.seq == entry.seq }) { reply(id, entry.at, [ChatItem(id: id, kind: .dialog(dialog), seq: entry.seq, task: task.id)]) }
                continue
            }
            reply(id, entry.at, taskItems(entry, task: task.id, id: id, answered: answered))
        }
        let sent = Set((page?.thread ?? []).compactMap(\.client))
        for message in queued where message.task == task.id && !sent.contains(message.id) {
            let old = Date().timeIntervalSince(message.at) > 86400
            thread.append(Message(id: message.id, from: "you", time: Self.clock.string(from: message.at), text: message.text, you: true, receipt: old ? .dayOld : offline ? .waitingMachine(machine) : live ? .sent : .waitingLink))
        }
        item.thread = thread
        return item
    }

    private func taskItems(_ entry: Item, task: String, id: String, answered: Bool) -> [ChatItem] {
        if entry.kind == "show" {
            return [ChatItem(id: id, kind: .planner([.code(snippet(entry, repo: task, task: task))]), seq: entry.seq, task: task)]
        }
        var said = [ChatItem(id: id, kind: .planner(Self.blocks(entry.doc.text ?? "")), seq: entry.seq, task: task)]
        if entry.kind == "ask" {
            if let chosen = entry.doc.chosen {
                said.append(ChatItem(id: "\(id)-chosen", kind: .answered(chosen), seq: entry.seq, task: task))
            } else if !answered {
                said.append(ChatItem(id: "\(id)-ask", kind: .ask((entry.doc.choices ?? []).map { AskOption(label: $0.label, why: $0.why ?? "") }), seq: entry.seq, task: task))
            }
        }
        return said
    }

    private static func receipt(_ line: ThreadLine, _ status: Status) -> Receipt {
        if line.read != nil { return .read }
        if line.waits == "question" { return .waitingQuestion }
        switch status {
        case .waiting, .blocked, .stopped, .ready, .conflicts, .stale, .failed: return .waitingStart
        case .working, .needs: return .waitingTurn
        default: return .sent
        }
    }

    private static func age(_ since: Double) -> String {
        let seconds = Int(Date().timeIntervalSince1970 - since)
        if seconds < 60 { return "just now" }
        if seconds < 3600 { return "\(seconds / 60)m" }
        if seconds < 86400 { return "\(seconds / 3600)h" }
        return seconds < 172800 ? "yesterday" : "\(seconds / 86400)d"
    }

    private func applyShelf(_ page: ShelfPage, repo id: String) {
        shelves[id] = page
        keep.put(page: page, key: "shelf/\(id)")
        guard let index = repos.firstIndex(where: { $0.id == id }) else { return }
        rebuildShelf(index)
    }

    private func list(_ id: String) async {
        guard !id.isEmpty else { return }
        if let page = try? await backend.tasks(repo: id) { applyShelf(page, repo: id) }
    }

    func refreshShelf() {
        guard live else { return }
        guard !listing else {
            relist = true
            return
        }
        listing = true
        Task {
            defer { listing = false }
            repeat {
                relist = false
                await list(currentID)
                if let open = shelfPath.last { await read(open) }
            } while relist
        }
    }

    func read(_ id: String) async {
        guard let page = try? await backend.task(id) else { return }
        pages[id] = page
        keep.put(page: page, key: "task/\(id)")
        rebuild(currentID)
    }

    private func receipt(_ item: Item, _ planner: Planner) -> Receipt {
        if item.read != nil { return .read }
        if item.waits == "question", asking(item) { return .waitingQuestion }
        switch planner {
        case .working, .elsewhere, .asks, .blocked: return .waitingTurn
        case .starting, .stopped: return .waitingPlanner
        case .idle: return .sent
        }
    }

    static func blocks(_ text: String) -> [Block] {
        text.components(separatedBy: "\n\n").compactMap { part in
            let lines = part.split(separator: "\n").map(String.init)
            guard !lines.isEmpty else { return nil }
            if lines.allSatisfy({ $0.hasPrefix("- ") }) { return .list(lines.map { String($0.dropFirst(2)) }) }
            return .p(part)
        }
    }

    private func snippet(_ item: Item, repo: String, task: String? = nil) -> Snippet {
        snippet(item.doc, key: "\(repo)/\(item.machine ?? "")/\(item.seq)", task: task)
    }

    func snippet(_ doc: Doc, key: String, task: String? = nil) -> Snippet {
        if let kept = snippets[key] { return kept }
        let lines = doc.lines ?? []
        let file = doc.file ?? ""
        let first = doc.line ?? 1
        let marked = doc.hot ?? []
        let hot = marked.count == 2 && marked[0] <= marked[1] ? marked[0]...marked[1] : 0...0
        var offset = 0
        var coded: [CodeLine] = []
        let spans = backend.highlight(file: file, text: lines.joined(separator: "\n"))
        for (index, text) in lines.enumerated() {
            let length = text.utf8.count
            let inside = spans.filter { $0.start < offset + length && $0.end > offset }.map { TextSpan(start: max($0.start, offset) - offset, end: min($0.end, offset + length) - offset, capture: $0.capture) }
            coded.append(CodeLine(first + index, text, hot: hot.contains(first + index), spans: inside))
            offset += length + 1
        }
        let made = Snippet(id: key, file: file, lines: coded, commit: String((doc.commit ?? "").prefix(7)), task: task)
        snippets[key] = made
        return made
    }

    func task(_ id: String) -> WorkItem? { repo.tasks.first { $0.id == id } }

    private func applyQuiz(_ id: String) {
        guard let index = repos.firstIndex(where: { $0.id == id }) else { return }
        rebuildShelf(index)
    }

    private func saveQuiz() {
        kept.plays = plays
        keep.put(page: kept, key: "quiz/kept")
    }

    private func readRounds(_ id: String) async {
        guard !id.isEmpty, let page = try? await backend.quizRounds(repo: id) else { return }
        roundPages[id] = page
        keep.put(page: page, key: "quiz/rounds/\(id)")
        applyQuiz(id)
    }

    private func readMap(_ id: String) async {
        guard !id.isEmpty, let page = try? await backend.quizMap(repo: id) else { return }
        maps[id] = page
        keep.put(page: page, key: "quiz/map/\(id)")
        applyQuiz(id)
    }

    private func syncQuiz(_ id: String) async {
        await sendAnswers()
        await readRounds(id)
        await readMap(id)
        moveMap(id)
    }

    func openQuiz() {
        let id = currentID
        guard live, !id.isEmpty else { return }
        Task {
            await syncQuiz(id)
            guard id == currentID, repo.rounds.isEmpty, repo.writing == nil, repo.failed == nil, play == nil else { return }
            try? await backend.quizAhead(repo: id, about: nil, again: false)
            await readRounds(id)
        }
    }

    func tryWritingAgain() {
        let id = currentID
        Task {
            try? await backend.quizAhead(repo: id, about: nil, again: true)
            await readRounds(id)
        }
    }

    func quizMe(_ subsystem: String) {
        let id = currentID
        Task {
            try? await backend.quizAhead(repo: id, about: subsystem, again: false)
            await readRounds(id)
        }
    }

    var waitingForAnswers: Bool { kept.pending.contains { $0.repo == currentID } }

    private func playable(_ round: QuizRound) -> Bool {
        round.id != play?.round.id && result(round.id) == nil && !kept.pending.contains { $0.repo == currentID && $0.round == round.id } && round.answers.isEmpty
    }

    var nextRound: QuizRound? { repo.rounds.first { $0.about == nil && $0.taken == nil && playable($0) } }

    var extraRound: QuizRound? { repo.rounds.first { $0.about != nil && $0.taken == nil && playable($0) } }

    var unfinishedRound: QuizRound? { repo.rounds.first { !$0.answers.isEmpty && $0.id != play?.round.id && result($0.id) == nil } }

    func result(_ round: String) -> Int? { kept.results["\(currentID)/\(round)"] }

    func subjectRound(_ name: String) -> QuizRound? { repo.rounds.first { $0.about == name && $0.taken == nil && playable($0) } }

    func start(_ round: QuizRound) {
        if let play, !play.finished {
            if play.round.id == round.id { roundOpen = true }
            return
        }
        var fresh = RoundPlay(repo: currentID, round: round)
        for (name, tile) in repo.map.map({ ($0.name, $0.mastery) }) { if let tile { fresh.before[name] = tile } }
        for answer in round.answers.sorted(by: { $0.n < $1.n }) { fresh.answers.append(answer.pick) }
        fresh.index = min(fresh.answers.count, max(0, fresh.count - 1))
        play = fresh
        roundOpen = true
        saveQuiz()
    }

    func start(roundID: String) {
        if let round = repo.rounds.first(where: { $0.id == roundID }) { start(round) } else if play?.round.id == roundID { roundOpen = true }
    }

    func startNext() {
        if let round = extraRound ?? nextRound { start(round) }
    }

    func answer(_ choice: Int) {
        guard var current = play, !current.revealed else { return }
        let question = current.current
        current.answers.append(choice)
        current.revealed = true
        kept.pending.append(PendingAnswer(repo: current.repo, round: current.round.id, n: current.index, pick: choice, again: question.again))
        UINotificationFeedbackGenerator().notificationOccurred(choice == question.answer ? .success : .warning)
        withAnimation(.snappy) { plays[current.repo] = current }
        saveQuiz()
        Task { await sendAnswers() }
    }

    func nextQuestion() {
        guard var current = play else { return }
        if current.index + 1 >= current.count {
            current.finished = true
            kept.results["\(current.repo)/\(current.round.id)"] = current.right
        } else {
            current.index += 1
            current.revealed = false
        }
        withAnimation(.snappy) { plays[current.repo] = current }
        saveQuiz()
        rebuild(current.repo)
        if current.finished { Task { await syncQuiz(current.repo) } }
    }

    private func sendAnswers() async {
        guard !syncing else { return }
        syncing = true
        defer { syncing = false }
        while live, let next = kept.pending.first(where: { answer in repos.first { $0.id == answer.repo }?.plannerKey == linked?.key }) {
            do {
                try await backend.quizAnswer(round: next.round, n: next.n, pick: next.pick, again: next.again)
            } catch let refused as Refused where refused.code != "unreachable" {
                log("couldn't keep an answer: \(refused.message)")
            } catch {
                return
            }
            if let sent = kept.pending.firstIndex(of: next) { kept.pending.remove(at: sent) }
            saveQuiz()
        }
    }

    private func moveMap(_ id: String) {
        guard var current = plays[id], current.finished, current.moves.isEmpty, !kept.pending.contains(where: { $0.repo == id && $0.round == current.round.id }) else { return }
        let names = Set(current.round.questions.compactMap(\.subsystem))
        let tiles = repos.first { $0.id == current.repo }?.map ?? []
        current.moves = tiles.filter { names.contains($0.name) }.map { MapMove(name: $0.name, from: current.before[$0.name] ?? 0, to: $0.mastery ?? 0) }
        plays[id] = current
        saveQuiz()
    }

    func closeRound() {
        roundOpen = false
        if play?.finished == true {
            play = nil
            saveQuiz()
        }
    }

    func anotherRound() {
        guard nextRound != nil else { return }
        play = nil
        startNext()
    }

    func ageMessage(repo: String, task: String?) {
        let message = Queued(id: UUID().uuidString, repo: repo, text: "Written yesterday", at: Date().addingTimeInterval(-90000), task: task)
        queued.append(message)
        keep.context.insert(message)
        keep.save()
    }

    func flipFixtureLink() {
        guard let fixtures = backend as? FixtureBackend else { return }
        fixtures.down.toggle()
        showChipPop = false
        if fixtures.down { return lost() }
        generation += 1
        waking = false
        wake()
    }

    func deskCount(_ machine: String) -> Int { repo.tasks.filter { $0.desk == machine }.count }

    func pick(_ id: String) {
        guard live else { return }
        if repo.desks.count > 1 {
            pendingPick = id
        } else if let desk = repo.desks.first {
            choose(desk: desk.machine, for: id)
        } else {
            pickError = "None of your machines is a Mac, so there's no Desk to pick it for."
        }
    }

    func choose(desk: String, for id: String) {
        pendingPick = nil
        if deskCount(desk) >= 3 {
            pickFull = desk
            fullFor = id
            return
        }
        landPick(id, desk: desk, room: nil)
    }

    func shelve(_ moved: String) {
        guard let id = fullFor, let desk = pickFull else { return }
        pickFull = nil
        fullFor = nil
        landPick(id, desk: desk, room: moved)
    }

    private func landPick(_ id: String, desk: String, room: String?) {
        let index = repos.firstIndex { $0.id == currentID }
        picking.insert(id)
        if let index { rebuildShelf(index) }
        Task {
            defer {
                picking.remove(id)
                if let index, index < repos.count { rebuildShelf(index) }
            }
            do {
                try await backend.pick(task: id, desk: desk, room: room)
                UINotificationFeedbackGenerator().notificationOccurred(.success)
            } catch let refused as Refused where refused.code == "task_limit" {
                pickFull = desk
                fullFor = id
            } catch {
                pickError = error.localizedDescription
            }
            await list(currentID)
            await read(id)
        }
    }

    func message(task id: String, text: String) {
        let message = Queued(id: UUID().uuidString, repo: currentID, text: text, at: Date(), task: id)
        queued.append(message)
        keep.context.insert(message)
        keep.save()
        rebuild(currentID)
        flush()
    }

    static let keptRecent = 20

    func refreshBusy() {
        guard linked != nil else { return }
        Task { if let page = try? await backend.busy() { busy = Dictionary(grouping: page.projects, by: \.repo) } }
    }

    func needsYou(_ repo: Repo) -> Bool {
        repo.planner == .asks || repo.planner == .blocked || busy[repo.id, default: []].contains { $0.needs > 0 }
    }

    private func working(_ repo: Repo) -> Bool {
        if case .working = repo.planner { return true }
        return busy[repo.id, default: []].contains { $0.working > 0 }
    }

    var reposByUse: [Repo] {
        let opened = ([currentID] + recent).reduce(into: [String]()) { ids, id in if !ids.contains(id) { ids.append(id) } }.compactMap { id in repos.first { $0.id == id } }
        let rest = repos.filter { repo in !opened.contains { $0.id == repo.id } }
        let rank = { (repo: Repo) in self.needsYou(repo) ? 0 : self.working(repo) ? 1 : 2 }
        return opened + rest.enumerated().sorted { (rank($0.element), $0.offset) < (rank($1.element), $1.offset) }.map(\.element)
    }

    func selectRepo(_ id: String) {
        if id != currentID { closeRound() }
        currentID = id
        UserDefaults.standard.set(id, forKey: "repo")
        recent = Array(([id] + recent.filter { old in old != id && repos.contains { $0.id == old } }).prefix(Self.keptRecent))
        UserDefaults.standard.set(recent, forKey: "recentRepos")
        showRepos = false
        guard paired else { return }
        if linked == nil || (repo.plannerKey != linked?.key && !repo.plannerKey.isEmpty) {
            relink()
            return
        }
        if linkPath != .off { step(.answered(linkPath)) }
        guard live else { return }
        Task { try? await catchUp(id) }
        afterTabChange()
    }

    func select(_ new: AppTab) {
        if new == tab, new == .chat { toLatest += 1 }
        tab = new
    }

    func afterTabChange() {
        switch tab {
        case .shelf: refreshShelf()
        case .machines: refreshMachines()
        case .stats:
            askedStats = .distantPast
            refreshStats()
        case .quiz: openQuiz()
        case .chat: toLatest += 1
        }
    }

    private func applyMachines(_ page: MachinesPage, repo id: String) {
        machinePages[id] = page
        keep.put(page: page, key: "machines/\(id)")
    }

    func refreshMachines() {
        guard linked != nil else { return }
        let id = currentID
        Task { if let page = try? await backend.machines(repo: id) { applyMachines(page, repo: id) } }
    }

    func refreshStats() {
        guard live, Date().timeIntervalSince(askedStats) >= 60 else { return }
        askedStats = Date()
        let id = currentID
        Task {
            guard let reply = try? await backend.stats(repo: id) else { return }
            let page = reply.keeping(statsPages[id])
            statsPages[id] = page
            keep.put(page: page, key: "stats/\(id)")
        }
    }

    func movePlanner(to machine: String) {
        guard linked != nil, !moving else { return }
        moving = true
        let id = currentID
        Task {
            defer { moving = false }
            do {
                let moved = try await backend.move(repo: id, machine: machine)
                UINotificationFeedbackGenerator().notificationOccurred(.success)
                change(id) {
                    $0.plannerMachine = moved.planner
                    $0.plannerKey = moved.plannerKey
                    $0.planner = .starting
                }
                relink()
            } catch {
                pickError = "Couldn't move the planner: \(error.localizedDescription)"
            }
        }
    }

    func askLocalNetwork() {
        backend.askLocalNetwork()
    }

    func beginScan() {
        pairError = nil
        pairStep = .scan
        if fixture {
            Task {
                try? await Task.sleep(for: .seconds(4))
                scanned("fixture")
            }
        }
    }

    func scanned(_ code: String) {
        pairStep = .confirm
        Task {
            do {
                _ = try await backend.pair(scanned: code)
                let hello = try await backend.connect(to: nil)
                arrived(hello, on: hello.key)
                step(.answered(.lan))
                pairStep = .done
                await measure()
            } catch {
                pairError = error.localizedDescription
                pairStep = .start
            }
        }
    }

    func finishPairing(repo id: String) {
        paired = true
        active = true
        selectRepo(id)
        Task {
            try? await catchUp(id)
            flush()
            poll(generation)
        }
    }

    func forgetPairing(keepingKey: Bool = false) {
        generation += 1
        if keepingKey { backend.leave() } else { backend.forget() }
        keep.wipe()
        items = [:]
        queued = []
        shelves = [:]
        pages = [:]
        maps = [:]
        roundPages = [:]
        kept = QuizKept()
        plays = [:]
        machinePages = [:]
        statsPages = [:]
        repos = []
        currentID = ""
        paired = false
        pairStep = .start
        unlinked()
        link = LinkState(state: "offline", why: "unreachable", since: 0)
        linkKey = ""
    }

    func send(_ text: String) {
        let message = Queued(id: UUID().uuidString, repo: currentID, text: text, at: Date())
        queued.append(message)
        keep.context.insert(message)
        keep.save()
        rebuild(currentID)
        flush()
    }

    private func flush() {
        guard live, !flushing else { return }
        flushing = true
        Task {
            defer { flushing = false }
            while live, let next = queued.first(where: { message in Date().timeIntervalSince(message.at) <= 86400 && repos.first { $0.id == message.repo }?.plannerKey == linked?.key }) {
                do {
                    if let task = next.task {
                        try await backend.tell(task: task, id: next.id, text: next.text)
                        await read(task)
                        drop(next.id)
                        continue
                    }
                    let item = try await backend.send(repo: next.repo, id: next.id, text: next.text)
                    merge([item], repo: next.repo)
                } catch let refused as Refused where refused.code == "moved" {
                    reread()
                    return
                } catch let refused as Refused where refused.code != "unreachable" {
                    drop(next.id)
                    if next.task != nil {
                        pickError = "Couldn't send that: \(refused.message)"
                        continue
                    }
                    let repo = next.repo
                    let warning = Item(seq: (items[repo]?.last?.seq ?? 0), at: Date().timeIntervalSince1970, kind: "sys", doc: Doc(text: "Couldn't send that: \(refused.message)"))
                    merge([warning], repo: repo)
                } catch {
                    return
                }
            }
        }
    }

    private func drop(_ id: String) {
        guard let message = queued.first(where: { $0.id == id }) else { return }
        queued.removeAll { $0.id == id }
        keep.context.delete(message)
        keep.save()
        rebuild(message.repo)
    }

    func resendAged(_ id: String, keep hold: Bool) {
        if hold {
            queued.first { $0.id == id }?.at = Date()
            keep.save()
            rebuild(currentID)
            flush()
        } else {
            drop(id)
        }
    }

    private func chosen(_ task: String, seq: Int, _ choice: String?) {
        if let index = pages[task]?.items.firstIndex(where: { $0.seq == seq }) {
            pages[task]?.items[index].doc.chosen = choice
            rebuild(currentID)
        }
    }

    private static func unsettled(_ item: Item) -> Bool {
        item.kind == "dialog" && DialogState(rawValue: item.doc.state ?? "")?.unsettled == true
    }

    private func asking(_ message: Item) -> Bool {
        items.values.contains { $0.contains(message) && $0.contains(where: { Self.unsettled($0) && $0.machine == message.machine }) }
    }

    var dialogOpen: Bool { (items[currentID] ?? []).contains { Self.unsettled($0) && $0.machine == repo.plannerMachine } }

    func draft(_ dialog: Dialog) -> DialogDraft { drafts[dialog.id] ?? DialogDraft(dialog.questions) }

    private func mark(_ dialog: Dialog, repo: String, _ state: DialogState) {
        if let task = dialog.task {
            if let index = pages[task]?.items.firstIndex(where: { $0.seq == dialog.seq }) { pages[task]?.items[index].doc.state = state.rawValue }
        } else if let index = items[repo]?.firstIndex(where: { $0.kind == "dialog" && $0.seq == dialog.seq && $0.machine == dialog.machine }) {
            items[repo]?[index].doc.state = state.rawValue
        }
        rebuild(repo)
    }

    func answer(_ dialog: Dialog) {
        let draft = draft(dialog)
        let answers = dialog.questions.enumerated().compactMap { draft.answer($0.offset, $0.element) }
        guard live, answers.count == dialog.questions.count else { return }
        let repo = currentID
        let id = UUID().uuidString
        mark(dialog, repo: repo, .sending)
        Task {
            do {
                if let task = dialog.task {
                    try await backend.answer(task: task, id: id, seq: dialog.seq, answers: answers)
                    await read(task)
                } else {
                    merge([try await backend.answer(repo: repo, id: id, seq: dialog.seq, answers: answers)], repo: repo)
                }
            } catch {
                drafts[dialog.id, default: draft].error = "Couldn't send that: \(error.localizedDescription)"
                mark(dialog, repo: repo, dialog.state)
                guard live else { return }
                if let task = dialog.task {
                    await read(task)
                } else if let page = try? await backend.read(repo: repo, after: dialog.seq - 1) {
                    merge(page.items, repo: repo)
                }
            }
        }
    }

    func answerAsk(_ item: ChatItem, _ option: AskOption) {
        if let task = item.task {
            chosen(task, seq: item.seq, option.label)
            Task {
                do {
                    try await backend.choose(task: task, id: UUID().uuidString, seq: item.seq, choice: option.label)
                    await read(task)
                } catch {
                    chosen(task, seq: item.seq, nil)
                    pickError = "Couldn't send that: \(error.localizedDescription)"
                }
            }
            return
        }
        let repo = currentID
        if let index = items[repo]?.firstIndex(where: { $0.seq == item.seq }) {
            items[repo]?[index].doc.chosen = option.label
            rebuild(repo)
        }
        Task {
            do {
                let sent = try await backend.choose(repo: repo, id: UUID().uuidString, seq: item.seq, choice: option.label)
                merge([sent], repo: repo)
            } catch {
                if let index = items[repo]?.firstIndex(where: { $0.seq == item.seq }) {
                    items[repo]?[index].doc.chosen = nil
                    rebuild(repo)
                }
            }
        }
    }
}
