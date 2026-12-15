import AppKit

struct MachineRow: Equatable {
    let name: String
    let detail: String
    let path: String
    let note: String
    let explanation: String

    var tone: NSColor {
        switch path {
        case "Relayed": return .systemOrange
        case "Offline", "Incompatible": return .systemRed
        default: return .secondaryLabelColor
        }
    }
}

@MainActor
final class MachinesPage: NSView {
    private let scroller = NSScrollView()
    private let document = MachinesDocument()
    private var shown: [MachineRow]?
    private var phones: [String] = []
    private var cloud = CloudSummary.none
    private var passkeys = false
    private(set) var cloudShown: (text: String, button: String?, second: String?, third: String?)?
    private var cloudControls: [String: NSView] = [:]
    var pair: (() -> Void)?
    var revoke: ((String) -> Void)?
    var signIn: (() -> Void)?
    var signOut: (() -> Void)?
    var addPasskey: (() -> Void)?
    var passkey: (() -> Void)?
    var cancelLink: (() -> Void)?
    var openLink: (() -> Void)?
    var newAccount: (() -> Void)?
    var remove: ((CloudDevice) -> Void)?
    var dismiss: (() -> Void)?
    private var cloudDevices: [CloudDevice] = []
    private(set) var cloudListed: [String] = []
    private(set) var cloudNotice: String?
    private(set) var badges: [String: NSRect] = [:]

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
        scroller.drawsBackground = false
        scroller.hasVerticalScroller = true
        scroller.autoresizingMask = [.width, .height]
        scroller.frame = bounds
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

    var machines: [MachineRow] { shown ?? [] }

    func show(_ machines: [MachineRow], phones: [String] = [], cloud: CloudSummary = .none, passkeys: Bool = false) {
        guard machines != shown || phones != self.phones || cloud != self.cloud || passkeys != self.passkeys else { return }
        shown = machines
        self.phones = phones
        self.cloud = cloud
        self.passkeys = passkeys
        lay()
    }

    @objc private func pairPressed() { pair?() }

    @objc private func signInPressed() { signIn?() }

    @objc private func signOutPressed() { signOut?() }

    @objc private func addPasskeyPressed() { addPasskey?() }

    @objc private func passkeyPressed() { passkey?() }

    @objc private func cancelLinkPressed() { cancelLink?() }

    @objc private func openLinkPressed() { openLink?() }

    @objc private func newAccountPressed() { newAccount?() }

    func center(ofCloud control: String) -> NSPoint? {
        guard let view = cloudControls[control] else { return nil }
        document.scrollToVisible(view.frame)
        return view.convert(NSPoint(x: view.bounds.midX, y: view.bounds.midY), to: nil)
    }

    @objc private func removePressed(_ sender: NSButton) {
        guard cloudDevices.indices.contains(sender.tag) else { return }
        remove?(cloudDevices[sender.tag])
    }

    @objc private func dismissPressed() { dismiss?() }

    private static func icon(_ kind: String) -> String {
        switch kind {
        case "phone": "iphone"
        case "linux": "server.rack"
        default: "desktopcomputer"
        }
    }

