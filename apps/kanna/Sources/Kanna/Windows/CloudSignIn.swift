import AppKit
import AuthenticationServices

enum CloudSummary: Equatable {
    case none
    case unknown
    case signedOut
    case signedIn(account: String, providers: String, devices: [String])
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
            default: return identity
            }
        }
        let passkeys = (reply["passkeys"]?.array ?? []).filter { $0["removed"]?.number == nil }.count
        let ways = providers + (passkeys == 0 ? [] : [passkeys == 1 ? "a passkey" : "\(passkeys) passkeys"])
        let devices = (reply["devices"]?.array ?? []).compactMap { device -> String? in
            guard let name = device["name"]?.string else { return nil }
            return device["key"]?.string == me ? "\(name) (this Mac)" : name
        }
        return .signedIn(account: reply["account"]?.string ?? "", providers: ways.joined(separator: " and "), devices: devices)
    }
}

@MainActor
final class CloudSignIn: NSObject, ASWebAuthenticationPresentationContextProviding {
    private let window: NSWindow?
    private let finishWith: ([String: String], @escaping (JSON) -> Void) -> Void
    private let needs: String
    private let done: (String?) -> Void
    private var session: ASWebAuthenticationSession?
    private var finished = false

    init(window: NSWindow?, needs: String = "proof", finishWith: @escaping ([String: String], @escaping (JSON) -> Void) -> Void, done: @escaping (String?) -> Void) {
        self.window = window
        self.needs = needs
        self.finishWith = finishWith
        self.done = done
    }

    nonisolated func presentationAnchor(for session: ASWebAuthenticationSession) -> ASPresentationAnchor {
        MainActor.assumeIsolated { window ?? NSApp.keyWindow ?? ASPresentationAnchor() }
    }

    func start(page: URL, scheme: String) {
        let session = ASWebAuthenticationSession(url: page, callbackURLScheme: scheme) { [weak self] url, error in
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
        let items = url.flatMap { URLComponents(url: $0, resolvingAgainstBaseURL: false)?.queryItems } ?? []
        let given = Dictionary(items.compactMap { item in item.value.map { (item.name, $0) } }, uniquingKeysWith: { first, _ in first })
        guard given[needs] != nil else {
            return finish("Kanna Cloud's page didn't say it finished.")
        }
        finishWith(given) { [weak self] reply in
            if reply["ok"]?.bool == true {
                self?.finish(nil)
            } else if reply["error"]?["code"]?.string == "expired" {
                self?.finish("That took too long. Try again.")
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
        request("cloud", ["action": "join", "app": true]) { [weak self] reply in
            guard let self else { return }
            guard reply["ok"]?.bool == true, let start = reply["start"]?.string, let scheme = reply["callback"]?.string,
                  let url = URL(string: start) else {
                if reply["error"]?["code"]?.string != "joined" {
                    cloudProblem(reply["error"]?["message"]?.string ?? "Kanna Cloud didn't give this Mac a page to sign in on.", over: window)
                }
                return loadCloud()
            }
            cloudSummary = .working("Sign in on Kanna Cloud's page.")
            refresh()
            let signIn = CloudSignIn(window: window, finishWith: { [weak self] given, answer in
                self?.request("cloud", ["action": "finish", "proof": .string(given["proof"] ?? "")]) { answer($0) }
            }, done: { [weak self] problem in
                guard let self else { return }
                cloudSignIn = nil
                if let problem { cloudProblem(problem, over: window) }
                loadCloud()
            })
            cloudSignIn = signIn
            signIn.start(page: url, scheme: scheme)
        }
    }

    func addCloudPasskey(over window: NSWindow?) {
        guard cloudSignIn == nil, case let .signedIn(account, _, _) = cloudSummary else { return }
        request("cloud", ["action": "passkey_new"]) { [weak self] reply in
            guard let self else { return }
            guard reply["ok"]?.bool == true, let start = reply["start"]?.string, let scheme = reply["callback"]?.string,
                  let url = URL(string: start) else {
                cloudProblem(reply["error"]?["message"]?.string ?? "Kanna Cloud didn't give this Mac a page to add a passkey on.", over: window)
                return loadCloud()
            }
            let name = "\(Host.current().localizedName ?? "Mac"), \(Date.now.formatted(.dateTime.day().month()))"
            let adding = CloudSignIn(window: window, needs: "attestationObject", finishWith: { [weak self] given, answer in
                self?.request("cloud", [
                    "action": "passkey_add", "account": .string(account), "name": .string(name),
                    "r": .string(given["r"] ?? ""), "clientDataJSON": .string(given["clientDataJSON"] ?? ""),
                    "attestationObject": .string(given["attestationObject"] ?? ""),
                ]) { answer($0) }
            }, done: { [weak self] problem in
                guard let self else { return }
                cloudSignIn = nil
                if let problem { cloudProblem(problem, over: window) }
                loadCloud()
            })
            cloudSignIn = adding
            adding.start(page: url, scheme: scheme)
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
