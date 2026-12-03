# iPhone Release

**Status:** draft, decisions open (§1) · **Builds on:** [Kanna on the phone](mobile-app.md), [link and pairing](mobile-link.md), [release](release.md), [release candidates](release-candidates.md) · **Listing:** [App Store checklist](ios-store-listing.md) · **Why:** the iPhone app only runs from Xcode; nothing takes a commit to a build on the user's phone or in the App Store

`scripts/release-ios.sh` takes a Mac release's commit, archives the iPhone app at it, exports and checks the build on this Mac, and only then, as its last and separate step, uploads it to App Store Connect. Every upload lands in TestFlight first; the App Store gets a build that TestFlight already has, by a submission the user makes. The phone follows the Mac's releases: its builds come from the Mac's tags, never from a commit of their own.

## Contents

1. [Decisions](#1-decisions)
2. [The app on the store](#2-the-app-on-the-store)
3. [Versions and the Mac](#3-versions-and-the-mac)
4. [The command](#4-the-command)
5. [Checks before an upload](#5-checks-before-an-upload)
6. [Credentials](#6-credentials)
7. [Who does what](#7-who-does-what)
8. [Rejected](#8-rejected)
9. [Glossary](#9-glossary)

## 1. Decisions

| | Question | Recommended | Why |
|---|---|---|---|
| R1 | Where first | **TestFlight, internal testing** | Internal testers (people on the team in App Store Connect, up to 100) get a build minutes after it processes, with no review. The App Store also needs the listing, privacy answers, screenshots, a reviewer's way in (§2) and a review of a day or more, and an app that pairs with a Mac nobody can download yet will be asked how a reviewer tries it |
| R2 | Bundle IDs | **`dev.kanna.phone` is the store app, *Kanna*; dev builds become `dev.kanna.phone.dev`, *Kanna Dev*** | As the Mac's channels: production takes the plain ID, and a dev build installs beside it. Costs one thing: the dev install on the iPhone now loses its key and pairs again |
| R3 | How a phone release goes with the Mac's | **Its own command, built from a Mac tag** | A Mac candidate ships daily if need be; an App Store review takes days, and a TestFlight build lasts 90. The phone stream's own version (§3) is what lets them move apart |
| R4 | Signing | **Automatic, with the App Store Connect API key** | The key is needed to upload anyway; with it `xcodebuild` makes the App Store profile, and the Apple Distribution certificate if the key may use cloud signing. No certificate to export or renew by hand |
| R5 | iPhone or iPad | **iPhone only, portrait, iOS 26** | As built (`TARGETED_DEVICE_FAMILY 1`). iPads still run it scaled, and App Review may test it there. *iPhone and iPad apps on Apple silicon Macs* off in App Store Connect: the Mac has Kanna itself |
| R6 | A reviewer's way in | **A demo on the pairing screen,** the `FixtureBackend` the UI tests use | App Review won't pair with a Mac. Only for the App Store, so after R1 |

## 2. The app on the store

What App Store Connect needs from the project, and where each stands:

| Needs | Now | To do |
|---|---|---|
| Bundle ID and team | `dev.kanna.phone`, team `EA4J68749Z`, automatic signing | R2: per-configuration IDs and names in `project.yml` |
| Distribution signing and profile | only Apple Development identities on this Mac | R4: made by the first export with the API key |
| The app record | none | the user makes it, or says to (§7) |
| Icon | light, dark and tinted, 1024 px, opaque ([app icon](ios-app-icon.md)) | none |
| Launch screen | `UILaunchScreen: {}`: blank in the system colour | none |
| Privacy manifest | none | `PrivacyInfo.xcprivacy`: tracking none, data collected none, and a reason for each required-reason API the binary calls; the reasons come from the archive's symbols (§5), and Rust's `std` alone calls `stat` and `mach_absolute_time` |
| Usage strings | camera, local network, `_kanna-phone._udp` | none: there are no notifications yet ([phone §1](mobile-app.md#1-rules)) |
| Export compliance | not declared | `ITSAppUsesNonExemptEncryption` in the Info.plist, and the questionnaire in App Store Connect (below) |
| Minimum iOS | 26.0 (the Rust library builds for 18.0) | none |
| Devices | iPhone, portrait | R5 |

- **Encryption.** The app encrypts with its own code, not only Apple's: iroh's QUIC is TLS 1.3 through rustls, keys are Ed25519 and pairing is SPAKE2, all standard and published algorithms, for authentication and for the user's own data. That's the mass-market case of the US export rules (category 5D992.c). In App Store Connect: *uses encryption: yes*, *proprietary or non-standard: no*, *standard algorithms instead of or as well as Apple's: yes*. Whether a yearly self-classification report to BIS is still owed is the account holder's call; Apple asks for nothing more unless the app is sold in France. The Info.plist key says *yes*, so each build doesn't stop on the question.
- **The private API:** iroh's `fast-apple-datapath` is off for iOS ([phone §5](mobile-app.md#5-what-depends-on-a-real-iphone)), and §5 checks that no symbol of it is left.

## 3. Versions and the Mac

A phone build's version is the Mac tag's: `CFBundleShortVersionString` is `X.Y.Z` and `CFBundleVersion` is the commit count, as [`ios-version.sh`](release.md#versions) does now. A build from `v4.3.0-staging.2` is `4.3.0 (C)`, and the App Store's `4.3.0` is that same build: promoting the Mac candidate rebuilds the Mac app, but the phone's binary is the one already in TestFlight.

What decides whether a phone and a Kanna talk is the **phone stream's version** (`kanna_net::phone::VERSION`, now 1), never the app's version ([link §3](mobile-link.md#3-the-phone-stream)). A daemon at stream version D serves phones at D and D−1.

| Phone at P, Kanna at D | Result |
|---|---|
| D = P or D = P+1 | works |
| D < P | refused, `other_phone_version`: *studio speaks phone stream D: update Kanna on this machine* |
| D > P+1 | refused, the same, ending *update this phone's app* |

The app shows the refusal's words in the connection chip, keeps the cache readable, and queues messages as offline does ([link §5](mobile-link.md#5-offline)). Today `LiveBackend.dial` keeps only a `revoked` refusal and turns every other into *Can't reach*, so a phone that's too old reads as a machine that's asleep: `other_phone_version` has to come through the same way `revoked` does. So:

- **A phone in TestFlight** is built from a Mac candidate's commit: it speaks the candidate's D, which Kanna Staging runs.
- **A phone for the App Store** must speak a D that the production Mac already serves. `release-ios.sh` refuses to offer for the App Store a build whose P is above the production tag's D.
- **A Mac release that raises D** cuts off phones at D−2. `release.sh --promote` will warn when the App Store's phone (recorded in its `ios/` tag, §4) would be cut off, and say to ship the phone first.
- **Raise D last:** a change to the phone stream adds fields where it can ([link §3](mobile-link.md#3-the-phone-stream)).

## 4. The command

```mermaid
flowchart TB
    P["Preflight<br/>tag, Xcode, team, iOS Rust targets;<br/>API key only for export and upload"] --> W["worktree .worktrees/release-ios<br/>detached at the tag's commit"]
    W --> F["scripts/build-ios-ffi.sh release"]
    F --> A["xcodegen; xcodebuild archive<br/>Release, KANNA_VERSION from the tag"]
    A --> E["xcodebuild -exportArchive<br/>app-store-connect, destination export"]
    E --> C["checks (§5) → verification.txt"]
    C --> D{"--dry-run?"}
    D -->|yes| X["stop: archive, IPA, checks in<br/>target/release-ios/X.Y.Z-C/"]
    D -->|no| Q{"Upload to App Store Connect? [y/N]"}
    Q -->|no| X
    Q -->|yes| U["xcrun altool --upload-app<br/>tag ios/vX.Y.Z-staging.N"]
```

| `scripts/release-ios.sh …` | Does |
|---|---|
| `[--dry-run] [TAG]` | builds the phone at a Mac tag (default: the open version's latest candidate) and uploads it after the prompt; `--dry-run` stops before the prompt |
| `--upload DIR` | uploads a build already made and checked, after the same prompt |
| `--status` | the builds made and uploaded, each with its tag, build number and stream version |

- **The upload is the only step that sends anything to Apple's servers,** apart from the export with automatic signing, which fetches the profile and certificate. A dry run with neither the key nor the record goes as far as the archive and the checks that need no IPA, and says so.
- **The tag `ios/vX.Y.Z-staging.N`** marks an upload: which Mac tag, the build number, and `phone: P` in its message. A submission the user makes for the App Store is recorded with `--submitted VERSION`, which tags `ios/vX.Y.Z`; that's what `release.sh --promote` reads (§3).
- **Its own worktree,** so a phone build and a Mac build can run at once. The output, like the Mac's, is in the checkout it's run from.
- **The Mac's release is unchanged** apart from the §3 warning.

## 5. Checks before an upload

Each one runs on this Mac, stops the release when it fails, and is written to `verification.txt`:

| Check | How |
|---|---|
| The version | the built Info.plist's `CFBundleShortVersionString` is the tag's `X.Y.Z`, `CFBundleVersion` the commit count, higher than the last `ios/` tag's |
| The app | `CFBundleIdentifier` is `dev.kanna.phone`, display name *Kanna*, `UIDeviceFamily` `[1]`, `MinimumOSVersion` 26.0 |
| Usage strings and keys | camera and local network strings, `NSBonjourServices`, `ITSAppUsesNonExemptEncryption` |
| The privacy manifest | `PrivacyInfo.xcprivacy` is in the app, and each required-reason API the binary imports (`nm -u`, against Apple's list) has a reason in it |
| The architectures | `lipo -archs` is `arm64`, no simulator slice in any Mach-O |
| No private API | none of `fast-apple-datapath`'s symbols is imported |
| The icon | `AppIcon` is in `Assets.car`, opaque |
| The signature | `codesign --verify --strict`; the entitlements have no `get-task-allow` and the App Store's `beta-reports-active` |
| The stream version | `phone: P` read from the source at the tag, and checked against the production Mac's for an App Store build (§3) |

## 6. Credentials

`~/.kanna/.env.release.local`, read for these keys only, as for the Mac:

| Key | What |
|---|---|
| `ASC_KEY_ID` | the App Store Connect API key's ID |
| `ASC_ISSUER_ID` | the team's issuer ID, on the same page |
| `ASC_KEY_PATH` | the `AuthKey_KEYID.p8` file, readable only by the user, e.g. in `~/.kanna/secrets/` |

The user makes the key in App Store Connect → Users and Access → Integrations → Team Keys, with the **App Manager** role and *Access to Cloud Managed Distribution Certificate* (R4); the `.p8` downloads once. The team (`EA4J68749Z`) is in `project.yml`.

## 7. Who does what

- **Only the user**, on the Apple Developer account: makes the API key; makes the app record (*My Apps → +*, bundle ID `dev.kanna.phone`, SKU, name) or tells an agent to; adds internal testers; answers export compliance and the privacy questions once; submits for review.
- **The planner** offers a phone build when a Mac candidate is out and the user wants one, as for `release.sh --staging` ([AGENTS.md](../../AGENTS.md)). It never uploads, makes the record or submits without being told.
- **`release-ios.sh`** runs on the MacBook Pro, beside `release.sh`.

## 8. Rejected

- **Riding `release.sh --staging`:** every Mac candidate would wait on an Apple upload and its processing, and a phone change would need a Mac candidate.
- **A Staging app on the store** (a second record, `dev.kanna.phone.staging`): TestFlight is the staging channel of the one record, and one app pairs with any Kanna ([link §2](mobile-link.md#2-pairing)).
- **A certificate and profile kept by hand:** one more secret to back up and renew each year.

## 9. Glossary

| Term | Meaning |
|---|---|
| **App record** | The app in App Store Connect that builds upload to; made once |
| **TestFlight** | Apple's beta channel for a record's builds; internal testers need no review |
| **Phone stream version** | `phone::VERSION`: what a phone and a daemon check to talk |
| **Required-reason API** | A system call Apple asks an app to give a reason for in its privacy manifest |
| **Export compliance** | The questions on the app's encryption that US export rules ask, answered in App Store Connect |
