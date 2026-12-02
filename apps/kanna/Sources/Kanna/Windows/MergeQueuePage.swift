import AppKit
import KannaWindows

struct QueueEntry: Equatable {
    let id: String
    let task: String
    let name: String
    let branch: String?
    let state: String
    let since: Double?
    let endedAt: Double?
    let main: String?
    let base: String?
    let landed: String?
    let why: String?
    let terminal: String?
    let run: String?
    let stage: String?
    let label: String?
    let logOf: String?
    let needs: String?
    let told: String?
    let kept: String?
    let asks: String?
    let outputOf: String?
    let sectioned: Bool
    let resolved: Bool
    var after: String?

    init(_ json: JSON) {
        let doc = json["doc"]
        id = json["id"]?.string ?? ""
        task = json["task"]?.string ?? ""
        name = doc?["name"]?.string ?? task
        branch = doc?["branch"]?.string
        state = json["state"]?.string ?? ""
        since = doc?["since"]?.number
        endedAt = json["endedAt"]?.number
        main = doc?["main"]?.string
        base = doc?["base"]?.string
        landed = doc?["landed"]?.string
        why = doc?["why"]?.string
        terminal = json["terminal"]?.string
        run = json["run"]?.string
        stage = doc?["stage"]?.string
        label = doc?["label"]?.string
        logOf = doc?["logOf"]?.string
        needs = state == "testing" ? doc?["needs"]?.string : nil
        told = doc?["told"]?.string
        kept = doc?["kept"]?.string
        asks = doc?["asks"]?.string
        outputOf = doc?["outputOf"]?.string
        sectioned = !(doc?["sections"]?.array?.isEmpty ?? true)
        resolved = doc?["resolved"]?.bool == true
    }

    var doing: String { label ?? stage ?? "testing" }

    var live: Bool { ["queued", "testing", "landing"].contains(state) }

    static func short(_ commit: String?) -> String? { commit.map { String($0.prefix(8)) } }

    @MainActor static func clock(from start: Double?, to end: Double? = nil) -> String? {
        guard let start else { return nil }
        let seconds = Int(max(0, (end ?? Date().timeIntervalSince1970 + DeskTask.skew) - start))
        return seconds < 60 ? "\(seconds)s" : "\(seconds / 60)m\(String(format: "%02d", seconds % 60))s"
    }

    @MainActor var said: String {
        let main = self.main ?? "main"
        switch state {
        case "testing" where needs != nil:
            return ["needs you", needs, Self.clock(from: since)].compactMap { $0 }.joined(separator: " · ")
        case "testing":
            let on = ["\(doing) on \(main)", Self.short(base)].compactMap { $0 }.joined(separator: " ")
            return [on + (branch.map { " + \($0)" } ?? ""), Self.clock(from: since)].compactMap { $0 }.joined(separator: " · ")
        case "landing": return why.map { "landing · waits: \($0)" } ?? "landing on \(main)"
        case "failed": return ["failed", why, DeskTask.ago(endedAt), "back on the Shelf"].compactMap { $0 }.joined(separator: " · ")
        case "landed": return [Self.short(landed).map { "landed as \($0)" } ?? "landed", DeskTask.ago(endedAt), Self.clock(from: since, to: endedAt).map { "tested in \($0)" }, resolved ? "conflicts resolved by the queue" : nil].compactMap { $0 }.joined(separator: " · ")
        default: return ([after.map { "waiting · tested on top of \u{201C}\($0)\u{201D}" } ?? "waiting"] + [branch].compactMap { $0 }).joined(separator: " · ")
        }
    }
}

enum QueueShown: Equatable {
    case terminal(String)
    case log(String, String)
    case doc(String, String)
    case note(String)
}

struct QueuePanes: Equatable {
    let tab: String
    let entries: String
    let entry: String
    let type: String
    var ended: String?

    var ids: [String] { [entries] + (ended.map { [$0] } ?? []) + [entry] }

    var mark: JSON { ["tab": .string(tab), "panes": .array(ids.map { .string($0) }), "entry": .string(entry), "type": .string(type)] }
}

@MainActor
final class QueueNote: NSView {
    private let label = NSTextField(wrappingLabelWithString: "")
    var onFocus: (() -> Void)?

