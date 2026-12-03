# iPhone Release

**Status:** built up to a checked archive; nothing uploaded · **Decided:** with the user, 2026-12-03 · **Builds on:** [Kanna on the phone](mobile-app.md), [link and pairing](mobile-link.md), [release](release.md), [release candidates](release-candidates.md) · **Listing:** [App Store checklist](ios-store-listing.md) · **Why:** Kanna v2's phone app is on the App Store; v4's native app replaces it there, and nothing yet takes a v4 commit to a build in that record

Kanna v2 shipped a React Native app to the App Store as **Kanna**, `build.kanna.app`, team `EA4J68749Z`: version 1.0.0, build 3 live since 2026-08-17 ([v2's release](https://github.com/tampopogk/kanna2/blob/main/docs/dev/release.md), [its listing](https://github.com/tampopogk/kanna2/blob/main/docs/2026-08-09-mobile-app-store-listing.md)). v4's SwiftUI app ships as the next version of that record, so every v2 install gets it as an update.

`scripts/release-ios.sh` takes a Mac release's tag, archives the iPhone app at its commit, exports and checks the build on this Mac, and only then, as its last and separate step, uploads it to App Store Connect. An upload lands in TestFlight; the App Store gets a build TestFlight already has, by a submission the user makes.

## Contents

1. [Decisions](#1-decisions)
2. [From v2 to v4](#2-from-v2-to-v4)
3. [What the project needs](#3-what-the-project-needs)
4. [Versions and the Mac](#4-versions-and-the-mac)
5. [The command](#5-the-command)
6. [Checks before an upload](#6-checks-before-an-upload)
7. [Credentials](#7-credentials)
8. [Who does what](#8-who-does-what)
9. [Rejected](#9-rejected)
10. [Glossary](#10-glossary)

## 1. Decisions

| | Question | Decided | Why |
|---|---|---|---|
| R1 | Where first | **TestFlight, internal testing,** then the App Store | Internal testers get a build minutes after it processes, with no review: the user tries v4 from the store's own record on the iPhone 15 before any v2 user gets it |
| R2 | Bundle IDs | **Release builds `build.kanna.app`, *Kanna*; dev builds stay `dev.kanna.phone`, *Kanna Dev*** | The record's ID is fixed. The dev install keeps its key and pairing, and both sit on one phone |
| R3 | v2's users | **v4 replaces v2 for everyone,** with a What's New that says to install Kanna v4 on the Mac | An update can't ask first: a v2 user's phone becomes v4 and can't reach their v2 Mac (§2). The alternative is a new record and leaving v2's alone |
| R4 | How a phone release goes with the Mac's | **Its own command, from a Mac tag** | A Mac candidate ships daily if need be; a review takes days. The phone stream's version (§4) lets them move apart |
| R5 | Signing | **Automatic, as v2's:** an Apple Distribution certificate and Xcode's account for the team; the profile from `-allowProvisioningUpdates` | v2 did this; this Mac has no Apple Distribution certificate yet. With cloud signing, the API key alone would do |
| R6 | A reviewer's way in | **A demo on the pairing screen,** the `FixtureBackend` the UI tests use | v2's reviewer signed in to a demo account paired with a review iMac. v4 has no account, and pairing needs a QR scanned within 5 minutes |

- **The demo:** *Try the demo* under *Scan the code* runs the app on a `Store` over `FixtureBackend`, kept beside the live one, which goes on unpaired. Every tab's chip reads *Demo*; its pop-over and the repo sheet end it. Nothing of the demo is kept. Tested by `testTheDemoRunsOnSampleDataAndEnds`.

## 2. From v2 to v4

| | v2 (1.0.0) | v4 |
|---|---|---|
| Reaches the Mac | Firebase account, `wss://relay.kanna.build` | the peer log and iroh, LAN or the user's relay ([link](mobile-link.md)) |
| Account | email and password, in-app deletion | none |
| Data collected (privacy label) | email, user ID, device ID, user content, diagnostics | none |
| Push | FCM, `aps-environment` | none yet ([phone §1](mobile-app.md#1-rules)) |
| Over-the-air updates | Expo Updates, channel `production` | none: only store updates |
| Purchases | `build.kanna.cloud.monthly` planned for 1.1.0, never live | none |
| Photos, Bonjour | photo library string; `_kanna-mobile._tcp` | no photos; `_kanna-phone._udp` |

- **A v2 user who updates** has a phone that can't reach their v2 Mac. v4's first screen is pairing, and What's New says to install Kanna v4 on the Mac.
- **v2's OTA channel:** a v4 binary ignores it. Publish no more v2 OTAs once v4 is on the store.
- **v2's accounts** stay in Firebase `kanna-build`. v4 can't create or delete them, so Guideline 5.1.1(v) no longer applies to the app; the privacy policy has to say how a v2 account is deleted.
- **The draft subscription** in App Store Connect stays unsubmitted; the server notification URLs can stay.

## 3. What the project needs

| Needs | Now | To do |
|---|---|---|
| Bundle ID and team | `dev.kanna.phone`, `EA4J68749Z` | R2: Release config `build.kanna.app`, *Kanna*; Debug stays |
| Distribution signing | Apple Development identities only, on this Mac | R5: an Apple Distribution certificate in the login keychain |
| App record | v2's | none |
| Icon | light, dark, tinted, 1024 px, opaque ([app icon](ios-app-icon.md)) | none |
| Launch screen | `UILaunchScreen: {}` | none |
| Privacy manifest | none | `PrivacyInfo.xcprivacy`: no tracking, no data collected, a reason for each required-reason API the binary imports (§6); Rust's `std` alone calls `stat` and `mach_absolute_time` |
| Usage strings | camera, local network, `_kanna-phone._udp` | none |
| Export compliance | not declared, as v2's wasn't | `ITSAppUsesNonExemptEncryption` *true* in the Info.plist (below) |
| Minimum iOS | 26.0 | the store shows v2's users on older iOS the last version that runs |
| Devices | iPhone, portrait | Apple silicon Mac availability off, as for v2 |

- **Encryption.** v2 only had TLS and called itself exempt. v4 encrypts with its own code: QUIC with TLS 1.3 through rustls, Ed25519 keys, SPAKE2 pairing. All are standard algorithms, used for authentication and the user's own data, which is the mass-market case (5D992.c). App Store Connect's answers: *encryption: yes*, *proprietary: no*, *standard algorithms besides Apple's: yes*. Whether a yearly self-classification report to BIS is owed is the account holder's call.
- **The private API:** iroh's `fast-apple-datapath` is off for iOS, and §6 checks that none of its symbols is left.

## 4. Versions and the Mac

A phone build's version is the Mac tag's: `CFBundleShortVersionString` `X.Y.Z`, `CFBundleVersion` the commit count ([`ios-version.sh`](release.md#versions)). Both are far above v2's (1.0.0, builds up to 4), as the store requires. A build from `v4.2.0-staging.2` is `4.2.0 (C)`, and the App Store's 4.2.0 is that same binary.

What decides whether a phone and a Kanna talk is the **phone stream's version** (`kanna_net::phone::VERSION`, now 1), never the app's ([link §3](mobile-link.md#3-the-phone-stream)). A daemon at D serves phones at D and D−1.

| Phone at P, Kanna at D | Result |
|---|---|
| D = P or P+1 | works |
| D < P | refused, `other_phone_version`: *… update Kanna on this machine* |
| D > P+1 | refused, *… update this phone's app* |

- **The app shows the refusal's words:** the banner reads *Kanna versions don't match* over the daemon's message, and the chip's pop-over gives it in place of *It may be asleep*; the cache stays readable and messages wait. `LiveBackend.dial` passes `other_phone_version` through as it does `revoked` (`Refused.final`). Tested by `testAPhoneTooOldForItsMacSaysToUpdate`.
- **A TestFlight build** speaks its Mac candidate's D, which Kanna Staging runs.
- **An App Store build** must speak a D the production Mac serves; `release-ios.sh` refuses one whose P is above the production tag's.
- **A Mac release that raises D** cuts off phones at D−2: `release.sh --promote` warns when the App Store's phone (its `ios/` tag, §5) would be one.

## 5. The command

```mermaid
flowchart TB
    P["Preflight<br/>tag, Xcode, team, iOS Rust targets,<br/>distribution certificate"] --> W["worktree .worktrees/release-ios<br/>detached at the tag's commit"]
    W --> F["scripts/build-ios-ffi.sh release"]
    F --> A["xcodegen; xcodebuild archive<br/>Release, KANNA_VERSION from the tag"]
    A --> E["xcodebuild -exportArchive<br/>app-store-connect, destination export"]
    E --> C["checks (§6) → verification.txt"]
    C --> D{"--dry-run?"}
    D -->|yes| X["stop: archive, IPA, checks in<br/>target/release-ios/X.Y.Z-C/"]
    D -->|no| Q{"Upload to App Store Connect? [y/N]"}
    Q -->|no| X
    Q -->|yes| U["xcrun altool --upload-app<br/>tag ios/vX.Y.Z-staging.N"]
```

| `scripts/release-ios.sh …` | Does |
|---|---|
| `[--dry-run] [TAG]` | builds at a Mac tag (default: the open version's latest candidate) and uploads after the prompt; `--dry-run` stops before it |
| `--dry-run --at REF TAG` | a rehearsal: builds REF as TAG would be, e.g. a branch before its candidate; `--upload` refuses its output |
| `--upload DIR` | uploads a build already made and checked, after the same prompt |
| `--submitted VERSION` | records that the user submitted that version for the App Store: the tag `ios/vX.Y.Z` |
| `--status` | builds made and uploaded, with tag, build number and stream version |

- **Only the upload sends the app to Apple.** The archive and export fetch profiles with `-allowProvisioningUpdates`, as v2's did, with the API key when it's set and Xcode's account otherwise.
- **A dry run without the distribution certificate** archives and runs the checks that need no signing, and says it skipped export.
- **The tag `ios/vX.Y.Z-staging.N`** marks an upload: the Mac tag, the build number, and `phone: P` in its message. v2's were `mobile-vX.Y.Z-B`.
- **Its own worktree,** so a phone build and a Mac build can run at once.

## 6. Checks before an upload

Each runs on this Mac, stops the release when it fails, and goes in `verification.txt`:

| Check | How |
|---|---|
| The version | `CFBundleShortVersionString` the tag's `X.Y.Z`, `CFBundleVersion` the commit count, above the last `ios/` tag's |
| The app | `build.kanna.app`, *Kanna*, `UIDeviceFamily` `[1]`, `MinimumOSVersion` 26.0 |
| Keys | camera and local network strings, `NSBonjourServices`, `ITSAppUsesNonExemptEncryption` |
| The privacy manifest | in the app, with a reason for each required-reason API the binary imports (`nm -u` against Apple's list) |
| Architectures | `arm64` only, no simulator slice |
| No private API | none of `fast-apple-datapath`'s symbols |
| The icon | `AppIcon` in `Assets.car`, opaque |
| The signature | Apple Distribution; no `get-task-allow`, no `ProvisionedDevices` |
| The stream version | `phone: P` from the source at the tag; for the App Store, served by production (§4) |

## 7. Credentials

v2 kept the App Store Connect API key where `altool` looks by itself, `~/.appstoreconnect/private_keys/AuthKey_KEYID.p8`, and this Mac has one. Its ID and issuer go in `~/.kanna/.env.release.local`, read for these keys only:

| Key | What |
|---|---|
| `ASC_KEY_ID` | the key's ID, as in its file name |
| `ASC_ISSUER_ID` | the team's issuer ID, from App Store Connect → Users and Access → Integrations |

## 8. Who does what

- **Only the user**, on the Apple Developer account: makes the Apple Distribution certificate (Xcode → Settings → Accounts → Manage Certificates), adds internal testers, answers export compliance and the privacy label, edits the listing, submits for review.
- **The planner** offers a phone build when a Mac candidate is out and the user wants one. It never uploads or submits without being told ([AGENTS.md](../../AGENTS.md)).
- **`release-ios.sh`** runs on the MacBook Pro, beside `release.sh`.

## 9. Rejected

- **A new record for v4:** v2's users would keep an app that only reaches v2, and v4 would start with no name, since *Kanna* is v2's.
- **Riding `release.sh --staging`:** every Mac candidate would wait on Apple's upload and processing.
- **A Staging app on the store:** v2 had none either; TestFlight is the record's staging channel, and one app pairs with any Kanna ([link §2](mobile-link.md#2-pairing)).
- **A review Mac and a QR in the notes, as v2's demo account:** a pairing code lasts 5 minutes and pairs once.

## 10. Glossary

| Term | Meaning |
|---|---|
| **App record** | The app in App Store Connect that builds upload to: v2's *Kanna* |
| **TestFlight** | Apple's beta channel for a record's builds; internal testers need no review |
| **Phone stream version** | `phone::VERSION`: what a phone and a daemon check to talk |
| **Required-reason API** | A system call Apple asks an app to give a reason for in its privacy manifest |
| **Export compliance** | The questions on the app's encryption that US export rules ask |
