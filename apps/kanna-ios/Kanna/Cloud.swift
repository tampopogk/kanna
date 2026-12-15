import AuthenticationServices
import CryptoKit
import SwiftUI

struct CloudDevice: Identifiable, Equatable {
    let key: String
    let name: String
    let kind: String
    var id: String { key }
}

struct CloudPasskey: Identifiable, Equatable {
    let credential: String
    let name: String
    let removed: Bool
    var id: String { credential }
}

enum CloudState: Equatable {
    case unknown
    case signedOut
    case signedIn(account: String, identities: [String], passkeys: [CloudPasskey], devices: [CloudDevice])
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
    @ObservationIgnored private let sheet = PasskeySheet()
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

    private func call(_ method: String, _ path: String, _ body: [String: Any]? = nil, sign: [String: Any]? = nil) async throws -> [String: Any] {
        guard let secret = Keychain.read() ?? Keychain.make() else {
            throw Refused(code: "no_key", message: "This phone can't keep a key: set a passcode.")
        }
        var request: [String: Any] = ["secret": secret, "service": service, "method": method, "path": path]
        if let body { request["body"] = body }
        if let sign { request["sign"] = sign }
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
            let passkeys = (account["passkeys"] as? [[String: Any]] ?? []).compactMap { passkey -> CloudPasskey? in
                guard let credential = passkey["credential"] as? String else { return nil }
                return CloudPasskey(credential: credential, name: passkey["name"] as? String ?? "Passkey", removed: !(passkey["removed"] is NSNull || passkey["removed"] == nil))
            }
            state = .signedIn(account: account["account"] as? String ?? "", identities: identities, passkeys: passkeys, devices: devices)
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

    private func passkeyFailed(_ error: Error) {
        if let auth = error as? ASAuthorizationError, auth.code == .canceled { return }
        problem = Self.said(error)
    }

    private static func challenge(key: String, r: String, at: Int) -> Data? {
        func bytes(_ hex: String) -> [UInt8]? {
            var out: [UInt8] = []
            var index = hex.startIndex
            while index < hex.endIndex {
                let next = hex.index(index, offsetBy: 2, limitedBy: hex.endIndex) ?? hex.endIndex
                guard let byte = UInt8(hex[index..<next], radix: 16) else { return nil }
                out.append(byte)
                index = next
            }
            return out
        }
        guard let k = bytes(key), k.count == 32, let random = bytes(r), random.count == 32, at >= 0 else { return nil }
        let time = withUnsafeBytes(of: UInt64(at).bigEndian, Array.init)
        return Data(SHA256.hash(data: Data(Array("kanna/cloud/passkey/1".utf8) + k + random + [1] + time)))
    }

    private func signWithPasskey(_ key: String, allow: Data? = nil) async throws -> [String: Any] {
        let begun = try await call("POST", "/v1/passkey/begin", ["key": key, "name": name(), "kind": "phone"])
        guard let rpId = begun["rpId"] as? String, let r = begun["r"] as? String, let at = begun["at"] as? Int,
              let challenge = Self.challenge(key: key, r: r, at: at) else {
            throw Refused(code: "bad_reply", message: "Kanna Cloud didn't give a passkey challenge.")
        }
        let authorization = try await sheet.perform(PasskeySheet.assertion(rpId: rpId, challenge: challenge, allow: allow))
        guard let assertion = authorization.credential as? ASAuthorizationPublicKeyCredentialAssertion else {
            throw Refused(code: "bad_passkey", message: "The passkey didn't sign.")
        }
        return [
            "r": r,
            "credential": Base64URL.encode(assertion.credentialID),
            "clientDataJSON": Base64URL.encode(assertion.rawClientDataJSON),
            "authenticatorData": Base64URL.encode(assertion.rawAuthenticatorData),
            "signature": Base64URL.encode(assertion.signature),
            "userHandle": Base64URL.encode(assertion.userID),
        ]
    }

    private func signInWithPasskey(_ key: String) async throws {
        let signed = try await signWithPasskey(key)
        _ = try await call("POST", "/v1/passkey/finish", signed.merging(["key": key, "name": name(), "kind": "phone"]) { _, given in given })
    }

    private func makePasskey(_ key: String) async throws -> Bool {
        let begun = try await call("POST", "/v1/passkey/new", ["key": key, "kind": "phone"])
        guard let rpId = begun["rpId"] as? String, let r = begun["r"] as? String, let at = begun["at"] as? Int,
              let challenge = Self.challenge(key: key, r: r, at: at),
              let handle = (begun["handle"] as? String).flatMap(Base64URL.decode) else {
            throw Refused(code: "bad_reply", message: "Kanna Cloud didn't give a passkey challenge.")
        }
        let exclude = (begun["exclude"] as? [String] ?? []).compactMap(Base64URL.decode)
        let made = begun["made"] as? Bool ?? false
        let authorization = try await sheet.perform(PasskeySheet.registration(rpId: rpId, challenge: challenge, handle: handle, exclude: exclude))
        guard let registration = authorization.credential as? ASAuthorizationPlatformPublicKeyCredentialRegistration,
              let attestation = registration.rawAttestationObject else {
            throw Refused(code: "bad_passkey", message: "The passkey wasn't made.")
        }
        var body: [String: Any] = [
            "r": r, "name": "\(name()), \(Date.now.formatted(.dateTime.day().month()))",
            "clientDataJSON": Base64URL.encode(registration.rawClientDataJSON),
            "attestationObject": Base64URL.encode(attestation),
        ]
        if !made {
            body["link"] = try await signWithPasskey(key, allow: registration.credentialID)
        }
        _ = try await call("POST", "/v1/passkey/add", body, sign: made ? nil : ["at": at])
        return made
    }

    func passkeySignIn() async {
        guard let key else { return }
        problem = nil
        working = true
        defer { working = false }
        do {
            try await signInWithPasskey(key)
            await refresh()
        } catch {
            passkeyFailed(error)
        }
    }

    func passkeyNewAccount() async {
        guard let key else { return }
        problem = nil
        working = true
        defer { working = false }
        do {
            _ = try await makePasskey(key)
            try await signInWithPasskey(key)
            await refresh()
        } catch {
            passkeyFailed(error)
        }
    }

    func addPasskey() async {
        guard let key else { return }
        problem = nil
        working = true
        defer { working = false }
        do {
            _ = try await makePasskey(key)
            await refresh()
        } catch {
            passkeyFailed(error)
        }
    }

    func removePasskey(_ passkey: CloudPasskey) async {
        guard case let .signedIn(account, _, _, _) = state else { return }
        problem = nil
        working = true
        defer { working = false }
        do {
            _ = try await call("POST", "/v1/passkey/remove", ["credential": passkey.credential], sign: ["account": account, "removed": passkey.credential])
            await refresh()
        } catch {
            problem = Self.said(error)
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
            case let .signedIn(_, identities, passkeys, devices):
                signedIn(identities, passkeys, devices)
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
            PrimaryButton(title: "Sign in with a passkey", off: cloud.working) {
                Task { await cloud.passkeySignIn() }
            }
            .accessibilityIdentifier("cloud-passkey")
            Button("No Kanna passkey yet? Make one for a new account") {
                Task { await cloud.passkeyNewAccount() }
            }
            .font(.footnote)
            .disabled(cloud.working)
            .accessibilityIdentifier("cloud-passkey-new")
        }
        .padding(16)
    }

    private func signedIn(_ identities: [String], _ passkeys: [CloudPasskey], _ devices: [CloudDevice]) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            Text("Signed in to Kanna Cloud")
                .foregroundStyle(K.muted)
                .padding(.horizontal, 16)
                .padding(.vertical, 10)
            ForEach(devices) { device in
                Row(title: device.name, sub: device.key == cloud.key ? "this phone" : nil) {
                    Image(systemName: Self.kind(device.kind)).foregroundStyle(K.muted).frame(width: 22)
                } trail: { EmptyView() }
            }
            GroupHead(title: "Ways in")
            ForEach(identities, id: \.self) { identity in
                Row(title: Self.provider(identity), sub: nil) {
                    Image(systemName: "apple.logo").foregroundStyle(K.muted).frame(width: 22)
                } trail: { EmptyView() }
            }
            ForEach(passkeys.filter { !$0.removed }) { passkey in
                Row(title: passkey.name, sub: "passkey") {
                    Image(systemName: "person.badge.key").foregroundStyle(K.muted).frame(width: 22)
                } trail: {
                    Button("Remove", role: .destructive) { Task { await cloud.removePasskey(passkey) } }
                        .disabled(cloud.working)
                }
            }
            Button("Add a passkey") { Task { await cloud.addPasskey() } }
                .disabled(cloud.working)
                .padding(.horizontal, 16)
                .padding(.vertical, 10)
                .accessibilityIdentifier("cloud-passkey-add")
            PrimaryButton(title: cloud.working ? "Signing out…" : "Sign this phone out", off: cloud.working) {
                Task { await cloud.signOut() }
            }
            .padding(16)
            .accessibilityIdentifier("cloud-sign-out")
        }
    }
}
