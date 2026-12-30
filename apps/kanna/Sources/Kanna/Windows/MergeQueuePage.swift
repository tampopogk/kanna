import AppKit
import KannaWindows

struct QueueAway: Equatable {
    let machine: String
    let since: Double?

    init?(_ group: JSON) {
        guard group["away"]?.bool == true, let machine = group["machine"]?.string else { return nil }
        self.machine = machine
        since = group["since"]?.number
    }

    var said: String {
        let when = since.map { Date(timeIntervalSince1970: $0).formatted(date: .omitted, time: .shortened) }.map { " since \($0)" } ?? ""
        return "\(machine), where this queue lands, is offline\(when). This is the queue as it last said."
    }
}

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
    let batch: String?
    let place: Int?
    let of: Int?
    let held: String?
    let suspect: Bool
    let suspects: Int
    let merge: String?
    let waits: String?
    let head: String?
    let refused: Bool
    let offOrigin: Bool
    let join: Bool
    var machine: String?
    var lands: String?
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
        batch = state == "testing" ? doc?["batch"]?.string : nil
        place = doc?["place"]?.number.map { Int($0) }
        of = doc?["of"]?.number.map { Int($0) }
        held = doc?["in"]?.string
        suspect = doc?["suspect"]?.bool == true
        suspects = doc?["suspects"]?.number.map { Int($0) } ?? 0
        merge = doc?["merge"]?.string
        waits = doc?["waits"]?.string
        head = json["head"]?.string
        refused = needs != nil && doc?["refused"]?.bool == true
        offOrigin = json["offOrigin"]?.bool == true
        join = doc?["join"]?.bool == true
        lands = json["lands"]?.string
    }

    init(_ json: JSON, on group: JSON) {
        self.init(json)
        machine = group["here"]?.bool == true ? nil : group["machine"]?.string
        lands = group["machine"]?.string ?? lands
    }

    static let offOriginSaid = "not on origin yet"

    func named(_ entry: String) -> Bool { id == entry || (!join && task == entry) }

    static func ordinal(_ n: Int) -> String {
        let suffix = (11...13).contains(n % 100) ? "th" : n % 10 == 1 ? "st" : n % 10 == 2 ? "nd" : n % 10 == 3 ? "rd" : "th"
        return "\(n)\(suffix)"
    }

    var putBack: Bool { held == "putback" }

    var inBatch: String {
        let could = suspect && suspects > 1 ? "one of \(suspects) it could be" : nil
        if let needs { return ["needs you", needs].joined(separator: " \u{b7} ") }
        switch held {
        case "putback": return "put back by the judge \u{b7} handed back if the rest pass without it"
        case "aside": return ["set aside", could].compactMap { $0 }.joined(separator: " \u{b7} ")
        default: return [Self.short(merge).map { "merged as \($0)" } ?? "to merge", could].compactMap { $0 }.joined(separator: " \u{b7} ")
        }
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
        case "testing" where batch != nil: return inBatch
        case "testing" where needs != nil:
            return ["needs you", needs, Self.clock(from: since)].compactMap { $0 }.joined(separator: " · ")
        case "testing":
            let on = ["\(doing) on \(main)", Self.short(base)].compactMap { $0 }.joined(separator: " ")
            return [on + (branch.map { " + \($0)" } ?? "") + (join ? Self.short(head).map { " \($0)" } ?? "" : ""), Self.clock(from: since)].compactMap { $0 }.joined(separator: " · ")
        case "landing": return why.map { "landing · waits: \($0)" } ?? "landing on \(main)"
        case "failed": return ["failed", why, DeskTask.ago(endedAt), "back on the Shelf"].compactMap { $0 }.joined(separator: " · ")
        case "landed": return [Self.short(landed).map { "landed as \($0)" } ?? "landed", offOrigin ? Self.offOriginSaid : nil, DeskTask.ago(endedAt), Self.clock(from: since, to: endedAt).map { "tested in \($0)" }, resolved ? "conflicts resolved by the queue" : nil].compactMap { $0 }.joined(separator: " · ")
        default:
            if let waits { return waits }
            return ([after.map { "waiting · tested on top of \u{201C}\($0)\u{201D}" } ?? "waiting"] + [branch].compactMap { $0 }).joined(separator: " · ")
        }
    }
}

