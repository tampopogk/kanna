import AppKit

struct QueueSection: Equatable {
    let stage: String?
    let label: String
    let kind: String
    let verdict: String?
    let from: Int
    let to: Int

    init(_ json: JSON) {
        stage = json["stage"]?.string
        label = json["label"]?.string ?? json["stage"]?.string ?? "log"
        kind = json["kind"]?.string ?? "run"
        verdict = json["verdict"]?.string
        from = Int(json["from"]?.number ?? 0)
        to = Int(json["to"]?.number ?? 0)
    }

    var mark: String {
        switch verdict {
        case "pass": "✓"
        case "fail": "✗"
        case nil where kind != "answers": "‖"
        default: ""
        }
    }
}

struct QueuePage: Equatable {
    let id: String
    let size: Int
    let sections: [QueueSection]
    let from: Int
    let to: Int
    let text: String

    init(id: String, _ reply: JSON) {
        self.id = id
        size = Int(reply["size"]?.number ?? 0)
        sections = reply["sections"]?.array?.map(QueueSection.init) ?? []
        from = Int(reply["from"]?.number ?? 0)
        to = Int(reply["to"]?.number ?? 0)
        text = reply["text"]?.string ?? ""
    }
}

final class QueueText: NSTextView {
    var pasteboard: () -> NSPasteboard = { .general }

    override func copy(_ sender: Any?) {
        let picked = selectedRanges.map(\.rangeValue).filter { $0.length > 0 }
        guard !picked.isEmpty else { return }
        let text = picked.map { (string as NSString).substring(with: $0) }.joined(separator: "\n")
        let board = pasteboard()
        board.clearContents()
        board.setString(text, forType: .string)
    }

    override func validateUserInterfaceItem(_ item: NSValidatedUserInterfaceItem) -> Bool {
        if item.action == #selector(copy(_:)) { return selectedRange().length > 0 }
        return super.validateUserInterfaceItem(item)
    }
}

@MainActor
final class QueueOutputView: NSView {
    static let page = 256 * 1024
    private let scroller = NSScrollView()
    let text = QueueText()
    private let strip = NSView()
    private var chips: [(section: Int, view: NSTextField)] = []
    private(set) var entry: String?
    private(set) var size = 0
    private(set) var sections: [QueueSection] = []
    private(set) var loaded = 0
    private var prefix = 0
    private var asking: Int?
    private var aim: Int?
    private var places: [Int: Int] = [:]
    private var version: String?
    private var restore: CGFloat?
    var onAsk: ((String, Int) -> Void)?

