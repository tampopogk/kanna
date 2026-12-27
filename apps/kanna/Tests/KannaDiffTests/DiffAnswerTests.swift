import Testing
@testable import KannaDiff

struct DiffAnswerTests {
    @Test func aDiffThatCameBeforeTheAnswerToANewWatchIsShown() {
        #expect(DiffAnswer.showsLatest(latest: "d1", answered: nil, shown: nil))
    }

    @Test func theLatestDiffIsShownWhenTheAnswerHasTheSameOne() {
        #expect(DiffAnswer.showsLatest(latest: "d1", answered: "d1", shown: nil))
    }

    @Test func anOlderDiffWaitsForTheOneTheAnswerNames() {
        #expect(!DiffAnswer.showsLatest(latest: "d1", answered: "d2", shown: nil))
    }

    @Test func withNoDiffYetTheAnswerIsShown() {
        #expect(!DiffAnswer.showsLatest(latest: nil, answered: nil, shown: nil))
        #expect(!DiffAnswer.showsLatest(latest: nil, answered: "d1", shown: nil))
    }

    @Test func aDiffThePaneShowsIsNotShownAgainAfterAReconnect() {
        #expect(!DiffAnswer.showsLatest(latest: "d1", answered: nil, shown: "d1"))
        #expect(!DiffAnswer.showsLatest(latest: "d1", answered: "d1", shown: "d1"))
        #expect(DiffAnswer.showsLatest(latest: "d2", answered: nil, shown: "d1"))
    }
}