struct QueueOrigin: Equatable {
    let title: String
    let detail: String
    let needs: Bool
    let retry: Bool

    init?(_ json: JSON) {
        guard let told = json["told"], let title = told["title"]?.string else { return nil }
        self.title = title
        detail = told["detail"]?.string ?? ""
        needs = told["needs"]?.bool == true
        retry = told["retry"]?.bool == true
    }
}

struct QueueBatch: Equatable {
    struct Candidate: Equatable {
        let shown: String
        let verdict: String?
        let landed: Bool
        let by: String
    }

    let id: String
    let main: String
    let base: String?
    let doing: String
    let needs: String?
    let startedAt: Double?
    let most: Int?
    let chain: [String]
    let candidates: [Candidate]

    init(_ json: JSON) {
        id = json["id"]?.string ?? ""
        main = json["main"]?.string ?? "main"
        base = json["base"]?.string
        doing = json["doing"]?.string ?? ""
        needs = json["needs"]?.string
        startedAt = json["startedAt"]?.number
        most = json["most"]?.number.map { Int($0) }
        chain = (json["entries"]?.array ?? []).map { $0["in"]?.string ?? "" }
        candidates = (json["candidates"]?.array ?? []).map { Candidate(shown: $0["shown"]?.string ?? "", verdict: $0["verdict"]?.string, landed: $0["landed"]?.bool == true, by: $0["by"]?.string ?? "") }
    }

    var note: String? {
        if let at = chain.firstIndex(of: "putback") { return "the judge put the \(QueueEntry.ordinal(at + 1)) back" }
        switch candidates.last?.by {
        case "halves": return "narrowing by halves"
        case "judge": return "the judge chose what to test"
        case "rebuilt": return "built again"
        default: return nil
        }
    }

    @MainActor var title: String { [needs.map { "needs you \u{b7} \($0)" } ?? doing, QueueEntry.clock(from: startedAt)].compactMap { $0 }.joined(separator: " \u{b7} ") }

