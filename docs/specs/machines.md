# Your Machines

**Status:** planned · **Parts:** [identity and pairing](machine-identity.md), [tasks across machines](machine-tasks.md), [the Desk across machines](machines-app.md), [one link per machine](machine-links.md), [setting up a Linux machine](machine-setup.md), [agent sign-in](agent-sign-in.md), [build order](machines-build-order.md) · **Builds on:** [architecture](architecture.md), [app link](app-link.md), [the app and the Desk](app-desk.md), [Shelf runners](shelf-runners.md) · **Built on by:** [Kanna Cloud](kanna-cloud.md) · **Research:** [fleet](../research/fleet.md)

**Your machines** are the machines your daemons trust: paired by code, listed in your signed peer log, connected over iroh, sharing your Shelf and passing tasks between them. A MacBook Pro is usually the client; a Mac mini at home, a Linux box, or a VM Kanna Cloud made for you runs tasks too. Once a machine has joined, it's a peer like any other, whoever runs it. Kanna develops any project, not only Kanna.

It's free and open source, with no account and no server of Kanna's: on the LAN, and from away through a relay of your own or an address you give. [Kanna Cloud](kanna-cloud.md) is Kanna's paid service that runs tasks on Kanna's infrastructure; nothing it runs ever joins your machines.

**The first milestone** is your machines on the LAN, reached from away through your own relay or a fixed address. All of them are yours, so it needs no isolation between users.

## Contents

