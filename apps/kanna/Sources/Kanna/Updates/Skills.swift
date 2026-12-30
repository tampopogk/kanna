import AppKit
import KannaUpdates

@MainActor
final class Skills: NSObject, NSMenuItemValidation {
    private static let toastID = "skills"

    let menuItem = NSMenuItem(title: "", action: #selector(menuPressed), keyEquivalent: "")
    private weak var app: AppController?
    private var state = SkillsState()

    init(_ app: AppController) {
        self.app = app
        super.init()
        menuItem.target = self
        refreshMenu()
    }

    func refresh() {
        call("offer") { [weak self] reply in self?.offered(reply) }
    }

    private func call(_ action: String, reply: @escaping (JSON) -> Void) {
        app?.request("agents", ["action": .string(action)], on: .some(nil), reply: reply)
    }

    private func refreshMenu() {
        menuItem.title = state.menuTitle ?? ""
        menuItem.isHidden = state.menuTitle == nil
    }

    private static func changes(_ reply: JSON) -> [String: String] {
        guard case .object(let fields)? = reply["changes"] else { return [:] }
        return fields.compactMapValues { $0.string }
    }

    private func offered(_ reply: JSON) {
        guard reply["ok"]?.bool == true else { return }
        let offer = reply["offer"]?.string.flatMap { SkillsKind(rawValue: $0) }.map { SkillsOffer(kind: $0, changes: $0 == .update ? Self.changes(reply) : [:]) }
        let answer = state.offered(offer, declined: reply["setup"]?.string == "no")
        refreshMenu()
        switch answer {
        case .ask: if let offer { ask(offer) }
        case .close: app?.closeLocal(Self.toastID)
        case .keep: break
        }
    }

    private func ask(_ offer: SkillsOffer) {
        switch offer.kind {
        case .setup:
            show(Toast(id: Self.toastID, title: SkillsText.install, detail: SkillsText.needed, symbol: "sparkles", tint: .controlAccentColor, sticky: true, warning: SkillsText.sandbox,
                       link: ToastAction(title: SkillsText.whatItInstalls) { [weak self] in self?.explain() }, actions: [
                ToastAction(title: "Don't Install") { [weak self] in self?.decline() },
                ToastAction(title: "Install", primary: true) { [weak self] in self?.accept() },
            ]))
        case .update:
            show(Toast(id: Self.toastID, title: SkillsText.newer, detail: SkillsText.changed(offer.changes), symbol: "sparkles", tint: .controlAccentColor, sticky: true, warning: SkillsText.conflicts(offer.changes),
                       link: ToastAction(title: "Skip this version") { [weak self] in self?.skip() }, actions: [
                           ToastAction(title: "Later") { [weak self] in self?.later() },
                           ToastAction(title: "Update", primary: true) { [weak self] in self?.accept() },
                       ]))
        }
    }

    private func show(_ toast: Toast) {
        app?.showLocal(toast)
    }

    private func told(_ title: String, _ detail: String?, warning: String? = nil) {
        show(Toast(id: Self.toastID, title: title, detail: detail, symbol: "checkmark.circle", tint: .systemGreen, warning: warning))
    }

    private func later() {
        state.later()
        refreshMenu()
        app?.closeLocal(Self.toastID)
    }

    private func decline() {
        call("decline") { [weak self] _ in
            self?.state.finished()
            self?.told(SkillsText.declined, SkillsText.anyTime)
            self?.refresh()
        }
    }

    private func skip() {
        call("skip") { [weak self] _ in
            self?.state.finished()
            self?.told(SkillsText.skipped, SkillsText.updateAnyTime)
            self?.refresh()
        }
    }

    private func accept() {
        guard let kind = state.accepted() else { return }
        refreshMenu()
        app?.closeLocal(Self.toastID)
        call(kind.rawValue) { [weak self] reply in self?.finished(kind, reply) }
    }

    private func finished(_ kind: SkillsKind, _ reply: JSON) {
        state.finished()
        if reply["ok"]?.bool == true {
            let changes = Self.changes(reply)
            switch kind {
            case .setup: told(SkillsText.installed, SkillsText.fromNowOn, warning: SkillsText.conflicts(changes))
            case .update: told(changes.isEmpty ? SkillsText.upToDate : SkillsText.updated, changes.isEmpty ? nil : SkillsText.nextAgents, warning: SkillsText.conflicts(changes))
            }
        } else {
            show(Toast(id: Self.toastID, title: SkillsText.failed(kind), detail: reply["error"]?["message"]?.string, symbol: "exclamationmark.triangle.fill", tint: .systemRed, sticky: true,
                       actions: [ToastAction(title: "Close") { [weak self] in self?.app?.closeLocal(Self.toastID) }]))
        }
        refresh()
    }

    private func explain() {
        let alert = NSAlert()
        alert.messageText = SkillsText.install
        alert.informativeText = SkillsText.installs
        alert.addButton(withTitle: "Install")
        alert.addButton(withTitle: "Not Now")
        alert.addButton(withTitle: "Don't Install")
        let answered: (NSApplication.ModalResponse) -> Void = { [weak self] response in
            switch response {
            case .alertFirstButtonReturn: self?.accept()
            case .alertThirdButtonReturn: self?.decline()
            default: break
            }
        }
        if let window = NSApp.keyWindow {
            alert.beginSheetModal(for: window, completionHandler: answered)
        } else {
            answered(alert.runModal())
        }
    }

    @objc private func menuPressed() {
        if state.offer?.kind == .update { accept() } else { explain() }
    }

    func validateMenuItem(_ item: NSMenuItem) -> Bool {
        state.menuEnabled
    }
}
