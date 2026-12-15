import AppKit
import Testing
@testable import KannaDiff

@MainActor
struct DiffBoundTests {
    func listed(_ count: Int, shown: String? = nil) -> DiffResult {
        var files = (0..<count).map { i in
            DiffFile(path: ".pnpm-store/v3/m\(i).js", oldPath: nil, status: "A", added: 3, removed: 0, binary: nil, untracked: nil, fold: "list", note: "Listed only.", size: 60, sizeText: "60 bytes", hunks: [])
        }
        if let shown {
            let hunk = DiffHunk(old: 0, new: 1, scope: "", lines: [DiffLine(kind: .added, text: "fn b() {}", old: nil, new: 1)])
            files.append(DiffFile(path: shown, oldPath: nil, status: "M", added: 1, removed: 0, binary: nil, untracked: nil, fold: nil, note: nil, hunks: [hunk]))
        } else {
            files.append(DiffFile(path: "a.rs", oldPath: nil, status: "M", added: 1, removed: 0, binary: nil, untracked: nil, fold: "list", note: "Listed only.", hunks: []))
        }
        let bound = DiffBound(files: files.count, bytes: 7 << 20, why: "over 1,000 files", unlisted: 0, folder: ".pnpm-store", folderFiles: count, message: "\(files.count) files: showing the list")
        return DiffResult(folder: "/r", args: [], command: "git diff", top: "/r", files: files, added: count * 3 + 1, removed: 0, error: nil, bound: bound)
    }

    @Test func aListedDiffOfThirtyThousandFilesIsQuick() {
        let pane = DiffPaneView(view: "unified")
        pane.frame = NSRect(x: 0, y: 0, width: 1400, height: 800)
        let clock = ContinuousClock()
        let first = clock.measure { pane.receive(listed(30_000), serial: 1); pane.layoutSubtreeIfNeeded() }
        #expect(first < .milliseconds(300), "the first list took \(first)")
        #expect(pane.document.rows.isEmpty && pane.listShown && pane.boundMessage == "30001 files: showing the list")
        var asked: [[String]] = []
        pane.onShowFiles = { asked.append($0) }
        pane.pick(".pnpm-store/v3/m7.js")
        #expect(asked == [[".pnpm-store/v3/m7.js"]] && pane.updating)
        #expect(pane.debugRows.map { $0["text"] as? String } == [".pnpm-store/v3/m7.js", "Listed only. Show the diff"])
        let second = clock.measure { pane.receive(listed(30_000, shown: "a.rs"), serial: 2); pane.layoutSubtreeIfNeeded() }
        #expect(second < .milliseconds(300), "the next list took \(second)")
    }

    @Test func aNarrowPaneStillShowsTheListOfABoundedDiff() {
        let pane = DiffPaneView(view: "unified")
        pane.frame = NSRect(x: 0, y: 0, width: 700, height: 600)
        pane.receive(listed(50), serial: 1)
        pane.layoutSubtreeIfNeeded()
        #expect(pane.listShown)
    }
}
