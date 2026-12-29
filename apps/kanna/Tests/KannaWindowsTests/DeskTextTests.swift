import Foundation
import Testing
@testable import KannaWindows

struct DeskTextTests {
    private var utc: Calendar {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(identifier: "UTC")!
        return calendar
    }

    @Test func aRowSaysItsStatusItsMachineItsAgentAndItsBranch() {
        let row = DeskText.row(state: "working", idle: nil, machine: "jeremys-mac-studio", agent: "claude", branch: "ink-drawing")
        #expect(row.text == "working · on jeremys-mac-studio · claude · ink-drawing")
        #expect(row.tone == .plain)
    }

    @Test func aRowThatNeedsYouSaysSoInTheWarnColour() {
        let row = DeskText.row(state: "needs-you", idle: "5m", machine: "vm", agent: "codex", branch: "b")
        #expect(row.lead == "needs you 5m")
        #expect(row.tone == .warn)
        #expect(row.rest == "on vm · codex · b")
    }

    @Test func withOneMachineARowNamesNone() {
        #expect(DeskText.row(state: "idle", idle: "2h", machine: nil, agent: "claude", branch: "b").text == "idle 2h · claude · b")
    }

    @Test func anAgentThatNeverRanATurnShowsNoTime() {
        #expect(DeskText.row(state: "idle", idle: nil, machine: "vm", agent: "claude", branch: "b").text == "idle · on vm · claude · b")
    }

    @Test func aTaskThatIsNotRunningKeepsItsStateBesideItsAgentsTime() {
        #expect(DeskText.row(state: "stopped", idle: "1d", machine: nil, agent: "claude", branch: "b").text == "stopped, idle 1d · claude · b")
        #expect(DeskText.row(state: "exited", idle: "1d", machine: nil, agent: "claude", branch: "b").text == "stopped, idle 1d · claude · b")
        #expect(DeskText.row(state: "merged", idle: "3h", machine: "vm", agent: "claude", branch: "b").text == "merged, idle 3h · on vm · claude · b")
        #expect(DeskText.row(state: nil, idle: "2h", machine: nil, stack: "ready", agent: "claude", branch: "b").text == "idle 2h · ready · claude · b")
    }

    @Test func aTaskThatDidNotStartSaysWhy() {
        #expect(DeskText.row(state: "stopped", idle: nil, machine: "vm", why: "its branch conflicts", agent: "claude", branch: nil).text == "stopped · its branch conflicts · on vm · claude")
    }

    @Test func anAwayTaskSaysSinceWhenWhatItWasAndWhere() {
        let now = Date(timeIntervalSince1970: 1_767_020_400)
        let today = 1_767_016_920.0
        let offline = DeskText.offline(since: today, now: now, calendar: utc)
        #expect(offline == "offline since 14:02")
        let row = DeskText.away(offline, was: "needs-you", machine: "jeremys-mac-studio")
        #expect(row.text == "offline since 14:02 · was needs you · on jeremys-mac-studio")
        #expect(row.tone == .bad)
        #expect(DeskText.offline(since: today - 86400, now: now, calendar: utc) == "offline since 28 Dec 14:02")
        #expect(DeskText.offline(since: nil) == "offline")
    }

    @Test func theCountIsOverOnlyPastTheLimitAndFullAtIt() {
        #expect(DeskCount(4, of: 3).text == "4 of 3 tasks")
        #expect([2, 3, 4].map { DeskCount($0, of: 3).over } == [false, false, true])
        #expect([2, 3, 4].map { DeskCount($0, of: 3).full } == [false, true, true])
    }

    @Test func aNoteSaysWhatLeftHowAndWhere() {
        #expect(DeskText.left("Ink 2", how: "shelved", on: "vm") == "“Ink 2” was moved to the Shelf on vm.")
        #expect(DeskText.left("Ink 2", how: "done", on: "vm") == "“Ink 2” was marked done on vm.")
        #expect(DeskText.left("Ink 2", how: "queued", on: "vm") == "“Ink 2” went to the merge queue on vm.")
        #expect(DeskText.left("Ink 2", how: "landed", on: "vm") == "“Ink 2” was merged on vm.")
        #expect(DeskText.left("Ink 2", how: "removed", on: "vm") == nil)
        #expect(DeskText.starts("Ink 2", when: "vm") == "“Ink 2” starts when vm is back.")
    }

    @Test func useIsSentAtOnceThenAtMostOnceASecondWithTheLastOneKept() {
        var clock = UseClock()
        #expect(clock.ago(at: 5) == nil)
        #expect(clock.use(at: 10) == .send)
        #expect(clock.use(at: 10.25) == .wait(0.75))
        #expect(clock.use(at: 10.5) == .nothing)
        clock.fire(at: 11)
        #expect(clock.ago(at: 11) == 0.5)
        #expect(clock.use(at: 11.5) == .wait(0.5))
        clock.fire(at: 12)
        #expect(clock.use(at: 14) == .send)
        #expect(clock.ago(at: 20) == 6)
    }
}
