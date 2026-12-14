import AuthenticationServices
import CryptoKit
import SwiftUI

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
    @ObservationIgnored private var appleRandom: String?
    @ObservationIgnored var onSignedIn: (() async -> Void)?
    @ObservationIgnored var onSignedOut: (() -> Void)?

    static var configured: String? {
        (Bundle.main.object(forInfoDictionaryKey: "KannaCloud") as? String).flatMap { $0.hasPrefix("https://") ? $0 : nil }
    }

    init(service: String, name: @escaping () -> String) {
        self.service = service
        self.name = name
    }

    var key: String? { Keychain.read().flatMap(Rust.key) }

    private func call(_ method: String, _ path: String, _ body: [String: Any]? = nil) async throws -> [String: Any] {
        guard let secret = Keychain.read() ?? Keychain.make() else {
            throw Refused(code: "no_key", message: "This phone can't keep a key: set a passcode.")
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

    func machines() async throws -> [String: Any] {
        guard let secret = Keychain.read() else { throw Refused(code: "signed_out", message: "This phone isn't signed in.") }
        let text = Rust.text(["secret": secret, "service": service])
        return try await Task.detached { try Rust.cloudMachines(text) }.value
    }

    func prepareApple(_ request: ASAuthorizationAppleIDRequest) {
        problem = nil
        if Keychain.read() == nil { _ = Keychain.make() }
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
                await onSignedIn?()
            } catch {
                problem = Self.said(error)
            }
        }
    }

    func signOut() async {
        guard let key else { return }
        problem = nil
        working = true
        defer { working = false }
        do {
            _ = try await call("DELETE", "/v1/devices/\(key)")
            state = .signedOut
            onSignedOut?()
        } catch let refused as Refused where refused.code == "signed_out" {
            state = .signedOut
            onSignedOut?()
        } catch {
            problem = Self.said(error)
        }
    }
}

struct CloudCard: View {
    let cloud: Cloud
    @Environment(\.colorScheme) private var scheme

    private static func provider(_ identity: String) -> String {
        switch identity.split(separator: ":").first {
        case "apple": "Apple"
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
            .clipShape(RoundedRectangle(cornerRadius: 12))
            .disabled(cloud.working)
            .accessibilityIdentifier("cloud-apple")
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
