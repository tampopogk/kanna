import AppKit
import AuthenticationServices

@MainActor
public final class WebSignIn: NSObject, ASWebAuthenticationPresentationContextProviding {
    public enum Outcome: Sendable, Equatable {
        case back([String: String])
        case canceled
        case failed(String)

        public static func from(_ url: URL?, _ error: (any Error)?) -> Outcome {
            if let error = error as? ASWebAuthenticationSessionError, error.code == .canceledLogin { return .canceled }
            if let error { return .failed(error.localizedDescription) }
            let items = url.flatMap { URLComponents(url: $0, resolvingAgainstBaseURL: false)?.queryItems } ?? []
            return .back(Dictionary(items.compactMap { item in item.value.map { (item.name, $0) } }, uniquingKeysWith: { first, _ in first }))
        }
    }

    private let window: NSWindow?
    private let done: (Outcome) -> Void
    public private(set) var session: ASWebAuthenticationSession?

    public init(window: NSWindow?, done: @escaping (Outcome) -> Void) {
        self.window = window
        self.done = done
    }

    public nonisolated func presentationAnchor(for session: ASWebAuthenticationSession) -> ASPresentationAnchor {
        MainActor.assumeIsolated { window ?? NSApp.keyWindow ?? ASPresentationAnchor() }
    }

    public func open(page: URL, callback: ASWebAuthenticationSession.Callback) -> ASWebAuthenticationSession {
        let session = ASWebAuthenticationSession(url: page, callback: callback) { @Sendable [weak self] url, error in
            let outcome = Outcome.from(url, error)
            Task { @MainActor in self?.back(outcome) }
        }
        session.presentationContextProvider = self
        session.prefersEphemeralWebBrowserSession = true
        self.session = session
        return session
    }

    public func start(page: URL, callback: ASWebAuthenticationSession.Callback) -> Bool {
        if open(page: page, callback: callback).start() { return true }
        session = nil
        return false
    }

    public func cancel() {
        session?.cancel()
        session = nil
    }

    private func back(_ outcome: Outcome) {
        guard session != nil else { return }
        session = nil
        done(outcome)
    }
}
