import AppKit
import KannaPerf
import KannaWindows

@MainActor
final class WindowController: NSObject, NSWindowDelegate {
    static let divider: CGFloat = 1

    let id: String
    let window: NSWindow
    private let stage = StageView()
    private let content = StageView()
    private let dockStage = NSView()
    private let deskStage = NSView()
    private(set) var dockDivider: DockDividerView?
    var relayout: (() -> Void)? { didSet { content.onLayout = relayout } }
    let tabBar = TabBar()
    let deskStrip = DeskStrip()
    let deskView = DeskView()
    let machinesPage = MachinesPage()
    let buildsPage = BuildsPage()
    let statsPage = StatsPage()
    let schedulesPage = SchedulesPage()
    let queuePage = MergeQueuePage()
    let queueNote = QueueNote()
    enum QueueRole { case entries, entry, ended }
    var queueEndedShare = 0.4
    var queueFocus: QueueRole?
    var queueMachine: String?
    private var splitTab: String?
    static let pages = ["Desk", "Machines", "Builds", "Stats", "Schedules", MergeQueuePage.title]
    var builds: [BuildMac] = []
    var queue: [QueueEntry]?
    var queueLive: Int?
    var mergeCount: Int { queueLive ?? merging.count }
    var queueAway: QueueAway?
    var queueBatch: QueueBatch?
    var queueOrigin: QueueOrigin?
    var stats: StatsReport?
    var statsRoot: String?
    var schedules: [ScheduleRow]?
    var schedulesRepo: String?
    var page: String?
    var deskTab: String?
    var onDeskTab: ((String?, String?) -> Void)?
    var machines: [MachineRow] = []
    var phones: [String] = []
    var cloud = CloudSummary.none
    var cloudPasskeys = false
    var stale: String?
    var headerTip: String?
    private var pageShown: String?
    var shownPage: String? { pageShown }
    private(set) var pages: [String] = []
    private var deskViewed = false
    var deskTasks: [DeskTask] = []
    var active: String?
    var others: [DeskTask] { deskTasks.filter { $0.id != active } }
    var switchable: [DeskTask] { others.filter(\.opens) }
    var keys: [String: String] { DeskOrder.keys(switchable.map(\.id)) }
    var deskDocks: [JSON] = []
    var shelf: [ShelfTask] = []
    var merging: [ShelfTask] = []
    var tally = DeskCount(0, of: DeskPage.limit)
    var dimmed: Set<String> = []
    var note = ""
    var project = ""
    var projectRoot: String?
    private var cheerAt = Int.random(in: 0..<DeskView.cheers.count)
    var cheer: String { DeskView.cheers[cheerAt] }
    private var deskTask = false
    let agentHeader = AgentHeader()
    var headerText = ""
    var titlePrefix: String?
    private(set) var desk = false
    private(set) var emptyDesk = false
    private(set) var leadShown: String?
    private(set) var tabless = false
    private var keyed = false
    var onCloseRequest: (() -> Void)?
    var onBecomeKey: (() -> Void)?
    var onFrameChange: (() -> Void)?
    var onDivider: ((DividerView, Double) -> Void)?
    var onDockWidth: ((String, Double) -> Void)?
    private(set) var shown: [String] = []
    private(set) var tab: String?
    var highlighted: [String] { (dockStage.subviews + stage.subviews).compactMap { ($0 as? PaneView).flatMap { $0.focused ? $0.id : nil } } }

