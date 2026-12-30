import AppKit
import KannaWindows

struct DeskEntry {
    let task: String
    let name: String?
    let message: String?
    let born: Double?
    let machine: String
    let here: Bool
    let pane: String?
    let workspace: String?
    let awaySince: Double?
    let starts: Bool
    let why: String?
    let state: String?
    let live: JSON

    init?(_ row: JSON) {
        guard let machine = row["machine"]?.string else { return nil }
        let here = row["here"]?.bool == true
        let row = here ? row : MachineIDs.qualified(row, on: machine)
        guard let task = row["id"]?.string else { return nil }
        self.task = task
        self.machine = machine
        self.here = here
        name = row["name"]?.string
        message = row["message"]?.string
        born = row["born"]?.number
        pane = row["pane"]?.string
        workspace = row["workspace"]?.string
        awaySince = row["awaySince"]?.number
        starts = row["starts"]?.bool == true
        why = row["why"]?.string
        state = row["state"]?.string
        live = row["live"] ?? [:]
    }

    var link: String? { here ? nil : machine }
    var running: Bool { live["running"]?.bool == true }
}

struct DeskProject {
    static let alone = "local:"

    let key: String
    let folder: String?
    let limit: Int
    let count: Int
    let desk: [DeskEntry]
    let shelf: [DeskEntry]
    let merging: [DeskEntry]
    let left: [JSON]

    init?(_ project: JSON) {
        guard let key = project["project"]?.string else { return nil }
        let rows = { (list: String) in (project[list]?.array ?? []).compactMap(DeskEntry.init) }
        self.key = key
        folder = project["folder"]?.string.map(canonical)
        desk = rows("desk")
        shelf = rows("shelf")
        merging = rows("merging")
        limit = project["limit"]?.number.map { Int($0) } ?? DeskPage.limit
        count = project["count"]?.number.map { Int($0) } ?? desk.count
        left = project["left"]?.array ?? []
    }
}

extension AppController {
    var manyMachines: Bool {
        (links?.peers ?? []).contains { $0["trusted"]?.bool == true && $0["revoked"]?.bool != true && $0["name"]?.string != nil }
            || (projects ?? []).contains { ($0.desk + $0.shelf + $0.merging).contains { !$0.here } }
    }

    var deskEntriesByAge: [DeskEntry] { (projects ?? []).flatMap(\.desk) }

    func workspaceID(_ entry: DeskEntry) -> String? { entry.workspace ?? taskWorkspaces[entry.task] }

    var deskWorkspaces: [String] { deskEntriesByAge.compactMap(workspaceID) }

    func onDesk(_ workspace: JSON) -> Bool { workspace["id"]?.string.map(deskWorkspaces.contains) == true }

    func deskEntry(of pane: String) -> DeskEntry? {
        let workspace = published["workspaces"]?.array?.first { $0["dock"]?["pane"]?.string == pane }?["id"]?.string
        return deskEntriesByAge.first { $0.pane == pane || $0.task == pane || workspace != nil && workspaceID($0) == workspace }
    }

    func taskID(_ reference: String) -> String { deskEntry(of: reference)?.task ?? reference }

    func projectsChanged(_ list: [JSON]) {
        let before = Set(deskWorkspaces)
        let first = projects == nil
        let next = list.compactMap(DeskProject.init)
        projects = next
        for project in next {
            if let folder = project.folder, !project.key.hasPrefix(DeskProject.alone) { identities[folder] = project.key }
            for entry in project.desk + project.shelf + project.merging {
                if let workspace = entry.workspace { taskWorkspaces[entry.task] = workspace }
            }
        }
        let now = Set(deskWorkspaces)
        let left = physical.desks.compactMap { desk in desk.active.flatMap { now.contains($0) ? nil : (desk.id, $0) } }
        if first || now != before { relayoutSoon() }
        restate()
        for (desk, workspace) in left {
            if let note = leftNote(workspace) { controllers[desk]?.note = note }
        }
        refreshSoon()
    }

    private func leftNote(_ workspace: String) -> String? {
        guard manyMachines, let task = taskWorkspaces.first(where: { $0.value == workspace })?.key, !deskEntriesByAge.contains(where: { $0.task == task }) else { return nil }
        let id = MachineIDs.bare(task)
        guard let left = (projects ?? []).lazy.flatMap(\.left).first(where: { $0["id"]?.string == id }),
              let how = left["how"]?.string, let machine = left["machine"]?.string, machine != links?.name else { return nil }
        return DeskText.left(left["name"]?.string ?? id, how: how, on: machine)
    }

    func oneDesk(at location: String?, key kept: String? = nil) -> DeskProject? {
        guard let location, let projects else { return nil }
        let (machine, path) = MachineIDs.split(location: rootLocation(location))
        if machine == nil, let own = projects.first(where: { $0.folder == path }) { return own }
        if let machine, let peer = links?.peers.first(where: { $0["name"]?.string == machine })?["key"]?.string,
           let own = projects.first(where: { $0.key == "\(DeskProject.alone)\(peer):\(path)" }) { return own }
        guard let key = identities[rootLocation(location)] ?? kept else { return nil }
        if machine == nil, key.hasPrefix("commit:"), projects.contains(where: { project in project.key.hasPrefix(DeskProject.alone) && project.folder.map { identities[$0] == key } == true }) { return nil }
        return projects.first { $0.key == key }
    }

    func oneDesk(of desk: DeskRecord) -> DeskProject? { oneDesk(at: deskProject(desk), key: desk.key) }