    override var isFlipped: Bool { true }
    override var acceptsFirstResponder: Bool { true }

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
        label.alignment = .center
        label.textColor = .secondaryLabelColor
        label.font = .systemFont(ofSize: 13)
        addSubview(label)
        paint()
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    var text: String {
        get { label.stringValue }
        set {
            guard label.stringValue != newValue else { return }
            label.stringValue = newValue
            needsLayout = true
        }
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        paint()
    }

    private func paint() { layer?.backgroundColor = resolved(.textBackgroundColor) }

    override func layout() {
        super.layout()
        let size = label.sizeThatFits(NSSize(width: max(100, bounds.width - 120), height: .greatestFiniteMagnitude))
        label.frame = NSRect(x: ((bounds.width - size.width) / 2).rounded(), y: ((bounds.height - size.height) / 2).rounded(), width: size.width, height: size.height)
    }

    override func becomeFirstResponder() -> Bool {
        onFocus?()
        return true
    }

    override func mouseDown(with event: NSEvent) { window?.makeFirstResponder(self) }
}

@MainActor
final class MergeQueuePage: NSView {
    static let title = "Merge queue"
    private let scroller = NSScrollView()
    private let document = QueueDocument()
    private var shown: [QueueEntry]?
    private var picked: String?
    var onTakeOut: ((String) -> Void)?
    var onResume: ((String) -> Void)?
    var onPick: (() -> Void)?
    var onFocus: (() -> Void)?
    let motion = RowAnimator("queue")
    private var fixtures: [(key: String, view: NSView)] = []