    init(id: String, cascadeFrom previous: NSWindow?) {
        self.id = id
        window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 960, height: 600), styleMask: [.titled, .closable, .miniaturizable, .resizable],
                          backing: .buffered, defer: false)
        super.init()
        window.isReleasedWhenClosed = false
        window.tabbingMode = .disallowed
        window.title = "Kanna"
        window.delegate = self
        if AppController.debugging { window.addTitlebarAccessoryViewController(Self.debugLabel()) }
        stage.wantsLayer = true
        let size = window.contentLayoutRect.size
        content.frame = NSRect(origin: .zero, size: size)
        content.wantsLayer = true
        tabBar.frame = NSRect(x: 0, y: size.height - TabBar.height, width: size.width, height: TabBar.height)
        stage.frame = NSRect(x: 0, y: 0, width: size.width, height: size.height - TabBar.height)
        content.addSubview(stage)
        content.addSubview(tabBar)
        content.addSubview(dockStage)
        dockStage.addSubview(agentHeader)
        content.addSubview(deskStrip)
        content.addSubview(deskView)
        content.addSubview(machinesPage)
        content.addSubview(buildsPage)
        content.addSubview(statsPage)
        content.addSubview(schedulesPage)
        content.addSubview(deskStage)
        deskStage.isHidden = true
        deskStrip.isHidden = true
        deskView.isHidden = true
        machinesPage.isHidden = true
        buildsPage.isHidden = true
        statsPage.isHidden = true
        schedulesPage.isHidden = true
        window.contentView = content
        if let previous {
            window.setFrameTopLeftPoint(window.cascadeTopLeft(from: NSPoint(x: previous.frame.minX, y: previous.frame.maxY)))
        } else {
            window.center()
        }
    }

    private static func debugLabel() -> NSTitlebarAccessoryViewController {
        let label = NSTextField(labelWithString: "Debug")
        label.font = .systemFont(ofSize: NSFont.smallSystemFontSize, weight: .medium)
        label.textColor = .secondaryLabelColor
        label.sizeToFit()
        let view = NSView(frame: NSRect(x: 0, y: 0, width: label.frame.width + 16, height: 28))
        label.frame.origin = NSPoint(x: 8, y: (view.frame.height - label.frame.height) / 2)
        view.addSubview(label)
        let accessory = NSTitlebarAccessoryViewController()
        accessory.view = view
        accessory.layoutAttribute = .trailing
        return accessory
    }

    func render(_ state: JSON, _ panes: PaneViews) {
        let span = Perf.begin(.render, "WindowController.render")
        defer { Perf.end(span) }
        tab = state["tab"]?.string
        let instance = AppController.instanceName
        desk = state["desk"]?.bool == true
        let named = desk ? titlePrefix ?? "Desk" : titlePrefix.map { WindowTitles.title($0, state["lead"]?["name"]?.string ?? state["title"]?.string) }
            ?? state["lead"]?["name"]?.string ?? "\(state["title"]?.string ?? "Kanna") — \(id)"
        window.title = named + (instance == "default" ? "" : " · \(instance)")
        let root = state["root"] ?? .null
        let task = Self.side(state["dock"])
        let lead = task == nil ? Self.side(state["lead"]) : nil
        let dock = task ?? lead
        let docked = dock?["pane"]?.string
        leadShown = lead?["pane"]?.string
        let ids = Self.paneIDs(root)
        shown = Self.shownPanes(state)
        emptyDesk = desk && task == nil && ids.isEmpty
        pages = desk && task == nil ? Self.pages : []
        if pages.isEmpty {
            deskViewed = false
        } else if deskTab == nil || state["planner"]?.string != nil {
            let tabs = (state["tabs"]?.array ?? []).compactMap { $0["id"]?.string }
            if deskViewed {
                if let tab, tab != deskTab { page = nil }
            } else if page.map({ !pages.contains($0) }) ?? (deskTab == nil) {
                page = pages[0]
            } else if let tab, tab != deskTab, deskTab.map(tabs.contains) ?? true {
                page = nil
            } else if page == nil, tab != deskTab {
                page = pages[0]
            }
            deskTab = tab
            deskViewed = true
            onDeskTab?(page, deskTab)
        }
        pageShown = pages.isEmpty ? nil : emptyDesk ? page ?? pages[0] : page
        if pageShown != MergeQueuePage.title { queueFocus = nil }
        let queued = state["queue"]
        let fixed = queued?["panes"]?.array?.compactMap(\.string) ?? []
        splitTab = queued?["tab"]?.string ?? tab
        if fixed.count >= 2 {
            _ = panes.view(fixed[0], type: "queue", holding: queuePage)
            if queued?["type"]?.string == "note" {
                if case .note(let text) = queuePage.entryShown { queueNote.text = text }
                _ = panes.view(queued?["entry"]?.string ?? fixed[fixed.count - 1], type: "note", holding: queueNote)
            }
        }
        tabBar.show(state, pages: pages, page: pageShown, counts: mergeCount == 0 ? [:] : [MergeQueuePage.title: mergeCount])
        if deskTask && emptyDesk { cheerAt = (cheerAt + 1) % DeskView.cheers.count }
        deskTask = desk && task != nil
        if deskTask, let activated = task?["pane"]?.string { Clicks.activated(activated) }
        tabless = task != nil && (state["tabs"]?.array ?? []).isEmpty
        let zoomed = state["zoomed"]?.string
        arrange(dock, zoomed: zoomed.map { $0 == docked ? .dock : .tab })
        let visible = Set(ids)
        for case let view as PaneView in stage.subviews where !visible.contains(view.id) { view.removeFromSuperview() }
        for case let view as PaneView in dockStage.subviews where view.id != docked { view.removeFromSuperview() }
        dividers.forEach { $0.removeFromSuperview() }
        dividers = []
        place(root, path: [], in: stage.bounds, panes)
        dividers.forEach { stage.addSubview($0) }
        if let dock, let docked, let view = panes.view(docked, type: dock["type"]?.string ?? "term") {
            if view.superview !== dockStage { dockStage.addSubview(view, positioned: .below, relativeTo: agentHeader) }
            let headed = self.desk || lead != nil || tabless
            let header = headed ? AgentHeader.height : 0
            view.frame = NSRect(x: 0, y: 0, width: dockStage.bounds.width, height: dockStage.bounds.height - header)
            view.autoresizingMask = []
            agentHeader.isHidden = !headed
            agentHeader.canShowDeskView = self.desk && lead == nil
            agentHeader.newable = tabless
            agentHeader.frame = NSRect(x: 0, y: dockStage.bounds.height - header, width: dockStage.bounds.width, height: header)
            agentHeader.show(headerText, stale: stale)
            agentHeader.toolTip = headerTip
        }
        hold(deskDocks, panes)
        window.invalidateCursorRects(for: content)
        let focusedID = state["focused"]?.string
        let visibleIDs = ids + (docked.map { [$0] } ?? [])
        let many = state["zoomed"]?.string == nil && shown.count > 1
        for id in visibleIDs {
            guard let view = panes[id] else { continue }
            panes.started(id)
            view.alphaValue = dimmed.contains(id) ? 0.55 : 1
            view.focused = many && id == focusedID && window.isKeyWindow
            view.grip.isHidden = id == docked && dock?["frozen"]?.bool == true || fixed.contains(id)
            view.terminal?.readOnly = fixed.contains(id)
        }
        if let focusedID, let target = panes.keyView(focusedID) {
            if Keyboard.moves(from: holder(of: target, panes), keyed: keyed) { window.makeFirstResponder(target) }
            keyed = keyed || window.firstResponder === target
        }
    }

    private func holder(of target: NSView, _ panes: PaneViews) -> Keyboard.Holder {
        let responder = window.firstResponder
        if responder === target { return .target }
        if responder == nil || responder === window { return .nothing }
        if panes.isKeyView(responder) { return .pane }
        return responder is NSText ? .text : .other
    }

    private enum Zoom { case dock, tab }

    var queueEntry: (id: String, type: String, path: String?) {
        let file = { [queueMachine] (kind: String, entry: String) in "file-\(kind)\(entry.filter { $0.isASCII && ($0.isLetter || $0.isNumber) })" + (queueMachine.map { "@\($0)" } ?? "") }
        switch queuePage.entryShown {
        case .terminal(let id): return (id, "term", nil)
        case .log(let entry, let path): return ("term-mq\(entry.filter { $0.isASCII && ($0.isLetter || $0.isNumber) })", "term", path)
        case .doc(let entry, let path): return (file("mqd", entry), "md", path)
        case .note: return ("queue-note-\(id)", "note", nil)
        }
    }

    var queueEnded: (id: String, path: String, stamp: String)? {
        guard let ended = queuePage.endedShown else { return nil }
        let stamp = String(ended.version.utf8.reduce(UInt32(5381)) { ($0 &* 33) &+ UInt32($1) }, radix: 36)
        return ("term-mqe\(ended.entry.filter { $0.isASCII && ($0.isLetter || $0.isNumber) })\(stamp)", ended.path, stamp)
    }

    var queuePanes: QueuePanes? {
        guard pageShown == MergeQueuePage.title else { return nil }
        let entry = queueEntry
        return QueuePanes(tab: "queue-tab-\(id)", entries: "queue-\(id)", entry: entry.id, type: entry.type, ended: queueEnded?.id)
    }

    private func arrange(_ dock: JSON?, zoomed: Zoom?) {
        var bounds = content.bounds
        let taskless = desk && leadShown != nil || emptyDesk
        let showsDeskView = pageShown == Self.pages[0]
        if deskView.isHidden == showsDeskView { deskView.isHidden = !showsDeskView }
        machinesPage.isHidden = pageShown != Self.pages[1]
        buildsPage.isHidden = pageShown != Self.pages[2]
        statsPage.isHidden = pageShown != Self.pages[3]
        schedulesPage.isHidden = pageShown != Self.pages[4]
        if deskStrip.isHidden == (desk && !taskless) { deskStrip.isHidden = !desk || taskless }
        if taskless {
        } else if desk {
            deskStrip.frame = NSRect(x: 0, y: 0, width: bounds.width, height: DeskStrip.height)
            deskStrip.show(DeskOrder.strip(switchable) + others.filter { !$0.opens }, keys: keys, waiting: shelf.count)
            bounds = NSRect(x: 0, y: DeskStrip.height, width: bounds.width, height: bounds.height - DeskStrip.height)
        }
        var side = bounds
        dockDivider?.removeFromSuperview()
        dockDivider = nil
        if let dock, let pane = dock["pane"]?.string {
            if zoomed == .dock || tabless {
                dockStage.frame = bounds
                side = .zero
            } else if zoomed != .tab {
                let total = bounds.width - Self.divider
                let left = dock["edge"]?.string != "right"
                dockStage.frame = Self.dockFrame(dock, in: bounds)
                let width = dockStage.frame.width
                side = NSRect(x: left ? width + Self.divider : 0, y: bounds.minY, width: total - width, height: bounds.height)
                let line = NSRect(x: left ? width : side.maxX, y: bounds.minY, width: Self.divider, height: bounds.height)
                let handle = DockDividerView(pane: pane, left: left, line: line, span: total, extent: bounds.width)
                handle.onWidth = { [weak self] width in self?.onDockWidth?(pane, width) }
                content.addSubview(handle)
                dockDivider = handle
            }
        }
        dockStage.isHidden = dock == nil || zoomed == .tab
        tabBar.isHidden = side.isEmpty
        let bar = tabBar.isHidden ? 0 : TabBar.height
        tabBar.frame = NSRect(x: side.minX, y: side.maxY - TabBar.height, width: side.width, height: TabBar.height)
        let below = NSRect(x: side.minX, y: side.minY, width: side.width, height: max(0, side.height - bar))
        if showsDeskView {
            deskView.frame = below
            deskView.show(DeskPage(active: active, tasks: DeskOrder.byAge(deskTasks, made: \.made), keys: keys, shelf: shelf, tally: tally, project: project, cheer: cheer, note: note))
        } else if pageShown == Self.pages[1] {
            machinesPage.frame = below
            machinesPage.show(machines, phones: phones, cloud: cloud, passkeys: cloudPasskeys)
        } else if pageShown == Self.pages[2] {
            buildsPage.frame = below
            buildsPage.show(builds)
        } else if pageShown == Self.pages[3] {
            statsPage.frame = below
            statsPage.show(stats, project: project)
        } else if pageShown == Self.pages[4] {
            schedulesPage.frame = below
            schedulesPage.show(schedules, here: schedulesRepo)
        }
        stage.isHidden = side.isEmpty || pageShown != nil && pageShown != Self.pages[5]
        stage.frame = below
    }

    static func dockFrame(_ dock: JSON, in bounds: NSRect) -> NSRect {
        let total = bounds.width - divider
        let low = min(DividerView.minimum, total / 2)
        let width = min(max((total * CGFloat(dock["width"]?.number ?? 0.4)).rounded(), low), total - low)
        let left = dock["edge"]?.string != "right"
        return NSRect(x: left ? 0 : bounds.width - width, y: bounds.minY, width: width, height: bounds.height)
    }

    private func hold(_ docks: [JSON], _ panes: PaneViews) {
        let held = Set(docks.compactMap { $0["task"]?.string })
        for case let view as PaneView in deskStage.subviews where !held.contains(view.id) { view.removeFromSuperview() }
        let bounds = content.bounds
        deskStage.frame = bounds
        let desk = NSRect(x: 0, y: DeskStrip.height, width: bounds.width, height: max(0, bounds.height - DeskStrip.height))
        for dock in docks {
            guard let id = dock["task"]?.string, dock["type"]?.string ?? "term" == "term", let view = panes.view(id, type: "term") else { continue }
            if view.superview !== deskStage { deskStage.addSubview(view) }
            let frame = (dock["tabs"]?.array ?? []).isEmpty ? desk : Self.dockFrame(dock, in: desk)
            view.frame = NSRect(x: frame.minX, y: frame.minY, width: frame.width, height: max(0, frame.height - AgentHeader.height))
            view.autoresizingMask = []
            panes.started(id)
        }
    }

    private(set) var dividers: [DividerView] = []

    @objc func performTextFinderAction(_ sender: Any?) {
        guard !deskView.isHidden, (sender as? NSMenuItem)?.tag == NSTextFinder.Action.showFindInterface.rawValue else { return }
        deskView.focusSearch()
    }

    @objc func validateMenuItem(_ item: NSMenuItem) -> Bool {
        guard item.action == #selector(performTextFinderAction(_:)) else { return true }
        return !deskView.isHidden && deskView.searchShown && item.tag == NSTextFinder.Action.showFindInterface.rawValue
    }

    static func shownPanes(_ window: JSON) -> [String] {
        let tab = window["tab"]?.string
        var ids: [String] = []
        if case .array(let tabs)? = window["tabs"], case .array(let list)? = tabs.first(where: { $0["id"]?.string == tab })?["panes"] {
            ids = list.compactMap(\.string)
        }
        if let queued = window["queue"]?["panes"]?.array { ids = queued.compactMap(\.string) }
        guard let dock = window["dock"], let pane = dock["pane"]?.string else {
            guard let lead = window["lead"]?["pane"]?.string else { return ids }
            return [lead] + ids
        }
        return dock["edge"]?.string == "right" ? ids + [pane] : [pane] + ids
    }

    static func side(_ pane: JSON?) -> JSON? {
        guard let pane, pane["pane"]?.string != nil else { return nil }
        return pane
    }

    static func paneIDs(_ node: JSON) -> [String] {
        if let id = node["pane"]?.string { return [id] }
        guard case .array(let children)? = node["children"] else { return [] }
        return children.flatMap(paneIDs)
    }

    private func place(_ node: JSON, path: [Int], in rect: NSRect, _ panes: PaneViews) {
        if let id = node["pane"]?.string {
            guard let view = panes.view(id, type: node["type"]?.string ?? "term") else { return }
            if view.superview !== stage { stage.addSubview(view, positioned: .below, relativeTo: nil) }
            view.frame = rect.integral
            view.autoresizingMask = []
            return
        }
        let horizontal = node["split"]?.string == "row"
        var previous: (frame: NSRect, size: Double, last: String?)?
        for (index, (child, frame, size)) in Self.split(node, in: rect).enumerated() {
            place(child, path: path + [index], in: frame, panes)
            if let previous, let tab = splitTab {
                let line = horizontal
                    ? NSRect(x: previous.frame.maxX, y: rect.minY, width: Self.divider, height: rect.height)
                    : NSRect(x: rect.minX, y: previous.frame.minY - Self.divider, width: rect.width, height: Self.divider)
                let handle = DividerView(tab: tab, path: path, index: index - 1, row: horizontal, sizes: (previous.size, size), after: previous.last,
                                         line: line, first: previous.frame, second: frame)
                handle.onShare = { [weak self, weak handle] share in
                    guard let self, let handle else { return }
                    onDivider?(handle, share)
                }
                dividers.append(handle)
            }
            previous = (frame, size, child["pane"]?.string)
        }
    }

    static func split(_ node: JSON, in rect: NSRect) -> [(node: JSON, frame: NSRect, size: Double)] {
        guard case .array(let children)? = node["children"], !children.isEmpty else { return [] }
        let horizontal = node["split"]?.string == "row"
        let total = (horizontal ? rect.width : rect.height) - divider * CGFloat(children.count - 1)
        var offset: CGFloat = 0
        return children.map { child in
            let size = child["size"]?.number ?? 1 / Double(children.count)
            let length = (total * CGFloat(size)).rounded()
            let frame = horizontal
                ? NSRect(x: rect.minX + offset, y: rect.minY, width: length, height: rect.height)
                : NSRect(x: rect.minX, y: rect.maxY - offset - length, width: rect.width, height: length)
            offset += length + divider
            return (child, frame, size)
        }
    }

    static func paneFrames(_ node: JSON, in rect: NSRect) -> [(pane: String, frame: NSRect)] {
        if let id = node["pane"]?.string { return [(id, rect.integral)] }
        return split(node, in: rect).flatMap { paneFrames($0.node, in: $0.frame) }
    }

    var stageFrame: NSRect? {
        guard !stage.isHiddenOrHasHiddenAncestor, stage.bounds.width >= 1, stage.bounds.height >= 1 else { return nil }
        return stage.convert(stage.bounds, to: nil)
    }

    func windowShouldClose(_ sender: NSWindow) -> Bool {
        onCloseRequest?()
        return false
    }

    func windowDidMove(_ notification: Notification) { onFrameChange?() }
    func windowDidResize(_ notification: Notification) { onFrameChange?() }
    func windowDidBecomeKey(_ notification: Notification) { onBecomeKey?() }
    func windowDidResignKey(_ notification: Notification) { onBecomeKey?() }
}

private final class StageView: NSView {
    var onLayout: (() -> Void)?
    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        paint()
    }
    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        paint()
    }
    private func paint() { layer?.backgroundColor = resolved(.separatorColor) }
    override func layout() {
        super.layout()
        onLayout?()
    }
}
