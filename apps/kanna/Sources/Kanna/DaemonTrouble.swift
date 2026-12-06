import AppKit

@MainActor
final class DaemonTrouble: NSObject {
    private var panel: NSPanel?
    private let log: String

    init(log: String) {
        self.log = log
    }

    func show(tries: Int, reason: String?, background: Bool) {
        panel?.close()
        let panel = NSPanel(contentRect: NSRect(x: 0, y: 0, width: 460, height: 200), styleMask: [.titled, .closable], backing: .buffered, defer: false)
        panel.title = "Kanna"
        panel.isReleasedWhenClosed = false
        panel.hidesOnDeactivate = false

        let title = NSTextField(labelWithString: "Kanna can't start its daemon")
        title.font = .boldSystemFont(ofSize: NSFont.systemFontSize + 1)
        let said = reason.map { "The last one said: \($0)" } ?? "The last one stopped without saying why."
        let body = NSTextField(wrappingLabelWithString: "It started one \(tries) times and none answered. \(said)\n\nYour terminals keep running. Kanna keeps trying every 10 seconds, and this closes once a daemon answers.")
        body.preferredMaxLayoutWidth = 420
        body.isSelectable = true

        let showLog = NSButton(title: "Show Log", target: self, action: #selector(openLog))
        let quit = NSButton(title: "Quit Kanna", target: NSApp, action: #selector(NSApplication.terminate(_:)))
        quit.keyEquivalent = "\r"
        let buttons = NSStackView(views: [showLog, quit])
        buttons.orientation = .horizontal
        buttons.spacing = 8

        let stack = NSStackView(views: [title, body, buttons])
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = 12
        stack.edgeInsets = NSEdgeInsets(top: 20, left: 20, bottom: 20, right: 20)
        stack.setHuggingPriority(.required, for: .vertical)
        buttons.setContentHuggingPriority(.required, for: .vertical)
        panel.contentView = stack
        panel.setContentSize(stack.fittingSize)
        panel.center()
        if background {
            panel.orderFront(nil)
        } else {
            NSApp.activate(ignoringOtherApps: true)
            panel.makeKeyAndOrderFront(nil)
        }
        self.panel = panel
    }

    func close() {
        panel?.close()
        panel = nil
    }

    var isShown: Bool { panel?.isVisible == true }

    @objc private func openLog() {
        NSWorkspace.shared.open(URL(fileURLWithPath: log))
    }
}