    override var isFlipped: Bool { true }
    override var acceptsFirstResponder: Bool { true }

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        if window != nil { motion.appeared(catchingUp: shown != nil) }
    }

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
        scroller.drawsBackground = false
        scroller.hasVerticalScroller = true
        scroller.documentView = document
        addSubview(scroller)
        paint()
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        paint()
    }

    private func paint() { layer?.backgroundColor = resolved(.textBackgroundColor) }

    var entries: [QueueEntry] { shown ?? [] }
    var selected: QueueEntry? { entries.first { $0.id == picked } ?? entries.first }

    var endedShown: (entry: String, path: String, version: String)? {
        guard let entry = selected, entry.live, entry.sectioned, let kept = entry.kept else { return nil }
        if case .log = entryShown { return nil }
        return (entry.id, kept, entry.outputOf ?? "")
    }

    var entryShown: QueueShown {
        guard let entry = selected else { return .note(shown == nil ? "" : "Nothing is merging. Tell a ready task's agent to merge and it shows here.") }
        switch entry.state {
        case "testing" where entry.needs != nil:
            return entry.asks.map { .doc(entry.id, $0) } ?? .note(entry.told ?? entry.needs ?? "")
        case "testing", "landing":
            if let terminal = entry.terminal { return .terminal(terminal) }
            if entry.state == "landing" { return .note(entry.why.map { "Its pipeline is done. It waits to land: \($0)" } ?? "Its pipeline is done. It's landing.") }
            return .note("Its terminal shows here once \(entry.doing) starts, or when it runs a command it asked for.")
        case "queued":
            return .note(entry.after.map { "Waiting. Its pipeline starts once \u{201C}\($0)\u{201D} lands or fails, and its terminal shows here." } ?? "Waiting. Its pipeline starts next, and its terminal shows here.")
        default:
            return entry.kept.map { .log(entry.id, $0) } ?? .note([entry.state == "failed" ? entry.why : nil, "It kept no answer and no log."].compactMap { $0 }.joined(separator: "\n\n"))
        }
    }

    func center(of entry: String, takeOut: Bool = false, resume: Bool = false) -> NSPoint? {
        guard window != nil, let row = document.subviews.compactMap({ $0 as? QueueRowView }).first(where: { $0.entry.id == entry || $0.entry.task == entry }) else { return nil }
        if resume, row.entry.needs == nil { return nil }
        document.scrollToVisible(row.frame)
        return row.convert(resume ? row.resumeCenter : takeOut ? row.takeOutCenter : NSPoint(x: 40, y: row.bounds.midY), to: nil)
    }

    func show(_ entries: [QueueEntry]?) {
        var entries = entries
        if var list = entries {
            var before: String?
            for index in list.indices where list[index].live {
                list[index].after = before
                before = list[index].name
            }
            entries = list
        }
        shown = entries
        lay()
    }

    func pick(_ entry: String) {
        picked = entries.first { $0.id == entry || $0.task == entry }?.id ?? entry
        lay()
        onPick?()
    }

    private func step(_ by: Int) {
        let order = entries.filter(\.live) + entries.filter { !$0.live }
        guard let at = order.firstIndex(where: { $0.id == selected?.id }), order.indices.contains(at + by) else { return }
        pick(order[at + by].id)
        if let row = document.subviews.compactMap({ $0 as? QueueRowView }).first(where: { $0.entry.id == picked }) { document.scrollToVisible(row.frame) }
    }

    override func becomeFirstResponder() -> Bool {
        onFocus?()
        return true
    }

    override func mouseDown(with event: NSEvent) { window?.makeFirstResponder(self) }

    override func keyDown(with event: NSEvent) {
        switch event.keyCode {
        case 125: step(1)
        case 126: step(-1)
        default: super.keyDown(with: event)
        }
    }

    override func resizeSubviews(withOldSize oldSize: NSSize) {
        super.resizeSubviews(withOldSize: oldSize)
        if oldSize != bounds.size { lay() }
    }

    private func label(_ text: String, weight: NSFont.Weight = .regular, color: NSColor = .labelColor) -> NSTextField {
        let field = NSTextField(labelWithString: text)
        field.font = .systemFont(ofSize: 12, weight: weight)
        field.textColor = color
        field.sizeToFit()
        document.addSubview(field)
        return field
    }

    private func header(_ title: String, detail: String, count: String, y: CGFloat, left: CGFloat, width: CGFloat) -> CGFloat {
        let name = label(title, weight: .semibold)
        name.frame.origin = NSPoint(x: left, y: y)
        let more = label(detail, color: .secondaryLabelColor)
        more.frame.origin = NSPoint(x: name.frame.maxX + 4, y: y)
        let tally = label(count, color: .secondaryLabelColor)
        tally.frame.origin = NSPoint(x: left + width - tally.frame.width, y: y)
        fixtures += [("head:" + title, name), ("detail:" + title, more), ("tally:" + title, tally)]
        return y + name.frame.height + 8
    }

    private func lay() {
        let old = document.subviews
        var rows: [(key: String, view: NSView)] = []
        fixtures = []
        let left: CGFloat = 32, width = max(320, bounds.width - left * 2)
        let live = entries.filter(\.live), past = entries.filter { !$0.live }
        let chosen = selected?.id
        var y: CGFloat = 22
        let main = live.first?.main ?? past.first?.main ?? "main"
        let at = live.first.flatMap { QueueEntry.short($0.base) }.map { " \($0)" } ?? ""
        y = header("Merging", detail: "into \(main)\(at)", count: live.isEmpty ? "" : "\(live.count) in line", y: y, left: left, width: width)
        if live.isEmpty {
            let none = label(shown == nil ? "Loading\u{2026}" : "Nothing is merging.", color: .secondaryLabelColor)
            none.frame.origin = NSPoint(x: left, y: y + 4)
            fixtures.append(("none", none))
            y += none.frame.height + 12
        }
        for entry in live + past {
            if entry.id == past.first?.id {
                y = header("Recent", detail: "", count: "landed or failed", y: y + 16, left: left, width: width)
            }
            let row = QueueRowView(entry: entry, width: width + 20, selected: entry.id == chosen)
            row.onPick = { [weak self] in
                guard let self else { return }
                window?.makeFirstResponder(self)
                pick(entry.id)
            }
            row.onTakeOut = { [weak self] in self?.onTakeOut?(entry.task) }
            row.onResume = { [weak self] in entry.run.map { self?.onResume?($0) } }
            row.frame.origin = NSPoint(x: left - 10, y: y)
            document.addSubview(row)
            rows.append((entry.id, row))
            y += row.frame.height
        }
        y += 12
        scroller.frame = bounds
        document.frame = NSRect(x: 0, y: 0, width: scroller.contentSize.width, height: max(y, bounds.height))
        if shown != nil { motion.update(document, rows: rows, fixtures: fixtures) }
        old.forEach { $0.removeFromSuperview() }
    }
}

private final class QueueDocument: NSView {
    override var isFlipped: Bool { true }
}

@MainActor
private final class QueueRowView: NSView {
    let entry: QueueEntry
    var onPick: (() -> Void)?
    var onTakeOut: (() -> Void)?
    var onResume: (() -> Void)?
    private let go = NSTextField(labelWithString: "Take out")
    private let carry = NSTextField(labelWithString: "Resume")
    private let selected: Bool
    private var hover = false

