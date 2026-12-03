# iPhone App Store Listing

**Status:** for the user to fill in · **Part of:** [iPhone release](ios-release.md) · **Why:** App Store Connect asks for these once per app, and some again per version; TestFlight internal testing needs only the first section

Tick each box as it's done. Suggested text is a start; the user owns every word.

## 1. Before the first TestFlight build

- [ ] **API key** made and its three values in `~/.kanna/.env.release.local` ([release §6](ios-release.md#6-credentials))
- [ ] **App record** made: platform iOS, bundle ID `dev.kanna.phone`, SKU (e.g. `kanna-phone`), primary language
- [ ] **Name** free on the store: *Kanna* is taken by anyone first; the fallback is a subtitle-style name such as *Kanna: Agent Desk* (30 characters at most)
- [ ] **Export compliance** answered: uses encryption, standard algorithms, not only Apple's ([release §2](ios-release.md#2-the-app-on-the-store))
- [ ] **Internal testers** added under TestFlight → Internal Testing: the user's own Apple ID at least
- [ ] **iPhone and iPad apps on Apple silicon Macs** turned off under Pricing and Availability

## 2. The listing

| Field | Limit | Suggested |
|---|---|---|
| Name | 30 | *Kanna* |
| Subtitle | 30 | *Your coding agents, in pocket* |
| Category | | Developer Tools; second: Productivity |
| Promotional text | 170 | *Talk to your repo's planning agent from anywhere. Read and steer its tasks, check your machines, and learn your code a round at a time.* |
| Description | 4000 | below |
| Keywords | 100 | `agents,coding,claude,codex,terminal,developer,git,tasks,planner,mac` |
| Support URL | | `https://kanna.build/support`, a page that has to exist |
| Marketing URL | | `https://kanna.build` |
| Privacy policy URL | | required; a page that says the app collects nothing (§4) |
| Copyright | | `2026 Jeremy Hale` |
| Age rating | | every answer *none*; unrestricted web access *no* |

**Description**, a start:

> Kanna on the iPhone is a companion to Kanna for Mac. Pair it once with a QR code, and chat with your repo's planning agent from wherever you are: ask what's going on, have it start work, answer its questions.
>
> • Chat with the planner of each repo, one at a time
> • The Shelf: read your tasks, message them, pick one to the Desk
> • Stats and Machines: how your repo and your Macs are doing
> • Quiz: rounds of questions on your own code, and a map of what you know
>
> The phone connects straight to your own machines, on your network or through your own relay. Nothing goes through a server of ours, and there is no account.
>
> Requires Kanna for Mac.

## 3. Screenshots

- [ ] **6.9" iPhone** (1320 × 2868), 3 to 10, required; Apple scales them for smaller iPhones
- [ ] Taken from the demo (R6) or a fixture run, never a real repo's private code
- [ ] Suggested set: chat with a code card, the Shelf, a task's page, Machines and Stats, the quiz map, pairing
- [ ] No iPad screenshots: the app is iPhone only

## 4. App privacy

- [ ] **Data collection:** *No, we do not collect data from this app.* The chat, tasks and code go between the phone and the user's own machines; the relay is the user's own; there's no analytics, crash reporting or account
- [ ] **Tracking:** none
- [ ] The privacy manifest says the same ([release §5](ios-release.md#5-checks-before-an-upload))

## 5. App Review

- [ ] **Sign-in required:** no; there is no account
- [ ] **Review notes:** say what the app needs and how to try it without that:

> Kanna for iPhone is a companion to Kanna for Mac and does nothing alone: it pairs with the user's own Mac by scanning a QR code the Mac shows, then talks to that Mac directly over the local network or the user's own relay.
>
> To try it without a Mac, tap **Try the demo** on the first screen. The demo runs the whole app on sample data: chat with a planner, the Shelf, Stats, Machines and the Quiz. Pairing is shown in the attached video.

- [ ] **The demo** built (R6), reachable from the pairing screen, and marked as a demo in every tab
- [ ] **A video** of pairing a real Mac and chatting, attached to the notes
- [ ] **Contact** name, phone and email for the reviewer

## 6. Each version

- [ ] **What's new**, from the Mac release's notes, cut to what the phone changed
- [ ] **The build** chosen from TestFlight, one already tested on the user's iPhone
- [ ] **The stream version** check of `release-ios.sh` passed for the App Store ([release §3](ios-release.md#3-versions-and-the-mac))
- [ ] **Release:** manually after approval, so it goes out with a Mac release that serves it
