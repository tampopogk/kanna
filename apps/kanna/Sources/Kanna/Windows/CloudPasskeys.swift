import AppKit
import AuthenticationServices

enum Base64URL {
    static func encode(_ data: Data) -> String {
        data.base64EncodedString().replacingOccurrences(of: "+", with: "-").replacingOccurrences(of: "/", with: "_").replacingOccurrences(of: "=", with: "")
    }

    static func decode(_ text: String) -> Data? {
        var plain = text.replacingOccurrences(of: "-", with: "+").replacingOccurrences(of: "_", with: "/")
        plain += String(repeating: "=", count: (4 - plain.count % 4) % 4)
        return Data(base64Encoded: plain)
    }
}

struct PasskeyProblem: Error, Equatable {
    let message: String?

    static let cancelled = PasskeyProblem(message: nil)
}

enum PasskeyAsk: Sendable, Equatable {
    case sign(rpId: String, challenge: Data, allow: Data?)
    case make(rpId: String, challenge: Data, handle: Data, exclude: [Data])

    var json: [String: Any] {
        switch self {
        case let .sign(rpId, challenge, allow):
            var asked: [String: Any] = ["rpId": rpId, "challenge": Base64URL.encode(challenge)]
            if let allow { asked["allow"] = Base64URL.encode(allow) }
            return asked
        case let .make(rpId, challenge, handle, exclude):
            return ["rpId": rpId, "challenge": Base64URL.encode(challenge), "handle": Base64URL.encode(handle), "exclude": exclude.map(Base64URL.encode)]
        }
    }
}

enum PasskeyAnswer: Sendable, Equatable {
    case signed(credential: Data, clientDataJSON: Data, authenticatorData: Data, signature: Data, userHandle: Data)
    case made(credential: Data, clientDataJSON: Data, attestationObject: Data)

    init?(_ given: [String: Any], for ask: PasskeyAsk) {
        func data(_ key: String) -> Data? { (given[key] as? String).flatMap(Base64URL.decode) }
        switch ask {
        case .sign:
            guard let credential = data("credential"), let client = data("clientDataJSON"), let authenticator = data("authenticatorData"), let signature = data("signature") else { return nil }
            self = .signed(credential: credential, clientDataJSON: client, authenticatorData: authenticator, signature: signature, userHandle: data("userHandle") ?? Data())
        case .make:
            guard let credential = data("credential"), let client = data("clientDataJSON"), let attestation = data("attestationObject") else { return nil }
            self = .made(credential: credential, clientDataJSON: client, attestationObject: attestation)
        }
    }

    var credential: Data {
        switch self {
        case let .signed(credential, _, _, _, _), let .made(credential, _, _): credential
        }
    }

    var fields: [String: JSON] {
        switch self {
        case let .signed(credential, client, authenticator, signature, userHandle):
            ["credential": .string(Base64URL.encode(credential)), "clientDataJSON": .string(Base64URL.encode(client)),
             "authenticatorData": .string(Base64URL.encode(authenticator)), "signature": .string(Base64URL.encode(signature)),
             "userHandle": .string(Base64URL.encode(userHandle))]
        case let .made(_, client, attestation):
            ["clientDataJSON": .string(Base64URL.encode(client)), "attestationObject": .string(Base64URL.encode(attestation))]
        }
    }
}

typealias PasskeyDone = @MainActor (Result<PasskeyAnswer, PasskeyProblem>) -> Void

@MainActor
protocol PasskeyAuthenticator: AnyObject {
    func perform(_ ask: PasskeyAsk, over window: NSWindow?, done: @escaping PasskeyDone)
}

@MainActor
final class SystemPasskeys: NSObject, PasskeyAuthenticator, ASAuthorizationControllerDelegate, ASAuthorizationControllerPresentationContextProviding {
    private var window: NSWindow?
    private var controller: ASAuthorizationController?
    private var done: PasskeyDone?

