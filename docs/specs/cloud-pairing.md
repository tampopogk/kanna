# Kanna Cloud: Signing In Pairs Your Devices

**Status:** **proposed** (13 Dec 2026), for the user's review before it's built, on branch `cloud-pairs-devices`, stacked on `cloud-sign-in` · **Part of:** [Kanna Cloud](kanna-cloud.md#prototype-stage), its first incarnation · **Builds on:** [the service](cloud-service.md) (sign-in, the account's devices, §11 item 7), [relays](cloud-relays.md), [identity and pairing](machine-identity.md), [the phone's link](mobile-link.md) · **Mockup:** [`cloud-pairing.html`](../../references/mockups/cloud-pairing.html) · **Order:** [build order](machines-build-order.md#kanna-cloud)

Sign in to Kanna Cloud on a Mac, a Linux machine and the phone with one account, from any network, and they are each other's machines: listed in Machines and on the phone, linked directly or through Kanna's relay, with no code typed. Sign one out, or remove it from another device, and it's no longer paired. Pairing by code keeps working for people with no account, and beside an account.

Signing in is built ([the service §3](cloud-service.md#3-accounts-and-devices)). This spec is what a daemon does with the account's device list, and what the phone does when it signs in before it has paired.

## Contents

1. [What you see](#1-what-you-see)
2. [Trust](#2-trust)
3. [The account's devices on a daemon](#3-the-accounts-devices-on-a-daemon)
4. [Beside pairing by code](#4-beside-pairing-by-code)
5. [Leaving and removing](#5-leaving-and-removing)
6. [Reach](#6-reach)
7. [The phone](#7-the-phone)
8. [What it needs of V2, and what waits for VMs](#8-what-it-needs-of-v2-and-what-waits-for-vms)
9. [Interfaces](#9-interfaces)
10. [Build steps and tests](#10-build-steps-and-tests)
11. [Decisions for the user](#11-decisions-for-the-user)
12. [Rejected](#12-rejected)

## 1. What you see

- **On a Mac:** Machines, Kanna Cloud section, *Sign in*. Once signed in, every other device on the account shows in the machines list with a Kanna Cloud mark, connected directly or through Kanna's relay, and can run your tasks, show its terminals and take `kanna --host`. A device that joins later shows within a minute, with a notice naming it and a Remove button.
- **On Linux:** `kanna cloud join`, confirm the code in any browser; then `kanna machine list` shows the account's machines under `account`.
- **On the phone, first launch:** the pairing screen offers *Sign in with Apple* and *Sign in with GitHub* above *Scan a code*. Signed in, it goes straight to the account's machines, as after pairing.
- **Remove a device** from any other (Mac, phone, `kanna cloud remove NAME`): it's off the account and every daemon drops its links. *Sign out* on a device does the same to itself.

The [mockup](../../references/mockups/cloud-pairing.html) shows each: the Mac's Machines page signed out, signed in with a device just joined, and removing one; the phone's first screen, its sign-in, and its Machines tab.

## 2. Trust

**Decided** ([the service §11, item 7](cloud-service.md#11-decisions-for-the-user), 13 Dec 2026): a daemon lets in any key the Worker lists for its account, as a Tailscale node trusts its coordination server's peer list ([Tailscale](https://tailscale.com/blog/how-tailscale-works)). Signing in is all a new device needs. What follows is what that costs and how the design keeps it contained.

| | Can | Can't |
|---|---|---|
| **The Worker, or whoever controls it or Kanna's Cloudflare account** | list a key of its own on your account, which your daemons then let in: your terminals and files | change your signed peer log: add to it, revoke in it, or override a revocation you made; read your traffic, which is end to end between devices; let in a key while you watch, unannounced (§5) |
| **Someone signed in to your Apple ID or GitHub** | sign their own device in to your account, as you would | do it unannounced |
| **A removed device** | nothing: no daemon admits it, the relay refuses it, and it can't sign back in until a device on the account allows it again (§5) | |

- **The account's devices are a second source of trust, kept beside the peer log, never written into it** (§4). The log stays what [identity](machine-identity.md) says: signed by your devices, with no server able to add to it. A key revoked in the log stays out whatever the Worker says.
- **Every join is announced** on your other devices, with Remove, which is the user's check on the Worker and on a stolen Apple ID or GitHub login.
- **What a stronger design would cost:** Tailscale's [tailnet lock](https://tailscale.com/kb/1226/tailnet-lock) has devices sign each new node key, so the coordination server only carries signatures; here that is approval by a device already on the account, the option §11 item 7 turned down as a second step on every new device. Since the account's list is kept apart from the log, adding it later is one rule in one place: a listed key counts only with a signature from a device already trusted.

**References:** Tailscale's netmap (the control server's peer list is the trust; a node removed from it is dropped by its peers at the next map); [Syncthing's introducers](https://docs.syncthing.net/users/introducer.html) (devices an introducer adds are removed when it stops listing them, while a device you also added yourself stays); Signal's [linked devices](https://support.signal.org/hc/en-us/articles/360007320551) and Apple's device list (any signed-in device removes another, and the removed one must sign in again). iroh's own pattern for the address half is a discovery service beside relays ([iroh](https://docs.iroh.computer/concepts/discovery)); the Worker's list is that service.

## 3. The account's devices on a daemon

```mermaid
flowchart LR
    W["Worker<br/>/v1/where · /v1/account"] -->|"each minute, and at once on a nudge:<br/>account, devices (key, name, kind, relay, addrs), Kanna's relay"| A["the account's devices<br/>kept in kanna.db"]
    L["signed peer log<br/>(pairing by code)"] --> V["your machines and phones:<br/>the log's, then the account's"]
    A --> V
    V --> U["admission · machine list · the Shelf · grants and runners · app links · phone streams"]
```

- **Where it comes from:** each answer to `/v1/where` (every minute, [the service §2](cloud-service.md#2-talking-to-the-service)) and `/v1/account` (each `kanna cloud`, each Machines page load) carries the account and its devices. The daemon keeps the latest as `account: {id, devices, at}` in its `machines` document in `kanna.db`, so a restart or a Worker that can't be reached keeps the last list (as a Tailscale node keeps its last netmap). `signed_out` clears it at once.
- **One view:** everything that asks who your machines are (admission of every stream, `machine list`, `--host`, the replicated Shelf, grants and runners, the app's links, phone streams) asks one merged view: the log's devices, then the account's that the log doesn't revoke. Today that is `PeerLog::view()`; it becomes `State::view()`, which works with a log, an account, or both.
- **Kinds:** `mac` and `linux` are machines; `phone` is a phone, with [the log's phone rules](mobile-link.md#1-a-phone-in-the-peer-log): it only opens phone streams, is never dialed, adds nobody.
- **Names:** an account device keeps the name it joined with when that's a valid machine name not taken by another key; otherwise its name with the key's first four digits (`mbp-3f9a`). A phone is `iphone-3f9a` from its key, as in the log. The log's names win a clash.
- **App keys:** Kanna.app's endpoint key is certified by its daemon's `device.key` ([identity §1](machine-identity.md#1-keys)); a certificate from an account machine is accepted as from a paired one. Each daemon reports its apps' keys in `/v1/where`'s `apps`, so Kanna's relay admits them.
- **The peer log isn't synced across accounts:** two account machines with different logs, or none, skip `machine.sync`. Only machines in one log swap it.

## 4. Beside pairing by code

- **Pairing by code is unchanged:** a PAKE between two devices, a gesture in the app, the add signed into the log. People with no account use only that.
- **A device can be both:** paired and on the account. It stays your machine while either says so: signing out of the account leaves it paired (Syncthing's rule for a device you also added yourself), and the Machines list marks it *Paired · Kanna Cloud*.
- **The log wins:** a key revoked in the log is refused even when the account lists it. Revoking is permanent; it's for a device you don't trust any more, not one that signed out.
- **Signing in writes nothing to the log,** so signing out needs no revocation and the same key can sign in again.

## 5. Leaving and removing

| You do | Where | Happens |
|---|---|---|
| **Sign out** | Mac: Machines, Sign Out; phone: Sign this phone out; `kanna cloud leave` | the Worker deletes the device; it clears its own list and drops every account-only link at once; the others drop it at their next poll, or at once on its nudge |
| **Remove** another device | Mac: Remove on its row or on the join notice; phone: swipe its row; `kanna cloud remove NAME` | the Worker deletes it and keeps it **removed**; every daemon drops it as above; the relay refuses it at its next connection |
| **Revoke** in the log | `kanna machine revoke NAME`, Revoke on a paired row | as today; on an account device the CLI removes it from the account too, and says so |

- **A nudge, not a claim:** after a sign-out or a removal, the daemon that did it sends `cloud.changed` to every account machine it has a link to, which asks the Worker at once. The nudge carries nothing to trust: a daemon only ever believes the Worker's list, so a forged nudge costs one request.
- **The lost-Mac limit is gone:** [V1](cloud-service-v1.md) couldn't put a lost Mac off the account. Now any device removes any other, and a removed key can't sign back in on its own: the Worker refuses it (`removed`) until a device on the account taps **Allow again** in the Removed list. Without that, a stolen laptop still signed in to GitHub in its browser could rejoin. **Open:** §11, item 1.
- **What stays:** Shelf records the removed device wrote stay, as after a revocation; its tasks read as on a machine that's gone.

## 6. Reach

- **Addresses from the Worker:** each device's `relay` and `addrs` in the list are where to dial it, as the log's descriptors and `kanna machine addr` are. V2's `learn` (commit `caf89284`) did this from the directory; it's carried over, fed by `/v1/where` instead.
- **Kanna's relay as home:** the Worker's replies name the channel's relay (`relay`, a plain var in `cloudflare.config.ts`: `https://relay.kanna.build:8446` for staging). A daemon with no relay of its own makes it its home while signed in, with no token, since the relay admits account keys by asking the Worker ([relays §2](cloud-relays.md#2-who-it-admits)). V2's `set_cloud_relay` is carried over. Your own relay, set with `kanna machine relay`, stays home if you have one.
- **From a café:** the Worker is on Cloudflare at `cloud.kanna.build`, reached over HTTPS from anywhere; nothing in this design needs the LAN. On the same LAN, iroh's mDNS still finds the direct path first.

## 7. The phone

- **Sign in before pairing:** the pairing screen leads with *Sign in with Apple* and *Sign in with GitHub* ([the service §3](cloud-service.md#3-accounts-and-devices), built), then *Pair with a code instead*. The phone makes its device key at sign-in (no longer only at pairing), signs in with it, and reads `/v1/account`.
- **Its first machine:** the account's machines that were seen in the last few minutes, most recent first; it dials each with its relay and addresses until one answers `hello`. From there it works as after pairing: `hello` lists your machines (the merged view, §3), and the link moves to each repo's planner machine ([phone machines §3](mobile-machines.md#3-the-link-moves)).
- **Kanna's relay** comes from the Worker's reply, so a phone that signed in needs no relay token: the relay admits it by key.
- **The same device list:** the Machines tab's Kanna Cloud card lists the account's devices with *Joined* notices and Remove; the machines above it come from `hello`, as now.
- **Signing out** with no manual pairing takes the phone back to the first screen, keeping its key, so signing in again is the same device. With a pairing too, it stays paired.
- **The stable key:** "Phone pairing: stable ID, no accidental unpair" keeps the phone's key across pairings; this spec needs the same of signing in, and the two share the key.
- **Push tokens:** none in this incarnation. The phone polls while open, as now; pushing a join or a planner's question through APNs is a later step on the Worker.

## 8. What it needs of V2, and what waits for VMs

| | Needed now | Waits for VMs for tasks (second incarnation) |
|---|---|---|
| **`cloud-sign-in`** (the base) | the Worker, sign-in, the device list, `/v1/where`, the relay's admission | — |
| **`cloud-v2-vms`, `caf89284` kanna-net** | `set_cloud_relay` (Kanna's relay as home) and `learn` (addresses from the list), ported by hand into `node.rs` | vouchers, `Vouched.relay`, the service's iroh link, pairing through the directory (dropped) |
| **`cloud-v2-vms`, the rest** | nothing | `kanna-cloud`, the gate, `kanna-cloud host`, `--cloud`, `cloud_task`, `check-egress.sh` |

So no V2 branch merges first: this stacks on `cloud-sign-in`, and the two functions are copied in.

## 9. Interfaces

| Daemon / CLI | Does |
|---|---|
| `kanna machine list` | each machine with how it's yours: `paired`, `account`, or both |
| `kanna cloud` | the account, its devices, and its Removed list |
| `kanna cloud remove NAME\|KEY` | removes another device from the account |
| `kanna cloud allow NAME\|KEY` | lets a removed device sign in again |
| `cloud.changed` (control request between machines) | ask the Worker now |
| `cloud {action: status\|join\|poll\|finish\|leave\|remove\|allow}` | the daemon's command, which the app and CLI use |

| Worker | Changes |
|---|---|
| `/v1/where`, `/v1/account` | also answer `relay`, the channel's relay URL; `/v1/account` also lists `removed` |
| `DELETE /v1/devices/KEY` | removing another device records it in `removed` (`key, account, by, at`); leaving yourself doesn't |
| `POST /v1/devices/KEY/allow` | drops it from `removed` |
| `/v1/signin`, `/v1/link` | refuse a removed key with `removed` |

## 10. Build steps and tests

Integration first ([reference-driven design](../../.claude/skills/reference-driven-design/SKILL.md)): the e2e scenario with two daemons and the phone's test client against a local Worker is written first, failing, and each step makes more of it pass.

1. **The e2e scenario, failing:** `cloud_pairs` in `scripts/e2e/cloud.sh`.
2. **The merged view** in `kanna-net`: the account's devices in `State`, saved, `State::view()` used everywhere the log's view is; unit tests beside the log's (an account key admitted, a log-revoked one refused, names, phones, no log at all).
3. **The daemon's poll feeds it,** with Kanna's relay and the addresses; `cloud.changed`.
4. **Removing:** the Worker's `removed`, `allow`, the CLI and the Mac's Remove.
5. **The phone:** sign in before pairing, dialing the account's machines; `FlowTests` on the fixture backend.
6. **The Mac's Machines page** to the mockup; the join notice.

| e2e (`scripts/e2e/cloud.sh`) | Shows |
|---|---|
| `cloud_pairs` | two private daemons and the phone's test client sign in to one account on a local Worker, with no pairing; each lists the others; `kanna --host` runs on the other; the phone's `hello` lists both machines |
| `cloud_pairs_apart` | a third daemon on another account sees none of them, and is refused `unpaired` when it dials one |
| `cloud_pairs_remove` | removing the second daemon from the first drops its links: `--host` refused, gone from the list; it can't sign in again until allowed |
| `machine_pair` (existing) | with no account, pairing by code still works |

## 11. Decisions for the user

1. **A removed device stays out until allowed again** (§5): safer against a stolen laptop still signed in to GitHub, at the cost of one tap on another device when you removed one by mistake. The other way, a removed device signs in again like any new one. **Recommended:** stays out. **Open.**

## 12. Rejected

- **Writing the account's devices into the peer log as signed adds:** the daemon would sign on the Worker's word, a removal would need a revocation, and since a revoked key can never come back, a device that signed out could never sign in again with the same key. It would also put the Worker's word into the one record no server is meant to touch.
- **A peer log per account, anchored by the first device:** two first devices on two networks race to anchor, and the log's merge rules are for devices that trust each other's signatures, which account devices haven't exchanged.
- **Approval of each new device by one already signed in** (tailnet lock's model): turned down by the user ([the service §11, item 7](cloud-service.md#11-decisions-for-the-user)); §2 says how it would be added.
- **Pushing changes over a WebSocket now:** the account's Durable Object is a later step ([the service §2](cloud-service.md#2-talking-to-the-service)); the minute's poll and the nudge cover removal until then.
