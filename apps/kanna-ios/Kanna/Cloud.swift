import AuthenticationServices
import CryptoKit
import SwiftUI
import UIKit

struct CloudDevice: Identifiable, Equatable {
    let key: String
    let name: String
    let kind: String
    var id: String { key }
}

enum CloudState: Equatable {
    case unknown
    case signedOut
    case signedIn(identities: [String], devices: [CloudDevice])
    case unreachable(String)
}

@MainActor
@Observable
final class Cloud {
    private(set) var state: CloudState = .unknown
    private(set) var working = false
    var problem: String?
    @ObservationIgnored let service: String
    @ObservationIgnored private let name: () -> String
    @ObservationIgnored private var session: ASWebAuthenticationSession?
    @ObservationIgnored private var appleRandom: String?
    @ObservationIgnored private var anchor: Anchor?

    static var configured: String? {
        (Bundle.main.object(forInfoDictionaryKey: "KannaCloud") as? String).flatMap { $0.hasPrefix("https://") ? $0 : nil }
    }

    init(service: String, name: @escaping () -> String) {
        self.service = service
        self.name = name
    }

    var key: String? { Keychain.read().flatMap(Rust.key) }

    private func call(_ method: String, _ path: String, _ body: [String: Any]? = nil) async throws -> [String: Any] {
        guard let secret = Keychain.read() else {
            throw Refused(code: "no_key", message: "Pair with one of your machines first: the phone signs in with the key it pairs with.")
        }
        var request: [String: Any] = ["secret": secret, "service": service, "method": method, "path": path]
        if let body { request["body"] = body }
        let text = Rust.text(request)
        return try await Task.detached { try Rust.cloud(text) }.value
    }

    private static func said(_ error: Error) -> String {
        (error as? Refused)?.message ?? error.localizedDescription
    }

    func refresh() async {
        do {
            let account = try await call("GET", "/v1/account")
            let identities = account["identities"] as? [String] ?? []
            let devices = (account["devices"] as? [[String: Any]] ?? []).compactMap { device -> CloudDevice? in
                guard let key = device["key"] as? String else { return nil }
                return CloudDevice(key: key, name: device["name"] as? String ?? "", kind: device["kind"] as? String ?? "")
            }
            state = .signedIn(identities: identities, devices: devices)
        } catch let refused as Refused where refused.code == "signed_out" {
            state = .signedOut
        } catch {
            state = .unreachable(Self.said(error))
        }
    }

    func prepareApple(_ request: ASAuthorizationAppleIDRequest) {
        problem = nil
        guard let key else { return }
        var bytes = [UInt8](repeating: 0, count: 16)
        guard SecRandomCopyBytes(kSecRandomDefault, bytes.count, &bytes) == errSecSuccess else { return }
        let random = bytes.map { String(format: "%02x", $0) }.joined()
        appleRandom = random
        request.requestedScopes = []
        request.nonce = SHA256.hash(data: Data("\(key).\(random)".utf8)).map { String(format: "%02x", $0) }.joined()
    }

    func finishApple(_ result: Result<ASAuthorization, Error>) async {
        switch result {
        case .failure(let error):
            if (error as? ASAuthorizationError)?.code != .canceled { problem = Self.said(error) }
        case .success(let authorization):
            guard let credential = authorization.credential as? ASAuthorizationAppleIDCredential,
                  let data = credential.identityToken, let token = String(data: data, encoding: .utf8),
                  let random = appleRandom, let key else {
                problem = "Apple didn't give Kanna a sign-in to check."
                return
            }
            working = true
            defer { working = false }
            do {
                _ = try await call("POST", "/v1/signin", ["provider": "apple", "token": token, "random": random, "key": key, "name": name(), "kind": "phone"])
                await refresh()
            } catch {
                problem = Self.said(error)
            }
        }
    }