    func perform(_ ask: PasskeyAsk, over window: NSWindow?, done: @escaping PasskeyDone) {
        guard self.done == nil else { return done(.failure(PasskeyProblem(message: "Another passkey request is still open."))) }
        let requests: [ASAuthorizationRequest]
        switch ask {
        case let .sign(rpId, challenge, allow):
            let platform = ASAuthorizationPlatformPublicKeyCredentialProvider(relyingPartyIdentifier: rpId).createCredentialAssertionRequest(challenge: challenge)
            platform.userVerificationPreference = .required
            if let allow {
                platform.allowedCredentials = [ASAuthorizationPlatformPublicKeyCredentialDescriptor(credentialID: allow)]
                requests = [platform]
            } else {
                let key = ASAuthorizationSecurityKeyPublicKeyCredentialProvider(relyingPartyIdentifier: rpId).createCredentialAssertionRequest(challenge: challenge)
                key.userVerificationPreference = .required
                requests = [platform, key]
            }
        case let .make(rpId, challenge, handle, exclude):
            let request = ASAuthorizationPlatformPublicKeyCredentialProvider(relyingPartyIdentifier: rpId)
                .createCredentialRegistrationRequest(challenge: challenge, name: "Kanna Cloud", userID: handle)
            request.userVerificationPreference = .required
            request.excludedCredentials = exclude.map { ASAuthorizationPlatformPublicKeyCredentialDescriptor(credentialID: $0) }
            requests = [request]
        }
        let controller = ASAuthorizationController(authorizationRequests: requests)
        controller.delegate = self
        controller.presentationContextProvider = self
        self.window = window
        self.controller = controller
        self.done = done
        controller.performRequests()
    }

    private func finish(_ result: Result<PasskeyAnswer, PasskeyProblem>) {
        let done = self.done
        self.done = nil
        controller = nil
        window = nil
        done?(result)
    }

    nonisolated func authorizationController(controller: ASAuthorizationController, didCompleteWithAuthorization authorization: ASAuthorization) {
        let result: Result<PasskeyAnswer, PasskeyProblem>
        if let signed = authorization.credential as? ASAuthorizationPublicKeyCredentialAssertion {
            result = .success(.signed(credential: signed.credentialID, clientDataJSON: signed.rawClientDataJSON, authenticatorData: signed.rawAuthenticatorData, signature: signed.signature, userHandle: signed.userID))
        } else if let made = authorization.credential as? ASAuthorizationPublicKeyCredentialRegistration, let attestation = made.rawAttestationObject {
            result = .success(.made(credential: made.credentialID, clientDataJSON: made.rawClientDataJSON, attestationObject: attestation))
        } else {
            result = .failure(PasskeyProblem(message: "The passkey didn't answer."))
        }
        Task { @MainActor in self.finish(result) }
    }

    nonisolated func authorizationController(controller: ASAuthorizationController, didCompleteWithError error: Error) {
        let cancelled = (error as? ASAuthorizationError)?.code == .canceled
        let problem = cancelled ? PasskeyProblem.cancelled : PasskeyProblem(message: error.localizedDescription)
        Task { @MainActor in self.finish(.failure(problem)) }
    }

    nonisolated func presentationAnchor(for controller: ASAuthorizationController) -> ASPresentationAnchor {
        MainActor.assumeIsolated { window ?? NSApp.keyWindow ?? ASPresentationAnchor() }
    }
}

@MainActor
final class StandInPasskeys: PasskeyAuthenticator {
    private let command: String

    init(command: String) {
        self.command = command
    }

    func perform(_ ask: PasskeyAsk, over window: NSWindow?, done: @escaping PasskeyDone) {
        let command = command
        Task.detached {
            let result = Self.run(command, ask)
            await MainActor.run { done(result) }
        }
    }

