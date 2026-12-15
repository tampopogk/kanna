import AuthenticationServices
import XCTest
@testable import KannaSignIn

@MainActor
final class WebSignInTests: XCTestCase {
    private func ended(_ url: URL?, _ error: NSError?) async throws -> WebSignIn.Outcome {
        let arrived = expectation(description: "the outcome arrives")
        nonisolated(unsafe) var outcome: WebSignIn.Outcome?
        let signIn = WebSignIn(window: nil) { given in
            XCTAssertTrue(Thread.isMainThread)
            outcome = given
            arrived.fulfill()
        }
        nonisolated(unsafe) let session = signIn.open(page: URL(string: "https://cloud.invalid/link/app?ticket=1")!, callback: .https(host: "cloud.invalid", path: "/link/back"))
        let end = NSSelectorFromString("_endSessionWithCallbackURL:error:")
        guard session.responds(to: end) else {
            XCTFail("ASWebAuthenticationSession no longer ends through \(end): find how this macOS calls the completion handler, or the handler's isolation is untested")
            throw CancellationError()
        }
        DispatchQueue.global().async {
            XCTAssertFalse(Thread.isMainThread)
            _ = session.perform(end, with: url, with: error)
        }
        await fulfillment(of: [arrived], timeout: 5)
        return try XCTUnwrap(outcome)
    }

    func testTheSessionsHandlerRunsOffTheMainThreadAndComesBackOnIt() async throws {
        let outcome = try await ended(URL(string: "https://cloud.invalid/link/back?proof=abc&proof=second&empty"), nil)
        XCTAssertEqual(outcome, .back(["proof": "abc"]))
    }

    func testACanceledSessionOffTheMainThread() async throws {
        let canceled = NSError(domain: ASWebAuthenticationSessionErrorDomain, code: ASWebAuthenticationSessionError.canceledLogin.rawValue)
        let outcome = try await ended(nil, canceled)
        XCTAssertEqual(outcome, .canceled)
    }

    func testAFailedSessionOffTheMainThread() async throws {
        let failed = NSError(domain: NSURLErrorDomain, code: NSURLErrorNotConnectedToInternet, userInfo: [NSLocalizedDescriptionKey: "offline"])
        let outcome = try await ended(nil, failed)
        XCTAssertEqual(outcome, .failed("offline"))
    }
}
