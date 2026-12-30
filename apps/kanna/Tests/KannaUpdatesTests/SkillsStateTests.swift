import KannaUpdates
import XCTest

final class SkillsStateTests: XCTestCase {
    private let one = SkillsOffer(kind: .update, changes: ["kanna-tasks": "updated"])
    private let two = SkillsOffer(kind: .update, changes: ["kanna-tasks": "updated", "kanna-quiz": "new"])

    func testAnOfferAsksOnceUntilItChanges() {
        var state = SkillsState()
        XCTAssertNil(state.menuTitle)
        XCTAssertEqual(state.offered(one, declined: false), .ask)
        XCTAssertEqual(state.offered(one, declined: false), .keep)
        XCTAssertEqual(state.menuTitle, "Update Kanna's Skills")
        state.later()
        XCTAssertEqual(state.phase, .waiting(one))
        XCTAssertEqual(state.offered(one, declined: false), .keep, "Later: not again until the next launch")
        XCTAssertEqual(state.menuTitle, "Update Kanna's Skills")
        XCTAssertEqual(state.offered(two, declined: false), .ask, "newer skills ask again")
    }

    func testAnOfferAnsweredElsewhereClosesTheToast() {
        var state = SkillsState()
        _ = state.offered(one, declined: false)
        XCTAssertEqual(state.offered(nil, declined: false), .close)
        XCTAssertEqual(state.phase, .idle)
        XCTAssertNil(state.menuTitle)
        XCTAssertEqual(state.offered(nil, declined: false), .keep, "a toast that says what was done isn't closed")
    }

    func testTheMenuUpdatesAfterLater() {
        var state = SkillsState()
        _ = state.offered(one, declined: false)
        state.later()
        XCTAssertEqual(state.accepted(), .update)
        XCTAssertFalse(state.menuEnabled)
        XCTAssertEqual(state.offered(nil, declined: false), .keep, "the result toast stays while it works")
        XCTAssertNil(state.accepted())
        state.finished()
        XCTAssertEqual(state.phase, .idle)
    }

    func testSetupIsOfferedAndStaysInTheMenuAfterNo() {
        var state = SkillsState()
        XCTAssertEqual(state.offered(SkillsOffer(kind: .setup), declined: false), .ask)
        XCTAssertEqual(state.menuTitle, "Install Kanna's Skills…")
        state.finished()
        XCTAssertEqual(state.offered(nil, declined: true), .keep)
        XCTAssertEqual(state.menuTitle, "Install Kanna's Skills…")
        XCTAssertEqual(state.accepted(), .setup)
    }

    func testTheToastNamesWhatChanged() {
        XCTAssertEqual(SkillsText.names(["kanna-tasks"]), "kanna-tasks")
        XCTAssertEqual(SkillsText.names(["kanna-tasks", "kanna-explain", "kanna-markup"]), "kanna-explain, kanna-markup and kanna-tasks")
        XCTAssertEqual(SkillsText.names(["d", "c", "b", "a"]), "a, b and 2 more")
        XCTAssertEqual(SkillsText.changed(["kanna-tasks": "updated"]), "kanna-tasks changed.")
        XCTAssertNil(SkillsText.conflicts(["kanna-tasks": "merged"]))
        XCTAssertEqual(SkillsText.conflicts(["kanna-tasks": "merged", "kanna-quiz": "conflict"]), "Your changes to kanna-quiz conflict, so it stays as it is.")
        XCTAssertEqual(SkillsText.conflicts(["kanna-tasks": "conflict", "kanna-quiz": "conflict"]), "Your changes to 2 skills conflict, so they stay as they are.")
    }
}
