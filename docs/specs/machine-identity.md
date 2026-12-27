# Machines: Identity and Pairing

**Status:** built in slice 2 (`crates/kanna-net`, the daemon's `machine` command and `kanna machine`), except the app's own endpoint key (slice 3) · **Part of:** [your machines](machines.md) · **Model:** [fleet-pairing](../../references/prototypes/fleet-pairing/README.md)

How one of your machines knows another is yours, with no account and no server. The rule for the peer log, here and in [Kanna Cloud](kanna-cloud.md): **its trust comes from your devices, never from a server.** Signing in to a Kanna Cloud account is the other way a device becomes yours, trusted once each device has checked Apple's proof of its sign-in itself, and kept beside the log, never in it ([signing in pairs your devices](cloud-pairing.md)).

## Contents

1. [Keys](#1-keys)
2. [Pairing](#2-pairing)
3. [The peer log](#3-the-peer-log)
4. [Risks](#4-risks)
5. [Interfaces](#5-interfaces)

## 1. Keys

| Key | Held by | Is |
|---|---|---|
| `device.key` (Ed25519 in hex, `0600`, in the instance's state folder, [instances](instances.md); made on first start) | the daemon | the device's signing key and the daemon's iroh endpoint ID |
| the app's endpoint key | Kanna.app, made at first launch | its own iroh endpoint, with a **certificate** from `device.key`: `{key, device, sig}` |
| a phone's device key (planned) | the phone's Keychain | its iroh endpoint, in the log with `role: "phone"`: it adds nobody and runs nothing ([phone link §1](mobile-link.md#1-a-phone-in-the-peer-log)) |

- **Why two:** an iroh endpoint *is* its key, so the daemon and the app can't share one. The relay would register only the latest, and the daemon would drop off while the app is open.
- **A remote daemon accepts** an endpoint whose certificate chains to a device in its peer log. The certificate is in the header of the app's `control` stream ([links §1](machine-links.md#1-making-a-link)).
- **On Kanna's relay** the app's key is admitted by the reverse: its own signature naming its device, which the daemon reports to Kanna Cloud ([app keys](cloud-app-keys.md)).
- **The CLI has no endpoint:** `kanna --host NAME` asks the local daemon to dial NAME and forwards the command, so a short-lived process never registers with a relay.

## 2. Pairing

A **PAKE** over a one-time code authenticates both keys directly between the two devices. You are the only party: no server takes part. A phone pairs by the same exchange with the Mac showing the code in a QR ([phone link §2](mobile-link.md#2-pairing)).

```mermaid
sequenceDiagram
    participant A as mbp (paired, or the first machine)
    participant B as new machine
    B->>B: kanna machine pair shows a code (5 min, 3 tries, one use) and advertises pair on mDNS
    A->>A: kanna machine pair CODE finds B on the LAN (or --peer KEY@HOST)
    A->>B: pair stream: hello_a (A's descriptor, the log's anchor)
    B-->>A: hello_b (B's descriptor, session) and B's SPAKE2 message
    A->>B: A's SPAKE2 message, A's proof (HMAC over the transcript, signed by device.key)
    B-->>A: B's proof, once A's checks out
    A->>A: Kanna.app asks Add B to your machines?
    A->>B: the peer log with A's signed add of B, sealed with the PAKE key
    B-->>A: ok, B installs the log
    A->>A: the log goes to every other machine A reaches
```

The exchange copies the [model](../../references/prototypes/fleet-pairing/README.md): SPAKE2 (the `spake2` crate's Ed25519 group) with both hellos as its identities, then explicit confirmation both ways, each an HMAC under a key derived with HKDF from the shared secret plus a device-key signature over the whole transcript. iroh's handshake already proves each side's endpoint key; each side also checks that the hello's key is the one it is connected to. The add is signed only after both proofs and the gesture, and only if the log would accept it, so an `identity_mismatch` is caught before the app asks.

- **Who starts the log:** a machine with no peer log that pairs another becomes its anchor: its descriptor is the log's root, and the log's ID is that descriptor's hash. The new machine must have no log (`already_paired`); it learns the anchor only from the sealed handoff.
- **One session takes the code:** the first exchange that proves the code uses it up; any other session still running is refused (`code_used`). The inviter keeps the add before it hands the log over, so if the newcomer never gets it, the newcomer is still unpaired and pairs again with a new code (same name, same key: no conflict).
- **Every machine on the LAN is tried:** a candidate that refuses before the code is proven (unreachable, wrong code, no offer, expired, used up) doesn't stop the search.
- **The gesture:** the daemon asks Kanna.app (`app.machine.confirm`), which shows a sheet naming the machine, its key and addresses; it waits two minutes. With no app attached the add is refused (`gesture_required`): a headless server joins a fleet, it never adds to one.
- **Finding the newcomer:** while a code is open, the daemon advertises `pair` in its mDNS record (service `kanna`); `kanna machine pair CODE` tries each machine on the LAN that advertises it. From another network, `--peer KEY@HOST[:PORT]` names it; `kanna machine pair` prints that line with each of its addresses. Machines signed in to one Kanna Cloud account need no code at all ([signing in pairs your devices](cloud-pairing.md), proposed). iroh's mDNS listens only on a machine's default interface, so a machine whose LAN isn't its default route (a VM with a second NIC) is paired with `--peer`.
- **macOS Local Network privacy:** macOS refuses LAN traffic (`EHOSTUNREACH`) and Bonjour to a process whose app hasn't been allowed on the local network. The daemon is Kanna.app's helper, so Kanna.app declares `NSLocalNetworkUsageDescription` and `NSBonjourServices` (`_kanna._udp`), and macOS asks once. A daemon started from elsewhere (a terminal, a test) gets its terminal's permission; loopback is never refused.
- **Not trust on first use:** v2's enrollment trusted whatever key it was first handed, so its introducer could put its own key in once. Here both sides prove the code.
- **Signing a peer takes a gesture in the app,** never a command alone (§4).

## 3. The peer log

The peers are a **signed log**, not a record that replicates by last writer wins. It is replicated to every peer.

| Entry | Valid when |
|---|---|
| `add {name, key, capabilities, relay, addrs}` | signed by a device trusted at that point in the log |
| `revoke {key}` | signed by any trusted device; it beats any later `add` of that key |

- **An add counts only through a chain of adds from the anchor,** and an add signed by a key that is later revoked counts only if the revocation saw it (it is among the revocation's ancestors). So a stolen key that pretends it never saw its revocation can't admit a new key on that stale branch, and a key it admitted there can't admit another. Revocations always count, so two devices revoking each other both end up revoked.
- **A revoked key can never re-add itself,** or be re-added under another name; a new key has to be paired.
- **A name that comes back with another key** is refused (`identity_mismatch`, as in v2).
- **Two devices revoking each other** (a stolen laptop forging timestamps) both end up revoked. You re-pair from a third device, or from the one you still hold, with a code.
- **Addresses:** an entry carries the peer's relay URL and last-known addresses. `kanna machine addr NAME HOST` adds one by hand, so a user with a VPN reaches a machine from away for free.
- **Signed under a domain:** each entry's body carries `domain: "kanna/machines/1"` and the log's ID in a `machines` field; the pairing transcript and the app's certificate use the same domain. A change to the format gets a new domain (`kanna/machines/2`).
- **Stored** in `kanna.db`'s `machines` table, one JSON document (a `fleet` table before the rename: the daemon renames it on first start and drops its peer log, which was signed under `kanna/fleet/1`, keeping the machine's name, port and hand-given addresses; machines paired before pair again): the machine's name, its UDP port, the anchor, every entry, and the addresses given by hand. The daemon checks every entry's signature on load and on sync; if the saved log doesn't verify, pairing is off on that machine (`broken`) and the document is left as it was.
- **Sync:** each new connection between two machines swaps logs first (`machine.sync` on a control stream), whatever it was opened for (a command, a ping). A sync that fails is reported, so `revoke` lists only the machines that took it. A pairing or a revocation is sent at once to every trusted machine that answers; one that's offline hears it when it next connects to any of them.
- **Dialing:** a daemon dials only a machine it trusts, checked before the dial and again when it connects, so a revocation in between leaves no link; any other key is refused here with `unpaired` or `revoked`. Pairing dials the key its code or `--peer` names. A revocation closes every connection to the machine.
- **Admission:** a stream from a key the log doesn't trust is refused before anything runs: `unpaired`, or `revoked`. It is checked again before every request on a control stream, so a revocation also ends streams already open. A machine won't dial a key it has revoked itself.
- **Revoking needs no gesture:** a revocation only shuts a machine out. A prompt-injected agent could revoke peers, which re-pairing undoes, but never add one.
- **Hand-given addresses aren't signed:** `kanna machine addr` keeps its addresses on that machine alone. An address only says where to try; the key proves who answers.

## 4. Risks

- **Any agent Kanna runs can read `device.key`:** every machine runs its agents as the daemon's user, and Kanna starts each agent without its permission prompts (`claude` and `agy` with `--dangerously-skip-permissions`, `codex` with `--yolo`), so a prompt-injected agent can read the key and sign a peer into your machines. Every machine you run is yours alone, so that's the same trust the user already gives the agent. The defence that holds is that signing an add needs a gesture in the app (§2). Agent setup's deny rules ([agent setup](agent-setup.md)) only narrow the ways to the key:
  - **Claude:** `~/.claude/settings.json` gets `Read(//SUPPORT/kanna*/device.key)` in `permissions.deny` and `//SUPPORT/kanna*/device.key` in `sandbox.filesystem.denyRead`, SUPPORT being the application support folder, so every instance's key is covered, and a daemon with a state folder elsewhere adds its own. The Read rule stops Claude's file tools (Read, Edit, Grep and the like), and holds under `--dangerously-skip-permissions`; that is all the deny rules reliably buy. They don't stop a shell command: the sandbox entry stops `cat` only while Claude's sandbox is on, which it isn't by default, and even then a bypassing agent can run a command outside the sandbox without asking unless `sandbox.allowUnsandboxedCommands` is false, which setup leaves to the user.
  - **Codex and the rest:** nothing. Codex denies reads only in a permission profile (`[permissions.NAME.filesystem]`, `"PATH" = "deny"`), which can't be used beside `sandbox_mode`, and `--yolo` is `sandbox_mode="danger-full-access"`. `agy` and `opencode` get no settings from setup.
- **A machine that runs your agent sees your code.** End-to-end encryption protects what passes through a relay, not what runs on a host.
- **A stolen key can still revoke on a stale branch:** those revocations stand (they must, for mutual revocation), so a thief can shut honest machines out until they re-pair. It can't let anything in.
- **Kanna Cloud's VMs are never peers:** a customer's Kanna reaches them through its link to Kanna Cloud, for one task each ([Cloud §6](kanna-cloud.md#6-the-link-to-kanna-cloud)), so no key someone else holds is ever in your peer log.

## 5. Interfaces

| CLI | Does |
|---|---|
| `kanna machine list` | this machine's name, key and UDP port; each of your machines with its path (`direct`, `relay`, or not connected), revoked or conflicting; machines on the LAN waiting to pair |
| `kanna machine pair` | on a new machine: shows a code, then waits until one of your machines adds it (or the code expires) |
| `kanna machine pair CODE [--peer KEY[@HOST[:PORT]]]` | on one of your machines, or the first one: adds the machine showing CODE, after Kanna.app confirms |
| `kanna machine name NAME` | names this machine before it's paired (default: its host name's first label) |
| `kanna machine ping MACHINE` | connects, opens one stream of each kind, and reports the path and round trip |
| `kanna machine addr MACHINE HOST[:PORT]` | another address to try for a machine (port 7470 if none) |
| `kanna machine revoke MACHINE` | revokes a machine for good and tells the others |
| `kanna --host MACHINE COMMAND …` (or `KANNA_HOST`) | runs COMMAND on that machine: its name, or its key |

A MACHINE is a name in the log or a 64-digit key. The daemon's `machine` command takes the same actions (`status`, `name`, `offer`, `wait`, `pair`, `ping`, `sync`, `addr`, `revoke`, `call`); `call {host, cmd, args}` is what `--host` sends, and its reply is the remote daemon's reply. Error codes: `unpaired`, `revoked`, `identity_mismatch`, `unreachable`, `not_found`, `gesture_required`, `pake_confirmation_failed`, `code_expired`, `rate_limited`, `already_paired`, `broken`.

**Port:** the endpoint binds the UDP port it used last (kept in the `machines` document), else 7470, else any free port. `KANNA_MACHINE_PORT` overrides it, and `KANNA_MACHINE_MDNS=0` turns LAN discovery off; tests set both, so test daemons never advertise on the LAN.

**Tested** (October 2026): `crates/kanna-net` ports the model's scenarios (log and pairing) and pairs real endpoints on loopback, refusing an unpaired and a revoked key on every stream kind; `crates/kanna/tests/machine.rs` pairs two daemons through the CLI with a stand-in app confirming, runs `kanna --host` commands, and is refused when unpaired or revoked. Between this Mac and an Ubuntu 26.04 lima VM (vzNAT, `scripts/server-setup.sh`): `kanna machine pair CODE --peer …` from the Mac, `kanna --host vm task list` matching the VM's own list (also after `systemctl --user restart kanna-daemon` there), `kanna machine ping vm` direct with all six stream kinds, and an unpaired Mac daemon refused (`unpaired`). The Mac reached the VM through lima's loopback forward of UDP 7470, since the test daemon had no Local Network permission (above); `machine ping` then moved to the direct path. Kanna.app's confirmation sheet was built, not clicked: the tests answer `app.machine.confirm` themselves.
