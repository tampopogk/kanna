import AppKit
import AuthenticationServices

enum CloudSummary: Equatable {
    case none
    case unknown
    case signedOut
    case signedIn(providers: String, devices: [String])
    case unreachable(String)
    case working(String)

    static func from(_ reply: JSON) -> CloudSummary {
        if reply["ok"]?.bool != true {
            if reply["error"]?["code"]?.string == "no_cloud" { return .none }
            return .unreachable(reply["error"]?["message"]?.string ?? "Kanna Cloud didn't answer.")
        }
        if let why = reply["unreachable"]?.string { return .unreachable(why) }
        guard reply["joined"]?.bool == true else { return .signedOut }
        let me = reply["me"]?.string
        let providers = (reply["identities"]?.array ?? []).compactMap(\.string).map { identity -> String in
            switch identity.split(separator: ":").first {
            case "apple": return "Apple"
            case "github": return "GitHub"
            default: return identity
            }
        }
        let devices = (reply["devices"]?.array ?? []).compactMap { device -> String? in
            guard let name = device["name"]?.string else { return nil }
            return device["key"]?.string == me ? "\(name) (this Mac)" : name
        }
        return .signedIn(providers: providers.joined(separator: " and "), devices: devices)
    }
}

@MainActor
final class CloudSignIn: NSObject, ASWebAuthenticationPresentationContextProviding {
    private let window: NSWindow?
    private let poll: (@escaping (JSON) -> Void) -> Void
    private let done: (String?) -> Void
    private var session: ASWebAuthenticationSession?
    private var timer: Timer?
    private var finished = false

    init(window: NSWindow?, poll: @escaping (@escaping (JSON) -> Void) -> Void, done: @escaping (String?) -> Void) {
        self.window = window
        self.poll = poll
        self.done = done
    }

    nonisolated func presentationAnchor(for session: ASWebAuthenticationSession) -> ASPresentationAnchor {
        MainActor.assumeIsolated { window ?? NSApp.keyWindow ?? ASPresentationAnchor() }
    }

    func start(page: URL) {
        let session = ASWebAuthenticationSession(url: page, callbackURLScheme: "kanna-cloud") { [weak self] _, _ in
            Task { @MainActor in self?.finish(nil) }
        }
        session.presentationContextProvider = self
        session.prefersEphemeralWebBrowserSession = true
        self.session = session
        guard session.start() else { return finish("Kanna couldn't open Kanna Cloud's page.") }
        timer = Timer.scheduledTimer(withTimeInterval: 2, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated { self?.check() }
        }
    }

    private func check() {
        poll { [weak self] reply in
            guard let self, !finished else { return }
            if reply["ok"]?.bool == true {
                if reply["status"]?.string == "joined" { finish(nil) }
            } else if reply["error"]?["code"]?.string == "expired" {
                finish("The code expired before it was confirmed. Try again.")
            } else {
                finish(reply["error"]?["message"]?.string ?? "Kanna Cloud didn't answer.")
            }
        }
    }

    func finish(_ problem: String?) {
        guard !finished else { return }
        finished = true
        timer?.invalidate()
        timer = nil
        session?.cancel()
        session = nil
        done(problem)
    }
}

extension AppController {
    func loadCloud() {
        request("cloud", ["action": "status"]) { [weak self] reply in
            self?.cloudSummary = CloudSummary.from(reply)
            self?.refresh()
        }
    }

    func signInToCloud(over window: NSWindow?) {
        guard cloudSignIn == nil else { return }
        cloudSummary = .working("Asking Kanna Cloud for a code…")
        refresh()
        request("cloud", ["action": "join"]) { [weak self] reply in
            guard let self else { return }
            guard reply["ok"]?.bool == true, let code = reply["code"]?.string, let page = reply["url"]?.string,
                  var parts = URLComponents(string: page) else {
                if reply["error"]?["code"]?.string != "joined" {
                    cloudProblem(reply["error"]?["message"]?.string ?? "Kanna Cloud didn't give this Mac a code.", over: window)
                }
                return loadCloud()
            }
            parts.queryItems = [URLQueryItem(name: "code", value: code)]
            guard let url = parts.url else { return loadCloud() }
            cloudSummary = .working("Sign in on Kanna Cloud's page, then add this Mac. Its code is \(code).")
            refresh()
            let signIn = CloudSignIn(window: window, poll: { [weak self] answer in
                self?.request("cloud", ["action": "poll"]) { answer($0) }
            }, done: { [weak self] problem in
                guard let self else { return }
                cloudSignIn = nil
                if let problem { cloudProblem(problem, over: window) }
                loadCloud()
            })
            cloudSignIn = signIn
            signIn.start(page: url)
        }
    }

    func signOutOfCloud(over window: NSWindow?) {
        let alert = NSAlert()
        alert.messageText = "Sign this Mac out of Kanna Cloud?"
        alert.informativeText = "It leaves your account and Kanna's relay. Machines you paired yourself stay paired."
        alert.addButton(withTitle: "Sign Out")
        alert.addButton(withTitle: "Cancel")
        guard alert.runModal() == .alertFirstButtonReturn else { return }
        request("cloud", ["action": "leave"]) { [weak self] reply in
            if reply["ok"]?.bool != true {
                self?.cloudProblem(reply["error"]?["message"]?.string ?? "This Mac couldn't leave.", over: window)
            }
            self?.loadCloud()
        }
    }

    private func cloudProblem(_ message: String, over window: NSWindow?) {
        let alert = NSAlert()
        alert.messageText = "Kanna Cloud"
        alert.informativeText = message
        if let window { alert.beginSheetModal(for: window) } else { alert.runModal() }
    }
}