    func signInOnTheWeb() async {
        problem = nil
        guard let key else {
            problem = "Pair with one of your machines first: the phone signs in with the key it pairs with."
            return
        }
        working = true
        defer { working = false }
        do {
            let link = try await call("POST", "/v1/link", ["key": key, "name": name(), "kind": "phone"])
            guard let code = link["code"] as? String, let page = link["url"] as? String, var parts = URLComponents(string: page) else {
                throw Refused(code: "failed", message: "Kanna Cloud didn't give the phone a code.")
            }
            parts.queryItems = [URLQueryItem(name: "code", value: code)]
            guard let url = parts.url else { throw Refused(code: "failed", message: "Kanna Cloud's page has no address.") }
            let windows = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.flatMap(\.windows)
            guard let window = windows.first(where: \.isKeyWindow) ?? windows.first else {
                throw Refused(code: "failed", message: "The phone has no window to show Kanna Cloud's page in.")
            }
            let anchor = Anchor(window: window)
            self.anchor = anchor
            let session = ASWebAuthenticationSession(url: url, callbackURLScheme: "kanna-cloud") { [weak self] _, _ in
                Task { @MainActor in self?.session = nil }
            }
            session.presentationContextProvider = anchor
            session.prefersEphemeralWebBrowserSession = true
            self.session = session
            guard session.start() else { throw Refused(code: "failed", message: "The phone couldn't open Kanna Cloud's page.") }
            while self.session === session {
                try await Task.sleep(for: .seconds(2))
                let polled = try await call("POST", "/v1/link/poll", [:])
                if polled["status"] as? String == "joined" {
                    session.cancel()
                    self.session = nil
                }
            }
        } catch let refused as Refused where refused.code == "expired" {
            problem = "The code expired before it was confirmed. Try again."
        } catch {
            problem = Self.said(error)
        }
        session?.cancel()
        session = nil
        anchor = nil
        await refresh()
    }

    func signOut() async {
        guard let key else { return }
        problem = nil
        working = true
        defer { working = false }
        do {
            _ = try await call("DELETE", "/v1/devices/\(key)")
            state = .signedOut
        } catch let refused as Refused where refused.code == "signed_out" {
            state = .signedOut
        } catch {
            problem = Self.said(error)
        }
    }
}

private final class Anchor: NSObject, ASWebAuthenticationPresentationContextProviding {
    private let window: UIWindow

    init(window: UIWindow) {
        self.window = window
    }

    func presentationAnchor(for session: ASWebAuthenticationSession) -> ASPresentationAnchor { window }
}

struct CloudCard: View {
    let cloud: Cloud
    @Environment(\.colorScheme) private var scheme

    private static func provider(_ identity: String) -> String {
        switch identity.split(separator: ":").first {
        case "apple": "Apple"
        case "github": "GitHub"
        default: identity
        }
    }

    private static func kind(_ kind: String) -> String {
        switch kind {
        case "mac": "desktopcomputer"
        case "linux": "server.rack"
        case "phone": "iphone"
        default: "questionmark.square"
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            GroupHead(title: "Kanna Cloud")
            switch cloud.state {
            case .unknown:
                Working(text: "Asking Kanna Cloud").padding(16)
            case .signedOut:
                signIn
            case let .signedIn(identities, devices):
                signedIn(identities, devices)
            case let .unreachable(why):
                VStack(alignment: .leading, spacing: 10) {
                    Text(why).foregroundStyle(K.muted)
                    PrimaryButton(title: "Try again") { Task { await cloud.refresh() } }
                }
                .padding(16)
            }
            if let problem = cloud.problem {
                Text(problem).foregroundStyle(K.bad).padding(.horizontal, 16).padding(.bottom, 12)
            }
        }
        .task { await cloud.refresh() }
    }

    private var signIn: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Sign in to put this phone on your Kanna Cloud account, beside your machines.").foregroundStyle(K.muted)
            SignInWithAppleButton(.signIn) { cloud.prepareApple($0) } onCompletion: { result in
                Task { await cloud.finishApple(result) }
            }
            .signInWithAppleButtonStyle(scheme == .dark ? .white : .black)
            .frame(height: 46)
            .disabled(cloud.working)
            .accessibilityIdentifier("cloud-apple")
            PrimaryButton(title: cloud.working ? "Signing in…" : "Sign in with GitHub", off: cloud.working) {
                Task { await cloud.signInOnTheWeb() }
            }
            .accessibilityIdentifier("cloud-github")
        }
        .padding(16)
    }

    private func signedIn(_ identities: [String], _ devices: [CloudDevice]) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            Text("Signed in with \(identities.map(Self.provider).joined(separator: " and "))")
                .foregroundStyle(K.muted)
                .padding(.horizontal, 16)
                .padding(.vertical, 10)
            ForEach(devices) { device in
                Row(title: device.name, sub: device.key == cloud.key ? "this phone" : nil) {
                    Image(systemName: Self.kind(device.kind)).foregroundStyle(K.muted).frame(width: 22)
                } trail: { EmptyView() }
            }
            PrimaryButton(title: cloud.working ? "Signing out…" : "Sign this phone out", off: cloud.working) {
                Task { await cloud.signOut() }
            }
            .padding(16)
            .accessibilityIdentifier("cloud-sign-out")
        }
    }
}