    override var isFlipped: Bool { true }

    init(entry: QueueEntry, width: CGFloat, selected: Bool) {
        self.entry = entry
        self.selected = selected
        let tall: CGFloat = entry.live ? 52 : 30
        super.init(frame: NSRect(x: 0, y: 0, width: width, height: tall))
        wantsLayer = true
        layer?.cornerRadius = 8
        let name = NSTextField(labelWithString: entry.name)
        name.font = .systemFont(ofSize: 13, weight: entry.state == "queued" || !entry.live ? .medium : .semibold)
        name.lineBreakMode = .byTruncatingTail
        let sub = NSTextField(labelWithString: "")
        let small = NSFont.systemFont(ofSize: 12)
        let said = NSMutableAttributedString(string: entry.said, attributes: [.font: small, .foregroundColor: entry.needs != nil || (entry.state == "landing" && entry.why != nil) ? NSColor.systemOrange : NSColor.secondaryLabelColor])
        if entry.state == "failed" { said.addAttribute(.foregroundColor, value: NSColor.systemRed, range: NSRange(location: 0, length: 6)) }
        sub.attributedStringValue = said
        sub.lineBreakMode = .byTruncatingTail
        if entry.live {
            let room: CGFloat = entry.needs == nil ? 140 : 210
            name.frame = NSRect(x: 30, y: 8, width: width - room, height: 18)
            sub.frame = NSRect(x: 30, y: 27, width: width - room, height: 17)
            go.font = small
            go.sizeToFit()
            go.frame.origin = NSPoint(x: width - go.frame.width - 10, y: (tall - go.frame.height) / 2)
            addSubview(go)
            if entry.needs != nil {
                carry.font = small
                carry.sizeToFit()
                carry.frame.origin = NSPoint(x: go.frame.minX - carry.frame.width - 18, y: go.frame.minY)
                addSubview(carry)
            }
        } else {
            name.sizeToFit()
            name.frame = NSRect(x: 30, y: 6, width: min(name.frame.width, (width - 50) * 0.5), height: 18)
            sub.frame = NSRect(x: name.frame.maxX + 10, y: 7, width: max(0, width - name.frame.maxX - 20), height: 17)
        }
        [name, sub].forEach(addSubview)
        addTrackingArea(NSTrackingArea(rect: .zero, options: [.mouseEnteredAndExited, .activeAlways, .inVisibleRect], owner: self))
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    var takeOutCenter: NSPoint { NSPoint(x: go.frame.midX, y: go.frame.midY) }
    var resumeCenter: NSPoint { NSPoint(x: carry.frame.midX, y: carry.frame.midY) }

    override func draw(_ dirtyRect: NSRect) {
        let ring = NSBezierPath(ovalIn: NSRect(x: 10.5, y: bounds.midY - 4, width: 8, height: 8))
        switch entry.state {
        case "queued":
            NSColor.controlAccentColor.setStroke()
            ring.lineWidth = 1.4
            ring.stroke()
        case "failed":
            NSColor.systemRed.setFill()
            ring.fill()
        case "landed":
            NSColor.systemGreen.setFill()
            ring.fill()
        default:
            (entry.needs == nil ? DeskTask.color("working") : NSColor.systemOrange).setFill()
            ring.fill()
        }
    }

    private func paint() {
        layer?.backgroundColor = selected ? resolved(.quaternaryLabelColor) : hover ? resolved(.quaternaryLabelColor.withAlphaComponent(0.5)) : nil
        go.textColor = hover ? .controlAccentColor : .tertiaryLabelColor
        carry.textColor = .controlAccentColor
    }

    override func viewDidMoveToWindow() { paint() }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        paint()
    }

    override func mouseEntered(with event: NSEvent) {
        hover = true
        paint()
    }

    override func mouseExited(with event: NSEvent) {
        hover = false
        paint()
    }

    override func mouseDown(with event: NSEvent) {
        let point = convert(event.locationInWindow, from: nil)
        if entry.live, go.frame.insetBy(dx: -8, dy: -8).contains(point) { return onTakeOut?() ?? () }
        if entry.needs != nil, carry.frame.insetBy(dx: -8, dy: -8).contains(point) { return onResume?() ?? () }
        onPick?()
    }
}