    nonisolated private static func run(_ command: String, _ ask: PasskeyAsk) -> Result<PasskeyAnswer, PasskeyProblem> {
        let process = Process()
        let (input, output) = (Pipe(), Pipe())
        process.executableURL = URL(fileURLWithPath: command)
        if case .sign = ask { process.arguments = ["sign"] } else { process.arguments = ["make"] }
        process.standardInput = input
        process.standardOutput = output
        do {
            try process.run()
            try input.fileHandleForWriting.write(contentsOf: JSONSerialization.data(withJSONObject: ask.json))
            try input.fileHandleForWriting.close()
        } catch {
            return .failure(PasskeyProblem(message: "The stand-in passkey \(command) didn't run: \(error.localizedDescription)"))
        }
        let said = output.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()
        guard let given = try? JSONSerialization.jsonObject(with: said) as? [String: Any] else {
            return .failure(PasskeyProblem(message: "The stand-in passkey \(command) answered nothing to read."))
        }
        if given["cancelled"] as? Bool == true { return .failure(.cancelled) }
        guard let answer = PasskeyAnswer(given, for: ask) else {
            return .failure(PasskeyProblem(message: given["error"] as? String ?? "The stand-in passkey \(command) didn't sign."))
        }
        return .success(answer)
    }
}

enum CloudPasskeys {
    static let standIn: String? = {
        guard KannaBuild.channel == "dev", let command = ProcessInfo.processInfo.environment["KANNA_PASSKEY_STAND_IN"], command.hasPrefix("/") else { return nil }
        return command
    }()

    @MainActor static func native(for service: String?, signedFor: Set<String> = CloudSignIn.webCredentials, standIn: String? = standIn) -> Bool {
        if standIn != nil { return service != nil }
        guard let host = service.flatMap(URL.init(string:))?.host() else { return false }
        return signedFor.contains(host)
    }

    @MainActor static func authenticator() -> PasskeyAuthenticator {
        standIn.map { StandInPasskeys(command: $0) } ?? SystemPasskeys()
    }

    static func name(on date: Date = .now) -> String {
        "\(Host.current().localizedName ?? "Mac"), \(date.formatted(.dateTime.day().month()))"
    }

    static func problem(in reply: JSON, else fallback: String) -> String? {
        if reply["ok"]?.bool == true { return nil }
        switch reply["error"]?["code"]?.string {
        case "expired": return "That took too long. Try again."
        case "no_passkey": return "That passkey isn't on a Kanna Cloud account. Sign in with Apple, or make a passkey for a new account."
        default: return reply["error"]?["message"]?.string ?? fallback
        }
    }
}

extension AppController {
    var nativePasskeys: Bool { CloudPasskeys.native(for: cloudService) }

    private func passkeysDone(_ problem: PasskeyProblem?, over window: NSWindow?) {
        cloudPasskeys = nil
        if let message = problem?.message { cloudProblem(message, over: window) }
        loadCloud()
    }

    private func passkeySign(_ passkeys: PasskeyAuthenticator, allow: Data?, over window: NSWindow?, then: @escaping @MainActor (Result<[String: JSON], PasskeyProblem>) -> Void) {
        request("cloud", ["action": "passkey_begin"]) { reply in
            guard reply["ok"]?.bool == true, let rpId = reply["rpId"]?.string, let r = reply["r"]?.string,
                  let challenge = reply["challenge"]?.string.flatMap(Base64URL.decode) else {
                return then(.failure(PasskeyProblem(message: CloudPasskeys.problem(in: reply, else: "Kanna Cloud didn't give this Mac a passkey challenge.") ?? "Kanna Cloud didn't give this Mac a passkey challenge.")))
            }
            passkeys.perform(.sign(rpId: rpId, challenge: challenge, allow: allow), over: window) { result in
                then(result.map { answer in answer.fields.merging(["r": .string(r)]) { _, r in r } })
            }
        }
    }

