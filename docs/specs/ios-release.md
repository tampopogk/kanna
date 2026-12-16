# iPhone Release

**Status:** built up to a checked archive; nothing uploaded · **Decided:** with the user, 2026-12-03; the staging app, 2026-12-14, installed directly, 2026-12-15 · **Builds on:** [Kanna on the phone](mobile-app.md), [link and pairing](mobile-link.md), [release](release.md), [release candidates](release-candidates.md) · **Listing:** [App Store checklist](ios-store-listing.md) · **Why:** Kanna v2's phone app is on the App Store; v4's native app replaces it there, and nothing yet takes a v4 commit to a build in that record

Kanna v2 shipped a React Native app to the App Store as **Kanna**, `build.kanna.app`, team `EA4J68749Z`: version 1.0.0, build 3 live since 2026-08-17 ([v2's release](https://github.com/tampopogk/kanna2/blob/main/docs/dev/release.md), [its listing](https://github.com/tampopogk/kanna2/blob/main/docs/2026-08-09-mobile-app-store-listing.md)). v4's SwiftUI app ships as the next version of that record, so every v2 install gets it as an update.

The phone has an app per channel, as the Mac does. `scripts/release-ios.sh` takes a Mac release's tag and archives that tag's app at its commit: *Kanna Staging* for a candidate, *Kanna* for a release. It checks the build on this Mac, and only then, as its last and separate step, sends it out: *Kanna Staging* is installed on the phones paired with this Mac, and *Kanna* is uploaded to App Store Connect. `scripts/release.sh` runs it as the last step of `--staging` and `--promote`. An upload lands in TestFlight; the App Store gets a build of *Kanna* that TestFlight already has, by a submission the user makes.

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
| R2 | Bundle IDs | **An app per channel** (below) | v2's record's ID is fixed. Each install keeps its own key, pairing and Kanna Cloud account, and all three sit on one phone |
| R3 | v2's users | **v4 replaces v2 for everyone,** with a What's New that says to install Kanna v4 on the Mac | An update can't ask first: a v2 user's phone becomes v4 and can't reach their v2 Mac (§2). The alternative is a new record and leaving v2's alone |
| R4 | How a phone release goes with the Mac's | **The last step of `release.sh --staging` and `--promote`,** and its own command from a Mac tag | The phone's Kanna Staging follows each candidate as the Mac's does. Neither an install nor an upload waits for a review; a phone step that fails leaves the Mac's release out and says how to run it again |
| R5 | Signing | **Automatic, as v2's:** an Apple Distribution certificate and Xcode's account for the team; the profile from `-allowProvisioningUpdates` | v2 did this; this Mac has no Apple Distribution certificate yet. With cloud signing, the API key alone would do |
| R6 | A reviewer's way in | **A demo on the pairing screen,** the `FixtureBackend` the UI tests use | v2's reviewer signed in to a demo account paired with a review iMac. v4 has no account, and pairing needs a QR scanned within 5 minutes |
| R7 | A staging app | **Yes: *Kanna Staging*, `build.kanna.app.staging`** | Kanna Staging on the Mac signs in to staging's Kanna Cloud Worker, so the phone needs an app that does too ([cloud service §11, item 6](cloud-service.md#11-decisions-for-the-user)). Decided 2026-12-14 |
| R8 | How Kanna Staging reaches the phone | **Installed from this Mac,** signed for development, on each paired phone its profile names | One phone tries candidates, so it needs no App Store Connect record, distribution certificate or wait for Apple. The phone has to be unlocked and on this Mac's network or cable when the candidate is released; TestFlight's internal testing is the way back if a second tester comes. Decided 2026-12-15 |

| App | Bundle ID | Xcode configuration | Kanna Cloud Worker | Built by | Goes to |
|---|---|---|---|---|---|
| Kanna Dev | `build.kanna.app.dev` | Debug | staging's | Xcode | a phone, from Xcode |
| Kanna Staging | `build.kanna.app.staging` | Staging | staging's | a candidate, `vX.Y.Z-staging.N` | the paired phones, from this Mac |
| Kanna | `build.kanna.app` | Release | production's | a release, `vX.Y.Z` | TestFlight, then the App Store |

- **The Worker** is `staging` or `production` in `crates/kanna-build/cloud.json` at the tag's commit, the file the Mac's builds read. An empty one leaves the app without the Kanna Cloud card: production's is empty until its Worker is deployed.
- **Never submitted:** Kanna Staging is signed for development and has no App Store Connect record, so it can't go to TestFlight or the App Store.
- **The build that soaks isn't the build submitted:** *Kanna* is archived from the candidate's commit at the promote, as the Mac's production build is ([release candidates §8](release-candidates.md#8-same-source-two-builds)).
- **The demo:** *Try the demo*, the last button of the first screen (under *Scan the code*, or under *Pair with a code instead* in a build with Kanna Cloud, [cloud pairing §1](cloud-pairing.md#1-what-you-see)), runs the app on a `Store` over `FixtureBackend`, kept beside the live one, which goes on unpaired. Every tab's chip reads *Demo*; its pop-over and the repo sheet end it. Ending it returns to the first screen. Nothing of the demo is kept. Tested by `testTheDemoRunsOnSampleDataAndEnds`.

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
| Bundle ID and team | `dev.kanna.phone`, `EA4J68749Z` | R2: Release config `build.kanna.app`, *Kanna*; Staging config `build.kanna.app.staging`, *Kanna Staging*; Debug `build.kanna.app.dev`, *Kanna Dev* |
| Distribution signing | Apple Development identities only, on this Mac | R5: an Apple Distribution certificate in the login keychain |
| Icon | light, dark, tinted, 1024 px, opaque ([app icon](ios-app-icon.md)) | Kanna Staging's has a STAGING band |
| Launch screen | `UILaunchScreen: {}` | none |
| Privacy manifest | none | `PrivacyInfo.xcprivacy`: no tracking, no data collected, a reason for each required-reason API the binary imports (§6); Rust's `std` alone calls `stat` and `mach_absolute_time` |
| Usage strings | camera, local network, `_kanna-phone._udp` | none |
| Export compliance | not declared, as v2's wasn't | `ITSAppUsesNonExemptEncryption` *true* in the Info.plist (below) |
| Minimum iOS | 26.0 | the store shows v2's users on older iOS the last version that runs |
| Devices | iPhone, portrait | Apple silicon Mac availability off, as for v2 |

- **Encryption.** v2 only had TLS and called itself exempt. v4 encrypts with its own code: QUIC with TLS 1.3 through rustls, Ed25519 keys, SPAKE2 pairing. All are standard algorithms, used for authentication and the user's own data, which is the mass-market case (5D992.c). App Store Connect's answers: *encryption: yes*, *proprietary: no*, *standard algorithms besides Apple's: yes*. Whether a yearly self-classification report to BIS is owed is the account holder's call.
- **The private API:** iroh's `fast-apple-datapath` is off for iOS, and §6 checks that none of its symbols is left.

## 4. Versions and the Mac

A phone build's version is the Mac tag's: `CFBundleShortVersionString` `X.Y.Z`, `CFBundleVersion` the commit count ([`ios-version.sh`](release.md#versions)). Both are far above v2's (1.0.0, builds up to 4), as the store requires. Kanna Staging from `v4.2.0-staging.2` is `4.2.0 (C)`, and Kanna from `v4.2.0` has the same version and build number, since it's the same commit; each app counts its own builds.

What decides whether a phone and a Kanna talk is the **phone stream's version** (`kanna_net::phone::VERSION`, now 1), never the app's ([link §3](mobile-link.md#3-the-phone-stream)). A daemon at D serves phones at D and D−1.

| Phone at P, Kanna at D | Result |
|---|---|
| D = P or P+1 | works |
| D < P | refused, `other_phone_version`: *… update Kanna on this machine* |
| D > P+1 | refused, *… update this phone's app* |

- **The app shows the refusal's words:** the banner reads *Kanna versions don't match* over the daemon's message, and the chip's pop-over gives it in place of *It may be asleep*; the cache stays readable and messages wait. `LiveBackend.dial` passes `other_phone_version` through as it does `revoked` (`Refused.final`). Tested by `testAPhoneTooOldForItsMacSaysToUpdate`.
- **Kanna Staging** speaks its Mac candidate's D, which Kanna Staging on the Mac runs.
- **Kanna** is built from a production tag, so it speaks the D that release serves; `--submitted` refuses a build whose P is above the last production tag's.
- **A Mac release that raises D** cuts off phones at D−2: `release.sh --promote` warns when the App Store's phone (its `ios/submitted/` tag, §5) would be one.

## 5. The command

```mermaid
flowchart TB
    P["Preflight<br/>tag and its app, Xcode, team,<br/>iOS Rust targets, distribution certificate"] --> W["worktree .worktrees/release-ios<br/>detached at the tag's commit"]
    W --> F["scripts/build-ios-ffi.sh release"]
    F --> A["xcodegen; xcodebuild archive<br/>Staging or Release, KANNA_VERSION from the tag,<br/>KANNA_CLOUD from cloud.json"]
    A -->|Kanna| E["xcodebuild -exportArchive<br/>app-store-connect, destination export"]
    A -->|Kanna Staging| C
    E --> C["checks (§6) → verification.txt"]
    C --> D{"--dry-run?"}
    D -->|yes| X["stop: archive and checks in<br/>target/release-ios/TAG-C/"]
    D -->|no| Q{"Install or upload? [y/N]<br/>(--yes: no prompt)"}
    Q -->|no| X
    Q -->|Kanna Staging| I["xcrun devicectl device install app<br/>on each paired phone; tag ios/TAG"]
    Q -->|Kanna| U["xcrun altool --upload-app<br/>tag ios/TAG"]
```

| `scripts/release-ios.sh …` | Does |
|---|---|
| `[--dry-run] [--yes] [TAG]` | builds the tag's app at a Mac tag (default: the open version's latest candidate) and, after the prompt, installs Kanna Staging or uploads Kanna; `--dry-run` stops before it, `--yes` skips the prompt |
| `--dry-run --at REF TAG` | a rehearsal: builds REF as TAG would be, e.g. a branch before its candidate, whether TAG exists yet or not; `--deliver` refuses its output |
| `--deliver DIR [--yes]` | installs or uploads a build already made and checked, after the same prompt: for a phone that was away at the release |
| `--submitted VERSION` | records that the user submitted that version of Kanna for the App Store: the tag `ios/submitted/vX.Y.Z` |
| `--status` | builds made and sent out, with tag, app, build number and stream version, and the versions submitted |

- **The tag picks the app:** a candidate's is Kanna Staging, a release's is Kanna. Nothing else does, so a candidate's commit can't be uploaded as Kanna before it's promoted.
- **From `release.sh`:** `--staging` and `--promote` end with `release-ios.sh --yes TAG`, since running them is the go-ahead; their `--dry-run` ends with `release-ios.sh --dry-run --at COMMIT TAG`. A phone step that fails is a warning naming the command to run again: the Mac's release is already out.
- **Kanna Staging goes to** every paired phone its development profile names, which Xcode's automatic signing fills with the team's registered devices. A phone it can't reach is a warning with the `--deliver` command for later; none reached fails the step.
- **Only the upload sends an app to Apple.** The archive and export fetch profiles with `-allowProvisioningUpdates`, as v2's did, with the API key when it's set and Xcode's account otherwise.
- **A dry run without the distribution certificate** archives and runs the checks that need no signing, and says it skipped export.
- **The tag `ios/TAG`** marks a build sent out (`ios/vX.Y.Z-staging.N` Kanna Staging's first install, `ios/vX.Y.Z` Kanna's upload): the build number, `Phone: P`, the bundle ID and, for an install, the phones in its message. v2's were `mobile-vX.Y.Z-B`.
- **Its own worktree,** so a phone build and a Mac build can run at once.

## 6. Checks before a build goes out

Each runs on this Mac, stops the release when it fails, and goes in `verification.txt`:

| Check | How |
|---|---|
| The version | `CFBundleShortVersionString` the tag's `X.Y.Z`, `CFBundleVersion` the commit count, above the same app's last build out |
| The app | the tag's bundle ID and name (§1), `UIDeviceFamily` `[1]`, `MinimumOSVersion` 26.0 |
| Kanna Cloud | `KannaCloud` is the channel's Worker in `cloud.json` |
| Keys | camera and local network strings, `NSBonjourServices`, `ITSAppUsesNonExemptEncryption` |
| The privacy manifest | in the app, with a reason for each required-reason API the binary imports (`nm -u` against Apple's list) |
| Architectures | `arm64` only, no simulator slice |
| No private API | none of `fast-apple-datapath`'s symbols |
| The icon | the app's own, `AppIcon` or `AppIconStaging`, in `Assets.car` |
| The signature | Kanna: Apple Distribution; no `get-task-allow`, no `ProvisionedDevices`; a profile for the app's bundle ID. Kanna Staging: Apple Development; its own bundle ID's profile, naming a phone paired with this Mac |
| The stream version | `phone: P` from the source at the tag; for the App Store, served by production (§4) |

## 7. Credentials

v2 kept the App Store Connect API key where `altool` looks by itself, `~/.appstoreconnect/private_keys/AuthKey_KEYID.p8`, and this Mac has one. Its ID and issuer go in `~/.kanna/.env.release.local`, read for these keys only:

| Key | What |
|---|---|
| `ASC_KEY_ID` | the key's ID, as in its file name |
| `ASC_ISSUER_ID` | the team's issuer ID, from App Store Connect → Users and Access → Integrations |

## 8. Who does what

Kanna ships through TestFlight from now on. Its first upload waits for these steps, top to bottom. Only the user can do 1–3 and 6–8, on the Apple Developer account; an agent does 4, 5 and 9. Kanna Staging needs none of 1–3 and 6–8: only a phone registered with the team and paired with this Mac, as Jerome's iPhone 15 is.

1. [ ] **Apple Distribution certificate**, on the MacBook Pro. Xcode → Settings… → Accounts → your Apple ID → team EA4J68749Z → Manage Certificates… → **+** → Apple Distribution. Check: `security find-identity -v -p codesigning` lists an "Apple Distribution" identity.
2. [ ] **The API key's ID.** App Store Connect → Users and Access → Integrations → App Store Connect API → Team Keys. Find the key whose ID is in the name of the file in `~/.appstoreconnect/private_keys/` (`AuthKey_ID.p8`), and check that it is active and its access is Admin or App Manager. If it was revoked, generate a new one there with App Manager access, and put its `.p8` in that folder.
3. [ ] **The issuer ID**, shown above the Team Keys table on the same page. Add both to `~/.kanna/.env.release.local`:
   ```
   ASC_KEY_ID=…
   ASC_ISSUER_ID=…
   ```
4. [ ] **A dry run with signing.** `scripts/release-ios.sh --dry-run` builds Kanna Staging from the latest Mac candidate, and `--dry-run --at TAG vX.Y.Z` builds Kanna; every check, the signing ones included, says `ok`.
5. [ ] **A Mac candidate.** `scripts/release.sh --staging` ends by installing Kanna Staging on the paired phones and tags `ios/vX.Y.Z-staging.N`; `--promote` ends by uploading Kanna and tags `ios/vX.Y.Z`. `scripts/release-ios.sh --status` lists what went out before.
6. [ ] **By hand, say "upload" or "install".** For a tag whose phone step failed or predates this, the agent runs `scripts/release-ios.sh TAG` and answers its y/N prompt only then.
7. [ ] **Export compliance, the record's first v4 build only.** App Store Connect → Apps → the app → TestFlight → iOS Builds: the new build shows "Missing Compliance" → **Manage**. Answer: uses encryption, yes; standard algorithms besides Apple's operating system (TLS 1.3 and QUIC through rustls, Ed25519, SPAKE2); not proprietary; mass market, 5D992.c. Builds after this one carry the answer from the Info.plist key ([§3](#3-what-the-project-needs)).
8. [ ] **Internal testers.** Same app → TestFlight → Internal Testing → **+** → a group (e.g. "Kanna team") with automatic distribution on → add your Apple ID; testers must be users in Users and Access. On the iPhone, install TestFlight from the App Store and accept the invitation email.
9. [ ] **The device check.** On Jerome's iPhone 15, the TestFlight build pairs with the Mac and shows the demo from the pairing screen; Kanna Staging, installed from this Mac, signs in to Kanna Cloud's staging Worker.

### The App IDs' group

Only the user can do this, once for each of `build.kanna.app.staging` and `build.kanna.app.dev`:

1. [ ] [Identifiers](https://developer.apple.com/account/resources/identifiers/list) → the App ID → Sign in with Apple → Edit → *Group with an existing primary App ID* → `build.kanna.app`. Outside the group, the app may get another Apple user ID than the Mac's sign-in page, and so an account of its own ([cloud service §5](cloud-service.md#5-apple)).

## 9. Rejected

- **A new record for v4:** v2's users would keep an app that only reaches v2, and v4 would start with no name, since *Kanna* is v2's.
- **One app for candidates and releases** (the first design, 2026-12-03): TestFlight was the one record's staging channel, and the binary that soaked was the binary submitted. It fell to Kanna Cloud: one app signs in to one Worker, so the phone and a Mac on Kanna Staging were on different accounts.
- **Kanna Staging on production's Worker:** [cloud service §11, item 6](cloud-service.md#11-decisions-for-the-user).
- **Kanna Staging through TestFlight's internal testing** (built 2026-12-14, with `testFlightInternalTestingOnly`): it reaches a phone anywhere and updates by itself, for a second App Store Connect record and Apple's processing wait at each candidate. Dropped while one phone tries candidates (R8).
- **A review Mac and a QR in the notes, as v2's demo account:** a pairing code lasts 5 minutes and pairs once.

## 10. Glossary

| Term | Meaning |
|---|---|
| **App record** | The app in App Store Connect that builds upload to: v2's *Kanna* |
| **TestFlight** | Apple's beta channel for a record's builds; internal testers need no review |
| **Internal testers** | Up to 100 members of the App Store Connect team |
| **Paired phone** | An iPhone this Mac's Xcode has paired with (`xcrun devicectl list devices`), by cable or on its network |
| **Phone stream version** | `phone::VERSION`: what a phone and a daemon check to talk |
| **Required-reason API** | A system call Apple asks an app to give a reason for in its privacy manifest |
| **Export compliance** | The questions on the app's encryption that US export rules ask |
