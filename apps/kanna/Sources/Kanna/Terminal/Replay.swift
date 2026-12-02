import Foundation

@MainActor
final class Replay: TerminalLink {
    static let prefix = "replay:"
    var read: ((_ path: String, _ machine: String?, _ done: @escaping @MainActor (Data?) -> Void) -> Void)?

    static func id(_ path: String, on machine: String?) -> String { "\(prefix)\(machine ?? ""):\(path)" }

    static func shows(_ terminal: String) -> Bool { terminal.hasPrefix(prefix) }

    static func screen(_ bytes: Data) -> Data {
        var shown = Data(capacity: bytes.count + bytes.count / 16)
        var last: UInt8 = 0
        for byte in bytes {
            if byte == 0x0A, last != 0x0D { shown.append(0x0D) }
            shown.append(byte)
            last = byte
        }
        while let end = shown.last, end == 0x0A || end == 0x0D { shown.removeLast() }
        shown.append(contentsOf: Array("\u{1b}[0m\u{1b}[?25l".utf8))
        return shown
    }

    func opened(_ terminal: ExternalTerminal) {
        let source = terminal.id.dropFirst(Self.prefix.count)
        guard let colon = source.firstIndex(of: ":") else { return }
        let machine = String(source[..<colon])
        let path = String(source[source.index(after: colon)...])
        read?(path, machine.isEmpty ? nil : machine) { [weak terminal] bytes in
            terminal?.output(Self.screen(bytes ?? Data("can't read \(path)".utf8)))
        }
    }

    func input(_ bytes: Data, from terminal: ExternalTerminal) {}

    func resizeRequested(_ terminal: ExternalTerminal, cols: UInt16, rows: UInt16, width: UInt32, height: UInt32) {
        terminal.setGrid(cols: cols, rows: rows)
    }

    func closed(_ terminal: ExternalTerminal) {}

    func settingsChanged(_ settings: TerminalSettings) {}
}
