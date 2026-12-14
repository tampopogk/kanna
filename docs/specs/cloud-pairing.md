# Kanna Cloud: Signing In Pairs Your Devices

**Status:** **built** (14 Dec 2026; proposed 13 Dec, approved 14 Dec) on branch `cloud-pairs-devices`; the phone's Sign in with Apple is still to be tried on a device · **Part of:** [Kanna Cloud](kanna-cloud.md#prototype-stage), its first incarnation · **Builds on:** [the service](cloud-service.md) (sign-in, the account's devices, §11 item 7), [relays](cloud-relays.md), [identity and pairing](machine-identity.md), [the phone's link](mobile-link.md) · **Mockup:** [`cloud-pairing.html`](../../references/mockups/cloud-pairing.html) · **Order:** [build order](machines-build-order.md#kanna-cloud)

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
- **On the phone, first launch:** the pairing screen offers *Sign in with Apple* above *Pair with a code instead*. Signed in, it goes straight to the account's machines, as after pairing.
- **Remove a device** from any other (Mac, phone, `kanna cloud remove NAME`): it's off the account and every daemon drops its links. *Sign out* on a device does the same to itself.

The [mockup](../../references/mockups/cloud-pairing.html) shows each: the Mac's Machines page signed out, signed in with a device just joined, removing one, and a device the Worker lists whose proof doesn't check; the phone's first screen and its Machines tab.

## 2. Trust

**Decided** ([the service §11, item 7](cloud-service.md#11-decisions-for-the-user), 13 Dec 2026): automatic, with no approval step, and **each device checks for itself the proof that came with another's sign-in** before it trusts it. The Worker only carries proofs; it can't make one, so it can't add a device by itself.

**The proof** is Apple's identity token from that device's sign-in, with the random value its nonce was made from: `{provider: "apple", token, random}`. A daemon or the phone trusts device K on its account when:

| Check | Against |
|---|---|
| the token's RS256 signature | a key Apple publishes at `https://appleid.apple.com/auth/keys`, fetched by the device itself over TLS, by `kid`, and kept |
| `iss` | `https://appleid.apple.com` |
| `aud` | one of Kanna's audiences, compiled in (`kanna-net`'s `cloud.rs`): the phone apps' bundle IDs, which make it a phone, and the Mac apps' and Services IDs of every channel, which make it a machine |
| `sub` | the account's Apple user ID, which this device learned from **its own** proof when it signed in |
| `nonce` | `hex(SHA-256(K + "." + random))`: the token was made for K's key and no other |
| not removed | no removal of K, signed by a device on the account, later than the token's `iat` (§5): a removal bars the sign-in it was made against, not the next one |

- **`exp` isn't checked after the sign-in:** Apple's tokens last ten minutes, and a device may first see another's months later. Age doesn't weaken what the token says (Apple signed in this person, for this key, at `iat`); the Worker checks `exp` when the device signs in, as now.
- **Its own account:** a device checks its own proof when it joins and keeps `apple:SUB` as its account. The Worker can't move it to another account, or show it another account's devices, without a token Apple signed for that account and this key.
- **The link page's nonce** is made from the device's key too: `random` is the link's browser value, so the nonce is `SHA-256(K + "." + browser)` and a headless machine's sign-in carries the same proof as the phone's native one. This is a change to `cloud-sign-in`'s `/link/apple` (whose nonce is the browser's value alone), built here, as is keeping each device's token on the Worker.
- **The phone checks too:** it dials only machines whose proof it has checked, so a Worker can't point it at a machine of someone else's to hand its chat and agent instructions to.
- **Passkeys, later:** a passkey's assertion over a challenge holding K, checked against the account's passkeys, which a trusted device registered and signed. Same rule: a proof the Worker can't make.

| | Can | Can't |
|---|---|---|
| **The Worker, or whoever controls it or Kanna's Cloudflare account** | withhold devices or proofs (your devices then don't see each other); delay a removal; serve a fake link page and have you sign in for a bad machine's key (the one weak spot, §11 item 7 of the service) | add a device: it has no token Apple signed for your account and that device's key; bring back a removed device on its old proof; read traffic, which is end to end between devices |
| **Someone signed in to your Apple Account** | sign their own device in, as you would | do it unannounced (§5) |
| **A removed device** | sign in again, like any new device, which every device announces (§5) | come back on its old proof: every device keeps the signed removal |

- **Apple's key rotation:** a device can't check a token whose `kid` Apple no longer publishes and it never kept. Apple rotates rarely and keeps several keys; such a device reads *can't be checked: sign in again on it* in Machines. A device re-proving itself with a fresh sign-in is the remedy, not trusting the Worker.
- **Kept beside the peer log, never written into it** (§4). The log stays signed by your devices alone, and a key it revokes stays out whatever the account says.

**References:** Tailscale's netmap for the shape (a control plane hands each node its peers, removal takes them off) and [tailnet lock](https://tailscale.com/kb/1226/tailnet-lock) for the rule that a node trusts a peer only on a signature the control plane can't make; here the signer is Apple (and later your passkey) instead of a device. Signal's and Apple's device lists for *any signed-in device removes another*. [Syncthing's introducers](https://docs.syncthing.net/users/introducer.html) for coexistence: a device an introducer listed goes when it stops listing it, while one you also added yourself stays. Sign in with Apple's [nonce](https://developer.apple.com/documentation/authenticationservices/asauthorizationopenidrequest/nonce) is what binds a token to one key.

## 3. The account's devices on a daemon

```mermaid
flowchart LR
    W["Worker<br/>/v1/where · /v1/account"] -->|"each minute, and at once on a nudge:<br/>devices (key, name, kind, relay, addrs, proof),<br/>signed removals, Kanna's relay"| C{"each proof checked<br/>here, against Apple's keys<br/>and this device's own account"}
    C -->|passes| A["the account's devices<br/>kept in kanna.db"]
    L["signed peer log<br/>(pairing by code)"] --> V["your machines and phones:<br/>the log's, then the account's"]
    A --> V
    V --> U["admission · machine list · the Shelf · grants and runners · app links · phone streams"]
```

- **Where it comes from:** each answer to `/v1/where` (every minute, [the service §2](cloud-service.md#2-talking-to-the-service)) and `/v1/account` (each `kanna cloud`, each Machines page load) carries the account's devices with their proofs, and the signed removals. The daemon checks each proof it hasn't checked before (§2), and keeps the devices that pass as `account: {sub, devices, removals, at}` in its `machines` document in `kanna.db`, with the Apple keys it fetched. A restart, or a Worker that can't be reached, keeps the last list. `signed_out` clears it at once. A device that fails reads *can't be checked* in Machines, with why, and isn't let in.
- **One view:** everything that asks who your machines are (admission of every stream, `machine list`, `--host`, the replicated Shelf, grants and runners, the app's links, phone streams) asks one merged view: the log's devices, then the account's checked ones that the log doesn't revoke. Today that is `PeerLog::view()`; it becomes `State::view()`, which works with a log, an account, or both.
- **Kinds:** `mac` and `linux` are machines; `phone` is a phone, with [the log's phone rules](mobile-link.md#1-a-phone-in-the-peer-log): it only opens phone streams, is never dialed, adds nobody. The kind is the Worker's word, so a device whose proof's `aud` is a phone app is a phone whatever the Worker says.
- **Names:** an account device keeps the name it joined with when that's a valid machine name not taken by another key; otherwise its name with the key's first four digits (`mbp-3f9a`). A phone is `iphone-3f9a` from its key, as in the log. The log's names win a clash.
- **App keys:** Kanna.app's endpoint key is certified by its daemon's `device.key` ([identity §1](machine-identity.md#1-keys)); a certificate from an account machine is accepted as from a paired one. Each daemon reports its apps' keys in `/v1/where`'s `apps`, so Kanna's relay admits them.
- **The peer log isn't synced across logs:** two account machines with different logs, or none, skip `machine.sync`. Only machines in one log swap it.

## 4. Beside pairing by code

- **Pairing by code is unchanged:** a PAKE between two devices, a gesture in the app, the add signed into the log. People with no account use only that.
- **A device can be both:** paired and on the account. It stays your machine while either says so: signing out of the account leaves it paired (Syncthing's rule for a device you also added yourself), and the Machines list marks it *Paired · Kanna Cloud*.
- **The log wins:** a key revoked in the log is refused even when the account lists it. Revoking is permanent; it's for a device you don't trust any more, not one that signed out.
- **Signing in writes nothing to the log,** so signing out needs no revocation and the same key can sign in again.

## 5. Leaving and removing

| You do | Where | Happens |
|---|---|---|
| **Sign out** | Mac: Machines, Sign Out; phone: Sign this phone out; `kanna cloud leave` | the Worker deletes the device; it clears its own list and drops every account-only link at once; the others drop it when the Worker stops listing it, at their next poll or at once on its nudge |
| **Remove** another device | Mac: Remove on its row or on the join notice; phone: its row's Remove; `kanna cloud remove NAME` | the removing device signs `remove {key, at}` with its `device.key`; the Worker stores it and deletes the device; every device keeps the removal and drops the key; the relay refuses it |
| **Revoke** in the log | `kanna machine revoke NAME`, Revoke on a paired row | as today; on an account device the CLI also removes it from the account, and says so |

- **Removals are signed by your devices, so the Worker can't undo one:** a removal counts when its signer is a device this one trusts (checked proof, or in the log), and it bars every proof of that key made before it. A Worker that relists a removed device with its old proof gets nowhere. Leaving yourself isn't signed: it only stops the Worker listing you.
- **A removed device can sign in again,** with a fresh sign-in, like any new device: every device shows it joining, with Remove. There's no Removed list to manage and no Allow again (decided, §11 item 1).
- **The lost-Mac limit is gone:** [V1](cloud-service-v1.md) couldn't put a lost Mac off the account. Now any device removes any other. A stolen Mac is Find My's to lock or erase, which also locks away or wipes its `device.key`; Kanna doesn't try to keep out a thief who has your unlocked Mac and your Apple sign-in.
- **A nudge, not a claim:** after a sign-out or a removal, and when a daemon first trusts a new machine, it opens a `nudge` stream to each account machine, which asks the Worker at once (at most every 3 seconds, and not when signed out). A nudge needs no admission, since the newcomer isn't known yet; a forged one costs one request.
- **What stays:** Shelf records the removed device wrote stay, as after a revocation; its tasks read as on a machine that's gone.

## 6. Reach

- **Addresses from the Worker:** each device's `relay` and `addrs` in the list are where to dial it, as the log's descriptors and `kanna machine addr` are. V2's `learn` (commit `caf89284`) did this from the directory; it's carried over, fed by `/v1/where` instead.
- **Kanna's relay as home:** the Worker's replies name the channel's relay (`relay`, a plain var in `cloudflare.config.ts`: `https://relay.kanna.build:8446` for staging). A daemon with no relay of its own makes it its home while signed in, with no token, since the relay admits account keys by asking the Worker ([relays §2](cloud-relays.md#2-who-it-admits)). V2's `set_cloud_relay` is carried over. Your own relay, set with `kanna machine relay`, stays home if you have one.
- **From a café:** the Worker is on Cloudflare at `cloud.kanna.build`, reached over HTTPS from anywhere; nothing in this design needs the LAN. On the same LAN, iroh's mDNS still finds the direct path first.

## 7. The phone

- **Sign in before pairing:** the pairing screen leads with *Sign in with Apple* ([the service §3](cloud-service.md#3-accounts-and-devices), built, natively), then *Pair with a code instead*. The phone makes its device key at sign-in (no longer only at pairing), signs in with it, checks its own token as its account (§2), and reads `/v1/account`, checking each machine's proof in Rust with `kanna-net`'s `Proof::check`.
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
| `kanna machine list` | each machine with how it's yours: paired, Kanna Cloud, or both |
| `kanna cloud` | the account and its devices; one that can't be checked says why |
| `kanna cloud remove NAME\|KEY` | signs a removal of another device and sends it |
| `nudge` (a stream kind between machines, unadmitted) | ask the Worker now |
| `cloud {action: status\|join\|poll\|finish\|leave\|remove}` | the daemon's command, which the app and CLI use |

| `kanna-net` | Does |
|---|---|
| `cloud::check(key, proof, keys)` | §2's checks on one proof: the account it names, phone or machine, `iat` |
| `cloud::Account::from_reply` | the account's devices from a Worker answer, each proof checked against this device's own account, signed removals applied; shared by the daemon, the phone test client and the phone's FFI (`checked_account`) |
| `cloud::removal` | a signed `remove {key, until, at}` under the domain `kanna/cloud-devices/1`, barring the key's proofs with `iat` up to `until`; a removal signed by a device that is itself removed doesn't count, unless the two removed each other |
| `Node::take_account`, `State::view()` | the checked devices kept beside the peer log, removals kept whatever the Worker lists later, and the merged view everything else uses |

| Worker | Changes |
|---|---|
| `devices` | a `proof` column: the token and random the device signed in with, kept for the account's other devices |
| `/link/apple` | the nonce is `SHA-256(KEY + "." + browser)`, the device's key in it (§2) |
| `/v1/where`, `/v1/account` | each device's `proof`, the account's signed `removals`, and `relay`, the channel's relay URL |
| `DELETE /v1/devices/KEY` | removing another device takes a signed removal in the body and keeps it; leaving yourself doesn't |
| `removals` | the signed removals, by account |
| test provider | mints an RS256 JWT with a key kept in `test_keys`, `iss` `https://kanna.test`, `aud` `kanna.test` or `kanna.test.phone`, the same nonce rule; its keys at `/v1/test/keys`, on localhost only. A daemon accepts that issuer only in a dev build whose `cloud.service` is a plain-HTTP Worker on this machine |

## 10. Build steps and tests

Integration first ([reference-driven design](../../.claude/skills/reference-driven-design/SKILL.md)): the e2e scenario with two daemons and the phone's test client against a local Worker is written first, failing, and each step makes more of it pass.

1. **The e2e scenario, failing:** `cloud_pairs` in `scripts/e2e/cloud.sh`.
2. **Proofs:** the Worker keeps and returns them, the link page's nonce, the test provider's signed tokens; `kanna-net`'s `Proof::check` with unit tests (a good proof, another key's, another account's, another audience, a forged signature, an unknown `kid`).
3. **The merged view** in `kanna-net`: checked account devices in `State`, saved, `State::view()` used everywhere the log's view is; unit tests beside the log's (an account key admitted, a log-revoked one refused, names, phones, no log at all).
4. **The daemon's poll feeds it,** with Kanna's relay and the addresses; the nudge.
5. **Removing:** signed removals on the daemon and the Worker, the CLI, the Mac's Remove.
6. **The phone:** sign in before pairing, checking proofs and dialing the account's machines; `FlowTests` on the fixture backend.
7. **The Mac's Machines page** to the mockup; the join notice.

| e2e (`scripts/e2e/cloud.sh`) | Shows |
|---|---|
| `cloud_pairs` | two private daemons and the phone's test client sign in to one account on a local Worker, with no pairing; each lists the others; `kanna --host` runs on the other; the phone's `hello` lists both machines |
| `cloud_pairs_forged` | a device the Worker lists with a proof made for another key, or for another account, isn't let in (the Worker's database edited, as a Worker under someone else's control would) |
| `cloud_pairs_apart` | a third daemon on another account sees none of them, and is refused `unpaired` when it dials one |
| `cloud_pairs_remove` | removing the second daemon from the first drops its links: `--host` refused, gone from the list; relisting it in the Worker's database with its old proof doesn't bring it back; signing in again does, and the first daemon announces it |
| `cloud_pairs_page` | the Mac's Machines page lists the account's devices, its app links to an account machine, and a device that joins later shows its notice |
| the `machine_*` and `phone_*` scenarios (existing) | with no account, pairing by code still works |

## 11. Decisions for the user

1. **A removed device can sign in again** (§5), like any new one, and is announced on every device. **Decided** (14 Dec 2026): a stolen laptop is Find My's to lock or erase, not Kanna Cloud's; keeping removed devices out until allowed cost a Removed list and an Allow again for little.
2. **The phone checks proofs too** (§2): it costs the phone an Apple key fetch and the same Rust check as the daemon; without it a Worker under someone else's control could point the phone at a machine of theirs and receive what you type to the planner. **Decided** (14 Dec 2026): yes.

## 12. Rejected

- **Writing the account's devices into the peer log as signed adds:** the daemon would sign on the Worker's word, a removal would need a revocation, and since a revoked key can never come back, a device that signed out could never sign in again with the same key. It would also put the Worker's word into the one record no server is meant to touch.
- **A peer log per account, anchored by the first device:** two first devices on two networks race to anchor, and the log's merge rules are for devices that trust each other's signatures, which account devices haven't exchanged.
- **Trusting whatever the Worker lists** (Tailscale's netmap alone): the first take on [the service §11, item 7](cloud-service.md#11-decisions-for-the-user), superseded on 13 Dec 2026: whoever controlled the Worker could add a device that reaches your terminals.
- **Approval of each new device by one already signed in:** a second step on every new device; Apple's proof gives the same assurance with none.
- **Devices vouching for each other's proofs, so a rotated Apple key doesn't matter:** a signed chain like the peer log's, for a case Apple's rare rotation makes rarer; signing in again covers it.
- **Pushing changes over a WebSocket now:** the account's Durable Object is a later step ([the service §2](cloud-service.md#2-talking-to-the-service)); the minute's poll and the nudge cover removal until then.
