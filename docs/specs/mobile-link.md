# Phone: Link and Pairing

**Status:** built, on the LAN ([slice 1](mobile-app.md#9-build-order)), with more than one machine ([slice 3](mobile-machines.md#3-the-link-moves)) and away from the LAN ([slice A](mobile-app.md#9-build-order)); connecting as a state of its own (§5) · **Tested:** the link's states by `kanna-net`'s `link_state` unit tests, e2e `phone_link` (a daemon stopped for 4 s, then one that's gone), `FlowTests` `testAMachineSlowToAnswerSaysConnectingNotOffline` and `testAMachineThatIsGoneSaysOfflineOnceTheDialFails` · **Part of:** [Kanna on the phone](mobile-app.md) · **Builds on:** [identity and pairing](machine-identity.md), [one link per machine](machine-links.md), [remote terminals §3](remote-terminals.md#3-your-relay)

How a phone becomes yours and reaches your machines. It signs in to your Kanna Cloud account ([signing in pairs your devices §7](cloud-pairing.md#7-the-phone), proposed), or it pairs once, with any one machine, and from then on can reach any of them, though it holds one link at a time, to the current repo's planner machine: on the LAN directly, away through your relay, moving to a direct path when one opens. This holds no account and needs no server of Kanna's, as for [your machines](machines.md#1-rules).

## Contents

1. [A phone in the peer log](#1-a-phone-in-the-peer-log)
2. [Pairing](#2-pairing)
3. [The phone stream](#3-the-phone-stream)
4. [The path](#4-the-path)
5. [Connected, connecting, offline](#5-connected-connecting-offline)
6. [Rejected](#6-rejected)

## 1. A phone in the peer log

A phone has its own Ed25519 device key, which is its iroh endpoint, and an `add` in the signed log with `role: "phone"`. An entry with no role is a machine, so nothing already in a log changes.

| A `phone` entry | Rule |
|---|---|
| Is dialed | never: the phone dials out. `View::machines()` leaves phones out, so sync, grants, runners, takeover and the app's links never see one |
| Signs an `add` | invalid: only machines add |
| Signs a `revoke` | valid only of its own key: *Forget this phone* |
| Is revoked | by any machine, with no gesture, as for a machine; its streams end at once |
| Named | `iphone-3f9a`, from its key, since [a name can't come back with another key](machine-identity.md#3-the-peer-log), even a revoked one, and a phone that pairs again has a new key |
| Shows | under Phones in `kanna machine list` and the Mac's Machines tab, with Revoke |

- **The key** is in the Keychain, `WhenPasscodeSetThisDeviceOnly`, so it needs the phone unlocked and never goes to a backup. The Secure Enclave doesn't hold Ed25519.
- **A key left by a deleted app:** the Keychain outlives the app. A first launch that finds a key checks the log on connecting, and on `revoked` makes a new one and starts at pairing.
- **The phone keeps the log,** which it gets at pairing and swaps on each hello, and checks it with `kanna-net` as any machine does. That's how it knows your machines and their addresses and relay.
- **The domain stays `kanna/machines/1`:** `role` is a new field in an entry's signed body. A new domain would make every machine pair again.
- **The relay token** isn't in the log. The phone gets it sealed in the pairing handoff and again in `hello` ([remote terminals §3](remote-terminals.md#3-your-relay)). It's one shared token, so revoking a lost phone should go with rotating it; `kanna machine revoke` says so.

## 2. Pairing

The Mac shows the code, since the phone has the camera. The code travels in a QR, never typed. The proof is [the same SPAKE2 exchange](machine-identity.md#2-pairing); only who makes the secret and who dials change.

```mermaid
sequenceDiagram
    participant M as Kanna.app and daemon (A)
    participant P as phone (B)
    M->>M: Machines tab, Pair a phone: makes a code (5 min, 3 tries, one use)
    M-->>P: QR: code, the Mac's key, its addresses
    P->>P: makes its device key
    P->>M: dials the key, pair stream {joining: true}
    M->>P: hello_a
    P-->>M: hello_b {role: phone} and its SPAKE2 message
    M->>P: A's SPAKE2 message, A's proof
    P-->>M: B's proof
    M->>M: Add iphone-3f9a to your machines? (a gesture)
    M->>P: the log with A's signed add, and the relay token, sealed
    P-->>M: ok
    M->>M: the log goes to every other machine
```

- **The relay stays out of the QR.** A shared-token relay turns away a phone with no token, so its URL alone is no use, and a token in the QR could be read by any camera that sees the screen. It would cost size too: at level L a QR with four addresses is 53 modules today, 57 with the URL and 65 with the URL and token, on a code people scan from across a desk.
- **So pairing needs a direct path to the machine:** the same LAN, or an address the phone can reach. The relay starts working once the handoff has given the phone its token.
- **Local Network is asked for on the pairing screen,** before Scan can be tapped, by a short `NWBrowser`. Asked at Scan, its prompt came up with the camera's and was lost, and the first dial failed.
- **Sealed** means the PAKE key's MAC over the payload, which travels inside iroh's encrypted stream.
- **Who opens the stream** is now separate from who speaks first: with `joining`, the dialer is B. The code is 128 random bits, since nobody types it.
- **`kanna phone pair`** shows the same QR in a terminal, for a Linux machine you're logged in to. Adding still takes a gesture in a Kanna.app, so a machine with no app refuses (`gesture_required`).
- **The gesture stays on the Mac.** The phone waits on *Confirm on the Mac*.
- **Sign in instead:** the pairing screen leads with Sign in with Apple and GitHub; a phone that signs in needs no code, no relay token and no direct path ([signing in pairs your devices §7](cloud-pairing.md#7-the-phone)).
- **Pair with another machine,** at the foot of the repo sheet, forgets this machine, its chat and the key, and goes back to pairing. Revoking from the Mac does the same to a phone when it next dials.
- **One log per install:** dev, staging and production Kannas are separate logs ([build channels](build-channels.md)), and an install pairs with one of them. The store's *Kanna* pairs with whichever the user runs, Staging included, and *Kanna Dev* installs beside it for a dev Kanna ([iPhone release](ios-release.md#1-decisions)).

Mockup of the Mac's side: `#pair-mac` in [`mobile.html`](../../references/mockups/mobile.html).

## 3. The phone stream

A new stream kind, `phone`, opened by a key with the `phone` role. It stays out of `KINDS`, which `machine ping` opens on every machine. A phone's key may open no other kind, and a machine's or app's key may not open this one. That check is at the stream's header, like `sync`'s, and matters because a phone has no certificate, the mark that today tells an app from a daemon.

- **Why its own kind:** the phone needs a dozen requests, not the app link's terminals, layouts and `send`.
- **Its bytes** are JSON lines: `{id, cmd, args}` answered by `{id, ok, …}`, and notices with no `id` that the daemon pushes while the stream is open.
- **Its own version:** the header carries `phone: N` in place of the [one protocol per build](machine-versions.md#2-protocols). A phone updates through the App Store, later than a Mac and out of step with it, so a Mac update mustn't make the phone Incompatible. The stream changes by adding fields, which both sides ignore when they don't know them. A breaking change raises N; a daemon serves its last two, and the phone says which side to update.

| Request | Does | Spec |
|---|---|---|
| `hello` | The machine's name, every project with its planner machine, your machines' keys and addresses, the log, the relay and its token. A machine with no relay leaves out both, and the phone keeps the ones it has | [Machines and Stats §3](mobile-machines.md#3-the-link-moves) |
| `chat.read {repo, after}`, `chat.send`, `chat.choose` | The conversation | [chat §3](mobile-chat.md#3-the-conversation) |
| `chat.answer {repo, id, seq, answers}`, `task.answer {task, id, seq, answers}` | Answer an agent's question dialog | [questions §7](mobile-questions.md#7-wire-and-store) |
| `machines {repo}` | The repo's machines | [Machines and Stats §6](mobile-machines.md#6-machines) |
| `planner.move {repo, machine}` | Sets the planner machine | [Machines and Stats §4](mobile-machines.md#4-moving-the-planner) |
| `tasks.list {repo}`, `task.read {task}`, `task.send {task, id, text}`, `task.pick {task, desk, room?}` | The Shelf | [Shelf](mobile-shelf.md) |
| `stats {repo}` | The [same reply](stats.md#4-adding-a-metric) as `kanna stats --json` | |
| `quiz.map`, `quiz.rounds`, `quiz.answer`, `quiz.ahead` | The Quiz tab | [quiz §2](mobile-quiz.md#2-the-stream) |

Notices: `chat {repo, item}`, `planner {repo, status, since}`, `tasks {repo}`, `projects`, `quiz {repo}`.

- **`repo` is a project's identity** (`url:host/path`, [links §4](machine-links.md#4-projects-desks-and-claims)); each daemon turns it into its own clone's path.

## 4. The path

```mermaid
flowchart TD
    O["the app comes to the front"] --> E["iroh endpoint, your relay from the log"]
    E --> L["dial the planner machine: last good address,<br/>the log's, NWBrowser's"]
    L -->|"answers"| D["Direct · LAN"]
    L -->|"no answer"| R["through the relay: Relayed"]
    R -->|"hole punch works"| I["Direct · internet"]
    R -->|"no relay, or machine away"| F["Offline"]
    L -.->|"no answer in 20 s"| F
    D & I & R -->|"network changes"| L
```

- **One link, to the planner machine.** `hello` lists your projects and each one's planner machine, from the [project records](mobile-machines.md#1-the-project-record). Switching to a repo on another planner machine moves the link. If it can't be reached, the phone dials the other machines in the log only for the Machines tab, so you can *Run the planner here* ([chat §1](mobile-chat.md#1-the-planner-machine)).
- **The endpoint lives as long as the app.** Going to the background closes nothing: iOS freezes the process, and its relay connection and QUIC connection survive a short absence. Rebuilding them is what cost a return 12 s on cellular ([measured](../../references/prototypes/phone-probe/README.md#timed-and-fixed)): TCP, TLS, relay auth and QUIC through the relay, each several round trips of a link that takes seconds to wake.
- **Coming back within 25 s** asks the kept link for `hello`, under the QUIC idle limit of 30 s. An answer within 3 s means it's alive; meanwhile the link is *connecting* (§5), since nothing yet says the link outlived the absence. No answer drops the link and dials, still connecting.
- **Coming back later** drops the link without asking, since the Mac has timed it out, and dials on the same endpoint, keeping the relay connection if it survived. Either way the app reads from the last `seq` and shows the cache until then. Nothing runs in the background: this is what iOS allows without push.
- **The direct path can come and go.** A carrier link that goes quiet loses it after iroh's 15 s path idle limit, and iroh tries again about every 60 s. The link stays up on the relay and the chip says so.
- **Names resolve through the OS.** The phone's endpoint uses `getaddrinfo`, not iroh's own DNS client, whose queries to the carrier's nameservers timed out where the system answered from its cache in 2 ms.
- **LAN first, with no multicast.** Raw multicast takes an Apple entitlement, so the phone dials the last good address, the log's `addrs` and what `NWBrowser` finds, under `NSBonjourServices` and `NSLocalNetworkUsageDescription`.
- **A Bonjour service of our own.** Each daemon publishes `_kanna-phone._udp`, its port and, as the instance name, its key in lowercase base32. iroh's `_kanna._udp` records can be listed but [never resolve](../../references/prototypes/phone-probe/README.md#results), on an iPhone or a Mac. On macOS the daemon registers with the system's `DNSServiceRegister`: a responder of its own, as `mdns-sd` runs, isn't seen even by the same Mac. On Linux, where no responder can be counted on, it uses `mdns-sd`. Bonjour only finds the address; the link is iroh's.
- **Relay second.** The endpoint uses the relay in the log, with an empty relay map otherwise, as every Kanna endpoint does. A phone reaches `https://relay.kanna.build:8444` like any machine ([remote terminals §3](remote-terminals.md#3-your-relay)); nothing on the relay changes. A chat message is small enough that a relay's 320 ms from Japan doesn't matter, so the phone never needs a relay of its own.
- **Direct whenever it can.** iroh moves a connection to a direct path by itself; `NWPathMonitor` tells it the network changed. A machine's last good address is only ever a direct one: the relay isn't an address to dial.
- **The chip** reads `path(key)` for the planner machine ([links §5](machine-links.md#5-paths-the-machines-tab-and-offline)), and `NWPathMonitor` tells *no network* from *machine asleep*.

## 5. Connected, connecting, offline

The planner machine is in one of three states on the phone. Coming back to the front used to read *Offline* for the seconds a redial took; offline now means the phone knows it can't reach it.

![Connecting: the chip at once; after 1.5 s the banner, and a message waiting to be sent. The pop-over. The Machines tab. Offline once the dial failed](mobile-connecting.png)

```mermaid
stateDiagram-v2
    [*] --> Connecting: launch
    Connecting --> Connected: it answers
    Connecting --> Offline: the dial fails, or 20 s pass
    Connected --> Connecting: coming back, a lost link, another repo's planner
    Offline --> Connecting: coming back, a network change, another repo's planner
    Offline --> Connected: a retry gets through
    Connected --> Offline: no network
    Connecting --> Offline: no network
```

| State | Means | The chip | Elsewhere |
|---|---|---|---|
| Connected | The planner machine answered on this link | *Direct · LAN*, *Direct · internet*, *Relayed* | Live |
| Connecting | A dial is under way and hasn't answered or failed | *Connecting…* | After 1.5 s: a grey banner, *Connecting to studio*, and *As of 9:12* under the repo's name |
| Offline | The dial failed, took 20 s, or the phone has no network | *Offline* | The red banner, *Can't reach studio · Last seen 9:12*, or *No network* |

- **One state machine,** `kanna_net::link_state`, the same code on the phone (through `kanna_phone_link`) and in `tools/phone-client watch`, so e2e runs what the phone runs. It takes events with the time (`dial`, `retry`, `answered`, `failed`, `tick`, `network_down`, `network_up`) and keeps no clock of its own.
- **Connecting** starts on launch, on coming back, on a lost link, on a network change from no network, and on a move to another repo's planner machine. A dial while connecting keeps its deadline, so a revive that fails over to a fresh dial doesn't start the 20 s again.
- **Twenty seconds,** because the slowest return on cellular measured 12.6 s ([phone probe](../../references/prototypes/phone-probe/README.md#timed-and-fixed)), and a dial to one address gives up at 10 s (`DIAL`). A dial that fails sooner, as one to a machine that's gone does, says offline then: that's known.
- **The planner machine's own dial decides it.** When that fails, the chip says *Offline* at once, while the phone goes on to dial your other machines for the Machines tab ([Machines §3](mobile-machines.md#3-the-link-moves)); those dials, up to 10 s each, aren't waited for.
- **Retries while offline stay offline:** every 3 s the phone dials again, and the chip says *Offline* until one gets through. A real outage reads as one, with when it was last seen, and doesn't flicker.
- **No network** is offline at once: `NWPathMonitor` says so, and a dial can't change it until the network is back.
- **Last seen** is the planner machine's last answer, kept per machine across launches, so a repo whose planner is elsewhere doesn't borrow another machine's time.
- **The banner waits 1.5 s,** so a return that answers in half a second changes the chip and nothing else.
- **Every place reads the one state:** the chip and its pop-over, the line under the repo's name, the banners on Chat, Shelf, a task's page, Stats, Quiz and Machines, the repo list's row for the current planner machine, and each machine's row and page (the planner machine's is the link's; others read *Connecting…* until the first answer).

What the phone shows and does without a live link:

| | Connecting | Offline |
|---|---|---|
| Reads | The app's own store (SwiftData): the chat, the Shelf, a task's page, Stats, the map, Machines, as last had, not emptied | The same, with *last seen 9:12* |
| A message | Queues, *Sends once connected*, and goes when it answers | Queues, *Sends when studio is back*; after 24 hours *A day old, not sent*, with Discard and Keep waiting |
| An answer to a question | Off until connected | Off |
| Pick, Quiz me, a new round | Off, *Once connected* | Off, *Needs its machine* |
| A round on the phone | Plays; answers wait | Plays; answers wait, with no day limit ([quiz §2](mobile-quiz.md#2-the-stream)) |
| The planner's line | Its last status; *Planner · connecting* after 1.5 s | *Planner · last seen 9:12* |

Mockup, with the state machine to step through: [`mobile-connecting.html`](../../references/mockups/mobile-connecting.html).

- **Messages queue on the phone** with a UUID chosen when written, so sending twice can't deliver twice. The planner machine being reachable with no planner isn't offline ([chat §4](mobile-chat.md#4-a-planner-with-no-window)).
- **Pick stays off,** since it depends on what the Desk holds now.

## 6. Rejected

- **A link to every machine,** as Kanna.app has (before): it only saved a hop for live task status, which the planner machine can fetch with `machine call`. A phone sends no keystrokes, so the hop that [Machines rejected for the app](machines.md#12-rejected) costs it nothing.
- **A relay only Kanna Cloud provides:** the phone away from the LAN would need an account. Your own relay does the job, free.
- **Background connections:** iOS doesn't keep them. Push comes later, [through Cloud's directory](kanna-cloud.md#7-directory-and-relays).
- **The phone showing the code and the Mac scanning:** the Mac may have no camera, and typing a code on a phone is what the QR replaces.
- **A signing role:** a stolen phone adding a machine is the one thing a narrow role must rule out.
