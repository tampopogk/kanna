# Kanna Cloud: The Prototype

**Status:** built (Cloud V0), removed from main by `cloud-sign-in` ([§10](cloud-service.md#10-what-of-v1-and-v2-survives)); its stand-ins for the service are replaced by [the service](cloud-service.md) (V1) · **Part of:** [Kanna Cloud](kanna-cloud.md) · **Order:** [build order](machines-build-order.md#kanna-cloud) · **Builds on:** [how Kanna provisions](cloud-vms.md), [task transfer](task-transfer.md), [the replicated Shelf](machine-tasks.md) · **Tested:** `cargo test -p kanna --test machines_cloud`, `-p kanna-net voucher`, `-p kanna-daemon transfer::`, e2e `cloud_task`

The first Cloud stage you can try: `kanna task new … --cloud` on your Mac makes a VM on r720-1, the repo goes there as a bundle, the agent runs there, and the task sits on your Desk like any other. Done brings the branch home and destroys the VM.

It's a vertical slice in Cloud's real shape, thin: a link from your daemon to the VM, a voucher for that one task, no peer-log entry and no git credential on the VM. What's thin is who plays the service: `kanna-cloud` on your own Mac, and one hard-coded account.

## Contents

1. [Trying it](#1-trying-it)
2. [The flow](#2-the-flow)
3. [The link](#3-the-link)
4. [What stands in for what](#4-what-stands-in-for-what)
5. [The door](#5-the-door)
6. [Interfaces](#6-interfaces)
7. [Limits](#7-limits)

## 1. Trying it

```sh
cargo build --release -p kanna-cloud
kanna-cloud setup-host jeremyhale@172.16.0.11
scripts/build-linux.sh                   # a tarball of the Kanna you run
kanna-cloud key                          # Cloud's public key
```

Then in `~/.kanna-v4/config.json`, with the path of `kanna-cloud` if your daemon doesn't have it on its PATH:

```json
{ "cloud": { "host": "jeremyhale@172.16.0.11", "key": "<kanna-cloud key>", "tarball": "/path/Kanna-0.1.0-linux-x86_64.tar.gz", "command": "/path/kanna-cloud", "agents": "claude,codex" } }
```

```sh
kanna task new "Fix the notes" "Fix the typo in README.md" --cloud
kanna task pick task-3f9a                # onto the Desk, once it's on its VM
kanna task done task-3f9a                # its branch home, its VM destroyed
```

It takes 3 to 4 minutes to start. The task waits on your Shelf saying `starting on the cloud`, then shows as `cloud`. Your Kanna must be allowed on the Local Network (Privacy & Security), as for your other machines.

## 2. The flow

```mermaid
sequenceDiagram
    participant A as your daemon
    participant C as kanna-cloud (Cloud's stand-in)
    participant V as the task's VM
    A->>A: task on the Shelf, seed bundle of your branch
    A->>C: provision --task T --device your key
    C->>V: make the VM, server setup, tenant T for your device
    C->>C: open the door, sign the voucher
    C-->>A: record: VM key, door, voucher
    A->>A: check the voucher against Cloud's key
    A->>V: dial the door, transfer T: bundle, record
    V->>V: plant the clone, worktree, agent with T's first message
    V-->>A: folder, branch, pane
    Note over A,V: T's record syncs, and the app links to V, shown as cloud
    A->>V: tasks done T
    V->>V: agent quits, all work packed on the branch
    V->>A: transfer stream back: bundle of the branch
    A->>A: branch lands in your clone
    A-->>V: landed
    A->>C: release the VM
    A->>A: withdraw the voucher
```

- **Seed:** your main checkout's branch, whole, and only that. The VM's clone sits at the same place under `~/.kanna-v4/repos`, with your git name and email, and an `origin` that names the project and carries no credential: the agent commits, and nothing there can push.
- **Starting:** this is [task transfer](task-transfer.md)'s path with no handoff (`fresh`): your permission to start the task goes to the VM with the bundle, and the agent starts from the task's first message. The task leaves your Shelf and shows in `kanna task list` as on `cloud`.
- **Done, from anywhere:** `kanna task done` on your Mac, Done in the app, or the agent itself. The VM packs the worktree (uncommitted work included, as a `kanna: work in progress` commit on the branch) and sends what you lack. `kanna task done` says so: `task-3f9a is done: its branch task-3f9a came home, and its VM is being released`.
- **Landing:** the branch lands under the name your daemon sent the task with (`task-ID`), whatever the VM calls it: the VM names no ref of yours. If that's your clone's own branch, one checked out, or one it can't fast-forward, it lands as `cloud/TASK` and nothing of yours moves.
- **Failing:** a VM that can't be made, or a voucher that doesn't check, leaves the task stopped on your Shelf saying why. A task that doesn't reach its VM in 2 minutes stays with you and its VM is released. A release that fails is tried again every 30 s.

## 3. The link

Your daemon dials the VM, because a tenant VM can't reach the LAN. Streams then go both ways over that one QUIC connection, and each stream is admitted on its own.

| Who opens | Admitted by | Can do |
|---|---|---|
| your daemon, your app (certified by your daemon) | the VM's tenant record: your device key | everything on the VM |
| the VM | a current voucher in your daemon, for its key | a `sync` stream carrying `message` or `home_failed`, and a `transfer` stream with its own task going home |

- **Never to the VM:** your peer log. A connection to a vouched key swaps no logs, and `machine sync` refuses it.
- **Never from the VM:** `control`, `file`, `port` or `job` streams, so no `kanna --host`, no `machine` commands, no other task's terminals. A [remote stage's](remote-stages.md) worker on its `transfer` stream is refused too: a worker is taken only from one of your machines. A new task on the VM is refused; its messages go to the planner only.
- **One record:** every 3 s your daemon asks the VM for writes after its vector, keeps only the ones a task's VM may make ([Cloud §10](kanna-cloud.md#10-threat-model): T's record, signed with the VM's own key, its fields only, stamped at most 30 s ahead of your clock), and sends back only T's. A write stamped further ahead is taken once your clock catches up; once T's branch has landed, nothing more is taken. The VM never learns another task's record.
- **Your side of a command:** a `kanna task` command naming a cloud task (`pick`, `stop`, `start`, `shelve`, `activate`, `park`, `name`, `messages`, `show`, `edit`) goes to its VM over the `sync` stream, and only your key's are taken.
- **Messages:** `kanna task send TASK` reaches the VM's queue, and the agent's `kanna task send planner` reaches this repo's planner, each as a `message` over `sync`.

A voucher lasts 7 days and is checked on every stream. The VM's `device.key` speaks for one task, as [Cloud §10](kanna-cloud.md#10-threat-model) requires.

## 4. What stands in for what

| The real shape | Here | Slice that replaces it |
|---|---|---|
| The service takes the request and provisions | your daemon runs `kanna-cloud` | V1, **built**: [`kanna-cloud serve`](cloud-service.md) |
| Cloud's key, pinned in each build | `cloud.key` in your config | V1, **built**: [pinned per build](cloud-service-v1.md#4-the-link-to-the-service) |
| Accounts and sign-in | one account, `owner`, whose only device is the Mac that asked | V1, **built**: [accounts by emailed code](cloud-service-v1.md#3-accounts) |
| Cloud withdraws the voucher | your daemon drops it, after the release | V1, **built**: [vouchers](cloud-service-v1.md#5-vouchers) |
| Relays, the VM dialling out | a door on the host, LAN only | V2 |

Since V1, §1's setup and §6's `cloud.host`, `cloud.key`, `cloud.command`, `cloud.tarball` and `cloud.agents` are gone: a Mac joins with `kanna cloud join EMAIL`, and the service's `serve.json` names the host, tarball and agents.

Skipped outright: `kanna task move --cloud` (V3), the laptop closed (V4), the cloud Shelf (V5), the cloud planner (V6), placement (V7), billing, quotas and a second tenant (V8). [The build order](machines-build-order.md#kanna-cloud) says what each adds.

## 5. The door

The tenant network drops all ingress and a VM can't reach the LAN, so a LAN-only link needs one way in. `scripts/cloud/door.sh` adds, per VM, an Incus network forward from a random UDP port on the host's LAN address to the VM's port 7470; `setup-host` adds one ACL rule, ingress UDP 7470 from the host's LAN. Release closes the door first.

Replies pass the VM's egress ACL as established flows; a VM still can't open anything to the LAN. Checked on r720-1 (2026-11-04): a datagram from the Mac reached the VM and was answered, and the VM's own connection to the router timed out. The door goes in V2, when VMs dial out to a relay.

## 6. Interfaces

| Command | Does |
|---|---|
| `kanna task new NAME [MESSAGE] --cloud` | `tasks {action: "new", cloud: true}`; `no_cloud` without `cloud.host` and `cloud.key`; `--after` and `--on` are refused |
| `kanna-cloud key` | prints Cloud's public key, making `cloud.key` beside the records on first use |
| `kanna-cloud provision HOST --task TASK --device KEY [--tool FILE] …` | also adds `task`, `addrs` and `voucher` to the record; `--tool` copies a program into the VM's `~/.local/bin`, for tests |
| `kanna machine tenant TASK DEVICE…` | makes this daemon a task's VM, once; refused on a paired machine, and from another machine. A tenant then pairs with nothing: `machine pair` and `phone pair` are refused on it |

| Config | |
|---|---|
| `cloud.host`, `cloud.key` | the host's ssh destination; Cloud's public key (both required). Read from `~/.kanna-v4/config.json` only: a repo's file can't name a command or a host |
| `cloud.command`, `cloud.tarball`, `cloud.agents` | `kanna-cloud`'s path; a Linux tarball, else the latest release; `provision --agents` |

`tasks locate` answers a task on one of your Cloud VMs as here, so `kanna task …` and pane commands on it go to your own daemon, which reaches the VM over its link; a VM is never a `--host` ([machines §5](machines.md)).

The voucher is `{body: {domain, vm, account, task, expires}, signature}`, signed by Cloud's key (`kanna_net::voucher`). `machine status` adds `cloud` (your vouched VMs) and `tenant`. `kanna.db` adds `cloud_vms (task, vm, state, doc, at)`; state goes `sending`, `running`, `releasing`, `done`.

## 7. Limits

- A VM that stops answering holds its task: `kanna task done` fails with `unreachable`, and `kanna-cloud release` is the way out; the branch is lost with it.
- Kanna stopping during provisioning leaves the task stopped and the VM up, listed by `kanna-cloud list`.
- Messages reach the planner and the user, not other tasks. A message to the VM fails while it can't be reached; it doesn't wait.
- Agents: a Claude setup token or an API key reaches the VM with [your accounts](agent-sign-in.md). A Codex ChatGPT login doesn't work there, since the VM can't ask your Mac for tokens. Your accounts are on the VM before its task arrives, and its setup marks Claude's onboarding done, so the first agent starts signed in. Claude's folder-trust question still waits for you on the Desk, and it starts on "No, exit".
- The VM's tabs vanish with it; only the branch comes home.
- Ignored files, LFS objects and submodules don't go, as in [transfer §7](task-transfer.md#7-limits).
- macOS keeps unsigned binaries off the LAN ([links §8](machine-links.md#8-limits)), so the e2e reaches the door through `tools/udp-relay` on loopback, which carries the datagrams over `ssh` to the host and sends them to the door from there: Apple's `ssh` reaches the LAN where the relay's own Python may not, so `cloud_task` needs only the ssh access it provisions with, not Local Network permission for anything on the Mac.

**Tested on r720-1** (2026-11-04, e2e `cloud_task`, a private instance with the app and a real VM, the mock agent): the task on the Desk as `cloud · Direct · LAN`, its terminal read back through the app, a diff of the VM's worktree shown, messages both ways, no git credential on the VM, Done bringing the branch home; no instance, door or voucher left. VM ready in 159–239 s. 

**Tried with a real agent on r720-1** (2026-11-04, the dev app on the Mac, Claude Code 2.1.318): the app's daemon reached the door directly with no relay, so macOS Local Network doesn't stop a signed app. Claude read the README, fixed it and committed; Done brought the branch home under the user's git name and destroyed the VM; nothing was left on r720-1. That run waited on one key press, the folder-trust question.
