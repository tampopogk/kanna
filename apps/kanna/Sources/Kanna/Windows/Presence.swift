import AppKit
import KannaWindows

extension AppController {
    private static var now: Double { ProcessInfo.processInfo.systemUptime }

    var shownWorkspaces: Set<String> {
        let desks = physical.desks.compactMap { $0.shows ?? $0.planner }
        let own = windows.filter { $0["desk"]?.bool != true }.compactMap { $0["workspace"]?.string }
        return Set(desks + own)
    }

    func tellShowing() {
        let shown = Dictionary(grouping: shownWorkspaces, by: { MachineIDs.machine(of: $0) ?? "" })
        for link in links?.all ?? [] where link.attached {
            let machine = link.machine ?? ""
            let ids = Set((shown[machine] ?? []).map(MachineIDs.bare))
            guard showing[machine] != ids else { continue }
            showing[machine] = ids
            link.notice("showing", ["workspaces": .array(ids.sorted().map { .string($0) })])
        }
    }

    func installUse() {
        NSEvent.addLocalMonitorForEvents(matching: [.keyDown, .scrollWheel]) { [weak self] event in
            MainActor.assumeIsolated { self?.used() }
            return event
        }
        NotificationCenter.default.addObserver(forName: NSApplication.didBecomeActiveNotification, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.used() }
        }
    }

    func used() {
        switch useClock.use(at: Self.now) {
        case .send: tellUse()
        case .wait(let seconds):
            DispatchQueue.main.asyncAfter(deadline: .now() + seconds) { [weak self] in
                MainActor.assumeIsolated {
                    guard let self else { return }
                    self.useClock.fire(at: Self.now)
                    self.tellUse()
                }
            }
        case .nothing: break
        }
    }

    private func tellUse() {
        guard let ago = useClock.ago(at: Self.now) else { return }
        for link in links?.all ?? [] { link.notice("active", ["ago": .number(ago)]) }
    }

    func tellUse(on machine: String?) {
        guard let ago = useClock.ago(at: Self.now) else { return }
        links?.link(machine)?.notice("active", ["ago": .number(ago)])
    }
}
