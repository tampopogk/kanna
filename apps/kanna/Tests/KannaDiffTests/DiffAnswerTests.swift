import Testing
@testable import KannaDiff

struct DiffAnswerTests {
    @Test func aDiffThatCameBeforeTheAnswerToANewWatchIsShown() {
        #expect(DiffAnswer.showsLatest(latest: "d1", answered: nil))
    }

    @Test func theLatestDiffIsShownWhenTheAnswerHasTheSameOne() {
        #expect(DiffAnswer.showsLatest(latest: "d1", answered: "d1"))
    }

    @Test func anOlderDiffWaitsForTheOneTheAnswerNames() {
        #expect(!DiffAnswer.showsLatest(latest: "d1", answered: "d2"))
    }

    @Test func withNoDiffYetTheAnswerIsShown() {
        #expect(!DiffAnswer.showsLatest(latest: nil, answered: nil))
        #expect(!DiffAnswer.showsLatest(latest: nil, answered: "d1"))
    }
}