    private func passkeyMake(_ passkeys: PasskeyAuthenticator, over window: NSWindow?, then: @escaping @MainActor (Result<(made: PasskeyAnswer, fields: [String: JSON], new: Bool), PasskeyProblem>) -> Void) {
        request("cloud", ["action": "passkey_new", "native": true]) { reply in
            guard reply["ok"]?.bool == true, let rpId = reply["rpId"]?.string, let r = reply["r"]?.string, let at = reply["at"]?.number,
                  let challenge = reply["challenge"]?.string.flatMap(Base64URL.decode),
                  let handle = reply["handle"]?.string.flatMap(Base64URL.decode) else {
                return then(.failure(PasskeyProblem(message: CloudPasskeys.problem(in: reply, else: "Kanna Cloud didn't give this Mac a passkey challenge.") ?? "Kanna Cloud didn't give this Mac a passkey challenge.")))
            }
            let exclude = (reply["exclude"]?.array ?? []).compactMap { $0.string.flatMap(Base64URL.decode) }
            let new = reply["made"]?.bool == true
            passkeys.perform(.make(rpId: rpId, challenge: challenge, handle: handle, exclude: exclude), over: window) { result in
                then(result.map { answer in
                    let fields = answer.fields.merging(["r": .string(r), "at": .string(String(Int(at))), "name": .string(CloudPasskeys.name())]) { _, given in given }
                    return (answer, fields, new)
                })
            }
        }
    }

    private func passkeyStart(_ working: String) -> PasskeyAuthenticator? {
        guard cloudSignIn == nil, cloudPasskeys == nil, nativePasskeys else { return nil }
        let passkeys = CloudPasskeys.authenticator()
        cloudPasskeys = passkeys
        cloudSummary = .working(working)
        refresh()
        return passkeys
    }

    private func passkeyJoin(_ passkeys: PasskeyAuthenticator, allow: Data?, over window: NSWindow?) {
        passkeySign(passkeys, allow: allow, over: window) { [weak self] signed in
            guard let self else { return }
            switch signed {
            case let .failure(problem): passkeysDone(problem, over: window)
            case let .success(fields):
                request("cloud", fields.merging(["action": "passkey_finish"]) { _, action in action }) { [weak self] reply in
                    self?.passkeysDone(CloudPasskeys.problem(in: reply, else: "Kanna Cloud didn't answer.").map(PasskeyProblem.init(message:)), over: window)
                }
            }
        }
    }

    func signInWithPasskey(over window: NSWindow?) {
        guard let passkeys = passkeyStart("Use your passkey to sign in.") else { return }
        passkeyJoin(passkeys, allow: nil, over: window)
    }

    func newAccountWithPasskey(over window: NSWindow?) {
        guard let passkeys = passkeyStart("Making a passkey for a new Kanna Cloud account…") else { return }
        passkeyMake(passkeys, over: window) { [weak self] made in
            guard let self else { return }
            switch made {
            case let .failure(problem): passkeysDone(problem, over: window)
            case let .success((answer, fields, new)):
                guard new else { return passkeysDone(PasskeyProblem(message: "This Mac is already on a Kanna Cloud account."), over: window) }
                request("cloud", fields.merging(["action": "passkey_add", "made": true]) { _, given in given }) { [weak self] reply in
                    guard let self else { return }
                    if let problem = CloudPasskeys.problem(in: reply, else: "Kanna Cloud didn't keep the passkey.") {
                        return passkeysDone(PasskeyProblem(message: problem), over: window)
                    }
                    passkeyJoin(passkeys, allow: answer.credential, over: window)
                }
            }
        }
    }

    func addNativePasskey(over window: NSWindow?) {
        guard let passkeys = passkeyStart("Making a passkey for your Kanna Cloud account…") else { return }
        passkeyMake(passkeys, over: window) { [weak self] made in
            guard let self else { return }
            switch made {
            case let .failure(problem): passkeysDone(problem, over: window)
            case let .success((answer, fields, new)):
                guard !new else { return passkeysDone(PasskeyProblem(message: "This Mac isn't on a Kanna Cloud account."), over: window) }
                passkeySign(passkeys, allow: answer.credential, over: window) { [weak self] link in
                    guard let self else { return }
                    switch link {
                    case let .failure(problem): passkeysDone(problem, over: window)
                    case let .success(link):
                        request("cloud", fields.merging(["action": "passkey_add", "link": .object(link)]) { _, given in given }) { [weak self] reply in
                            self?.passkeysDone(CloudPasskeys.problem(in: reply, else: "Kanna Cloud didn't keep the passkey.").map(PasskeyProblem.init(message:)), over: window)
                        }
                    }
                }
            }
        }
    }
}
