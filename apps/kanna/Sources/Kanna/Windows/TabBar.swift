import AppKit
import KannaWindows

@MainActor
final class TabBar: NSView {
    static let height: CGFloat = 34
    static let lead: CGFloat = 8

    var editing: Bool { items.contains { $0.isEditing } }
    var onSelect: ((String) -> Void)?
    var onClose: ((String) -> Void)?
    var onNew: (() -> Void)?
    var onRename: ((String, String) -> Void)?
    var onEditEnded: (() -> Void)?
    var onDrag: ((String, CGFloat) -> Void)?
    var onMoveToNewWindow: ((String) -> Void)?
    var onPage: ((String) -> Void)?
    var onCycle: ((Int) -> Void)?
    var badge: ((String) -> String?)?
    private var shown: [(id: String, title: String, active: Bool, badge: String?)] = []
    private var shownPages: [String] = []
    private var shownPage: String?
    private var shownCounts: [String: Int] = [:]
    private let clip = NSView()
    private let strip = NSView()
    private let fades = (left: EdgeFade(left: true), right: EdgeFade(left: false))
    private(set) var shape = TabStrip(tabs: [], start: TabBar.lead, width: 0)
    private(set) var offset: CGFloat = 0
    private var edge: (speed: CGFloat, tick: (() -> Void)?, timer: Timer?, last: CFTimeInterval) = (0, nil, nil, 0)

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
        clip.wantsLayer = true
        clip.layer?.masksToBounds = true
        clip.addSubview(strip)
        addSubview(clip)
        addSubview(fades.left)
        addSubview(fades.right)
        paint()
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        paint()
        needsDisplay = true
        subviews.forEach { $0.needsDisplay = true }
        items.forEach { $0.needsDisplay = true }
    }

    private func paint() {
        layer?.backgroundColor = resolved(.windowBackgroundColor)
        fades.left.paint(resolved(.windowBackgroundColor))
        fades.right.paint(resolved(.windowBackgroundColor))
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    var activeTab: String? { shown.first(where: \.active)?.id }

    func show(_ window: JSON, pages: [String] = [], page: String? = nil, counts: [String: Int] = [:]) {
        guard case .array(let entries)? = window["tabs"] else { return }
        let active = page == nil ? window["tab"]?.string : nil
        let badged = { (tab: JSON) in (tab["panes"]?.array ?? []).compactMap(\.string).lazy.compactMap { self.badge?($0) }.first }
        let tabs = entries.compactMap { tab in tab["id"]?.string.map { (id: $0, title: tab["title"]?.string ?? $0, active: $0 == active, badge: badged(tab)) } }
        guard tabs.map(\.id) != shown.map(\.id) || tabs.map(\.title) != shown.map(\.title) || tabs.map(\.active) != shown.map(\.active) || tabs.map(\.badge) != shown.map(\.badge)
            || pages != shownPages || page != shownPage || counts != shownCounts else { return }
        let moved = tabs.map(\.id) != shown.map(\.id) || activeTab != active
        let before = shown
        shownCounts = counts
        shown = tabs
        shownPages = pages
        shownPage = page
        subviews.filter { $0 is PageItem || $0 === plus || $0 === list }.forEach { $0.removeFromSuperview() }
        strip.subviews.forEach { $0.removeFromSuperview() }
        for name in pages {
            let item = PageItem(title: name, active: name == page, count: counts[name])
            item.onSelect = { [weak self] in self?.onPage?(name) }
            item.onCycle = { [weak self] step in self?.onCycle?(step) }
            addSubview(item)
        }
        for tab in tabs {
            let item = TabItem(id: tab.id, title: tab.title, active: tab.active, badge: tab.badge)
            item.onSelect = { [weak self] in self?.onSelect?(tab.id) }
            item.onClose = { [weak self] in self?.onClose?(tab.id) }
            item.onRename = { [weak self] title in self?.onRename?(tab.id, title) }
            item.onEditEnded = { [weak self] in self?.onEditEnded?() }
            item.onDrag = { [weak self] grab in self?.onDrag?(tab.id, grab) }
            item.onMoveToNewWindow = { [weak self] in self?.onMoveToNewWindow?(tab.id) }
            strip.addSubview(item)
        }
        let plus = NSButton(title: "+", target: self, action: #selector(newTab))
        plus.isBordered = false
        plus.font = .systemFont(ofSize: 15)
        plus.contentTintColor = .secondaryLabelColor
        plus.frame.size = NSSize(width: 22, height: 22)
        plus.toolTip = "New tab"
        addSubview(plus)
        self.plus = plus
        let list = NSButton(image: NSImage(systemSymbolName: "chevron.down", accessibilityDescription: "All tabs") ?? NSImage(), target: self, action: #selector(showList))
        list.isBordered = false
        list.symbolConfiguration = NSImage.SymbolConfiguration(pointSize: 10, weight: .semibold)
        list.contentTintColor = .secondaryLabelColor
        list.frame.size = NSSize(width: 22, height: 22)
        list.toolTip = "All tabs"
        list.setAccessibilityLabel("All tabs")
        addSubview(list)
        self.list = list
        place(animated: false, reveal: moved ? active : nil, scrolling: !before.isEmpty && self.window != nil && !Motion.still)
    }

    override func setFrameSize(_ newSize: NSSize) {
        let changed = newSize.width != frame.width
        super.setFrameSize(newSize)
        if changed { place(animated: false, reveal: activeTab) }
    }

    struct Gap: Equatable {
        let owner: ObjectIdentifier
        let hiding: String
        let width: CGFloat
        let index: Int?
    }

    private(set) var gap: Gap?

    func setGap(_ gap: Gap?, animated: Bool) {
        guard gap != self.gap else { return }
        self.gap = gap
        place(animated: animated)
    }

    func clearGap(owner: ObjectIdentifier, animated: Bool) {
        guard gap?.owner == owner else { return }
        setGap(nil, animated: animated)
    }

    private var tabsStart: CGFloat { clip.frame.minX - offset }

    private func others(hiding: String?) -> [TabItem] { items.filter { $0.id != hiding } }

    func gapIndex(center: CGFloat, width: CGFloat, hiding: String?) -> Int {
        var x = tabsStart
        for (i, item) in others(hiding: hiding).enumerated() {
            if center <= x + (item.frame.width + width) / 2 { return i }
            x += item.frame.width + TabStrip.spacing
        }
        return others(hiding: hiding).count
    }

    func gapRect(_ index: Int, width: CGFloat, hiding: String?) -> NSRect {
        let x = others(hiding: hiding).prefix(index).reduce(tabsStart) { $0 + $1.frame.width + TabStrip.spacing }
        return NSRect(x: x, y: 0, width: width, height: TabBar.height)
    }

    func tabsSpan(hiding: String?, width: CGFloat) -> ClosedRange<CGFloat> {
        let end = others(hiding: hiding).reduce(tabsStart) { $0 + $1.frame.width + TabStrip.spacing }
        let low = max(tabsStart, clip.frame.minX), high = min(end, max(clip.frame.maxX - width, clip.frame.minX))
        return low...max(low, high)
    }

    func index(of id: String) -> Int? { items.firstIndex { $0.id == id } }

    func frame(of id: String) -> NSRect? { items.first { $0.id == id }.map { convert($0.frame, from: strip) } }

    func image(of id: String) -> NSImage? {
        guard let item = items.first(where: { $0.id == id }), let rep = item.bitmapImageRepForCachingDisplay(in: item.bounds) else { return nil }
        item.cacheDisplay(in: item.bounds, to: rep)
        let image = NSImage(size: item.bounds.size)
        image.addRepresentation(rep)
        return image
    }

    private func place(animated: Bool, reveal: String? = nil, scrolling: Bool = false) {
        var x = TabBar.lead
        var moves: [(NSView, NSRect)] = []
        for page in subviews.compactMap({ $0 as? PageItem }) {
            moves.append((page, NSRect(origin: NSPoint(x: x, y: 0), size: page.frame.size)))
            x += page.frame.width + TabStrip.spacing
        }
        let all = items
        let hidden = gap.flatMap { gap in all.firstIndex { $0.id == gap.hiding } }
        shape = TabStrip(tabs: all.map { TabStrip.Tab(label: $0.natural, extra: $0.extra) }, hidden: hidden,
                          gap: gap.flatMap { gap in gap.index.map { TabStrip.Gap(index: $0, width: gap.width) } }, start: x, width: bounds.width)
        for (i, item) in all.enumerated() {
            item.isHidden = i == hidden
            item.fit(label: shape.labels[i])
            let frame = NSRect(x: shape.xs[i], y: 0, width: shape.widths[i], height: TabBar.height)
            if item.isHidden || item.frame.size != frame.size { item.frame = frame } else { moves.append((item, frame)) }
        }
        clip.frame = NSRect(x: x, y: 0, width: shape.viewport, height: TabBar.height)
        strip.frame.size = NSSize(width: max(shape.content, shape.viewport), height: TabBar.height)
        offset = reveal.flatMap { id in all.firstIndex { $0.id == id } }.map { shape.reveal($0, from: offset) } ?? shape.clamp(offset)
        if let plus { moves.append((plus, NSRect(origin: NSPoint(x: shape.plusX, y: (TabBar.height - 22) / 2), size: plus.frame.size))) }
        if let list {
            list.isHidden = !shape.overflow
            list.setFrameOrigin(NSPoint(x: shape.listX, y: (TabBar.height - 22) / 2))
        }
        let scroll = NSPoint(x: -offset, y: 0)
        placeFades()
        guard animated || scrolling else {
            strip.setFrameOrigin(scroll)
            return moves.forEach { $0.0.frame = $0.1 }
        }
        if !animated { moves.forEach { $0.0.frame = $0.1 } }
        NSAnimationContext.runAnimationGroup { context in
            context.duration = scrolling ? 0.2 : 0.16
            context.timingFunction = CAMediaTimingFunction(controlPoints: 0.2, 0.8, 0.2, 1)
            context.allowsImplicitAnimation = true
            if strip.frame.origin != scroll { strip.animator().setFrameOrigin(scroll) }
            if animated { for (view, frame) in moves where view.frame != frame { view.animator().frame = frame } }
        }
    }

    private func placeFades() {
        let hidden = shape.hidden(at: offset)
        fades.left.frame = NSRect(x: clip.frame.minX, y: 1, width: TabStrip.fade, height: TabBar.height - 1)
        fades.right.frame = NSRect(x: clip.frame.maxX - TabStrip.fade, y: 1, width: TabStrip.fade, height: TabBar.height - 1)
        fades.left.isHidden = !hidden.left
        fades.right.isHidden = !hidden.right
    }

    func reveal(_ id: String) {
        guard let i = index(of: id) else { return }
        offset = shape.reveal(i, from: offset)
        strip.setFrameOrigin(NSPoint(x: -offset, y: 0))
        placeFades()
    }

    func scroll(by delta: CGFloat) {
        let next = shape.scrolled(offset, by: delta)
        guard next != offset else { return }
        offset = next
        strip.setFrameOrigin(NSPoint(x: -offset, y: 0))
        placeFades()
    }

    override func scrollWheel(with event: NSEvent) {
        guard shape.overflow else { return super.scrollWheel(with: event) }
        let dx = event.scrollingDeltaX, dy = event.scrollingDeltaY
        let delta = (abs(dx) >= abs(dy) ? dx : dy) * (event.hasPreciseScrollingDeltas ? 1 : 12)
        scroll(by: -delta)
    }

    func edgeScroll(at x: CGFloat?, tick: (() -> Void)? = nil) {
        edge.speed = x.map(shape.edgeSpeed(at:)) ?? 0
        edge.tick = tick
        guard edge.speed != 0 else {
            edge.timer?.invalidate()
            edge.timer = nil
            return
        }
        guard edge.timer == nil else { return }
        edge.last = CACurrentMediaTime()
        let timer = Timer(timeInterval: 1.0 / 60, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self else { return }
                let now = CACurrentMediaTime(), before = self.offset
                self.scroll(by: self.edge.speed * CGFloat(now - self.edge.last))
                self.edge.last = now
                if self.offset != before { self.edge.tick?() }
            }
        }
        RunLoop.main.add(timer, forMode: .common)
        edge.timer = timer
    }

    var listTitles: [String] { listMenu().items.map(\.title) }

    func pickFromList(_ index: Int) {
        let menu = listMenu()
        guard menu.items.indices.contains(index) else { return }
        menu.performActionForItem(at: index)
    }

    private func listMenu() -> NSMenu {
        let menu = NSMenu()
        for tab in shown {
            let item = NSMenuItem(title: tab.badge.map { "\(tab.title)  ·  \($0)" } ?? tab.title, action: #selector(listPicked), keyEquivalent: "")
            item.target = self
            item.representedObject = tab.id
            item.state = tab.active ? .on : .off
            menu.addItem(item)
        }
        return menu
    }

    @objc private func showList() {
        guard let list else { return }
        listMenu().popUp(positioning: nil, at: NSPoint(x: 0, y: list.bounds.maxY + 4), in: list)
    }

    @objc private func listPicked(_ item: NSMenuItem) {
        guard let id = item.representedObject as? String else { return }
        onSelect?(id)
    }

    var pageCounts: [String: Int] { shownCounts }

    var pageItems: [(title: String, center: NSPoint)] {
        subviews.compactMap { $0 as? PageItem }.map { ($0.title, $0.convert(NSPoint(x: $0.bounds.midX, y: $0.bounds.midY), to: nil)) }
    }

    private weak var plus: NSButton?
    private weak var list: NSButton?
    var plusCenter: NSPoint { plus.map { NSPoint(x: $0.frame.midX, y: $0.frame.midY) } ?? .zero }
    var listCenter: NSPoint? { list.flatMap { $0.isHidden ? nil : NSPoint(x: $0.frame.midX, y: $0.frame.midY) } }
    private var items: [TabItem] { strip.subviews.compactMap { $0 as? TabItem } }

    var visibleTabs: [(id: String, frame: NSRect, label: CGFloat, full: Bool)] {
        items.enumerated().map { i, item in
            (item.id, convert(item.frame, from: strip), item.labelWidth, shape.shows(i, at: offset))
        }
    }

    func target(at point: NSPoint) -> (tab: String?, frame: NSRect)? {
        if clip.frame.contains(point), let item = items.first(where: { !$0.isHidden && convert($0.frame, from: strip).contains(point) }) {
            return (item.id, convert(item.frame, from: strip).intersection(clip.frame))
        }
        if let plus, plus.frame.insetBy(dx: -4, dy: -3).contains(point) { return (nil, plus.frame) }
        return nil
    }

    func center(of id: String) -> NSPoint? {
        guard let item = items.first(where: { $0.id == id }) else { return nil }
        return item.convert(NSPoint(x: item.bounds.midX - 8, y: item.bounds.midY), to: nil)
    }

    @objc private func newTab() { onNew?() }

    override func draw(_ dirtyRect: NSRect) {
        NSColor.separatorColor.setFill()
        NSRect(x: 0, y: 0, width: bounds.width, height: 1).fill()
    }
}

@MainActor
private final class EdgeFade: NSView {
    private let gradient = CAGradientLayer()
    private let line = CALayer()
    private let left: Bool

    init(left: Bool) {
        self.left = left
        super.init(frame: .zero)
        wantsLayer = true
        gradient.startPoint = CGPoint(x: left ? 0 : 1, y: 0.5)
        gradient.endPoint = CGPoint(x: left ? 1 : 0, y: 0.5)
        layer?.addSublayer(gradient)
        layer?.addSublayer(line)
        isHidden = true
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    func paint(_ background: CGColor) {
        gradient.colors = [background, background.copy(alpha: 0) ?? background]
        line.backgroundColor = resolved(.separatorColor)
    }

    override func layout() {
        super.layout()
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        gradient.frame = bounds
        line.frame = NSRect(x: left ? 0 : bounds.width - 1, y: 7, width: 1, height: max(0, bounds.height - 14))
        CATransaction.commit()
    }

    override func setFrameSize(_ newSize: NSSize) {
        super.setFrameSize(newSize)
        needsLayout = true
    }
}

@MainActor
private final class PageItem: NSView {
    let title: String
    var onSelect: (() -> Void)?
    var onCycle: ((Int) -> Void)?
    private let active: Bool

    override var acceptsFirstResponder: Bool { true }
    override var canBecomeKeyView: Bool { true }

    override func keyDown(with event: NSEvent) {
        switch event.keyCode {
        case 123: onCycle?(-1)
        case 124: onCycle?(1)
        case 36, 49, 76: onSelect?()
        default: super.keyDown(with: event)
        }
    }

    init(title: String, active: Bool, count: Int? = nil) {
        self.title = title
        self.active = active
        let font = NSFont.systemFont(ofSize: 12, weight: active ? .semibold : .regular)
        let text = NSMutableAttributedString(string: title, attributes: [.font: font, .foregroundColor: active ? NSColor.labelColor : NSColor.secondaryLabelColor])
        if let count { text.append(NSAttributedString(string: "  \(count)", attributes: [.font: NSFont.monospacedDigitSystemFont(ofSize: 11, weight: .medium), .foregroundColor: NSColor.controlAccentColor])) }
        let label = NSTextField(labelWithAttributedString: text)
        label.sizeToFit()
        super.init(frame: NSRect(x: 0, y: 0, width: label.frame.width + 24, height: TabBar.height))
        label.frame.origin = NSPoint(x: 12, y: (TabBar.height - label.frame.height) / 2)
        addSubview(label)
        setAccessibilityRole(.radioButton)
        setAccessibilityLabel(title)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    override func draw(_ dirtyRect: NSRect) {
        guard active else { return }
        NSColor.controlAccentColor.setFill()
        NSRect(x: 6, y: 1, width: bounds.width - 12, height: 2).fill()
    }

    override func mouseDown(with event: NSEvent) { onSelect?() }
}

@MainActor
private final class TabItem: NSView, NSTextFieldDelegate {
    let id: String
    var onSelect: (() -> Void)?
    var onClose: (() -> Void)?
    var onRename: ((String) -> Void)?
    var onEditEnded: (() -> Void)?
    var onDrag: ((CGFloat) -> Void)?
    var onMoveToNewWindow: (() -> Void)?
    private let active: Bool
    private let label: NSTextField
    private var editor: NSTextField?
    var isEditing: Bool { editor != nil }
    private var cancelled = false

    let natural: CGFloat
    let extra: CGFloat
    private let title: String
    private let full: CGFloat
    private let pill: TabBadge?
    private let close: NSButton
    var labelWidth: CGFloat { label.frame.width }

    init(id: String, title: String, active: Bool, badge: String? = nil) {
        self.id = id
        self.title = title
        self.active = active
        label = NSTextField(labelWithString: title)
        label.font = .systemFont(ofSize: 12, weight: active ? .semibold : .regular)
        label.textColor = active ? .labelColor : .secondaryLabelColor
        label.lineBreakMode = .byTruncatingTail
        label.sizeToFit()
        full = label.frame.width
        pill = badge.map { TabBadge(text: $0) }
        extra = pill.map { $0.frame.width + 16 } ?? 0
        natural = min(max(full, pill == nil ? 40 : 0), TabStrip.maxLabel)
        close = NSButton(title: "×", target: nil, action: #selector(closeClicked))
        super.init(frame: NSRect(x: 0, y: 0, width: natural + TabStrip.chrome + extra, height: TabBar.height))
        addSubview(label)
        if let pill { addSubview(pill) }
        close.target = self
        close.isBordered = false
        close.font = .systemFont(ofSize: 13)
        close.contentTintColor = .tertiaryLabelColor
        close.toolTip = "Close tab"
        addSubview(close)
        fit(label: natural)
    }

    func fit(label width: CGFloat) {
        label.frame = NSRect(x: 10, y: (TabBar.height - label.frame.height) / 2, width: width, height: label.frame.height)
        pill?.frame.origin = NSPoint(x: label.frame.maxX + 6, y: (TabBar.height - 15) / 2)
        close.frame = NSRect(x: width + 14 + extra, y: (TabBar.height - 18) / 2, width: 16, height: 18)
        toolTip = width < full - 0.5 ? title : nil
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    override func draw(_ dirtyRect: NSRect) {
        guard active else { return }
        NSColor.controlAccentColor.setFill()
        NSRect(x: 6, y: 1, width: bounds.width - 12, height: 2).fill()
    }

    override func mouseDown(with event: NSEvent) {
        if event.clickCount == 2 { return startEditing() }
        let origin = screenPoint(event)
        let grab = convert(event.locationInWindow, from: nil).x
        while let next = NSApp.nextEvent(matching: [.leftMouseDragged, .leftMouseUp], until: .distantFuture, inMode: .eventTracking, dequeue: true) {
            if next.type == .leftMouseUp { break }
            let point = screenPoint(next)
            if hypot(point.x - origin.x, point.y - origin.y) >= 5 {
                onDrag?(grab)
                return
            }
        }
        onSelect?()
    }

    override func menu(for event: NSEvent) -> NSMenu? {
        let menu = NSMenu()
        menu.addItem(withTitle: "Move Tab to New Window", action: #selector(moveToNewWindow), keyEquivalent: "").target = self
        menu.addItem(withTitle: "Close Tab", action: #selector(closeClicked), keyEquivalent: "").target = self
        return menu
    }

    @objc private func moveToNewWindow() { onMoveToNewWindow?() }

    private func startEditing() {
        guard editor == nil else { return }
        let field = NSTextField(string: label.stringValue)
        field.font = label.font
        field.frame = label.frame.insetBy(dx: -3, dy: -2)
        field.frame.size.width = max(field.frame.width, 90)
        field.focusRingType = .exterior
        field.delegate = self
        cancelled = false
        label.isHidden = true
        addSubview(field)
        editor = field
        window?.makeFirstResponder(field)
        field.currentEditor()?.selectAll(nil)
    }

    func control(_ control: NSControl, textView: NSTextView, doCommandBy selector: Selector) -> Bool {
        guard selector == #selector(NSResponder.cancelOperation(_:)) else { return false }
        cancelled = true
        window?.makeFirstResponder(nil)
        return true
    }

    func controlTextDidEndEditing(_ notification: Notification) {
        guard let field = editor else { return }
        editor = nil
        field.removeFromSuperview()
        label.isHidden = false
        let title = field.stringValue.trimmingCharacters(in: .whitespaces)
        if !cancelled, !title.isEmpty, title != label.stringValue { onRename?(title) }
        window?.makeFirstResponder(nil)
        onEditEnded?()
    }

    @objc private func closeClicked() { onClose?() }
}

private final class TabBadge: NSView {
    let text: String
    private let attributes: [NSAttributedString.Key: Any] = [.font: NSFont.systemFont(ofSize: 10), .foregroundColor: NSColor.secondaryLabelColor]

    init(text: String) {
        self.text = text
        let width = ceil((text as NSString).size(withAttributes: attributes).width) + 12
        super.init(frame: NSRect(x: 0, y: 0, width: width, height: 15))
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    override func draw(_ dirtyRect: NSRect) {
        let path = NSBezierPath(roundedRect: bounds.insetBy(dx: 0.5, dy: 0.5), xRadius: 7, yRadius: 7)
        NSColor.separatorColor.setStroke()
        path.lineWidth = 1
        path.stroke()
        let size = (text as NSString).size(withAttributes: attributes)
        (text as NSString).draw(at: NSPoint(x: (bounds.width - size.width) / 2, y: (bounds.height - size.height) / 2), withAttributes: attributes)
    }
}
