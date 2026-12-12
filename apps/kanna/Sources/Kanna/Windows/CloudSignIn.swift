import AppKit
import AuthenticationServices
import Security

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
    private let finishWith: (String, @escaping (JSON) -> Void) -> Void
    private let done: (String?) -> Void
    private var session: ASWebAuthenticationSession?
    private var finished = false

    init(window: NSWindow?, finishWith: @escaping (String, @escaping (JSON) -> Void) -> Void, done: @escaping (String?) -> Void) {
        self.window = window
        self.finishWith = finishWith
        self.done = done
    }

    nonisolated func presentationAnchor(for session: ASWebAuthenticationSession) -> ASPresentationAnchor {
        MainActor.assumeIsolated { window ?? NSApp.keyWindow ?? ASPresentationAnchor() }
    }

    static let webCredentials: Set<String> = {
        guard let task = SecTaskCreateFromSelf(nil),
              let domains = SecTaskCopyValueForEntitlement(task, "com.apple.developer.associated-domains" as CFString, nil) as? [String] else { return [] }
        return Set(domains.compactMap { $0.hasPrefix("webcredentials:") ? String($0.dropFirst("webcredentials:".count)) : nil })
    }()

    struct Refused: Error {
        let message: String
    }

    static func callback(_ given: String?) throws(Refused) -> ASWebAuthenticationSession.Callback {
        guard let given else { throw Refused(message: "Kanna Cloud didn't say where its page comes back to.") }
        if webCredentials.isEmpty { return .customScheme(given) }
        guard let back = URL(string: given), back.scheme == "https", let host = back.host() else {
            throw Refused(message: "Kanna Cloud's page would come back on \(given), which other apps could catch.")
        }
        guard webCredentials.contains(host) else {
            throw Refused(message: "This Kanna signs in only to \(webCredentials.sorted().joined(separator: " or ")), not \(host).")
        }
        return .https(host: host, path: back.path())
    }

    func start(page: URL, callback: ASWebAuthenticationSession.Callback) {
        let session = ASWebAuthenticationSession(url: page, callback: callback) { [weak self] url, error in
            Task { @MainActor in self?.back(url, error) }
        }
        session.presentationContextProvider = self
        session.prefersEphemeralWebBrowserSession = true
        self.session = session
        guard session.start() else { return finish("Kanna couldn't open Kanna Cloud's page.") }
    }

    private func back(_ url: URL?, _ error: Error?) {
        session = nil
        if let error = error as? ASWebAuthenticationSessionError, error.code == .canceledLogin { return finish(nil) }
        if let error { return finish(error.localizedDescription) }
        guard let url, let proof = URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems?.first(where: { $0.name == "proof" })?.value else {
            return finish("Kanna Cloud's page didn't say the sign-in finished.")
        }
        finishWith(proof) { [weak self] reply in
            if reply["ok"]?.bool == true {
                self?.finish(nil)
            } else if reply["error"]?["code"]?.string == "expired" {
                self?.finish("The sign-in took too long. Try again.")
            } else {
                self?.finish(reply["error"]?["message"]?.string ?? "Kanna Cloud didn't answer.")
            }
        }
    }

    func finish(_ problem: String?) {
        guard !finished else { return }
        finished = true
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
        cloudSummary = .working("Opening Kanna Cloud's sign-in…")
        refresh()
        var join: [String: JSON] = ["action": "join", "app": true]
        if !CloudSignIn.webCredentials.isEmpty { join["callback"] = "https" }
        request("cloud", join) { [weak self] reply in
            guard let self else { return }
            guard reply["ok"]?.bool == true, let start = reply["start"]?.string, let url = URL(string: start) else {
                if reply["error"]?["code"]?.string != "joined" {
                    cloudProblem(reply["error"]?["message"]?.string ?? "Kanna Cloud didn't give this Mac a page to sign in on.", over: window)
                }
                return loadCloud()
            }
            let callback: ASWebAuthenticationSession.Callback
            do throws(CloudSignIn.Refused) {
                callback = try CloudSignIn.callback(reply["callback"]?.string)
            } catch {
                cloudProblem(error.message, over: window)
                return loadCloud()
            }
            cloudSummary = .working("Sign in on Kanna Cloud's page.")
            refresh()
            let signIn = CloudSignIn(window: window, finishWith: { [weak self] proof, answer in
                self?.request("cloud", ["action": "finish", "proof": .string(proof)]) { answer($0) }
            }, done: { [weak self] problem in
                guard let self else { return }
                cloudSignIn = nil
                if let problem { cloudProblem(problem, over: window) }
                loadCloud()
            })
            cloudSignIn = signIn
            signIn.start(page: url, callback: callback)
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