    func location(of project: DeskProject, for entry: DeskEntry) -> String? {
        project.folder ?? identities.filter { $0.value == project.key && MachineIDs.split(location: $0.key).machine == entry.link }.keys.min()
    }

    func away(_ machine: String?, since: Double?) -> Bool {
        guard let machine, offline(machine) else { return false }
        return since != nil || lastSeen[machine] != nil || incompatible(machine)
    }

    func offlineText(_ machine: String?, since: Double?) -> String? {
        guard let machine, away(machine, since: since) else { return nil }
        return DeskText.offline(since: since ?? lastSeen[machine]?.timeIntervalSince1970)
    }

    func deskRows(_ projects: [DeskProject]) -> [DeskTask] {
        let many = manyMachines
        let shown = Set(physical.desks.compactMap(\.shows))
        let workspaces = Dictionary((published["workspaces"]?.array ?? []).compactMap { ws in ws["id"]?.string.map { ($0, ws) } }, uniquingKeysWith: { first, _ in first })
        let recent = physical.deskTasks
        let rows = projects.flatMap(\.desk).enumerated().compactMap { at, entry -> (Int, DeskTask)? in
            let workspace = workspaceID(entry)
            if let workspace, shown.contains(workspace) { return nil }
            let known = workspace.flatMap { workspaces[$0] }
            let pane = known?["dock"]?["pane"]?.string ?? entry.pane
            let id = pane ?? entry.task
            let place = recent.firstIndex { $0.workspace == workspace }
            let heard = entry.live["status"]?.string
            let status = pane.flatMap { agentStatuses.statuses[$0] } ?? (entry.running ? heard : nil) ?? entry.state
            let task = DeskTask(id: id, title: taskTitle(id, name: entry.name), idleSince: entry.live["idleSince"]?.number, status: status,
                                detail: pane.map(taskDetail).flatMap { $0.isEmpty ? nil : $0 } ?? entry.live["branch"]?.string ?? "",
                                agent: known?["agent"]?.string ?? entry.live["agent"]?.string, place: "\(entry.machine) · \(pathLabel(entry.link))",
                                offline: offlineText(entry.link, since: entry.awaySince), made: at,
                                stack: ShelfTask.stack(entry.live), task: entry.task, machine: many ? entry.machine : nil, why: entry.why, opens: known?["dock"]?["pane"]?.string != nil)
            return (place ?? .max, task)
        }
        return DeskOrder.byAge(rows, made: \.0).map(\.1)
    }

    func shelfRows(_ projects: [DeskProject]) -> [ShelfTask] {
        let known = Dictionary(shelf.compactMap { entry in entry["id"]?.string.map { ($0, entry) } }, uniquingKeysWith: { first, _ in first })
        let many = manyMachines
        return projects.flatMap { $0.shelf.map { ($0, false) } + $0.merging.map { ($0, true) } }.compactMap { row, merging in
            guard let name = row.name ?? known[row.task]?["name"]?.string else { return nil }
            guard case .object(let heard) = row.live else { return nil }
            var fields = heard
            fields["held"] = row.pane.map { .string($0) }
            if case .object(let own)? = known[row.task], !offline(row.link) { fields.merge(own) { _, new in new } }
            let entry = JSON.object(fields)
            let pane = entry["held"]?.string
            let away = offlineText(row.link, since: row.awaySince)
            let running = entry["running"]?.bool == true && pane.flatMap { agentStatuses.statuses[$0] } != "exited"
            let status = offline(row.link) ? nil : entry["running"]?.bool == true ? pane.flatMap { agentStatuses.statuses[$0] } ?? entry["status"]?.string : ShelfTask.last(stopped: entry["stopped"]?.string)
            let waits = (entry["waits"]?.array ?? []).compactMap { $0["name"]?.string ?? $0["id"]?.string }
            return ShelfTask(id: row.task, name: name, message: entry["message"]?.string ?? row.message, from: entry["by"]?.string.flatMap(taskName), madeAt: entry["madeAt"]?.number ?? row.born, waits: waits,
                             agent: ShelfTask.program(entry["agent"]?.string), pane: pane, branch: entry["branch"]?.string, stack: ShelfTask.stack(entry), status: status, queue: QueueSpot(entry["queue"]) ?? (merging ? QueueSpot(["state": "waiting"]) : nil),
                             failed: entry["mergeFailed"]?["why"]?.string, running: running, failedEntry: entry["mergeFailed"]?["queue"]?.string, holding: ShelfTask.holding(entry, running: running, status: status),
                             machine: many ? row.machine : nil, offline: away, state: row.state)
        }
    }

    func runningOnShelf(_ projects: [DeskProject]) -> [JSON] {
        projects.flatMap(\.shelf).filter { $0.running }.compactMap { entry in
            guard let workspace = workspaceID(entry), let ws = published["workspaces"]?.array?.first(where: { $0["id"]?.string == workspace }),
                  let pane = ws["dock"]?["pane"]?.string else { return nil }
            return ["task": .string(pane), "type": "term", "tabs": ws["tabs"] ?? []]
        }
    }

    func openRow(_ id: String, from window: String) {
        if activateTask(id, into: window) != nil { return }
        guard let controller = controllers[window], let task = controller.deskTasks.first(where: { $0.id == id }) else { return }
        guard task.offline == nil, task.machine == nil || !offline(MachineIDs.machine(of: task.identity)) else {
            controller.note = DeskText.opens(task.title, when: task.machine ?? "its machine")
            return refresh()
        }
        startTask(task.identity, from: window)
    }
}
