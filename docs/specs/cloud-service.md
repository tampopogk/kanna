# Kanna Cloud: The Service

**Status:** built (Cloud V1), tested on one Mac; deployed on r720-1 on 2026-12-10 and pinned for staging; e2e `cloud_task` not yet run on r720-1 · **Part of:** [Kanna Cloud](kanna-cloud.md) · **Order:** [build order](machines-build-order.md#kanna-cloud) · **Tested:** `cargo test -p kanna-cloud`, `-p kanna --test machines_cloud`, `-p kanna-net cloud` · **Replaces:** the stand-ins of [the Prototype §4](cloud-prototype.md#4-what-stands-in-for-what) that name V1

V1 puts Kanna Cloud behind a service. A customer joins with `kanna cloud join EMAIL` and a code sent to that address; from then on `kanna task new … --cloud` asks the service, which makes the VM, vouches for it to every Mac on the account, renews the voucher while the task runs, and withdraws it when the VM is gone. Their Mac needs no `kanna-cloud`, no `cloud.host` and no `cloud.key`.

The service is `kanna-cloud serve`: Kanna's operator tool, kept running, holding Cloud's key. It runs the same steps `kanna-cloud provision` and `release` run by hand. VMs are still reached on the LAN through the host's door; relays come in V2.

## Contents

1. [Trying it](#1-trying-it)
2. [The flow](#2-the-flow)
3. [Accounts](#3-accounts)
4. [The link to the service](#4-the-link-to-the-service)
5. [Vouchers](#5-vouchers)
6. [Reaching the hosts](#6-reaching-the-hosts)
7. [Running the service](#7-running-the-service)
8. [Interfaces](#8-interfaces)
9. [Limits](#9-limits)

## 1. Trying it

```sh
kanna cloud join you@example.com     # a code arrives by email; type it
kanna cloud                          # the account, its Macs and its Cloud tasks
kanna task new "Fix the notes" "Fix the typo in README.md" --cloud
kanna task done task-3f9a            # its branch home; the service destroys the VM
```

## 2. The flow

```mermaid
sequenceDiagram
    participant A as your daemon
    participant S as kanna-cloud serve
    participant H as r720-1
    participant V as the task's VM
    A->>S: join EMAIL
    S-->>A: (a code, by email)
    A->>S: confirm EMAIL CODE ACCOUNT-KEY
    S->>S: the account, this device, the key's hash
    A->>S: task T, signed in
    S->>H: provision T for the account's devices
    H->>V: make the VM, tenant T
    S-->>A: VM key, door, voucher (account, T)
    A->>V: dial the door, transfer T (as in the Prototype)
    Note over A,S: every minute: vouchers, renewed or withdrawn
    A->>S: release T, after its branch is home
    S->>H: close the door, destroy the VM
    S->>S: withdraw T's voucher
```

## 3. Accounts

- **Joining:** `kanna cloud join EMAIL` asks the service for a code, which it emails: six digits, good for 10 minutes and 5 tries, at most one a minute and five an hour per address. The daemon then makes a 32-byte account key, sends it with the code, and keeps it in the Mac's Keychain (`cloud-account`); the service keeps its SHA-256 and the email.
- **A key per Mac:** each Mac that joins makes its own account key, bound to that daemon's endpoint key. The account's **devices** are those endpoint keys. Another Mac joins the same account by the same command; a stolen account key is useless without its daemon's `device.key`, and a Mac leaves (`kanna cloud leave`) without touching the others, once no VM of the account still takes its streams: each VM keeps the devices it was made for.
- **Signing in:** every request carries the account key over the link (§4), whose other end is Cloud's pinned key, so it reaches only the service. The service checks the key's hash and that the request came from that key's device.
- **Kanna v2's accounts** weren't copied: v2's source isn't on the build Macs, and this flow needs no web page or password.

## 4. The link to the service

- **Pinned per build:** the service's key and address, `KEY@HOST:PORT`, are compiled into each build from `crates/kanna-build/cloud.json`, one per channel. A dev build also takes `cloud.service` from your own config (`~/.kanna-v4/config.json`), for tests and a private service; staging and production never do. The service's endpoint key is Cloud's key, the one that signs vouchers, so one pin covers both.
- **Over kanna-net:** the daemon dials the service's key on its own ALPN, `kanna-cloud/1`, and opens one stream per request: a JSON line each way. The service is never a peer: it's in no peer log, and the daemon accepts no stream from it.
- **What the daemon asks:** `join`, `confirm`, `account`, `task`, `vouchers`, `release`, `leave` (§8). `task` waits while the VM is made, up to 8 minutes.

## 5. Vouchers

A voucher is the Prototype's, `{domain, vm, account, task, devices, expires}` signed by Cloud's key, now naming the real account and the devices the VM takes streams from, the asking Mac first. The VM is never one of them.

- **Issued** for each Cloud task, for 7 days. The VM takes streams from every device the account had when it was made, the asking Mac first: that's where its branch goes home.
- **The account's other devices:** every signed-in daemon asks for the account's `vouchers` each minute. A Mac that lacks one adds it and reaches the VM like the Mac that asked: the task's record comes from the VM, within what a task's VM may write ([Cloud §10](kanna-cloud.md#10-threat-model)), and its commands go there.
- **Relayed writes are signed:** each device signs every write it sends a task's VM (§10 of [Cloud](kanna-cloud.md#10-threat-model)); another Mac takes a write the VM passes on in a device's name only with a signature from a device the voucher names.
- **Renewed:** a voucher with under 3 days left, or one from before vouchers named their devices, is signed again for 7 more when asked for; the daemons swap it in.
- **Withdrawn:** once a release has destroyed the VM, the service drops its voucher and answers it as `withdrawn`; each daemon drops it and closes any link to that key.

## 6. Reaching the hosts

**Decided: C** (with the user, 2026-12-10). The service has to run `kanna-cloud`'s steps on r720-1 (172.16.0.11), behind the home router. Today those steps are `ssh` with passwordless sudo, from the Mac running `kanna-cloud`.

| | Option | Costs | Edge compromised means |
|---|---|---|---|
| **A** | **The service on the edge; each host dials out to it.** `kanna-cloud host` runs on r720-1 as a unit, holds an iroh link to the service, and runs only named steps (`provision`, `release`, `list`) with checked arguments, locally | a host agent and its step protocol; the steps run locally instead of over ssh | can make and destroy tenant VMs; no shell on the host |
| **B** | **The service on the edge, ssh over a tunnel** (WireGuard or a reverse ssh tunnel from home to GCP) | little code: today's ssh steps, unchanged | root on r720-1, inside the home LAN |
| **C** | **The service at home** (r720-1 or the Mac Studio), ssh over the LAN; the edge only relays (V2) | none now; a move to A later, when VMs are on more than one network or a provider | nothing: the edge holds no Cloud key |

**C now, A when Cloud leaves the LAN.** Customers find the service by its pinned key, so where it runs is a deployment choice they never see: moving it later changes no build's pin, only the address. In V1 every VM is on the home LAN anyway, so a service at home loses nothing and keeps Cloud's key and the accounts off an internet-facing machine that also runs a relay. A, not B, is the target once hosts are elsewhere: the edge must never hold a root ssh key into the LAN. The service runs on r720-1 itself, as the user `kanna-cloud`, and its host is `local`: the same steps, run with `bash` instead of over `ssh`. That user has passwordless sudo, as the ssh account `kanna-cloud` used by hand has today, so a hole in the service is root on r720-1; a narrower sudo rule wouldn't change that, since Incus administration is root-equivalent. Named steps run by a restricted manager on the host (option A's agent, the task "Cloud 12b: Restricted host VM manager") take that away.

## 7. Running the service

- **State:** `cloud.key`, `accounts/ACCOUNT.json`, `vms/INSTANCE.json` (the records `kanna-cloud` already keeps), in `kanna-cloud`'s folder; written whole and renamed.
- **Config:** `serve.json` beside the state: `port` (UDP, 7480), `address` (what it prints in its pin), `hosts` (`local`, or ssh destinations; the first is used), `tarball` (the Kanna each VM runs, else the latest release), `agents`, `mail`; for tests, `backend` (a program run as `make TASK DEVICES` and `release INSTANCE` in place of the hosts) and `codeEvery` (seconds between codes to one address).
- **Mail:** `mail` is a command run with the address and subject as its arguments and the message on stdin; the service holds no mail credential. In production it's `scripts/cloud/mail-resend.sh`, which sends through [Resend](https://resend.com) from `Kanna Cloud <cloud@tampopomyoko.com>` (Kanna has no mail domain of its own yet) with the API key in `/etc/kanna-cloud/resend-key`. Tests write the message to a file.
- **Deploy:** `scripts/cloud/deploy-service.sh DEST [--dry-run]` builds `kanna-cloud` for Linux, then on DEST (an ssh destination with sudo) makes the `kanna-cloud` user and its folder, installs the binary, the mail script, `serve.json` and a systemd unit, and prints the service's `KEY@ADDRESS` to pin. `--dry-run` prints every command and changes nothing.

## 8. Interfaces

| Command | Does |
|---|---|
| `kanna cloud join EMAIL` | asks for a code, prompts for it, keeps the account key in the Keychain |
| `kanna cloud` | the account's email, its devices (this one marked), its Cloud tasks |
| `kanna cloud leave` | this Mac leaves the account; refused (`busy`) while any of the account's VMs takes its streams |
| `kanna task new NAME [MESSAGE] --cloud` | `no_account` until this Mac has joined |
| `kanna-cloud serve [--config FILE]` | the service |

| Request (`kanna-cloud/1`) | Answer |
|---|---|
| `join {email}` | `{sent}`; `too_soon` |
| `confirm {email, code, key}` | `{account}`; `bad_code`, `expired` |
| `account {key}` | `{email, devices, tasks}` |
| `task {key, task}` | `{vm, addrs, voucher}`; `failed` with why |
| `vouchers {key}` | `{vouchers: [{task, vm, addrs, voucher}], withdrawn: [vm]}` |
| `release {key, task}` | `{released}`; any device of the task's account |
| `leave {key}` | `{left}` |

Every request but `join` and `confirm` refuses with `signed_out` when the key or its device doesn't match.

| Code | |
|---|---|
| `crates/kanna-net/src/cloud.rs` | the `kanna-cloud/1` link: the service's endpoint, a request from a daemon, the pin |
| `crates/kanna-cloud/src/service.rs` | accounts, codes, VMs, vouchers, behind a `Backend` (hosts, or a program) and a `Mail` |
| `crates/kanna-daemon/src/cloud.rs` | the account key, the pin, the `cloud` command |
| `crates/kanna-daemon/src/tasks/cloud.rs` | a Cloud task asked for, vouched, polled, released |
| `scripts/cloud/deploy-service.sh`, `mail-resend.sh` | §7 |

## 9. Limits

- A Mac that joins after a VM was made doesn't reach that VM.
- A lost Mac can't be put off the account from another Mac yet: its key and device stay good until it leaves.
- Every VM runs the service's one tarball, so a Mac on another protocol can't link to it ([versions](machine-versions.md)).
- A restart of the service while it makes a VM loses that request: the task stops on the Mac saying why, and the half-made VM is left for `kanna-cloud release`.
- Only the asking Mac takes the branch home; another Mac's Done is sent to the VM, which still sends the branch to the Mac that asked.
- The service is one process: while it's down, `--cloud` fails with `unreachable` and vouchers aren't renewed (a week's grace).
- LAN only, as in [the Prototype §5](cloud-prototype.md#5-the-door).