    private func cloudRows(_ devices: [CloudDevice], joined: String?, at top: CGFloat, left: CGFloat, width: CGFloat) -> CGFloat {
        var y = top
        cloudDevices = devices
        cloudListed = devices.map { $0.checked ? $0.label : "\($0.label) (can't be checked)" }
        cloudNotice = joined.flatMap { key in devices.first { $0.key == key }?.name }
        if let joined, let device = devices.first(where: { $0.key == joined }) {
            let notice = MachinesNotice(frame: NSRect(x: left, y: y, width: width, height: 52))
            document.addSubview(notice)
            let index = devices.firstIndex(of: device) ?? 0
            let ok = NSButton(title: "OK", target: self, action: #selector(dismissPressed))
            ok.sizeToFit()
            ok.frame.origin = NSPoint(x: left + width - ok.frame.width - 12, y: y + 12)
            document.addSubview(ok)
            let removing = NSButton(title: "Remove…", target: self, action: #selector(removePressed(_:)))
            removing.tag = index
            removing.sizeToFit()
            removing.frame.origin = NSPoint(x: ok.frame.minX - removing.frame.width - 8, y: y + 12)
            document.addSubview(removing)
            let what = label("\(device.name) joined your Kanna Cloud account", size: 13, weight: .semibold)
            what.frame = NSRect(x: left + 14, y: y + 8, width: removing.frame.minX - left - 24, height: what.frame.height)
            let how = label(device.checked ? "Apple's proof of its sign-in was checked on this Mac" : (device.why ?? "its sign-in can't be checked"), size: 11, color: .secondaryLabelColor)
            how.frame = NSRect(x: left + 14, y: y + 28, width: removing.frame.minX - left - 24, height: how.frame.height)
            y += 64
        }
        for (index, device) in devices.enumerated() {
            let tone: NSColor = device.checked ? .secondaryLabelColor : .systemRed
            if let image = NSImage(systemSymbolName: device.checked ? Self.icon(device.kind) : "exclamationmark.triangle", accessibilityDescription: device.kind) {
                let view = NSImageView(image: image)
                view.contentTintColor = tone
                view.frame = NSRect(x: left, y: y + 4, width: 18, height: 18)
                document.addSubview(view)
            }
            let name = label(device.label, size: 13, weight: .semibold)
            name.frame.origin = NSPoint(x: left + 28, y: y)
            let meta = device.checked ? [device.kind, device.since.map { "joined \(DeskTask.ago($0))" }].compactMap { $0 }.joined(separator: " · ") : "can't be checked: \(device.why ?? "its sign-in isn't Apple's") · not let in"
            let detail = label(meta, size: 11, color: tone)
            var room = width - 28
            if !device.me {
                let button = NSButton(title: "Remove…", target: self, action: #selector(removePressed(_:)))
                button.tag = index
                button.sizeToFit()
                button.frame.origin = NSPoint(x: left + width - button.frame.width, y: y + 2)
                document.addSubview(button)
                room -= button.frame.width + 12
            }
            detail.frame = NSRect(x: left + 28, y: y + 19, width: room, height: detail.frame.height)
            detail.toolTip = meta
            y += 42
        }
        return y
    }

    private func cloudSection(at top: CGFloat, left: CGFloat, width: CGFloat) -> CGFloat {
        let text: String
        var button: NSButton?
        var second: NSButton?
        var third: NSButton?
        cloudShown = nil
        cloudControls = [:]
        switch cloud {
        case .none:
            return top
        case .unknown:
            text = "Asking Kanna Cloud…"
        case .signedOut where passkeys:
            text = "Not signed in."
            button = NSButton(title: "Sign In with Apple…", target: self, action: #selector(signInPressed))
            second = NSButton(title: "Sign In with a Passkey…", target: self, action: #selector(passkeyPressed))
            third = NSButton(title: "No Kanna passkey yet? Make one for a new account…", target: self, action: #selector(newAccountPressed))
        case .signedOut:
            text = "Sign in with Apple or a passkey to put this Mac on your Kanna Cloud account."
            button = NSButton(title: "Sign In…", target: self, action: #selector(signInPressed))
        case let .signedIn(providers, devices, _):
            text = "Signed in with \(providers) · \(devices.map(\.label).joined(separator: ", "))"
            button = NSButton(title: "Sign Out…", target: self, action: #selector(signOutPressed))
            if passkeys { second = NSButton(title: "Add a Passkey…", target: self, action: #selector(addPasskeyPressed)) }
        case let .unreachable(why):
            text = why
            button = NSButton(title: "Sign In…", target: self, action: #selector(signInPressed))
        case let .working(what):
            text = what
        case let .linking(code, _):
            text = "Code \(code): confirm it in your browser."
            button = NSButton(title: "Cancel", target: self, action: #selector(cancelLinkPressed))
            second = NSButton(title: "Open Again", target: self, action: #selector(openLinkPressed))
        }
        cloudShown = (text, button?.title, second?.title, third?.title)
        cloudControls = ["button": button, "second": second, "third": third].compactMapValues { $0 }
        var y = top + 24
        let head = label("KANNA CLOUD", size: 11, weight: .medium, color: .secondaryLabelColor)
        head.frame.origin = NSPoint(x: left, y: y)
        y += 22
        document.addSubview(MachinesRule(frame: NSRect(x: left, y: y, width: width, height: 1)))
        y += 12
        var room = width
        if let button {
            button.sizeToFit()
            button.frame.origin = NSPoint(x: left + width - button.frame.width, y: y)
            document.addSubview(button)
            room -= button.frame.width + 16
        }
        if let second {
            second.sizeToFit()
            second.frame.origin = NSPoint(x: left + room - second.frame.width, y: y)
            document.addSubview(second)
            room -= second.frame.width + 16
        }
        if case let .signedIn(providers, devices, joined) = cloud {
            let line = label("Signed in with \(providers)", size: 13, color: .secondaryLabelColor)
            line.frame = NSRect(x: left, y: y + 4, width: room, height: line.frame.height)
            y = cloudRows(devices, joined: joined, at: y + 36, left: left, width: width)
        } else {
            cloudDevices = []
            cloudListed = []
            cloudNotice = nil
            let line = label(text, size: 13, color: .secondaryLabelColor)
            line.toolTip = text
            line.frame = NSRect(x: left, y: y + 4, width: room, height: line.frame.height)
            y += 36
            if let third {
                third.isBordered = false
                third.contentTintColor = .linkColor
                third.font = .systemFont(ofSize: 12)
                third.sizeToFit()
                third.frame.origin = NSPoint(x: left, y: y - 8)
                document.addSubview(third)
                y += 24
            }
        }
        document.addSubview(MachinesRule(frame: NSRect(x: left, y: y, width: width, height: 1)))
        return y
    }

    @objc private func revokePressed(_ sender: NSButton) {
        guard phones.indices.contains(sender.tag) else { return }
        revoke?(phones[sender.tag])
    }

    override func resizeSubviews(withOldSize oldSize: NSSize) {
        super.resizeSubviews(withOldSize: oldSize)
        if oldSize.width != bounds.width { lay() }
    }

    private func label(_ text: String, size: CGFloat = 12, weight: NSFont.Weight = .regular, color: NSColor = .labelColor) -> NSTextField {
        let field = NSTextField(labelWithString: text)
        field.font = .systemFont(ofSize: size, weight: weight)
        field.textColor = color
        field.lineBreakMode = .byTruncatingTail
        field.sizeToFit()
        document.addSubview(field)
        return field
    }

    private func lay() {
        document.subviews.forEach { $0.removeFromSuperview() }
        badges = [:]
        let left: CGFloat = 32, width = max(320, min(800, scroller.contentSize.width - left * 2))
        let column = left + (width * 0.56).rounded()
        var y: CGFloat = 28
        let title = label("Machines", size: 22, weight: .bold)
        title.frame.origin = NSPoint(x: left, y: y)
        y += title.frame.height + 4
        let sub = label("Your machines · all projects", size: 13, color: .secondaryLabelColor)
        sub.frame.origin = NSPoint(x: left, y: y)
        let pairButton = NSButton(title: "Pair a Phone", target: self, action: #selector(pairPressed))
        pairButton.sizeToFit()
        pairButton.frame.origin = NSPoint(x: left + width - pairButton.frame.width, y: y - 2)
        document.addSubview(pairButton)
        y += sub.frame.height + 26
        for (text, x) in [("MACHINE", left), ("PATH FROM THIS MAC", column)] {
            let head = label(text, size: 11, weight: .medium, color: .secondaryLabelColor)
            head.frame.origin = NSPoint(x: x, y: y)
        }
        y += 22
        for machine in shown ?? [] {
            document.addSubview(MachinesRule(frame: NSRect(x: left, y: y, width: width, height: 1)))
            y += 14
            let name = label(machine.name, size: 13, weight: .semibold)
            name.frame.origin = NSPoint(x: left, y: y)
            let detail = label(machine.detail, color: .secondaryLabelColor)
            detail.frame = NSRect(x: left, y: y + 22, width: column - left - 16, height: detail.frame.height)
            let badge = MachinesBadge(text: machine.path, tone: machine.tone, explanation: machine.explanation)
            badge.frame.origin = NSPoint(x: column, y: y - 2)
            document.addSubview(badge)
            badges[machine.name] = badge.frame
            let note = label(machine.note, color: .secondaryLabelColor)
            note.frame = NSRect(x: column, y: y + 26, width: left + width - column, height: note.frame.height)
            y += 56
        }
        document.addSubview(MachinesRule(frame: NSRect(x: left, y: y, width: width, height: 1)))
        if !phones.isEmpty {
            y += 24
            let head = label("PHONES", size: 11, weight: .medium, color: .secondaryLabelColor)
            head.frame.origin = NSPoint(x: left, y: y)
            y += 22
            for (index, phone) in phones.enumerated() {
                document.addSubview(MachinesRule(frame: NSRect(x: left, y: y, width: width, height: 1)))
                y += 12
                let name = label(phone, size: 13, weight: .semibold)
                name.frame.origin = NSPoint(x: left, y: y + 2)
                let button = NSButton(title: "Revoke", target: self, action: #selector(revokePressed(_:)))
                button.tag = index
                button.sizeToFit()
                button.frame.origin = NSPoint(x: left + width - button.frame.width, y: y)
                document.addSubview(button)
                y += 36
            }
            document.addSubview(MachinesRule(frame: NSRect(x: left, y: y, width: width, height: 1)))
        }
        y = cloudSection(at: y, left: left, width: width)
        y += 24
        let footer = label("Connections change automatically. Tasks stay where they run when you bring them to a Desk.", color: .secondaryLabelColor)
        footer.frame = NSRect(x: left, y: y, width: width, height: footer.frame.height)
        y += footer.frame.height + 32
        document.frame = NSRect(x: 0, y: 0, width: scroller.contentSize.width, height: max(y, scroller.contentSize.height))
    }
}

private final class MachinesDocument: NSView {
    override var isFlipped: Bool { true }
}

private final class MachinesNotice: NSView {
    override func draw(_ dirtyRect: NSRect) {
        let shape = NSBezierPath(roundedRect: bounds.insetBy(dx: 0.5, dy: 0.5), xRadius: 8, yRadius: 8)
        NSColor.controlAccentColor.withAlphaComponent(0.08).setFill()
        shape.fill()
        NSColor.controlAccentColor.withAlphaComponent(0.4).setStroke()
        shape.stroke()
    }
}

private final class MachinesRule: NSView {
    override func draw(_ dirtyRect: NSRect) {
        NSColor.separatorColor.setFill()
        bounds.fill()
    }
}

@MainActor
private final class MachinesBadge: NSView {
    private let text: NSTextField
    private let tone: NSColor

    override var acceptsFirstResponder: Bool { true }

    init(text title: String, tone: NSColor, explanation: String) {
        text = NSTextField(labelWithString: title)
        self.tone = tone
        text.font = .systemFont(ofSize: 11, weight: .medium)
        text.textColor = tone
        text.sizeToFit()
        super.init(frame: NSRect(x: 0, y: 0, width: text.frame.width + 14, height: text.frame.height + 6))
        text.frame.origin = NSPoint(x: 7, y: 3)
        addSubview(text)
        toolTip = explanation
        setAccessibilityLabel("\(title): \(explanation)")
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    override func draw(_ dirtyRect: NSRect) {
        tone.withAlphaComponent(0.5).setStroke()
        let outline = NSBezierPath(roundedRect: bounds.insetBy(dx: 0.5, dy: 0.5), xRadius: 4, yRadius: 4)
        outline.lineWidth = 1
        outline.stroke()
    }
}
