import Testing
@testable import KannaStatus

struct AgentRestTests {
    private func rest(_ status: String?, _ ago: Double?) -> AgentRest { AgentRest(status: status, since: ago.map { 100_000 - $0 }, now: 100_000) }

    @Test func anIdleAgentSaysHowLongItHasBeenIdle() {
        #expect(rest("idle", 7500).long == "idle 2h")
        #expect(rest("idle", 7500).short == "idle 2h")
        #expect(rest("idle", 20).short == "idle <1m")
        #expect(rest("idle", nil).short == "idle")
    }

    @Test func aWorkingAgentHasNoAge() {
        #expect(rest("working", 7500).long == "working")
        #expect(rest("working", 7500).short == "working")
    }

    @Test func aQuestionSaysHowLongItHasWaited() {
        #expect(rest("needs-you", 300).long == "needs you 5m")
        #expect(rest("needs-you", nil).short == "needs you")
    }

    @Test func aStoppedTaskKeepsItsAgentsTime() {
        #expect(rest("exited", 90_000).long == "stopped, idle 1d")
        #expect(rest("exited", 90_000).short == "idle 1d")
        #expect(rest("exited", nil).long == "stopped")
    }

    @Test func anAgentThatNeverReportedSaysNothing() {
        #expect(rest(nil, nil).long == nil)
        #expect(rest(nil, nil).short == "")
    }

    @Test func aClockBehindTheOtherMachinesReadsAsUnderAMinute() {
        #expect(rest("idle", -90).short == "idle <1m")
    }
}
