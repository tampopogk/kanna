# Kanna Cloud: Passkeys

**Status:** **approved** (14 Dec 2026), built on branch `cloud-passkeys` but for the daemon's chain (§7), stacked on `cloud-sign-in` · **Part of:** [the service](cloud-service.md) (§5 passkeys, §11 items 2 and 7) · **Beside:** [signing in pairs your devices](cloud-pairing.md) (task "Signing in to Kanna Cloud pairs your machines and your phone"), whose daemons check each sign-in's proof · **Mockup:** [`cloud-passkeys.html`](../../references/mockups/cloud-passkeys.html)

A passkey is Kanna Cloud's second way in, beside Apple. Like Apple's identity token, a passkey's signature is a proof the Worker carries but can't make: the passkey signs a challenge holding the new device's key, and each of your daemons checks that signature itself before it trusts the device. The phone signs natively; the link page signs for a machine with no app; a device already on the account adds a passkey, which is also how you get back into an account whose passkeys are gone.

## Contents

1. [What you see](#1-what-you-see)
2. [The proof](#2-the-proof)
3. [The account's ways in](#3-the-accounts-ways-in)
4. [Where it signs](#4-where-it-signs)
5. [Adding a passkey, and recovery](#5-adding-a-passkey-and-recovery)
6. [The Worker](#6-the-worker)
7. [The daemon](#7-the-daemon)
8. [Build steps and tests](#8-build-steps-and-tests)
9. [Decisions for the user](#9-decisions-for-the-user)
10. [Rejected](#10-rejected)

## 1. What you see

- **The phone's Kanna Cloud card:** *Sign in with Apple* and *Sign in with a passkey*. The passkey button shows iOS's own sheet: your Kanna passkeys from iCloud Keychain (or a password manager's), and *Use a passkey from another device* (a QR code, for one on an Android phone or a security key).
- **Signed in, on the phone:** a *Ways in* list under the account's devices: *Apple* (if the account has it) and each passkey by name, with *Add a passkey* and *Remove*. **On the Mac:** the Machines page says how the account signs in (*Apple and 2 passkeys*), with *Add a Passkey…*; `kanna cloud` lists them and removes one.
- **The link page** (a Linux machine's code, or the Mac app's sheet): *Sign in with a passkey* below *Sign in with Apple*; the browser shows its passkey sheet.
- **A new account by passkey:** on a device that isn't signed in, *Sign in with a passkey* offers to make one when you have none (*Create a Kanna passkey*), which makes an account whose only way in is that passkey.

The [mockup](../../references/mockups/cloud-passkeys.html) shows each, on the phone, the Mac and the link page.

## 2. The proof

```mermaid
sequenceDiagram
    participant D as new device, key K
    participant W as Worker
    participant P as passkey
    participant O as your other daemon
    D->>W: POST /v1/passkey/begin, signed by K
    W-->>D: options: rpId, random R
    D->>P: get, its challenge SHA-256 of kanna/cloud/passkey/1, K, R, kind and time
    P-->>D: assertion: authenticatorData, clientDataJSON, signature, credential ID, userHandle
    D->>W: POST /v1/passkey/finish, signed by K, with the assertion
    W->>W: checks it against the account's credential, and K joins the account
    O->>W: /v1/where each minute
    W-->>O: devices, each with its proof, the assertion
    O->>O: checks the assertion itself: a way in it trusts, the challenge holds K
```

- **The challenge holds the device's key:** `SHA-256("kanna/cloud/passkey/1" ‖ K ‖ R ‖ phone ‖ at)`, where K is the device key (32 bytes), R 32 random bytes from the Worker, `phone` one byte (1 for a phone) and `at` the Unix time the Worker issued R, 8 bytes big-endian. The proof carries R, `phone` and `at` beside the assertion. Whoever builds the challenge says which key the signature lets in, and whether it's a phone. `at` is the sign-in's time, which the pairing task's removals compare with, as they do Apple's `iat`. The phone builds the challenge itself from its own key and R and `at` (`Cloud.challenge`), never taking the Worker's bytes. On the link page, the Worker's page builds it from the device's key on the link.
- **What a daemon checks,** as WebAuthn's assertion steps say ([WebAuthn §7.2](https://www.w3.org/TR/webauthn-3/#sctn-verifying-assertion)): `clientDataJSON.type` is `webauthn.get`; its `challenge` is the one above for the device's K and the R carried with the proof; its `origin` is `https://` the channel's Worker host; `authenticatorData`'s RP ID hash is SHA-256 of that host; the user-present and user-verified flags are set; the signature by the credential's public key (ES256, or Ed25519) over `authenticatorData ‖ SHA-256(clientDataJSON)` is good; the credential is one of the account's ways in (§3).
- **Not checked by the daemon:** the signature counter (synced passkeys always send 0) and freshness. A proof is a record of how a key joined, checked whenever it's shown, not a login: the Worker refuses a stale assertion when the device signs in (R is single use and lasts 5 minutes), and the daemon needs only that the passkey once said K.
- **Apple's proof is the same shape:** Apple's identity token, with a nonce made from K, checked against Apple's keys and the account's Apple user ID. A device's proof is whichever it signed in with.

## 3. The account's ways in

A daemon can only check a passkey it knows belongs to the account. The account's ways in (its Apple user ID and its passkeys' public keys) reach each daemon with proofs of their own, so the Worker can't add one either.

| A way in comes from | Its proof | A daemon accepts it when |
|---|---|---|
| **The daemon's own sign-in** | the proof it signed in with | always: the Apple user ID in Apple's token, or the passkey that signed its challenge, is the sign-in the user made on it |
| **A tie, made when a device on the account adds a passkey** (§5) | both sides sign: the new passkey's assertion over that device's key (its *link*), and the device's `kanna/cloud/way/1` statement over the passkey's credential ID and public key, naming the device's own way in | the link checks as a passkey sign-in for that device, the statement checks under its key, and the device's own proof checks under the way it names. Then either way in brings in the other |
| **The account being made by a passkey** | the first device's sign-in | as the first row, on that device. The others accept it through a tie, or by having signed in with it too |

- **Trusting a device:** a daemon trusts a device whose proof checks under one of the ways in it trusts. A device's proofs make it trusted and nothing more: they never bring in a way in.
- **Both sides sign a tie, because either alone is forgeable.** A device's key is public, so anyone can have their own passkey sign it, and a Worker could list that link. A device's statement alone would let the device's word tie a passkey account to its Apple ID. Requiring both, plus the device's proof under the way it names, means no one but the device and the passkey together can join two ways in.
- **The walk:** `kanna_net::cloud::Account::from_reply` starts from its own sign-in's way, adds the other side of every tie one of whose ways it holds until nothing changes, then trusts every device with a proof under those ways. A device the Worker lists twice, with a stranger's proof as the second, gets nothing from it.
- **Removing a way in** is a statement too (`kanna/cloud/way-removed/1`, signed by a device on the account). A removed passkey's proofs and ties stop counting, so devices that came in only by it are no longer trusted.

## 4. Where it signs

- **The relying party is the channel's Worker:** RP ID `cloud.kanna.build` for production, `cloud-staging.kanna.build` for staging, so a staging passkey is separate from a production one, as staging's accounts are. A local Worker (`localhost`) is its own RP ID, for tests.
- **The phone, natively:** `ASAuthorizationPlatformPublicKeyCredentialProvider(relyingPartyIdentifier:)` with the channel's host, which iOS allows because the phone has `webcredentials:` for both Workers in its Associated Domains and the Worker serves `apple-app-site-association` naming each of the phone's apps (`build.kanna.app`, `build.kanna.app.staging`, `build.kanna.app.dev`). The phone builds the challenge from its own key, so this sign-in has the web page's weak spot ([the service §11 item 7](cloud-service.md#11-decisions-for-the-user)) closed. `ASAuthorizationSecurityKeyPublicKeyCredentialProvider` is offered in the same request, for a security key.
- **The link page:** `navigator.credentials.get` with the challenge the page computed from the link's device key. Opened in `ASWebAuthenticationSession`, as the Mac app does, Safari's passkey sheet works as in Safari. The weak spot stays here, as for Apple on the page: a Worker under someone else's control could serve a page whose challenge holds its own key.
- **The Mac app** signs in on the link page, as it does for Apple: native passkeys need Associated Domains, which needs an App ID and provisioning profile it doesn't have ([the service §3](cloud-service.md#3-accounts-and-devices)). When it gets one, it signs natively as the phone does.
- **Discoverable credentials:** passkeys are made resident with `userVerification: required`; signing in sends no `allowCredentials`, so you pick the passkey from the sheet with no name typed, and its `userHandle` (16 random bytes per account) names the account.

## 5. Adding a passkey, and recovery

- **From a device on the account:** *Add a passkey* on the phone (natively), or *Add a Passkey…* on the Mac's Machines page (on the Worker's page, in a web sheet). It takes two touches of Face ID or Touch ID: one to make the passkey, one for the new passkey to sign the device's key.

```mermaid
sequenceDiagram
    participant D as device on the account, key K
    participant W as Worker
    participant P as new passkey
    D->>W: /v1/passkey/new, signed by K
    W-->>D: R1 and its time
    D->>P: create, challenge over K and R1
    P-->>D: registration, credential and public key
    D->>W: /v1/passkey/begin
    W-->>D: R2 and its time
    D->>P: get, only this credential, challenge over K and R2
    P-->>D: the link, an assertion over K
    D->>D: reads the registration, signs way/1 over the passkey naming its own way in
    D->>W: /v1/passkey/add with the registration, link and statement
```

  The device reads the registration itself (`kanna_net::cloud_proof::read_registration`) and signs only for one whose challenge holds its own key. On the Mac, the page does both steps and hands the registration, its time and the link back to the app (`/link/back`, or `kanna-cloud://passkey`), which gives them to its daemon to sign. They are all public, so a harmful app that caught them could do nothing with them. Attestation is `none`: the link and the statement are the proof, not the authenticator's maker. A machine with no app adds none: add it from the phone or a Mac.
- **Its name** is the device it was made on and the date (`iPhone, 13 Dec`). Renaming waits.
- **Recovery:** a passkey lost (a new Apple ID, a password manager left behind) is replaced from any device still on the account: add a new one there. Signed in with Apple, Apple's own recovery gets you back. With no device left and no way in that still works, the account can't be recovered, by design: anything that could recover it could be used by whoever controls the Worker. You make a new account and sign your devices in again.
- **A new account by passkey** (§9 item 1) has the passkey as its only way in until you add another from a device on it. Making it asks twice, once to make the passkey and once to sign in with it: a registration with `none` attestation isn't signed by the passkey, so the device's proof is the sign-in that follows. Adding Apple to a passkey account waits.

## 6. The Worker

| Request | Does |
|---|---|
| `POST /v1/passkey/begin {key, name, kind}` (signed) | options for `get`: rpId, the challenge, R, `at` and `phone`; R kept 5 minutes against the key, used once |
| `POST /v1/passkey/finish {key, name, kind, r, credential, clientDataJSON, authenticatorData, signature, userHandle}` (signed) | checks the assertion as §2, finds the account by the credential (and its `userHandle`); the device joins with the assertion as its proof |
| `POST /v1/passkey/new {key, kind, app?, callback?}` (signed) | options for `create`: rpId, the challenge, R, `at`, the account's `handle`, its live credentials (`exclude`), and `made` when the key is on no account, which makes a new one; with `app`, a `start` page and the callback (`/link/back` with `callback: https`, else `kanna-cloud`) |
| `POST /v1/passkey/add {r, clientDataJSON, attestationObject, name, link?, way?, signature?}` (signed) | checks the registration and stores the credential. On an account it needs the link (an assertion by the new credential over a `get` R for this key) and the device's `kanna/cloud/way/1` signature, and keeps both. For a new account it makes the account, and the passkey is its root, with neither |
| `POST /v1/passkey/remove {credential, signature}` (signed, a device on the account) | marks it removed, keeping the `kanna/cloud/way-removed/1` statement |
| `GET /link/passkey`, `POST /link/passkey` | the link page signs in with a passkey for the link's device key, then finishes as Apple does (the confirm page, or the app's proof) |
| `GET /link/passkey/new`, `POST /link/passkey/made` | the link page makes a passkey for a new account, then signs in with it |
| `GET /link/passkey/add`, `POST /link/passkey/add`, `POST /link/passkey/added` | the app's page: makes a passkey, checks it, asks the new passkey to sign the device's key, then hands the registration, `at` and the link back |

`/v1/account` and `/v1/where` list `passkeys` (credential, COSE public key, alg, name, added by, link, statement, way, removed, removed by, its statement) and each device's `proof`. Signing in with Apple natively keeps Apple's token and random as the device's proof, which your other devices check against Apple's keys: it goes only to the account's devices, expires in ten minutes, and its nonce binds it to the device's key.

- **Storage** (`migrations/0006_passkeys.sql`, after the pairing task's `0005_proofs.sql`): a `passkeys` table (credential, account, public key, alg, name, added by, added, link, statement, way, removed, removed by, its statement), `passkey_challenges` (R, key, purpose, the account and handle it's for, phone, at, expires), and an account's `handle`.
- **Algorithms:** ES256 and Ed25519. Apple's passkeys are ES256; RS256 (some Windows Hello keys) isn't taken, and Chromium warns that a page leaves it out.
- **Parsing:** the attestation object's CBOR and the COSE key are read with a small decoder in `cloud/worker/src/webauthn.ts` (only maps, byte and text strings, integers), as SimpleWebAuthn's own server does, rather than its whole package: the Worker needs only `none` attestation and two algorithms.
- **Page security:** the passkey pages' CSP allows one inline script by its hash (`pages.ts`, `PASSKEY_SCRIPT`), which calls `navigator.credentials` on a press and posts the result in a form; the pages have no other script.

## 7. The daemon

- **Checking a proof:** `kanna_net::cloud_proof::check_passkey` verifies an assertion as §2 says, with `ring` (already in the tree through rustls) for ES256 and Ed25519 and a small CBOR reader for the COSE key. `cloud/worker/test/passkey-vectors.json` is a real assertion Chromium's virtual authenticator made on the link page of a local Worker; the Worker's tests and `cloud_proof`'s both check it.
- **Vouching:** `kanna_net::worker::Service::vouch` signs a `way` statement only for a registration made for its own key, naming its own way in (the daemon's checked account, or on the phone the one `kanna_phone_cloud` checks then and there), and a `way-removed` statement. The daemon's `cloud` actions `passkey_add` and `passkey_remove` and the phone's `kanna_phone_cloud` (`sign`) use it.
- **The walk** (§3) is in `kanna_net::cloud::Account::from_reply`, the pairing task's check: `check_with` checks a passkey proof against the reply's passkeys and the service's relying party, and the account's id is the way in it anchors on (`apple:…`, or `passkey:CREDENTIAL`). A device it can't trust is listed with why, and let in nowhere.
- **The CLI:** `kanna cloud` lists the account's passkeys; `kanna cloud passkey remove NAME` takes one off by its name or the start of its ID.

## 8. Build steps and tests

1. **The Worker** (built): `webauthn.ts`, `passkeys.ts`, the requests and tables; Vitest with a software authenticator (`test/authenticator.ts`): a new account, a second device, a wrong origin, RP ID or user check, a challenge for another key, a reused R, a passkey on no account, adding with and without the device's signature, removing.
2. **The link page** (built): sign in and make a new account with a passkey, by code and from the apps; tried in Chromium with a virtual authenticator against a local Worker.
3. **The proof in Rust** (built): `cloud_proof` against `passkey-vectors.json`, and refusing another key, RP, origin or a changed signature.
4. **The phone** (built, compiled): sign in, make a new account, add and remove natively (`Passkeys.swift`, `Cloud.swift`). **To try by hand** on a real phone: the simulator has no iCloud Keychain passkeys.
5. **The Mac** (built): the Machines page counts the account's passkeys and adds one on the Worker's page; its sign-in sheet already offers the passkey.
6. **The walk on the daemon** (built): unit tests with a software authenticator in Rust, for a passkey-only account, a tie both ways, a tie missing the statement, naming another way or with a link over another key, and a device listed again with a stranger's proof.

| e2e (`scripts/e2e/cloud.sh`) | Shows |
|---|---|
| `cloud_passkey` (built) | a daemon signed in with Apple adds a passkey a stand-in browser made and linked (`test/stand-in.ts`); a second device signs in with it, and the daemon checks that device itself; once the passkey is removed, the daemon no longer trusts that device and the passkey signs nobody in |

## 9. Decisions for the user

1. **A new account by passkey alone:** recommended yes: someone with no Apple ID on a Linux machine, or who'd rather not use Apple, can still have an account; the passkey is the account's root. The other way, a passkey is only ever added to an account made with Apple. **Decided** by the user, 14 Dec 2026: yes.
2. **Stacking:** the chain (§3, §7) lives in the pairing task's `State` and the Apple check it's writing, so this branch's daemon side stacks on `cloud-pairs-devices`, and the Worker and phone sides could start now on `cloud-sign-in`. Recommended: build the Worker, the link page and the phone here first, then merge `cloud-pairs-devices` in for the daemon's chain. **Decided** by the user, 14 Dec 2026, as recommended.
3. **Where the proof format is decided:** §2 and §3's statements are a format both tasks use. Recommended: this spec defines it, and the pairing task's spec links here for the passkey half. **Decided** by the user, 14 Dec 2026, as recommended.

## 10. Rejected

- **The Worker vouching for passkeys:** it would be the one party the design is built not to trust.
- **One side of a tie alone** (§3): the device's statement alone, the first design, let a device's word join its Apple ID to a passkey account; the passkey's link alone can be made over anyone's public key. Both cost one touch more when adding a passkey.
- **Attestation (`direct`):** it says which maker built the authenticator, not whose it is; synced passkeys send none anyway.
- **Recovery by email or a code from Kanna:** whoever controls the Worker or the mailbox could use it; §5's limit is the price of the Worker not being able to add a device.
- **A passkey per device instead of synced ones:** each new device would need another device to add its passkey first, which is approval of each device, turned down in [the service §11 item 7](cloud-service.md#11-decisions-for-the-user).