1. [Rules](#1-rules)
2. [Machines and roles](#2-machines-and-roles)
3. [Reach: LAN first, relay second](#3-reach-lan-first-relay-second)
4. [Identity and pairing](#4-identity-and-pairing)
5. [The app link over the network](#5-the-app-link-over-the-network)
6. [One app, several machines](#6-one-app-several-machines)
7. [Terminals and panes](#7-terminals-and-panes)
8. [Where tasks run](#8-where-tasks-run)
9. [Server setup and versions](#9-server-setup-and-versions)
10. [Build order](#10-build-order)
11. [Open questions](#11-open-questions)
12. [Rejected](#12-rejected)
13. [Glossary](#13-glossary)

## 1. Rules

- **You work on projects, not machines.** Kanna decides where a task runs (§2). The app shows a machine only where it matters: a slow path, an offline machine, the Machines tab.
- **LAN first.** Machines connect directly whenever they can. A relay is only for when you're away or the LAN fails, and the app shows which path each machine is on.
- **Free and complete on its own.** Everything here, your own relay included, is open source and needs no account. Trust never depends on an account or a server.
- **Yours alone.** Every machine in your peer log runs only your work, so the boundary is the peer log, not a sandbox between users. Who runs a machine changes only how far you trust it ([Cloud §10](kanna-cloud.md#10-threat-model) for a VM Kanna runs).
- **End to end.** A relay carries only ciphertext and can't add a device.
- **Every daemon can send and receive tasks**, Macs included, at a boundary: not started, or stopped at a turn's end.
- **One protocol per build.** Daemons and apps of different releases work together while their protocol is the same; when it isn't, the Machines tab shows the machine as Incompatible and says which side to update.
- **Bring your own key.** Agents run on your own Claude or Codex subscription or API key. An account is added once and every machine can use it ([agent sign-in](agent-sign-in.md)).

## 2. Machines and roles

Every machine runs the same daemon and keeper. They differ in what each is for, which you say with placement preferences; matching tasks to machines by capability is [Kanna Cloud's](kanna-cloud.md#7-directory-and-relays).

```mermaid
flowchart LR
    subgraph LAN["your LAN"]
        subgraph MBP["MacBook Pro · mbp"]
            APP["Kanna.app"] --- LD["daemon + keeper<br/>local projects"]
        end
        LX["your Linux machines or VMs<br/>daemon + keeper<br/>runners · repos"]
        MAC["your other Macs<br/>daemon from launchd<br/>Mac tasks"]
    end
    RELAY["your own iroh-relay<br/>(optional, e.g. a small cloud VM)"]
    APP <==>|"direct"| LX & MAC
    APP -.->|"away: relayed"| RELAY -.- LX
    classDef kanna fill:#2f6f4f,stroke:#6fcf97,color:#ffffff
    classDef os fill:#4a4a55,stroke:#9a9aa8,color:#ffffff
    class APP,LD,LX,MAC kanna
    class RELAY os
```

| Machine | Role | Peer |
|---|---|---|
| `mbp` | the client; still a Kanna machine for local projects | yes |
| your Linux machines | run tasks: a box under the desk, a VM on it, a rented server | yes ([setup](machine-setup.md)) |
| your other Macs | run tasks that need macOS, whole | yes |
| your relay | an `iroh-relay` at a stable address, for reach from away | no |

**Placement: where work goes.**

- **Placement is a policy, not a place.** By default, any machine with free slots asks for the oldest waiting task, so a mini and ten Linux boxes share one Shelf without a scheduler ([tasks §2](machine-tasks.md#2-owners-and-grants)). Preferences narrow who asks (e2e on the mini, this project's agents on those machines).
- **A task runs whole on one machine.** A task that needs macOS goes to a Mac by preference.
- **Taking a task to the Desk doesn't move it.** It stays where it runs and is shown over the link.

## 3. Reach: LAN first, relay second

Networking is built into the daemon with **[iroh](https://github.com/n0-computer/iroh)** (Rust). An iroh endpoint *is* an Ed25519 key: you dial a key, not an address.

1. **On the LAN:** machines find each other with iroh's local discovery and connect directly at wire speed.
2. **Away, with your relay:** a relay is iroh's meeting point for hole punching. iroh connects directly through NAT when it can, and otherwise sends the traffic through the relay, which forwards QUIC it can't read. You run `iroh-relay` on any machine with a stable address and name it in your machines' settings.
3. **Away, through Kanna Cloud:** machines signed in to one Kanna Cloud account meet on Kanna's relay from any network ([relays](cloud-relays.md), proposed).
4. **Away, with an address:** `kanna machine addr NAME HOST` dials a peer at an address you give it, such as one on a VPN you already have ([identity §3](machine-identity.md#3-the-peer-log)).

**iroh's defaults are off,** which use n0's public relays and DNS discovery, so your machines depend on no third party's terms. iroh moves a connection to a direct path by itself as soon as one exists, so using the LAN takes no action from the user. Each machine's row in the app shows its path (direct on the LAN, direct over the internet, or relayed).

## 4. Identity and pairing

In short ([detail](machine-identity.md)):

- **The daemon has `device.key`**, an Ed25519 key that is its iroh endpoint and signs for the device. The app has its own endpoint key, certified by `device.key`. The CLI goes through the local daemon.
- **Pairing** is a PAKE over a one-time code, run directly between your two devices. You are the only party: no server takes part.
- **The peers form a signed log**, replicated to every peer. A revocation beats any later add, and a name that comes back with another key is refused. Signing a peer takes a gesture in the app.
- **Or sign in:** devices signed in to one [Kanna Cloud](kanna-cloud.md) account are each other's machines too, once each has checked Apple's proof of the other's sign-in itself, kept beside the log and never written into it; signing out or removing a device takes it away, and the log's revocations still win ([signing in pairs your devices](cloud-pairing.md), proposed).

## 5. The app link over the network

A remote link is an iroh connection to the daemon's endpoint. Its first stream carries the [app link](app-link.md)'s JSON lines unchanged: snapshot, output, input, resize, layout, diffs, toasts, `debug.*`. Bulk transfers get **streams of their own** on the same connection (`file.read`, screenshot bytes, port tunnels, transfers), so a keystroke never waits behind 20 MB.

```mermaid
sequenceDiagram
    participant A as Kanna.app (mbp)
    participant D as daemon on linux-1
    A->>D: connect (iroh: the app's endpoint key)
    A->>D: control stream {kind, cert}
    A->>D: app.hello {pid, app, client: "mbp", protocol: 4, commit}
    alt another protocol
        D-->>A: ok: false, other_protocol {protocol: 3, commit}
        Note over A: linux-1 is Incompatible: "update Kanna on linux-1", and the daemon keeps running
    else the same
        D-->>A: ok, protocol: 4, daemon {machine, commit, capabilities}, panes, layout
    end
```

| | Local daemon | Remote daemon |
|---|---|---|
| Transport | unix socket | iroh, through `kanna-net` in `kanna-ffi` for the app |
| Version check | binary hash; another build is replaced ([daemon build](daemon-build.md)) | the same protocol; `other_protocol` when it isn't |
| Who starts it | the app; on a Mac that serves your other machines, launchd | systemd (Linux), launchd (Macs) |
| Apps | any number: its own and any remote ([links §2](machine-links.md#2-the-hello)) | any number; a phone has [a stream of its own](mobile-link.md#3-the-phone-stream) and doesn't count |

- **One link per machine.** Every view is keyed by (machine, content ID), since `term-41` exists on every daemon. Built: [one link per machine](machine-links.md).
- **The CLI:** `kanna --host NAME` (or `KANNA_HOST`) sends any command to that machine: the local daemon dials it and forwards the command as `machine call` over a control stream, and the reply is the remote daemon's own. Inside a remote terminal nothing changes: the CLI there uses its own unix socket. Commands that read local files (`diagrams`, doc comments) still run on this machine.
- **A task finds its machine:** where a command takes a pane, a task does too, in any form `kanna task list` takes (`task-ac2b`, `ac2b`), and means its agent's pane. `kanna read ac2b` asks this daemon `tasks locate`, which answers from the [replicated Shelf](machine-tasks.md#1-the-replicated-shelf): a task here gives its pane; one another machine owns gives that machine (the record's `owner`), and the CLI sends the command there by the same `machine call` as `--host`, after asking that daemon for the task's pane. `kanna task` does the same for every action that names a task (`send`, `messages`, `start`, `stop`, `pick`, `shelve`, `done`, …): the action runs on the task's machine, except `send`, which this machine's daemon hands to the task's machine itself over the paired link, saying which task or planner it's from and that sender's permission class, so the other machine's Claude takes it as it would on one machine ([agent messaging §2](agent-messaging.md#2-delivery)), and `pick` claims this machine's Desk, taking the task off the Desk of whichever app had it (it goes by the Shelf, so its tabs come along). A short ID means a task some machine is running before a done task of this machine's that starts the same way. `activate` and `park` stay with this machine's Kanna.app, which shows the other machine's pane as `term-5@vm`. A plain pane ID (`term-21`) and a pane name are always this machine's, and `--host` still reaches any machine for everything else.

```mermaid
sequenceDiagram
    participant C as kanna (mbp)
    participant M as daemon (mbp)
    participant V as daemon (vm)
    C->>M: tasks locate ac2b
    M-->>C: task-ac2b "Fix", machine vm (its owner in the replicated Shelf)
    C->>M: machine call vm: tasks locate task-ac2b
    M->>V: tasks locate task-ac2b (control stream)
    V-->>M: pane term-5
    M-->>C: pane term-5
    C->>M: machine call vm: read term-5
    M->>V: read term-5 (control stream)
    V-->>M: the screen
    M-->>C: vm's own reply
```

- **What comes back here:** errors from the other machine start with its name (`vm: …`). When it can't be reached, the command exits 3 with `task-ac2b "Fix" runs on vm, which is unreachable: can't reach vm within 10s (…)`; a machine you've revoked is unreachable at once. A `screenshot` of a pane there (by task, or with `--host`) is taken by that machine's app and sent back as PNG bytes in the reply (`png: true`), and this daemon saves it here, at `-o FILE` or in `$TMPDIR`.
- **A Mac that serves your other machines** (a Mac whose tasks you reach from elsewhere) runs its daemon from launchd (`kanna machine serve`, undone by `--stop`), a LaunchAgent, `BUNDLE.daemon`, pointed at the `kanna-daemon` beside that `kanna`: the installed app's `Contents/Helpers`. The app's replace rule still holds: on `other_build` the daemon exits, and launchd starts it again from the updated bundle.
- **Streams:** one ALPN, `kanna/1`. Each stream opens with a header line naming its kind (`control`, `file`, `port`, `sync`, `job`, `transfer`, and planned [`phone`](mobile-link.md#3-the-phone-stream)) and the protocol the opener speaks, answered by `{ok: true, kind, name, protocol, release}` or a refusal (`unpaired`, `revoked`, `unknown_stream`, `other_protocol`), and its bytes follow ([versions §2](machine-versions.md#2-protocols)). A `control` stream carries JSON-line requests and replies, as on the unix socket. One more kind isn't checked: `pair`, the only one an unknown key may open ([identity §2](machine-identity.md#2-pairing)). A `port` stream carries one TCP connection to the machine's loopback ([port tunnels](port-tunnels.md)). A `sync` stream is a daemon's only (an app's certificate is refused) and carries the replicated Shelf's requests ([tasks §2](machine-tasks.md#2-owners-and-grants)), each stamped with the asking daemon's key. A `transfer` stream is a daemon's only and carries one task moving here, a header line and its bytes ([task transfer §6](task-transfer.md#6-interfaces)). Until their slices, `file` and `job` are acknowledged and closed; `job` is used by services built on top, such as [Kanna Cloud](kanna-cloud.md).

## 6. One app, several machines

See [the Desk across machines](machines-app.md) for project identity and what a Desk with tasks on several machines shows, [one Desk](one-desk.md) for how it's shared, and the [mockup](../../references/mockups/fleet.html) with screenshots and the Machines 3 comparison cases.

## 7. Terminals and panes

**Terminals keep the byte stream** of snapshot plus output. v2's lag came from its units, not the stream: whole scrollbacks re-sent on every reconnect, base64 through one Node loop, and a resize loop in the viewer ([research §2.5](../research/fleet.md#25-terminal-latency)).

- **Bounded snapshots:** `attach {scrollback: N}` sends the screen and a page; older scrollback comes on demand.
- **Reconnect by offset:** `output` carries a running byte offset, and `attach {from}` replays only the gap.
- **The 16 / 64 MiB limits stay**, and resizing stays the daemon's.
- **Local echo** (mosh-style prediction) is decided after slice 8 measures echo delay through the relay.
- How they're built and measured: [remote terminals](remote-terminals.md).

| Content | Remote task |
|---|---|
| Terminal, diff | over the link already |
| Markdown, code | through the daemon ([file panes](file-panes.md)); images and relative links with `file.read` ([files and threads](files-and-threads.md)) |
| Doc markup threads | `markup.*` through the daemon |
| `kanna screenshot` | the PNG comes back in the app's reply; the daemon writes the file where the agent asked |
| Web | **[port tunnel](port-tunnels.md):** the dev server stays on the machine's loopback; the app listens on `127.0.0.1:LOCAL` and carries each connection over a stream. The origin stays localhost; bodies are never rewritten. |

## 8. Where tasks run

In short ([detail](machine-tasks.md)):

- **The Shelf is replicated** to every one of your daemons, eventually consistent, ordered oldest first by a hybrid logical clock.
- **Each task has one owner.** A runner elsewhere with free slots, within the task's preferences, asks for it, and the owner grants it to exactly one.
- **Transfer** moves a task between any two daemons at a boundary. The branch goes as a git bundle over the link, and a new agent at the receiver's own paths carries on from a handoff the old one wrote ([task transfer](task-transfer.md)).

## 9. Server setup and versions

A Linux machine is set up with `scripts/server-setup.sh` and a systemd user unit ([setting up a Linux machine](machine-setup.md)), or with the release's Linux tarball installed however you like. Kanna doesn't update your Linux machines: machines work together while their protocol is the same, and the Machines tab shows a machine as Incompatible, and which side to update, when it isn't ([versions](machine-versions.md)). Kanna Cloud's servers are installed and updated by an internal tool.

## 10. Build order

[Models first, then your machines' slices, then Kanna Cloud's](machines-build-order.md).

## 11. Open questions

- **The user's GCP e2-micro** is the user's own relay, the example of "your own relay" ([deployed](remote-terminals.md#3-your-relay)). **Proposed:** Kanna Cloud's relays are a separate deployment.

## 12. Rejected

- **Tailscale or Headscale underneath:** users would need a Tailscale account, or Kanna would run Headscale for them. Either way, sign-in and pairing, the product's front door, would be someone else's design.
- **A TCP listener with Kanna's own signed hello** (the research's plan): that relied on a WireGuard mesh for reach. iroh gives reach and encryption in one piece.
- **The local daemon proxying the app's remote links:** it would put the MBP's daemon in every keystroke's path and make one app link carry several daemons. The CLI goes through it only because a short-lived process shouldn't register with a relay.
- **n0's public relays by default:** free reach from away, but on a third party's terms and capacity.
- **A fixed `/kanna/repos` path:** it needs root on users' Macs, and a moved task starts a new agent from a handoff, which doesn't care about paths.

## 13. Glossary

| Term | Meaning |
|---|---|
| **Peer** | One machine's Kanna, known by its device key: the MBP, a Linux machine, a Mac |
| **iroh** | A Rust library for direct, encrypted QUIC connections between keys, with hole punching and relays |
| **ALPN** | Application-Layer Protocol Negotiation: the name a connection asks for when it opens (`kanna/1`), so both ends agree what protocol it speaks before any data flows |
| **Relay** | A server that forwards encrypted packets between peers that can't connect directly |
| **PAKE** | Password-authenticated key exchange: proves both sides typed the same short code, without sending it |
| **Owner** | The machine that starts a task's agent, so it never starts twice; it can grant that to a runner that asks |
| **Hybrid logical clock** | A timestamp that stays ordered across machines whose clocks drift |
| **Your machines** | The machines in your peer log, whoever runs them |
| **Kanna Cloud** | Kanna's paid service that runs your tasks on its infrastructure, reached through one link, never joining your machines ([spec](kanna-cloud.md)) |