    var tally: String { "test \(candidates.count)" + (most.map { " of at most \($0)" } ?? "") }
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
    private(set) var batch: QueueBatch?
    private(set) var origin: QueueOrigin?
    private var picked: String?
    var onTakeOut: ((String) -> Void)?
    var onResume: ((String) -> Void)?
    var onRetry: (() -> Void)?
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
        case "testing" where entry.refused:
            return .note("Its tests passed, but \(entry.needs ?? "origin refuses the push").\n\nThe push is tried again every 5 minutes. The entries behind it wait.")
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
        guard window != nil, let row = document.subviews.compactMap({ $0 as? QueueRowView }).first(where: { $0.entry.named(entry) }) else { return nil }
        if resume, row.entry.needs == nil { return nil }
        if takeOut, row.entry.join { return nil }
        document.scrollToVisible(row.frame)
        return row.convert(resume ? row.resumeCenter : takeOut ? row.takeOutCenter : NSPoint(x: 40, y: row.bounds.midY), to: nil)
    }

    var retryCenter: NSPoint? {
        guard window != nil, let line = document.subviews.compactMap({ $0 as? QueueOriginView }).first, let center = line.retryCenter else { return nil }
        document.scrollToVisible(line.frame)
        return line.convert(center, to: nil)
    }

    private(set) var away: QueueAway?

    func show(_ entries: [QueueEntry]?, batch: QueueBatch? = nil, origin: QueueOrigin? = nil, away: QueueAway? = nil) {
        self.batch = batch
        self.origin = origin
        self.away = away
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
        picked = entries.first { $0.named(entry) }?.id ?? entry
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
        let batch = self.batch.flatMap { batch in live.contains { $0.batch == batch.id } ? batch : nil }
        let inside = live.filter { $0.batch != nil && $0.batch == batch?.id }, waiting = live.filter { $0.batch == nil || $0.batch != batch?.id }
        let count = batch == nil ? "\(live.count) in line" : "\(inside.count) in a batch" + (waiting.isEmpty ? "" : ", \(waiting.count) waiting")
        let place = live.first?.machine.map { " on \($0)" } ?? ""
        y = header("Merging", detail: "into \(main)\(at)\(place)", count: live.isEmpty ? "" : count, y: y, left: left, width: width)
        if let away {
            let note = label(away.said, color: .systemOrange)
            note.frame.origin = NSPoint(x: left, y: y)
            fixtures.append(("away", note))
            y += note.frame.height + 8
        }
        if let origin {
            let line = QueueOriginView(origin: origin, width: width + 2)
            line.onRetry = { [weak self] in self?.onRetry?() }
            line.frame.origin = NSPoint(x: left - 1, y: y)
            document.addSubview(line)
            fixtures.append(("origin", line))
            y += line.frame.height + 12
        }
        var box: (view: QueueBatchBox, top: CGFloat)?
        if let batch {
            let frame = QueueBatchBox()
            document.addSubview(frame)
            fixtures.append(("batch-box", frame))
            box = (frame, y - 2)
            y += 10
            let title = label("Batch of \(batch.chain.count)", weight: .semibold)
            title.frame.origin = NSPoint(x: left + 14, y: y)
            let doing = label("\u{b7} " + batch.title, color: batch.needs == nil ? .secondaryLabelColor : .systemOrange)
            doing.frame.origin = NSPoint(x: title.frame.maxX + 4, y: y)
            let tally = label(batch.tally, color: .controlAccentColor)
            tally.frame.origin = NSPoint(x: left + width - tally.frame.width - 14, y: y)
            fixtures += [("batch-title", title), ("batch-doing", doing), ("batch-tally", tally)]
            y += title.frame.height + 10
            let chain = QueueChainView(batch: batch)
            chain.frame.origin = NSPoint(x: left + 14, y: y)
            document.addSubview(chain)
            fixtures.append(("batch-chain", chain))
            y += chain.frame.height + 6
            let tried = NSMutableAttributedString()
            for candidate in batch.candidates {
                let (mark, color): (String, NSColor) = candidate.verdict == nil ? ("\u{25cf}", .controlAccentColor) : candidate.verdict == "pass" ? ("\u{2713}", .systemGreen) : ("\u{2717}", .systemRed)
                let said = candidate.verdict == nil ? "" : candidate.landed ? " landed" : candidate.verdict == "pass" ? " passed" : " failed"
                if tried.length > 0 { tried.append(NSAttributedString(string: "    ")) }
                tried.append(NSAttributedString(string: "\(mark) \(candidate.shown)", attributes: [.foregroundColor: color]))
                tried.append(NSAttributedString(string: said, attributes: [.foregroundColor: NSColor.secondaryLabelColor]))
            }
            tried.addAttribute(.font, value: NSFont.systemFont(ofSize: 12), range: NSRange(location: 0, length: tried.length))
            let line = label("")
            line.attributedStringValue = tried
            line.lineBreakMode = .byTruncatingHead
            line.frame = NSRect(x: left + 14, y: y, width: width - 28, height: 17)
            fixtures.append(("batch-tried", line))
            y += line.frame.height + 8
        }
        if live.isEmpty {
            let none = label(shown == nil ? "Loading\u{2026}" : "Nothing is merging.", color: .secondaryLabelColor)
            none.frame.origin = NSPoint(x: left, y: y + 4)
            fixtures.append(("none", none))
            y += none.frame.height + 12
        }
        for entry in inside + waiting + past {
            if let framed = box, entry.id != inside.first?.id, !inside.contains(where: { $0.id == entry.id }) {
                framed.view.frame = NSRect(x: left - 1, y: framed.top, width: width + 2, height: y + 6 - framed.top)
                box = nil
                y += 14
            }
            if batch != nil, entry.id == waiting.first?.id {
                y = header("Next batch", detail: "\u{b7} starts when this one is settled", count: "\(waiting.count) waiting", y: y + 8, left: left, width: width)
            }
            if entry.id == past.first?.id {
                y = header("Recent", detail: "", count: "landed or failed", y: y + 16, left: left, width: width)
            }
            let number = batch == nil || !entry.live ? nil : entry.batch != nil ? entry.place : waiting.firstIndex { $0.id == entry.id }.map { $0 + 1 }
            let row = QueueRowView(entry: entry, width: width + 20, selected: entry.id == chosen, number: number)
            row.onPick = { [weak self] in
                guard let self else { return }
                window?.makeFirstResponder(self)
                pick(entry.id)
            }
            row.onTakeOut = { [weak self] in self?.onTakeOut?(entry.task) }
            row.onResume = { [weak self] in entry.refused ? self?.onRetry?() : entry.run.map { self?.onResume?($0) } }
            row.frame.origin = NSPoint(x: left - 10, y: y)
            document.addSubview(row)
            rows.append((entry.id, row))
            y += row.frame.height
        }
        if let framed = box {
            framed.view.frame = NSRect(x: left - 1, y: framed.top, width: width + 2, height: y + 6 - framed.top)
            y += 14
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
private final class QueueOriginView: NSView {
    private let origin: QueueOrigin
    private let said = NSTextField(wrappingLabelWithString: "")
    private let again = NSTextField(labelWithString: "")
    var onRetry: (() -> Void)?

    override var isFlipped: Bool { true }

    init(origin: QueueOrigin, width: CGFloat) {
        self.origin = origin
        super.init(frame: .zero)
        let text = NSMutableAttributedString(string: origin.title, attributes: [.font: NSFont.systemFont(ofSize: 12, weight: .semibold), .foregroundColor: origin.needs ? NSColor.systemOrange : NSColor.labelColor])
        text.append(NSAttributedString(string: " " + origin.detail, attributes: [.font: NSFont.systemFont(ofSize: 12), .foregroundColor: NSColor.secondaryLabelColor]))
        said.attributedStringValue = text
        said.isSelectable = false
        again.stringValue = origin.needs ? "Try again" : "Try now"
        again.font = .systemFont(ofSize: 12)
        again.textColor = .controlAccentColor
        again.isHidden = !origin.retry
        again.sizeToFit()
        let room = width - 24 - (origin.retry ? again.frame.width + 14 : 0)
        let tall = said.sizeThatFits(NSSize(width: room, height: .greatestFiniteMagnitude)).height.rounded(.up)
        frame.size = NSSize(width: width, height: tall + 16)
        said.frame = NSRect(x: 12, y: 8, width: room, height: tall)
        again.frame.origin = NSPoint(x: width - again.frame.width - 12, y: 8)
        [said, again].forEach(addSubview)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    var retryCenter: NSPoint? { origin.retry ? NSPoint(x: again.frame.midX, y: again.frame.midY) : nil }

    override func draw(_ dirtyRect: NSRect) {
        let path = NSBezierPath(roundedRect: bounds.insetBy(dx: 0.5, dy: 0.5), xRadius: 8, yRadius: 8)
        (origin.needs ? NSColor.systemOrange.withAlphaComponent(0.6) : NSColor.separatorColor).setStroke()
        path.lineWidth = 1
        path.stroke()
    }

    override func mouseDown(with event: NSEvent) {
        if origin.retry, again.frame.insetBy(dx: -8, dy: -8).contains(convert(event.locationInWindow, from: nil)) { return onRetry?() ?? () }
        super.mouseDown(with: event)
    }

    override func hitTest(_ point: NSPoint) -> NSView? { frame.contains(point) ? self : nil }
}

@MainActor
private final class QueueBatchBox: NSView {
    override var isFlipped: Bool { true }

    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    override func draw(_ dirtyRect: NSRect) {
        let path = NSBezierPath(roundedRect: bounds.insetBy(dx: 0.5, dy: 0.5), xRadius: 8, yRadius: 8)
        NSColor.controlAccentColor.withAlphaComponent(0.7).setStroke()
        path.lineWidth = 1
        path.stroke()
    }
}

@MainActor
private final class QueueChainView: NSView {
    private let batch: QueueBatch
    private let lead: NSAttributedString
    private let note: NSAttributedString
    private static let cell = NSSize(width: 33, height: 22)

    override var isFlipped: Bool { true }

    init(batch: QueueBatch) {
        self.batch = batch
        let mono = NSFont.monospacedSystemFont(ofSize: 11, weight: .regular)
        lead = NSAttributedString(string: [batch.main, QueueEntry.short(batch.base), "+"].compactMap { $0 }.joined(separator: " "), attributes: [.font: mono, .foregroundColor: NSColor.secondaryLabelColor])
        note = NSAttributedString(string: batch.note ?? "", attributes: [.font: NSFont.systemFont(ofSize: 12), .foregroundColor: NSColor.secondaryLabelColor])
        let wide = lead.size().width + 8 + CGFloat(batch.chain.count) * Self.cell.width + 12 + note.size().width
        super.init(frame: NSRect(x: 0, y: 0, width: wide.rounded(.up), height: Self.cell.height))
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    override func draw(_ dirtyRect: NSRect) {
        lead.draw(at: NSPoint(x: 0, y: (bounds.height - lead.size().height) / 2))
        var x = lead.size().width + 8
        for (index, state) in batch.chain.enumerated() {
            let color: NSColor = switch state {
            case "candidate": .controlAccentColor
            case "landed": .systemGreen
            case "back", "putback": .systemRed
            default: .tertiaryLabelColor
            }
            let rect = NSRect(x: x + 0.5, y: 0.5, width: Self.cell.width - 1, height: Self.cell.height - 1)
            let path = NSBezierPath(rect: rect)
            if ["candidate", "landed", "back"].contains(state) {
                color.withAlphaComponent(0.16).setFill()
                path.fill()
            } else {
                path.setLineDash([3, 2], count: 2, phase: 0)
            }
            color.setStroke()
            path.lineWidth = 1
            path.stroke()
            let number = NSAttributedString(string: "\(index + 1)", attributes: [.font: NSFont.monospacedDigitSystemFont(ofSize: 11, weight: .regular), .foregroundColor: color])
            number.draw(at: NSPoint(x: x + (Self.cell.width - number.size().width) / 2, y: (bounds.height - number.size().height) / 2))
            x += Self.cell.width
        }
        note.draw(at: NSPoint(x: x + 12, y: (bounds.height - note.size().height) / 2))
    }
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

    private let number: Int?

    init(entry: QueueEntry, width: CGFloat, selected: Bool, number: Int? = nil) {
        self.entry = entry
        self.selected = selected
        self.number = number
        let tall: CGFloat = entry.live && number == nil ? 52 : 29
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
        if entry.putBack, entry.needs == nil { said.addAttribute(.foregroundColor, value: NSColor.systemRed, range: NSRange(location: 0, length: min(said.length, 21))) }
        sub.lineBreakMode = .byTruncatingTail
        if entry.state == "landed", entry.offOrigin { said.addAttribute(.foregroundColor, value: NSColor.systemOrange, range: (said.string as NSString).range(of: QueueEntry.offOriginSaid)) }
        sub.attributedStringValue = said
        if entry.refused { carry.stringValue = "Try again" }
        go.isHidden = entry.join
        if let number {
            let count = NSTextField(labelWithString: "\(number)")
            count.font = .monospacedDigitSystemFont(ofSize: 12, weight: .regular)
            count.textColor = .secondaryLabelColor
            count.sizeToFit()
            count.frame.origin = NSPoint(x: 22 - count.frame.width, y: 6)
            addSubview(count)
            go.font = small
            go.sizeToFit()
            go.frame.origin = NSPoint(x: width - go.frame.width - 10, y: (tall - go.frame.height) / 2)
            addSubview(go)
            var right = go.frame.minX - 14
            if entry.needs != nil {
                carry.font = small
                carry.sizeToFit()
                carry.frame.origin = NSPoint(x: go.frame.minX - carry.frame.width - 18, y: go.frame.minY)
                addSubview(carry)
                right = carry.frame.minX - 14
            }
            name.sizeToFit()
            name.frame = NSRect(x: 48, y: 5, width: min(name.frame.width, (right - 48) * 0.6), height: 18)
            sub.frame = NSRect(x: name.frame.maxX + 10, y: 6, width: max(0, right - name.frame.maxX - 10), height: 17)
        } else if entry.live {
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
        let ring = NSBezierPath(ovalIn: NSRect(x: 10.5 + (number == nil ? 0 : 20), y: bounds.midY - 4, width: 8, height: 8))
        if entry.putBack {
            NSColor.systemRed.setFill()
            return ring.fill()
        }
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
        if entry.live, !entry.join, go.frame.insetBy(dx: -8, dy: -8).contains(point) { return onTakeOut?() ?? () }
        if entry.needs != nil, carry.frame.insetBy(dx: -8, dy: -8).contains(point) { return onResume?() ?? () }
        onPick?()
    }
}