    override var isFlipped: Bool { true }

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        text.isEditable = false
        text.isSelectable = true
        text.font = .monospacedSystemFont(ofSize: 12, weight: .regular)
        text.textContainerInset = NSSize(width: 12, height: 10)
        text.drawsBackground = false
        text.autoresizingMask = [.width]
        text.isVerticallyResizable = true
        text.layoutManager?.allowsNonContiguousLayout = true
        scroller.drawsBackground = false
        scroller.hasVerticalScroller = true
        scroller.documentView = text
        scroller.contentView.postsBoundsChangedNotifications = true
        NotificationCenter.default.addObserver(self, selector: #selector(scrolled), name: NSView.boundsDidChangeNotification, object: scroller.contentView)
        addSubview(strip)
        addSubview(scroller)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    var shown: String { text.string }
    var labels: [String] { sections.map(\.label) }

    func show(entry: String, version: String?, top: String?) {
        guard entry != self.entry || version != self.version else { return }
        let again = entry == self.entry
        let at = scroller.contentView.bounds.origin
        self.entry = entry
        self.version = version
        size = 0
        sections = []
        loaded = 0
        places = [:]
        asking = nil
        aim = again ? aim : nil
        let head = top.map { $0 + "\n\n" } ?? ""
        prefix = (head as NSString).length
        text.textStorage?.setAttributedString(NSAttributedString(string: head, attributes: [.font: NSFont.systemFont(ofSize: 13), .foregroundColor: NSColor.labelColor]))
        layStrip()
        restore = again && at.y > 0 ? at.y : nil
        text.scroll(.zero)
        ask(from: 0)
    }

    func clear() {
        entry = nil
        version = nil
        text.string = ""
        sections = []
        layStrip()
    }

    func take(_ page: QueuePage) {
        guard page.id == entry, page.from == loaded else { return }
        asking = nil
        size = page.size
        if sections != page.sections {
            sections = page.sections
            layStrip()
        }
        let storage = text.textStorage
        let base = (text.string as NSString).length
        let bytes = Array(page.text.utf8)
        let body = NSMutableAttributedString(string: page.text, attributes: [.font: NSFont.monospacedSystemFont(ofSize: 12, weight: .regular), .foregroundColor: NSColor.labelColor])
        for (index, section) in sections.enumerated() where section.from >= page.from && section.from < page.to {
            let start = (String(decoding: bytes.prefix(section.from - page.from), as: UTF8.self) as NSString).length
            places[index] = base + start
            let line = (page.text as NSString).lineRange(for: NSRange(location: start, length: 0))
            let head = section.kind == "answers" ? NSRange(location: start, length: max(0, min((page.text as NSString).length, (String(decoding: bytes.prefix(section.to - page.from), as: UTF8.self) as NSString).length) - start)) : line
            body.addAttributes([.font: NSFont.monospacedSystemFont(ofSize: 12, weight: section.kind == "answers" ? .regular : .semibold)], range: head)
            if section.kind == "answers" { body.addAttribute(.foregroundColor, value: NSColor.labelColor, range: head) } else { body.addAttribute(.foregroundColor, value: NSColor.secondaryLabelColor, range: line) }
        }
        storage?.append(body)
        loaded = page.to
        if let y = restore {
            text.layoutManager?.ensureLayout(for: text.textContainer!)
            if text.frame.height < y + scroller.contentView.bounds.height, loaded < size { return ask(from: loaded) }
            restore = nil
            scroller.contentView.scroll(to: NSPoint(x: 0, y: y))
            scroller.reflectScrolledClipView(scroller.contentView)
        } else if let aim, let place = places[aim] {
            self.aim = nil
            scroll(to: place)
        } else if aim != nil || nearEnd {
            ask(from: loaded)
        }
    }

    func jump(to label: String) -> Bool {
        guard let index = sections.firstIndex(where: { $0.label == label || $0.stage == label }) else { return false }
        jump(index)
        return true
    }

    private func jump(_ index: Int) {
        if let place = places[index] {
            aim = nil
            scroll(to: place)
        } else {
            aim = index
            ask(from: loaded)
        }
    }

    private func scroll(to place: Int) {
        guard let layout = text.layoutManager, let container = text.textContainer else { return }
        let glyphs = layout.glyphRange(forCharacterRange: NSRange(location: place, length: 0), actualCharacterRange: nil)
        let rect = layout.boundingRect(forGlyphRange: NSRange(location: glyphs.location, length: 0), in: container)
        scroller.contentView.scroll(to: NSPoint(x: 0, y: max(0, rect.minY + text.textContainerInset.height - 4)))
        scroller.reflectScrolledClipView(scroller.contentView)
    }

    private var nearEnd: Bool {
        let visible = scroller.contentView.bounds
        return visible.maxY > text.frame.height - visible.height * 2
    }

    private func ask(from: Int) {
        guard let entry, asking == nil, from == 0 || from < size else { return }
        asking = from
        onAsk?(entry, from)
    }

    @objc private func scrolled() {
        if nearEnd, loaded < size { ask(from: loaded) }
    }

    private func layStrip() {
        chips.forEach { $0.view.removeFromSuperview() }
        chips = []
        for (index, section) in sections.enumerated() {
            let title = section.kind == "answers" ? "Answers" : [section.label, section.mark].filter { !$0.isEmpty }.joined(separator: " ")
            let chip = NSTextField(labelWithString: title)
            chip.font = .systemFont(ofSize: 12, weight: .medium)
            chip.textColor = section.verdict == "fail" ? .systemRed : .controlAccentColor
            chip.sizeToFit()
            strip.addSubview(chip)
            chips.append((index, chip))
        }
        needsLayout = true
        layout()
    }

    var stripHeight: CGFloat { chips.isEmpty ? 0 : 26 }

    override func layout() {
        super.layout()
        var x: CGFloat = 14
        for chip in chips {
            chip.view.frame.origin = NSPoint(x: x, y: 5)
            x += chip.view.frame.width + 16
        }
        strip.frame = NSRect(x: 0, y: 0, width: bounds.width, height: stripHeight)
        scroller.frame = NSRect(x: 0, y: stripHeight, width: bounds.width, height: max(0, bounds.height - stripHeight))
        text.frame.size.width = scroller.contentSize.width
    }

    func chipCenter(_ label: String) -> NSPoint? {
        guard let chip = chips.first(where: { sections[$0.section].label == label || sections[$0.section].stage == label }) else { return nil }
        return chip.view.convert(NSPoint(x: chip.view.bounds.midX, y: chip.view.bounds.midY), to: nil)
    }

    override func mouseDown(with event: NSEvent) {
        let point = strip.convert(event.locationInWindow, from: nil)
        if let chip = chips.first(where: { $0.view.frame.insetBy(dx: -6, dy: -5).contains(point) }) { return jump(chip.section) }
        super.mouseDown(with: event)
    }

    func select(_ wanted: String) -> Bool {
        let found = (text.string as NSString).range(of: wanted)
        guard found.location != NSNotFound else { return false }
        window?.makeFirstResponder(text)
        text.setSelectedRange(found)
        return true
    }
}
