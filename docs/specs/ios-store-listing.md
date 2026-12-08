# iPhone App Store Listing

**Status:** for the user to fill in · **Part of:** [iPhone release](ios-release.md) · **Why:** v4 updates v2's record, *Kanna* (`build.kanna.app`), and most of v2's listing describes an app v4 no longer is: an account, Firebase, push

Tick each box as it's done. v2's answers are from [its listing](https://github.com/tampopogk/kanna2/blob/main/docs/2026-08-09-mobile-app-store-listing.md) and [privacy label](https://github.com/tampopogk/kanna2/blob/main/docs/2026-08-08-mobile-app-privacy-label.md); the user owns every word.

## 1. Before the first TestFlight build

- [ ] **Apple Distribution certificate** in this Mac's login keychain (Xcode → Settings → Accounts → team → Manage Certificates → +)
- [ ] **API key's ID and issuer** in `~/.kanna/.env.release.local` ([release §7](ios-release.md#7-credentials)); the `.p8` is already in `~/.appstoreconnect/private_keys/`
- [ ] **Internal testers:** the user's Apple ID, under TestFlight → Internal Testing
- [ ] **Export compliance** answered for the first build: encryption yes, standard algorithms besides Apple's ([release §3](ios-release.md#3-what-the-project-needs)); later builds carry it in the Info.plist

## 2. The listing (a new version, 4.x)

| Field | v2 | v4 |
|---|---|---|
| Name | *Kanna* | keep |
| Subtitle | *Coding agents from your phone* | keep |
| Category | Developer Tools; Productivity | keep |
| Promotional text | v2's | *Talk to your repo's planning agent from anywhere. Read and steer its tasks, check your machines, and learn your code a round at a time.* |
| Description | v2's: account, relay, terminals | below |
| Keywords | `developer,terminal,coding,agent,git,tasks,remote,workflow,devtools,ssh,repo,build` | drop `terminal,ssh,remote`; add `planner,quiz,shelf` |
| Support, marketing, privacy URLs | `https://kanna.build/support/`, `https://kanna.build`, `https://kanna.build/privacy/` | keep; the privacy page rewritten (§4) |
| Copyright | `2026 Tampopo LLC` | keep |
| Age rating | 4+ | answer again: nothing changed |
| What's New | | *Kanna 4 is a new app for Kanna 4 on the Mac. Install Kanna 4 from kanna.build, then pair this phone by scanning the code it shows. Kanna 2 Macs are no longer supported.* |

**Description**, a start:

> Kanna on the iPhone is a companion to Kanna for Mac. Pair it once with a QR code, and chat with your repo's planning agent from wherever you are: ask what's going on, have it start work, answer its questions.
>
> • Chat with the planner of each repo
> • The Shelf: read your tasks, message them, pick one to the Desk
> • Stats and Machines: how your repo and your Macs are doing
> • Quiz: rounds of questions on your own code, and a map of what you know
>
> The phone connects straight to your own machines, on your network or through your own relay. There is no account, and nothing goes through a server of ours.
>
> Requires Kanna 4 for Mac.

## 3. Screenshots

- [ ] **6.9" iPhone** (1320 × 2868), 3 to 10, replacing v2's
- [ ] From the demo (R6) or a fixture run, never a real repo's private code
- [ ] Chat with a code card, the Shelf, a task, Machines and Stats, the quiz map, pairing

## 4. App privacy

- [ ] **Data collection** changes from v2's *Yes* (email, user ID, device ID, user content, diagnostics) to **No, we do not collect data**: chat, tasks and code go between the phone and the user's own machines, through the user's own relay; no account, analytics, crash reporting or push
- [ ] **Tracking:** none
- [ ] **Privacy policy page** says what v4 collects (nothing) and how a v2 account in Firebase is deleted
- [ ] The privacy manifest says the same ([release §6](ios-release.md#6-checks-before-an-upload))

## 5. App Review

- [ ] **Sign-in required:** off; v2's demo account `kanna.apple@…` and the review iMac are no longer used
- [ ] **Review notes,** replacing v2's:

> Kanna for iPhone is a companion to Kanna for Mac (kanna.build) and does nothing alone. It pairs with the user's own Mac by scanning a QR code the Mac shows, then talks to that Mac directly over the local network or the user's own relay. There is no account. This version replaces our earlier app, which signed in to our server; that server is no longer used.
>
> To try it without a Mac, tap **Try the demo** on the first screen: the whole app runs on sample data. Pairing with a real Mac is in the attached video. Local Network access is how the phone finds the user's Mac.

- [ ] **The demo** built (R6), on the pairing screen, marked as a demo in every tab
- [ ] **A video** of pairing a real Mac and chatting
- [ ] **Contact:** name, phone, `support@tampopomyoko.com`

## 6. Each version

- [ ] **What's New** from the Mac release's notes, cut to what the phone changed
- [ ] **The build** chosen from TestFlight, tried on the user's iPhone first
- [ ] **The stream version** check passed for the App Store ([release §4](ios-release.md#4-versions-and-the-mac))
- [ ] **Release manually** after approval, with a Mac release that serves it
