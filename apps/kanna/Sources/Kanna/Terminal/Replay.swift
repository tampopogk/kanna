import Foundation
import GhosttyKit

@MainActor
final class Replay: TerminalLink {
    static let prefix = "replay:"
    static let page = 256 * 1024
    var read: ((_ path: String, _ machine: String?, _ from: Int, _ done: @escaping @MainActor (Data?, _ size: Int) -> Void) -> Void)?

    static func id(_ path: String, on machine: String?, version: String? = nil) -> String {
        "\(prefix)\(version.map { "\($0)@" } ?? "")\(machine ?? ""):\(path)"
    }

    static func shows(_ terminal: String) -> Bool { terminal.hasPrefix(prefix) }

    static func source(_ terminal: String) -> (machine: String?, path: String)? {
        var head = terminal.dropFirst(prefix.count)
        guard let colon = head.firstIndex(of: ":") else { return nil }
        let path = String(head[head.index(after: colon)...])
        head = head[..<colon]
        if let at = head.lastIndex(of: "@") { head = head[head.index(after: at)...] }
        return (head.isEmpty ? nil : String(head), path)
    }

    static func screen(_ bytes: Data, after last: UInt8 = 0, ends: Bool = true) -> Data {
        var shown = Data(capacity: bytes.count + bytes.count / 16)
        var last = last
        for byte in bytes {
            if byte == 0x0A, last != 0x0D { shown.append(0x0D) }
            shown.append(byte)
            last = byte
        }
        guard ends else { return shown }
        while let end = shown.last, end == 0x0A || end == 0x0D { shown.removeLast() }
        shown.append(contentsOf: Array("\u{1b}[0m\u{1b}[?25l".utf8))
        return shown
    }

    func opened(_ terminal: ExternalTerminal) {
        guard let (machine, path) = Self.source(terminal.id) else { return }
        load(terminal, path: path, machine: machine, from: 0, last: 0)
    }

    private func load(_ terminal: ExternalTerminal, path: String, machine: String?, from: Int, last: UInt8) {
        read?(path, machine, from) { [weak self, weak terminal] bytes, size in
            guard let self, let terminal else { return }
            guard let bytes else { return terminal.output(Self.screen(Data("can't read \(path)".utf8))) }
            let next = from + bytes.count
            let ends = bytes.isEmpty || next >= size
            terminal.output(Self.screen(bytes, after: last, ends: ends)) { [weak self, weak terminal] in
                guard let self, let terminal else { return }
                if from == 0 { Self.top(terminal) }
                if !ends { load(terminal, path: path, machine: machine, from: next, last: bytes.last ?? last) }
            }
        }
    }

    private static func top(_ terminal: ExternalTerminal) {
        guard let surface = terminal.surface else { return }
        let action = "scroll_to_top"
        _ = ghostty_surface_binding_action(surface, action, UInt(action.utf8.count))
    }

    func input(_ bytes: Data, from terminal: ExternalTerminal) {}

    func resizeRequested(_ terminal: ExternalTerminal, cols: UInt16, rows: UInt16, width: UInt32, height: UInt32) {
        terminal.setGrid(cols: cols, rows: rows)
    }

    func closed(_ terminal: ExternalTerminal) {}

    func settingsChanged(_ settings: TerminalSettings) {}
}
