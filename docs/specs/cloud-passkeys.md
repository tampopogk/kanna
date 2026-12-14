# Kanna Cloud: Passkeys

**Status:** **approved** (14 Dec 2026), being built on branch `cloud-passkeys`, stacked on `cloud-sign-in` · **Part of:** [the service](cloud-service.md) (§5 passkeys, §11 items 2 and 7) · **Beside:** [signing in pairs your devices](cloud-pairing.md) (task "Signing in to Kanna Cloud pairs your machines and your phone"), whose daemons check each sign-in's proof · **Mockup:** [`cloud-passkeys.html`](../../references/mockups/cloud-passkeys.html)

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
- **Signed in, on the phone and the Mac:** a *Ways in* list under the account's devices: *Apple* (if the account has it) and each passkey by name and when it was added, with *Add a passkey* and *Remove*.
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
    D->>P: get, its challenge SHA-256 of kanna/cloud/passkey/1, K and R
    P-->>D: assertion: authenticatorData, clientDataJSON, signature, credential ID, userHandle
    D->>W: POST /v1/passkey/finish, signed by K, with the assertion
    W->>W: checks it against the account's credential, and K joins the account
    O->>W: /v1/where each minute
    W-->>O: devices, each with its proof, the assertion
    O->>O: checks the assertion itself: a way in it trusts, the challenge holds K
```

- **The challenge holds the device's key:** `SHA-256("kanna/cloud/passkey/1" ‖ K ‖ R)`, where K is the device key (32 bytes) and R 32 random bytes from the Worker. Whoever builds the challenge says which key the signature lets in. The phone builds it itself from its own key; on the link page the Worker's page builds it from the device's key on the link.
- **What a daemon checks,** as WebAuthn's assertion steps say ([WebAuthn §7.2](https://www.w3.org/TR/webauthn-3/#sctn-verifying-assertion)): `clientDataJSON.type` is `webauthn.get`; its `challenge` is the one above for the device's K and the R carried with the proof; its `origin` is `https://` the channel's Worker host; `authenticatorData`'s RP ID hash is SHA-256 of that host; the user-present and user-verified flags are set; the signature by the credential's public key (ES256, or Ed25519) over `authenticatorData ‖ SHA-256(clientDataJSON)` is good; the credential is one of the account's ways in (§3).
- **Not checked by the daemon:** the signature counter (synced passkeys always send 0) and freshness. A proof is a record of how a key joined, checked whenever it's shown, not a login: the Worker refuses a stale assertion when the device signs in (R is single use and lasts 5 minutes), and the daemon needs only that the passkey once said K.
- **Apple's proof is the same shape:** Apple's identity token, with a nonce made from K, checked against Apple's keys and the account's Apple user ID. A device's proof is whichever it signed in with.

## 3. The account's ways in

A daemon can only check a passkey it knows belongs to the account. The account's ways in (its Apple user ID and its passkeys' public keys) reach each daemon with proofs of their own, so the Worker can't add one either.

| A way in comes from | Its proof | A daemon accepts it when |
|---|---|---|
| **The daemon's own sign-in** | the proof it signed in with | it checked that proof itself when it signed in: the Apple user ID in Apple's token, or the passkey that signed its challenge |
| **A device on the account adding it** (§5) | `kanna/cloud/way/1`, the way (provider and subject, or credential ID and public key) and the account, signed by that device's key | the device that signed it is one the daemon already trusts |
| **The account being made by a passkey** | the first device's sign-in | as the first row, on that device; for the others, through that device |

- **A chain, each link checked:** a daemon trusts a device when the device's proof is signed by a way in it trusts; it trusts a way in when it came from its own sign-in or was added by a device it trusts. The Worker sends the account's ways in and devices with their proofs in `/v1/where` and `/v1/account`; each daemon walks them from what it knows. Whoever controls the Worker has nothing to sign with.
- **The first way in on a daemon** is its own sign-in's: a daemon signed in with a passkey trusts that passkey because it signed the challenge holding the daemon's own key. That is the same anchor as Apple: the sign-in the user made.
- **Removing a way in** is a statement too (`kanna/cloud/way-removed/1`, signed by a device on the account): daemons stop accepting proofs by it for devices that join later. Devices already trusted stay, as removing Apple from an account wouldn't sign out its devices.

