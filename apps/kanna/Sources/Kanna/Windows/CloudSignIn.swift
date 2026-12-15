import AppKit
import AuthenticationServices
import Security

struct CloudDevice: Equatable {
    let key: String
    let name: String
    let kind: String
    let me: Bool
    let checked: Bool
    let why: String?
    let place: String?
    let since: Double?

    var label: String { me ? "\(name) (this Mac)" : name }
}

enum CloudSummary: Equatable {
    case none
    case unknown
    case signedOut
    case signedIn(providers: String, devices: [CloudDevice], joined: String?)
    case unreachable(String)
    case working(String)
    case linking(code: String, page: String)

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
        let devices = (reply["devices"]?.array ?? []).compactMap { device -> CloudDevice? in
            guard let name = device["name"]?.string, let key = device["key"]?.string else { return nil }
            return CloudDevice(key: key, name: name, kind: device["kind"]?.string ?? "", me: key == me, checked: device["checked"]?.bool ?? true, why: device["why"]?.string, place: device["place"]?.string, since: device["since"]?.number)
        }
        return .signedIn(providers: ways.joined(separator: " and "), devices: devices, joined: nil)
    }

    var keys: Set<String> {
        guard case let .signedIn(_, devices, _) = self else { return [] }
        return Set(devices.filter { !$0.me }.map(\.key))
    }

    func noticing(_ joined: String?) -> CloudSummary {
        guard case let .signedIn(providers, devices, _) = self else { return self }
        return .signedIn(providers: providers, devices: devices, joined: joined.flatMap { key in devices.contains { $0.key == key } ? key : nil })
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

    static let webCredentials: Set<String> = {
        guard let task = SecTaskCreateFromSelf(nil),
              let domains = SecTaskCopyValueForEntitlement(task, "com.apple.developer.associated-domains" as CFString, nil) as? [String] else { return [] }
        return Set(domains.compactMap { $0.hasPrefix("webcredentials:") ? String($0.dropFirst("webcredentials:".count)) : nil })
    }()

    static func linkPage(of service: String?) -> URLComponents? {
        guard let service, var page = URLComponents(string: service), let host = page.host, page.user == nil,
              page.scheme == "https" || (page.scheme == "http" && ["127.0.0.1", "localhost"].contains(host)) else { return nil }
        page.path = "/link"
        page.query = nil
        page.fragment = nil
        return page
    }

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
            guard let self else { return }
            let summary = CloudSummary.from(reply)
            cloudService = reply["service"]?.string
            let before = cloudKnown
            cloudKnown = summary.keys
            if let before, case .signedIn = summary, let fresh = summary.keys.subtracting(before).first {
                cloudJoined = fresh
            }
            if let linking = cloudLinking, summary == .signedOut {
                cloudSummary = .linking(code: linking.code, page: linking.page.absoluteString)
            } else {
                cloudSummary = summary.noticing(cloudJoined)
            }
            refresh()
            scheduleCloud()
        }
    }

    private func scheduleCloud() {
        cloudTimer?.invalidate()
        guard case .signedIn = cloudSummary, controllers.values.contains(where: { $0.page == WindowController.pages[1] }) else { return }
        cloudTimer = Timer.scheduledTimer(withTimeInterval: 30, repeats: false) { [weak self] _ in
            MainActor.assumeIsolated { self?.loadCloud() }
        }
    }

    func dismissCloudNotice() {
        cloudJoined = nil
        cloudSummary = cloudSummary.noticing(nil)
        refresh()
    }

    func removeFromCloud(_ device: CloudDevice, over window: NSWindow?) {
        let alert = NSAlert()
        alert.messageText = "Remove \(device.name) from your account?"
        alert.informativeText = "Your machines drop it now, and Kanna's relay refuses it. If it signs in again, your devices show it joining, with Remove."
        alert.addButton(withTitle: "Remove")
        alert.addButton(withTitle: "Cancel")
        alert.buttons.first?.hasDestructiveAction = true
        guard alert.runModal() == .alertFirstButtonReturn else { return }
        if cloudJoined == device.key { cloudJoined = nil }
        request("cloud", ["action": "remove", "host": .string(device.key)]) { [weak self] reply in
            if reply["ok"]?.bool != true {
                self?.cloudProblem(reply["error"]?["message"]?.string ?? "\(device.name) couldn't be removed.", over: window)
            }
            self?.loadCloud()
        }
    }

    func signInToCloud(over window: NSWindow?) {
        guard cloudSignIn == nil, cloudPasskeys == nil, cloudLinking == nil else { return }
        cloudSummary = .working("Asking Kanna Cloud for a code…")
        refresh()
        request("cloud", ["action": "join"]) { [weak self] reply in
            guard let self else { return }
            guard reply["ok"]?.bool == true, let code = reply["code"]?.string, var page = CloudSignIn.linkPage(of: cloudService) else {
                if reply["error"]?["code"]?.string != "joined" {
                    cloudProblem(reply["error"]?["message"]?.string ?? "Kanna Cloud didn't give this Mac a code to sign in with.", over: window)
                }
                return loadCloud()
            }
            page.queryItems = [URLQueryItem(name: "code", value: code)]
            guard let page = page.url else { return loadCloud() }
            cloudLinking = (code, page)
            cloudSummary = .linking(code: code, page: page.absoluteString)
            refresh()
            openCloudPage()
            pollCloudLink()
        }
    }

    func openCloudPage() {
        guard let page = cloudLinking?.page, !background else { return }
        NSWorkspace.shared.open(page)
    }

    func cancelCloudLink(tell: Bool = true) {
        cloudLinkTimer?.invalidate()
        cloudLinkTimer = nil
        cloudLinking = nil
        cloudSummary = .unknown
        refresh()
        guard tell else { return loadCloud() }
        request("cloud", ["action": "cancel"]) { [weak self] _ in self?.loadCloud() }
    }

    private func pollCloudLink() {
        cloudLinkTimer?.invalidate()
        cloudLinkTimer = Timer.scheduledTimer(withTimeInterval: 2, repeats: false) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self, self.cloudLinking != nil else { return }
                self.request("cloud", ["action": "poll"]) { [weak self] reply in
                    guard let self, self.cloudLinking != nil else { return }
                    if reply["ok"]?.bool == true, reply["status"]?.string != "joined" { return self.pollCloudLink() }
                    if reply["ok"]?.bool != true {
                        self.cloudProblem(reply["error"]?["code"]?.string == "expired" ? "That took too long. Try again." : reply["error"]?["message"]?.string ?? "Kanna Cloud didn't answer.", over: NSApp.keyWindow)
                    }
                    self.cancelCloudLink(tell: false)
                }
            }
        }
    }

    func addCloudPasskey(over window: NSWindow?) {
        if nativePasskeys { return addNativePasskey(over: window) }
        guard cloudSignIn == nil else { return }
        request("cloud", ["action": "status"]) { [weak self] status in
            guard let account = status["account"]?.string else {
                self?.cloudProblem(status["error"]?["message"]?.string ?? "This Mac isn't on a Kanna Cloud account.", over: window)
                return
            }
            self?.addCloudPasskey(to: account, over: window)
        }
    }

    private func addCloudPasskey(to account: String, over window: NSWindow?) {
        var asked: [String: JSON] = ["action": "passkey_new"]
        if !CloudSignIn.webCredentials.isEmpty { asked["callback"] = "https" }
        request("cloud", asked) { [weak self] reply in
            guard let self else { return }
            guard reply["ok"]?.bool == true, let start = reply["start"]?.string, let url = URL(string: start) else {
                cloudProblem(reply["error"]?["message"]?.string ?? "Kanna Cloud didn't give this Mac a page to add a passkey on.", over: window)
                return loadCloud()
            }
            let callback: ASWebAuthenticationSession.Callback
            do throws(CloudSignIn.Refused) {
                callback = try CloudSignIn.callback(reply["callback"]?.string)
            } catch {
                cloudProblem(error.message, over: window)
                return loadCloud()
            }
            let name = "\(Host.current().localizedName ?? "Mac"), \(Date.now.formatted(.dateTime.day().month()))"
            let adding = CloudSignIn(window: window, needs: "link_signature", finishWith: { [weak self] given, answer in
                self?.request("cloud", [
                    "action": "passkey_add", "account": .string(account), "name": .string(name),
                    "r": .string(given["r"] ?? ""), "clientDataJSON": .string(given["clientDataJSON"] ?? ""),
                    "attestationObject": .string(given["attestationObject"] ?? ""),
                    "at": .string(given["at"] ?? ""),
                    "link": [
                        "r": .string(given["link_r"] ?? ""), "credential": .string(given["link_credential"] ?? ""),
                        "clientDataJSON": .string(given["link_clientDataJSON"] ?? ""),
                        "authenticatorData": .string(given["link_authenticatorData"] ?? ""),
                        "signature": .string(given["link_signature"] ?? ""),
                    ],
                ]) { answer($0) }
            }, done: { [weak self] problem in
                guard let self else { return }
                cloudSignIn = nil
                if let problem { cloudProblem(problem, over: window) }
                loadCloud()
            })
            cloudSignIn = adding
            adding.start(page: url, callback: callback)
        }
    }

    func signOutOfCloud(over window: NSWindow?) {
        let alert = NSAlert()
        alert.messageText = "Sign this Mac out of Kanna Cloud?"
        alert.informativeText = "It leaves your account and Kanna's relay, and your other devices drop it. Machines you paired yourself stay paired."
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

    func cloudProblem(_ message: String, over window: NSWindow?) {
        let alert = NSAlert()
        alert.messageText = "Kanna Cloud"
        alert.informativeText = message
        if let window { alert.beginSheetModal(for: window) } else { alert.runModal() }
    }
}
