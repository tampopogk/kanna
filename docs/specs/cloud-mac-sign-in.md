# Kanna Cloud: Signing In on the Mac

**Status:** passkeys **built** on branch `mac-native-cloud-sign-in` (15 Dec 2026), to be tried by hand on a Developer ID build (§6); Sign in with Apple **waits for a decision** (§4) · **Part of:** [the service](cloud-service.md) (§3), [passkeys](cloud-passkeys.md) (§4, §5) · **Proof:** [signing in pairs your devices](cloud-pairing.md)

The Mac app signed in to Kanna Cloud on the Worker's page, in a private Safari sheet with no address to check: you typed your Apple Account password into a page you couldn't verify, which is what phishing looks like. The phone signs in with the system's own dialogs. This spec is how far the Mac can do the same: passkeys natively, and what Apple allows for Sign in with Apple.

## Contents

1. [What Apple allows](#1-what-apple-allows)
2. [What you see](#2-what-you-see)
3. [Passkeys, natively](#3-passkeys-natively)
4. [Sign in with Apple: a decision](#4-sign-in-with-apple-a-decision)
5. [Interfaces](#5-interfaces)
6. [Tests](#6-tests)
7. [Rejected](#7-rejected)

## 1. What Apple allows

Kanna for Mac is signed with Developer ID and notarized, outside the Mac App Store. Read from Apple's documentation on 15 Dec 2026:

| Capability | Mac App Store | Developer ID | Source |
|---|---|---|---|
| Sign in with Apple (`com.apple.developer.applesignin`) | yes | **no** | [Supported capabilities (macOS)](https://developer.apple.com/help/account/reference/supported-capabilities-macos): the row is checked under *ADP* only |
| Associated Domains (`webcredentials:`, which passkeys need) | yes | yes | the same table |

- **Entitlements come from the profile:** [TN3125](https://developer.apple.com/documentation/technotes/tn3125-inside-code-signing-provisioning-profiles) says "Some entitlements are not supported by Developer ID profiles" and points at that table. A Developer ID profile can't carry the Sign in with Apple entitlement, and macOS won't launch an app that claims an entitlement its profile lacks.
- **The APIs exist on macOS:** `ASAuthorizationAppleIDProvider` (macOS 10.15) and `ASAuthorizationPlatformPublicKeyCredentialProvider` (macOS 12). Only the first needs the entitlement Developer ID can't have.
- **Nothing changes in the Apple account:** the Mac App IDs already have Associated Domains and a Developer ID profile each ([the service §3](cloud-service.md#3-accounts-and-devices)), which is all passkeys need. `scripts/mac-profiles.sh` is unchanged, and the Worker's Apple audiences stay the phone's apps and the Services ID.

## 2. What you see

![The Machines page signed out: Sign In with Apple, Sign In with a Passkey, and a link to make a passkey for a new account](cloud-mac-sign-in-signed-out.png)

- **Signed out,** on a build signed for the Worker's domain: *Sign In with Apple…*, *Sign In with a Passkey…*, and *No Kanna passkey yet? Make one for a new account…*. The passkey buttons show macOS's own passkey dialog over the window (Touch ID, a passkey from another device, a security key), with no browser.
- **Signed in:** *Add a Passkey…* shows the same dialog twice: once to make the passkey, once for it to sign this Mac's key ([passkeys §5](cloud-passkeys.md#5-adding-a-passkey-and-recovery)).
- **A dev build** has no Associated Domains, so macOS refuses it passkeys for the Worker's domain. It keeps one *Sign In…* button and the Worker's page for both.
- **A machine with no app** keeps `kanna cloud join` and the link page.

## 3. Passkeys, natively

```mermaid
sequenceDiagram
    participant A as Kanna.app
    participant D as its daemon, key K
    participant W as Worker
    participant P as macOS passkey dialog
    A->>D: cloud passkey_begin
    D->>W: POST /v1/passkey/begin, signed by K
    W-->>D: rpId, R, at
    D-->>A: rpId, R, and the challenge it built from K, R and at
    A->>P: sign the challenge for rpId
    P-->>A: assertion
    A->>D: cloud passkey_finish with the assertion
    D->>W: POST /v1/passkey/finish, signed by K
    W-->>D: the account
```

- **The daemon builds the challenge** from its own device key ([passkeys §2](cloud-passkeys.md#2-the-proof)) and drops the one the Worker sent, so the passkey signs this Mac's key whatever the Worker says. That closes, for passkeys on the Mac, the web page's weak spot ([the service §11 item 7](cloud-service.md#11-decisions-for-the-user)).
- **When it's native:** the app reads `webcredentials:` domains from its own signature and uses the dialog when the service's host is one of them. macOS checks the same association against the Worker's `apple-app-site-association`.
- **A new account, and adding a passkey,** make the passkey with `passkey_new {native: true}` (the Worker's options, with no page), then sign with it. The daemon vouches for an added passkey as before.
- **The Worker is unchanged:** these are the requests the phone already uses.

## 4. Sign in with Apple: a decision

Native Sign in with Apple isn't open to a Developer ID app (§1), so the Mac still reaches Apple through a web page. **For the user to decide:**

| | You see | Cost |
|---|---|---|
| **A. The sheet without private mode** | macOS first asks *"Kanna" wants to use "kanna.build" to sign in*, then Safari's sheet with Safari's own session: if Safari is signed in to Apple, Apple's page offers Touch ID with no password | still a sheet whose address can't be edited; one line of code (`prefersEphemeralWebBrowserSession` off) |
| **B. Your default browser** | Kanna shows a code and opens `cloud.kanna.build/link` in the browser you use, with its address bar, password manager and Apple session; you confirm the Mac there, as for a Linux machine | a code to compare and a Confirm press; the sign-in isn't tied to the app as the sheet's proof is, so it has the link page's protections instead ([the service §3](cloud-service.md#3-accounts-and-devices), *On a machine with no app*) |
| **C. Passkeys only on the Mac** | no Apple button on the Mac; an Apple account gets its first passkey on the phone, natively | a Mac can't be an Apple account's first device |

Until it's decided the app does what it did: *Sign In with Apple…* opens the private sheet.

## 5. Interfaces

| Daemon `cloud` action | Does |
|---|---|
| `passkey_begin` | asks `/v1/passkey/begin`; answers `rpId`, `r`, `at` and `challenge`, built here from this machine's key |
| `passkey_finish {r, credential, clientDataJSON, authenticatorData, signature, userHandle}` | sends the assertion to `/v1/passkey/finish`; this machine joins the passkey's account |
| `passkey_new {native: true}` | options to make a passkey with no page: `rpId`, `r`, `at`, `handle`, `exclude`, `made`, and the daemon's `challenge` |
| `passkey_add {…, made: true}` | a new account's first passkey, with no link or statement |

| App (`Windows/CloudPasskeys.swift`) | Does |
|---|---|
| `PasskeyAuthenticator` | signs a challenge or makes a passkey: `SystemPasskeys` is `ASAuthorizationController`; `StandInPasskeys` runs the program `KANNA_PASSKEY_STAND_IN` names, in a dev build only, for tests |
| `debug.click {cloud: button\|second\|third}` | presses a Kanna Cloud control on the Machines page |

## 6. Tests

| Test | Shows |
|---|---|
| `a_passkey_challenge_is_built_here_from_this_machines_key` (`kanna-daemon`) | the challenge is the daemon's, never the Worker's bytes; a phone's or a malformed challenge is refused |
| e2e `cloud_app_passkey` | on the Machines page, with a software authenticator standing in for macOS's dialog against a local Worker: signing in with no passkey leaves the Mac signed out; a new account by passkey signs it in; *Add a Passkey…* adds a second; after signing out, the passkey signs it back in to the same account, and the daemon checks its own proof |
| e2e `cloud_app`, `cloud_passkey` | the page's path still works, for dev builds and machines with no app |

**The mockup** ([`cloud-passkeys.html`](../../references/mockups/cloud-passkeys.html)) still shows the Mac on the link page; it changes with §4's decision.

**Tried by hand,** on a Developer ID build of Kanna Staging in a private instance, since only macOS's dialog can make and use a real passkey: sign in with a passkey from iCloud Keychain, make a new account, add a passkey, and cancel each dialog. Not yet done.

## 7. Rejected

- **Claiming the entitlement anyway:** a Developer ID profile doesn't list it, so macOS kills the app at launch.
- **Shipping the Mac app through the App Store** to get the entitlement: the sandbox it requires can't hold the daemon, keeper and terminals.
- **Signing a Mac in from the phone's Apple dialog,** with the nonce made from the Mac's key: the token's audience would be the phone's app, which daemons read as *this device is a phone* ([pairing §2](cloud-pairing.md#2-trust)).
