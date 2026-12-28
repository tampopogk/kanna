import AppKit

extension AppController {
    func loadQueue(_ controller: WindowController) {
        guard let root = controller.projectRoot else { return }
        let (machine, path) = MachineIDs.split(location: root)
        request("queue", ["action": "list", "repo": .string(path), "recent": 8], on: .some(machine)) { [weak self, weak controller] reply in
            guard let self, let controller, controller.projectRoot == root, let list = reply["queue"]?.array else { return }
            let counted = controller.mergeCount
            if let view = reply["view"], let groups = view["groups"]?.array {
                let live = groups.flatMap { group in (group["rows"]?.array ?? []).map { QueueEntry($0, on: group) } }
                let ended = (view["recent"]?.array ?? []).map(QueueEntry.init)
                controller.queue = live + ended
                controller.queueLive = view["live"]?.number.map { Int($0) }
                controller.queueAway = groups.compactMap(QueueAway.init).first
            } else {
                controller.queue = list.map(QueueEntry.init)
                controller.queueLive = nil
                controller.queueAway = nil
            }
            controller.queueBatch = reply["batches"]?.array?.first { $0["state"]?.string == "open" }.map(QueueBatch.init)
            controller.queueOrigin = reply["origins"]?.array?.compactMap(QueueOrigin.init).first
            guard controller.shownPage == WindowController.pages[5] else {
                if controller.mergeCount != counted { redraw(controller) }
                return
            }
            redraw(controller)
            controller.queuePage.motion.caughtUp()
        }
        guard queueTimer == nil else { return }
        queueTimer = Timer.scheduledTimer(withTimeInterval: 2, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated { self?.refreshQueues() }
        }
    }

    func queued(_ view: JSON) -> JSON {
        guard case .object(var fields) = view, case .array(let windows)? = fields["windows"] else { return view }
        fields["windows"] = .array(windows.map { window in
            guard case .object(var shown) = window, let id = shown["id"]?.string, shown["dock"]?["pane"]?.string == nil, let controller = controllers[id], let panes = controller.queuePanes else { return window }
            let share = physical.queueShare(id)
            let top: JSON = ["pane": .string(panes.entries), "type": "queue", "size": .number(share)]
            let below = controller.queueEndedShare
            let ended: JSON? = panes.ended.map { ["pane": .string($0), "type": "term", "size": .number(below)] }
            let entry: JSON = ["pane": .string(panes.entry), "type": .string(panes.type), "size": .number(ended == nil ? 1 - share : 1 - below)]
            let bottom: JSON = ended.map { ["split": "column", "children": [$0, entry], "size": .number(1 - share)] } ?? entry
            let lead = shown["lead"]?["pane"] ?? .null
            let focus: JSON? = controller.queueFocus.map { role in
                switch role {
                case .entries: top
                case .entry: entry
                case .ended: ended ?? entry
                }
            }
            let zoom = shown["zoomed"]?.string != nil
            shown["queue"] = panes.mark
            shown["focused"] = focus?["pane"] ?? lead
            shown["zoomed"] = zoom ? focus?["pane"] ?? lead : .null
            shown["root"] = zoom ? focus ?? .null : ["split": "column", "children": [top, bottom]]
            return .object(shown)
        })
        return .object(fields)
    }

    func draw(_ controller: WindowController, _ window: JSON) {
        readyQueue(controller)
        controller.render(window, panes)
        guard window["queue"] != controller.queuePanes?.mark else { return }
        restate()
        guard let again = self.window(controller.id) else { return }
        controller.render(again, panes)
    }

    private func readyQueue(_ controller: WindowController) {
        guard controller.page == MergeQueuePage.title else { return }
        if queueTimer == nil { loadQueue(controller) }
        controller.queuePage.show(controller.queue, batch: controller.queueBatch, origin: controller.queueOrigin, away: controller.queueAway)
        controller.queueMachine = controller.queuePage.selected?.machine ?? controller.projectRoot.flatMap { MachineIDs.split(location: $0).0 }
        let entry = controller.queueEntry
        if let ended = controller.queueEnded { shows(Replay.id(ended.path, on: controller.queueMachine, version: ended.stamp), in: ended.id) }
        guard let path = entry.path else { return }
        if entry.type == "term" { return shows(Replay.id(path, on: controller.queueMachine), in: entry.id) }
        guard !contents.shows(entry.id) else { return }
        contents.start(["id": .string(entry.id), "type": .string(entry.type), "path": .string(path)])
    }

    func queuePanes(holding pane: String) -> (controller: WindowController, role: WindowController.QueueRole)? {
        for controller in controllers.values {
            guard let panes = controller.queuePanes, panes.ids.contains(pane) else { continue }
            return (controller, pane == panes.entries ? .entries : pane == panes.ended ? .ended : .entry)
        }
        return nil
    }

    func fixed(_ pane: String) -> Bool { queuePanes(holding: pane) != nil }

    func showQueue(_ controller: WindowController, at entry: String) {
        controller.page = WindowController.pages[5]
        controller.queuePage.pick(entry)
        loadQueue(controller)
        redraw(controller)
    }

    func retryOrigin(_ controller: WindowController) {
        guard let root = controller.projectRoot else { return }
        let (machine, path) = MachineIDs.split(location: root)
        controller.note = ""
        request("queue", ["action": "retry", "repo": .string(path)], on: .some(machine)) { [weak self, id = controller.id] reply in
            self?.noted(id, reply, otherwise: "origin wasn't asked again")
            self?.queueChanged()
        }
    }

    func queueChanged() {
        controllers.values.filter { $0.shownPage == WindowController.pages[5] }.forEach(loadQueue)
    }

    private func refreshQueues() {
        let projects = controllers.values.filter { $0.projectRoot != nil }
        guard !projects.isEmpty else {
            queueTimer?.invalidate()
            queueTimer = nil
            return
        }
        projects.forEach(loadQueue)
    }
}