## 4. Where it signs

- **The relying party is the channel's Worker:** RP ID `cloud.kanna.build` for production, `cloud-staging.kanna.build` for staging, so a staging passkey is separate from a production one, as staging's accounts are. A local Worker (`localhost`) is its own RP ID, for tests.
- **The phone, natively:** `ASAuthorizationPlatformPublicKeyCredentialProvider(relyingPartyIdentifier:)` with the channel's host, which iOS allows because the phone has `webcredentials:` for both Workers in its Associated Domains and the Worker serves `apple-app-site-association` naming `build.kanna.app` and `dev.kanna.phone` (both built on `cloud-sign-in`). The phone builds the challenge from its own key, so this sign-in has the web page's weak spot ([the service §11 item 7](cloud-service.md#11-decisions-for-the-user)) closed. `ASAuthorizationSecurityKeyPublicKeyCredentialProvider` is offered in the same request, for a security key.
- **The link page:** `navigator.credentials.get` with the challenge the page computed from the link's device key. Opened in `ASWebAuthenticationSession`, as the Mac app does, Safari's passkey sheet works as in Safari. The weak spot stays here, as for Apple on the page: a Worker under someone else's control could serve a page whose challenge holds its own key.
- **The Mac app** signs in on the link page, as it does for Apple: native passkeys need Associated Domains, which needs an App ID and provisioning profile it doesn't have ([the service §3](cloud-service.md#3-accounts-and-devices)). When it gets one, it signs natively as the phone does.
- **Discoverable credentials:** passkeys are made resident with `userVerification: required`; signing in sends no `allowCredentials`, so you pick the passkey from the sheet with no name typed, and its `userHandle` (16 random bytes per account) names the account.

## 5. Adding a passkey, and recovery

- **From a device on the account:** *Add a passkey* on the phone or the Mac, or `kanna cloud passkey add` on a machine (which prints a link to open in a browser, as `join` does). The device asks `/v1/passkey/new` (signed), makes the credential with `navigator.credentials.create` or `ASAuthorizationPlatformPublicKeyCredentialProvider.createCredentialRegistrationRequest`, and sends its public key to the Worker with the `kanna/cloud/way/1` statement signed by its own device key. Attestation is `none`: the device's signature is the proof, not the authenticator's maker.
- **Its name** is the device it was made on and the date (`iPhone, 13 Dec`), which you can rename.
- **Recovery:** a passkey lost (a new Apple ID, a password manager left behind) is replaced from any device still on the account: add a new one there. Signed in with Apple, Apple's own recovery gets you back. With no device left and no way in that still works, the account can't be recovered, by design: anything that could recover it could be used by whoever controls the Worker. You make a new account and sign your devices in again.
- **A new account by passkey** (§9 item 1) has the passkey as its only way in until you add Apple or another passkey from a device on it.

## 6. The Worker

| Request | Does |
|---|---|
| `POST /v1/passkey/begin {key, name, kind}` (signed) | options for `get`: rpId, R; R kept 5 minutes against the key |
| `POST /v1/passkey/finish {assertion}` (signed) | checks it, as §2 and the counter rule of WebAuthn, finds the account by `userHandle` and credential ID; the device joins with the assertion as its proof |
| `POST /v1/passkey/new` (signed, a device on an account) | options for `create`: rpId, the account's `userHandle`, R, the credentials it already has (`excludeCredentials`) |
| `POST /v1/passkey/new` (signed, a key on no account) | the same for a new account (§9 item 1) |
| `POST /v1/passkey/add {attestation, statement}` (signed) | stores the credential (ID, COSE public key, name, added by) and its statement; on a key with no account, makes the account and joins the key, its proof the registration's own client data, whose challenge holds the key |
| `DELETE /v1/passkeys/ID {statement}` (signed, a device on the account) | removes it, keeping the statement |
| `POST /v1/link/passkey`, `GET /link/passkey` | the link page's begin and finish, for a link's device key |

- **Storage:** a `passkeys` table (credential ID, account, public key, name, added by, added, removed) and a `proof` column on `devices` (the sign-in's proof as JSON) and on `identities` and `passkeys` (the statement that added it). Signing in with Apple stores its token as the device's proof, which the pairing task needs too.
- **Parsing:** the attestation object's CBOR and the COSE key are read with a small decoder in `cloud/worker/src/webauthn.ts` (only maps, byte and text strings, integers), as SimpleWebAuthn's own server does, rather than its whole package: the Worker needs only `none` attestation and two algorithms.
- **Page security:** the link page's CSP gains `script-src` for one inline script by hash, which calls `navigator.credentials` and posts the result; the page has no other script.

## 7. The daemon

- **Checking a proof:** `kanna_net::cloud_proof` (shared with the pairing task's Apple check) verifies an assertion as §2 says: `p256` for ES256, `ed25519-dalek` for Ed25519, `ciborium` for the COSE key. Test vectors in `cloud/worker/test/passkey-vectors.json`, made by a software authenticator in the Worker's tests, keep the Rust and TypeScript sides agreeing byte for byte, as `vectors.json` does for request signatures.
- **The chain** (§3) lives with the account's devices in the pairing task's `State`: ways in, each with how it was learned; devices, each with its proof and whether it checked out. A device whose proof doesn't check out is listed as *unverified* and let in nowhere.
- **`kanna cloud passkey add|list|remove`** and the `cloud` command's `passkey` actions, for the CLI and the Mac app.

## 8. Build steps and tests

Integration first: an e2e scenario against a local Worker, failing, then each step makes more of it pass.

1. **`cloud_passkey`, failing:** in `scripts/e2e/cloud.sh`, a private daemon signs in with a test account, adds a passkey made by a software authenticator (a small Node script with Web Crypto standing in for the browser), a second daemon signs in with that passkey on the link page's API, and each lists the other.
2. **The Worker:** `webauthn.ts`, the requests, the tables; Vitest with the software authenticator, including a wrong origin, a wrong RP ID, a challenge for another key, a reused R, a removed passkey.
3. **The proof in Rust:** `cloud_proof`'s passkey check against `passkey-vectors.json`.
4. **The chain on the daemon,** in the pairing task's `State`.
5. **The link page's passkey button** and `kanna cloud passkey add`.
6. **The phone:** sign in and add natively; tried by hand on a real phone, since the simulator has no iCloud Keychain passkeys.
7. **The Mac app's Ways in list.**

| e2e (`scripts/e2e/cloud.sh`) | Shows |
|---|---|
| `cloud_passkey` | a passkey added from one daemon signs a second in; each trusts the other |
| `cloud_passkey_forged` | a device the Worker lists with no proof, or a proof for another key, is *unverified* and refused |
| `cloud_passkey_recover` | the account's passkey removed; a device on it adds a new one, which signs a third daemon in |

## 9. Decisions for the user

1. **A new account by passkey alone:** recommended yes: someone with no Apple ID on a Linux machine, or who'd rather not use Apple, can still have an account; the passkey is the account's root. The other way, a passkey is only ever added to an account made with Apple. **Decided** by the user, 14 Dec 2026: yes.
2. **Stacking:** the chain (§3, §7) lives in the pairing task's `State` and the Apple check it's writing, so this branch's daemon side stacks on `cloud-pairs-devices`, and the Worker and phone sides could start now on `cloud-sign-in`. Recommended: build the Worker, the link page and the phone here first, then merge `cloud-pairs-devices` in for the daemon's chain. **Decided** by the user, 14 Dec 2026, as recommended.
3. **Where the proof format is decided:** §2 and §3's statements are a format both tasks use. Recommended: this spec defines it, and the pairing task's spec links here for the passkey half. **Decided** by the user, 14 Dec 2026, as recommended.

## 10. Rejected

- **The Worker vouching for passkeys:** it would be the one party the design is built not to trust.
- **Attestation (`direct`):** it says which maker built the authenticator, not whose it is; synced passkeys send none anyway.
- **Recovery by email or a code from Kanna:** whoever controls the Worker or the mailbox could use it; §5's limit is the price of the Worker not being able to add a device.
- **A passkey per device instead of synced ones:** each new device would need another device to add its passkey first, which is approval of each device, turned down in [the service §11 item 7](cloud-service.md#11-decisions-for-the-user).
