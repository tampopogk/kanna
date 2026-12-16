# Kanna Cloud

**Status:** the [Prototype](cloud-prototype.md) and [the service on r720-1](cloud-service-v1.md) were built and are removed from main by `cloud-sign-in`; [the hosted service](cloud-service.md) and [relays](cloud-relays.md) are proposed (10 Dec 2026); the rest is planned · **Beside:** [the customer's own machines](machines.md) · **Parts:** [the Prototype](cloud-prototype.md), [the service](cloud-service.md), [installing a host](cloud-provisioning.md), [how Kanna provisions](cloud-vms.md), [build Macs](build-macs.md), [build Mac isolation](build-mac-isolation.md) · **Order:** [build order](machines-build-order.md#kanna-cloud)

**Kanna Cloud is Kanna's product:** a paid service that runs work for its customers on Kanna's servers. A customer uses it from Kanna itself (the app and the `kanna` CLI), signed in to a Cloud account. **They see only tasks:** any task can run on the cloud instead of on one of their machines, and Kanna provisions whatever it runs on. Hosts, VMs and their records are Kanna's internal business, run with Kanna's own tool, `kanna-cloud`, which no customer installs.

**It runs on Kanna's infrastructure, not on [the customer's own machines](machines.md).** Those are the machines the customer decided to trust and that belong to them, in their signed peer log; nothing Kanna runs ever joins them. A Cloud task runs on a VM of Kanna's, which the customer never sees, names or manages, and their Kanna reaches it through Kanna Cloud, signed in with their account. Pairing machines and moving tasks between them is free and needs no Cloud account.

**The problem it solves.** Kanna's agents run on the customer's own machines, which limits them three ways:

- **Capacity:** a laptop runs a few agents at once before it slows down, while a Shelf can hold far more work than that. Cloud can work through it with tens or hundreds of agents at once.
- **Availability:** a task stops when the laptop sleeps, closes or leaves the network; work queued on the Shelf waits for it.
- **Setup:** running a server of their own means buying it, installing Kanna, keeping it secure and updated, and giving it git and agent credentials by hand; building Apple code from Linux needs a Mac besides.

Kanna Cloud removes all three for a price. Its main use is **working through the customer's Shelf** with as many agents as the Shelf has tasks, with the laptop closed (§5). A single task sent to the cloud also runs at once, on a clean machine of its own, whether their laptop is open or not, with Apple builds on Kanna's Macs. They manage nothing but the task.

It is open source like the rest of Kanna. **A self-hosted Kanna Cloud is the same software run by someone else**: whoever runs it is the operator, and everything below about Kanna as operator applies to them.

## Contents

- [Prototype stage](#prototype-stage)
1. [Rules](#1-rules)
2. [What a customer gets](#2-what-a-customer-gets)
3. [Keys a customer gives Cloud](#3-keys-a-customer-gives-cloud)
4. [How Kanna runs it](#4-how-kanna-runs-it)
5. [Cloud tasks](#5-cloud-tasks)
6. [The link to Kanna Cloud](#6-the-link-to-kanna-cloud)
7. [Directory and relays](#7-directory-and-relays)
8. [Build Macs](#8-build-macs)
9. [Agent sign-in on Kanna-run machines](#9-agent-sign-in-on-kanna-run-machines)
10. [Threat model](#10-threat-model)
11. [Open questions](#11-open-questions)
12. [Glossary](#12-glossary)

## Prototype stage

**Two parts, in this order** (decided 10 Dec 2026):

1. **Signing in pairs your machines:** sign in on several machines and the phone with one account and they are each other's machines, from any network, with no pairing code ([signing in pairs your devices](cloud-pairing.md), proposed 13 Dec 2026). It needs [the service](cloud-service.md) on Cloudflare and [Kanna's relay](cloud-relays.md), and no VM.
2. **VMs for your tasks:** everything below about Cloud tasks, on hosts like r720-1, reached through the same service and relay.

The first stage built ([the Prototype](cloud-prototype.md), Cloud V0, removed from main until VMs for tasks): `kanna task new … --cloud` makes a VM on r720-1, in this spec's shape: a link from the customer's daemon to the VM with a voucher for that one task (§6), the repo and branch as bundles (§5), the VM never in their peer log and holding no git credential.

[The service on r720-1](cloud-service-v1.md) (V1) adds accounts by emailed code, the link to the service and vouchers for every Mac on the account; [the hosted service](cloud-service.md) and [relays](cloud-relays.md) replace it and take it off the LAN. Still to come: moving a task to the cloud (V3), the laptop closed (V4), the cloud Shelf (V5), the cloud planner (V6), placement (V7), and billing and quotas (V8). [The build order](machines-build-order.md#kanna-cloud) says what each slice adds.

## 1. Rules

- **Customers see tasks, not machines.** No customer command reaches a host, names a VM or asks for a machine. Making, setting up and destroying VMs is Kanna's (`kanna-cloud`, and later the provisioning service behind accounts).
- **A VM never holds two customers.** Each is one customer's, from creation to destruction, and is never handed to another.
- **The operator can see the customer's code.** A machine that runs a customer's agent sees their code, their agent's credentials and its transcripts, whoever operates it. End-to-end encryption protects only what passes through the directory and relays.
- **Two ways a device becomes yours.** Pairing by code: a signature from one of your own devices and a gesture in the app, which Cloud can withhold but never forge. Signing in to your account: a device on your account is trusted once each of your devices has checked, itself, Apple's proof of its sign-in, made for that device's key (decided 13 Dec 2026), so the service carries proofs but can't add a device; kept apart from the signed peer log, each join announced on your other devices ([signing in pairs your devices](cloud-pairing.md#2-trust)).
- **Nothing Kanna runs joins the customer's machines.** A Cloud VM is never in their peer log; their Kanna reaches it through its link to Kanna Cloud, which vouches for it for one task only (§6).
- **Tenants are isolated by VMs,** Linux and macOS alike, with the network enforced on the host. Host accounts are never the boundary.
- **Cloud covers only what needs servers:** Cloud tasks, the directory and relays, build Macs, and later push and an always-on Shelf copy. The phone away from the LAN works through your own relay ([phone link §4](mobile-link.md#4-the-path)). Everything else is the customer's own machines', and free.

## 2. What a customer gets

| Offer | The customer does | Kanna does | The customer sees |
|---|---|---|---|
| **Cloud tasks** | `kanna task new … --cloud`, or moves a task there (`kanna task move TASK --cloud`) | makes a VM for that task alone, runs it there, destroys the VM when the task is done (§5) | the task, on their Desk or Shelf like any other; never the VM |
| **Directory and relays** | signs their machines in to their account | publishes their peer log, carries pairing, relays traffic (§7) | their machines finding each other anywhere |
| **Build Macs** | runs a task (on the cloud or a Linux machine of theirs) that builds Apple code | runs the build on a macOS VM of theirs (§8) | `xcodebuild` working as if local |

## 3. Keys a customer gives Cloud

| Key | For | Where it lives | Who can read it |
|---|---|---|---|
| **Device key** | authenticates their Kanna to the service: each request is signed by it | the daemon's own key, in `device.key`; the service keeps the public half ([accounts and devices](cloud-service.md#3-accounts-and-devices)); V1's separate account key goes | the customer |
| **Git access: none by default** | — | the VM gets the repo as a git bundle from the customer's Kanna and hands back branches the same way (§5); it never holds a credential for the customer's git host | — |
| **Git access, opt-in** | fetching new commits, pushing finished branches and opening pull requests with the laptop closed | a GitHub App installed on chosen repos; its tokens go only to the project's **cloud planner** (§5), never to a task's VM | the planner's VM, so the operator |
| **Agent account** | the agent runs on their own Claude or Codex usage | supplied as to any of their machines ([agent sign-in](agent-sign-in.md)); a Codex ChatGPT login stays on their Mac and the VM gets short-lived tokens | the VM, so the operator, for a setup token or API key (§9) |

Kanna never holds the customer's GitHub sign-in, and by default no Cloud VM can push anywhere: the customer's own Kanna fetches a task's branch and pushes it, as for a task on any of their machines.

### Joining and billing

No web app of Kanna's own: a customer joins from Kanna and pays on a payment provider's page.

- **Signing in:** with Apple or GitHub, in the app on a Mac or the phone, or `kanna cloud join` on a machine with no app, which shows a code to confirm in any browser. The device's own key joins the account. Another machine or phone of theirs joins the same account the same way ([accounts and devices](cloud-service.md#3-accounts-and-devices)).
- **Billing:** the first time it's needed (`kanna cloud join` on a paid plan, or the first Cloud task), Kanna opens the payment provider's hosted checkout page in the browser (Stripe Checkout, say) to take card details; nothing about payment passes through Kanna. `kanna cloud billing` opens the provider's own customer portal for invoices, cards and cancelling.
- **`kanna cloud`** shows the account, its plan and what it's used this month; `kanna cloud leave` closes the account, after its tasks are done or stopped.

## 4. How Kanna runs it

```mermaid
flowchart LR
    subgraph YOU["the customer's own machines"]
        MBP["Kanna.app + daemon<br/>mbp"]
        OWN["their own Linux / Macs"]
    end
    subgraph K["Kanna Cloud (the operator's)"]
        DIR["directory<br/>accounts · published peer logs<br/>PAKE relay"]
        REL["relays"]
        subgraph R720["R720 hosts · Ubuntu + Incus"]
            VA["user A's VMs"]
            VB["user B's VMs"]
        end
        subgraph BM["build Mac hosts"]
            MA["A's macOS VM"]
            MB["B's macOS VM"]
        end
    end
    MBP <-.->|"directory, relayed or direct"| DIR & REL
    OWN <-.-> REL
    REL <-.-> VA
    VA ==>|"build jobs"| MA
    VB ==>|"build jobs"| MB
    classDef kanna fill:#2f6f4f,stroke:#6fcf97,color:#ffffff
    classDef os fill:#4a4a55,stroke:#9a9aa8,color:#ffffff
    class MBP,OWN,VA,VB,MA,MB kanna
    class DIR,REL os
```


| Piece | Runs on | Is |
|---|---|---|
| Tenant VMs | a backend: R720 hosts with Incus now, AWS or GCP later | the Linux VM one Cloud task runs on |
| Provisioning service | Kanna's servers | accounts and account keys; takes requests, makes and releases VMs on hosts (before it exists, `kanna-cloud` by hand) |
| Directory | Kanna's servers | each account's published peer log, relay URLs and addresses; carries PAKE messages |
| Relays | Kanna's servers | `iroh-relay`, the same as one a customer runs themselves |
| Build Macs | Kanna's Macs | tenant-exclusive macOS VMs that run Linux tasks' Apple builds |

**Provisioning, internal** ([how Kanna provisions](cloud-vms.md)):

**Where VMs run is a backend, not the design.** The first backend is Incus on Dell R720s, bought because they are the cheapest yen per GB of RAM; later ones are likely AWS or GCP. `kanna-cloud` hides which: it makes, sets up and destroys a VM for a task, and each backend does that its own way (Incus on a host, or the provider's API). What the rest of Cloud relies on is the same for all of them: a fresh Linux VM per task, isolated as below, destroyed with its disks when the task is done. On a provider, the isolation is its VPC, security groups and per-VM disks instead of the host's bridge and ACL.

**Kanna's public edge** (proposed) is the GCP e2-micro behind `relay.kanna.build`, which today runs your own relay ([remote terminals §3](remote-terminals.md#3-your-relay)): a relay, and later the provisioning service's public endpoint. Nothing is forwarded inbound to the R720s. Each host, and each task's VM, dials out (to the relay, and the host to the service over an iroh link of its own), so the R720s stay behind the home router with no open port. Relayed traffic is terminal and diff streams, which are small, and GCP bills it as egress; a task's git and package traffic goes straight from the VM to the internet, never through the micro. If the relay gets busy, or a customer's Kanna can't punch through to a VM, a larger relay or one per region comes before any forwarding.

With the R720 backend:

1. **A host:** `scripts/cloud/provision-idrac.sh` installs Ubuntu Server on an R720 through its iDRAC ([installing a host](cloud-provisioning.md)); `kanna-cloud setup-host` adds Incus, the tenant bridge, its ACL and profile, and the pool.
2. **A VM:** `kanna-cloud provision` makes an Incus VM (Ubuntu 26.04, stock cloud image) for one Cloud task and runs [server setup](machine-setup.md) in it; Kanna Cloud then vouches for its key for that task (§6).
3. **Releasing** destroys it with its disks, snapshots, logs and network state; nothing of it is reused (§10).

- **Networking, on any backend:** a tenant VM reaches the internet and relays, never another tenant's VM, the host's or provider's management or Kanna's LAN; enforced outside the VM (on the host, or by the provider's network), IPv4 and IPv6. Customers reach their VMs through iroh: direct when it can punch through, else relayed.
- **The service** is `kanna-cloud serve`, holding Cloud's key and running these steps; it runs at home on r720-1 while every host is on that LAN ([the service §6](cloud-service-v1.md#6-reaching-the-hosts)).

## 5. Cloud tasks

A task the customer sends to Cloud runs on a VM made for it alone, which they never see.

- **The VM is Kanna's, not one of their machines.** Their Kanna reaches it through Kanna Cloud (§6), which vouches for it for this task alone; [task transfer](task-transfer.md) carries the task there and its work back over that link. The task shows where it is as `cloud`; no VM is ever listed or named.
- **The task's repo** reaches the VM as a git bundle, the way [task transfer](task-transfer.md) already carries a task's branch (no clone on the VM's own credentials): the commits the task needs, less what the VM already has. The work comes back the same way, as local branches in a bundle, which the customer's Kanna fetches into its clone.
- **Done, stopped for good or moved off:** the VM's work is transferred back as a bundle, Kanna destroys the VM, and Kanna Cloud withdraws its voucher.
- **No gesture per task:** the customer turned Cloud on by joining it (§3); sending a task with `--cloud` is the request. Nothing is added to their machines, so there is nothing to confirm.

### The Shelf in the cloud

The main use of Cloud: the customer's Shelf is worked through on the cloud, many tasks at once, whether their laptop is open or not.

- **Cloud holds a copy of the Shelf** for each account that turns it on: every waiting task with its first message, project, agent and `--after` dependencies, kept in step with the customer's machines. A task added or changed on a machine reaches it, and its state comes back. It's a replica like any other machine's ([tasks §1–2](machine-tasks.md)), held by the service, not by a peer in the customer's log.
- **Cloud is a Shelf runner** with a limit the customer sets (`shelf.cloud`, tasks at once) instead of `shelf.runners`: it starts waiting tasks oldest first, unblocked ones only, each on its own VM.
- **Which tasks:** those sent with `--cloud`, and, when the customer turns it on, every waiting task their own machines haven't started within a delay. A task can be kept off the cloud (`--local`).
- **With the laptop closed** nothing needs it: Cloud has the task, a copy of the repo and the agent account (below). A task that needs the customer stops and waits, as on the Desk. When it's done, its branch waits on the service as a bundle, and the customer's machines fetch it, and see the task done, when they next sync.
- **What Cloud must hold for that,** which the open-laptop path didn't: a copy of each project's repo, which the customer's machines keep up to date with bundles as they sync (so Cloud never needs git access to fetch it), and the agent account (a Claude setup token or API key; a Codex ChatGPT login needs its holder on the service instead of the Mac). The operator could read both, as it can read everything on the VMs (§1).
- **The cloud planner holds the project's git access** (when the customer opts in, §3), and nothing else does. It fetches from the git host and sends tasks bundles, takes their finished branches back as bundles, and pushes them or opens pull requests. Task VMs stay without credentials, so prompt-injecting one of hundreds of task agents can't push; the one agent that can is the planner, which also holds the Shelf.
- **The planner goes with it** (proposed): a project whose Shelf runs on the cloud can have its planning agent run there too, on a VM of its own that stays up while the cloud Shelf is on. The customer's Desk shows that planner as it shows one on another machine today ([links §4](machine-links.md#4-projects-desks-and-claims)): the app attaches to it when open, and it keeps steering the Shelf (planning, answering tasks' messages, unblocking) when the laptop is closed. There is still one planner per project, on the laptop or on the cloud, never both.
- **Messages across the cloud and the customer's machines:** today a message is a row in one daemon's `kanna.db`, delivered by that daemon to an agent it runs ([agent messaging](agent-messaging.md)). With tasks spread over machines and the cloud, a message becomes a record in the replicated Shelf, addressed to a task ID or the project's planner, not to a daemon. Whichever machine runs the recipient (a customer's machine, a task's VM, the planner's VM) delivers it at the end of the recipient's turn, as now, and marks it delivered for everyone. A message to a task or planner that no one is running waits in the Shelf, and it wakes a stopped task wherever the task runs.
- **Scale:** hundreds of tasks at once is hundreds of VMs, so the backend matters (§4): a provider's capacity on demand, with the R720s as the cheap base.

## 6. The link to Kanna Cloud

The customer's Kanna holds one link to Kanna Cloud, not a pairing: Cloud is a service they signed in to, not a machine they trust.

```mermaid
sequenceDiagram
    participant A as customer's daemon (mbp)
    participant C as Kanna Cloud service
    participant V as the task's VM
    A->>C: iroh link to Cloud's pinned key, signed in with the account key
    A->>C: run task T on the cloud
    C->>V: make the VM, server setup
    C->>A: voucher {VM key, account, task T, expiry}, signed by Cloud
    C->>V: the account's device keys, for task T
    A->>V: dial V (relay), check the voucher
    A->>V: transfer task T: branch bundle, record
    V-->>A: terminal, diff, files of task T only
    V-->>A: task T done: branch bundle back
    C->>C: destroy V, withdraw the voucher
```

- **Cloud's key is pinned** in each build of Kanna (one per channel, with the service's address); the customer's daemon dials it and signs in with the account key (§3); through Kanna's relay from V2 ([the service §4](cloud-service-v1.md#4-the-link-to-the-service)).
- **A voucher, not a peer-log entry:** for each Cloud task, Kanna Cloud signs `{VM key, account, task, expiry}`. The customer's daemon accepts streams from that VM's key only with a current voucher, and only for that task: its Shelf record, its terminals, files and diffs, its transfer. Never `kanna --host`, `machine` commands, other tasks or other projects. The VM accepts streams only from the account's device keys that Cloud gave it. A VM can't dial a customer behind NAT, so the customer's daemon dials and the VM's streams come back over that connection.
- **The customer's peer log never changes:** no Cloud key can add, revoke or sign anything in it. Their own machines pair, trust and revoke each other exactly as without Cloud; the account's devices are trusted beside it, not in it ([signing in pairs your devices §4](cloud-pairing.md#4-beside-pairing-by-code)).
- **The Shelf in the cloud** (§5) is a replica held by the service, synced over the same link.

## 7. Directory and relays

[Relays](cloud-relays.md) and [the service](cloud-service.md) (proposed: a Cloudflare Worker).

- **The directory** holds each account's devices, each one's relay URL and last addresses, so the account's machines and phone find each other anywhere; it is also the list a daemon trusts for its account ([signing in pairs your devices §3](cloud-pairing.md#3-the-accounts-devices-on-a-daemon)).
- **Relays** are `iroh-relay`, as for a relay a customer runs; Kanna's are run for all tenants.
- **Later, on the directory:** push notifications, and a Kanna relay for a phone whose owner runs none. About $5 a month, as decided before; VM and build-Mac time are priced with billing.
- **A scheduler** can own every waiting task of a user's VMs and assign them centrally instead of runners asking ([tasks §2](machine-tasks.md#2-owners-and-grants)).
- **Placement by capability.** Each machine advertises its capabilities (OS, architecture, cores, RAM, Xcode versions, display) in its peer log entry ([identity §3](machine-identity.md#3-the-peer-log)). A task's `needs:` (`needs: xcode`, `needs: linux`) is matched against them, by a runner before it asks or by the scheduler, so a task goes only where it can run. It's Cloud's infrastructure: the app doesn't show capabilities ([links §5](machine-links.md#5-paths-the-machines-tab-and-offline)).

## 8. Build Macs

A Linux task's `xcodebuild`, `xcrun`, `simctl` and chosen `swift` calls run on a build Mac against the agent's worktree, as if Xcode were local, and a remote task's `.app` is fetched to the MBP's Simulator ([build Macs](build-macs.md)). Build Macs form a **pool** shared by tenants, so every build runs in a macOS VM exclusive to one tenant, and the host never runs project code ([isolation](build-mac-isolation.md)). Build Macs are a Cloud feature: the customer's own machines aren't designed around them, and a self-hoster who wants them runs the same pool software, for example in their own Kanna Cloud.

## 9. Agent sign-in on Kanna-run machines

[Agent sign-in](agent-sign-in.md) belongs to the customer's own machines: accounts are added once on the Mac and supplied to each machine. On a VM Kanna runs:

- **What sits on the VM, the operator can read:** a Claude setup token or an API key is there in its environment. Short-lived credentials are preferred: Codex's holder model gives the VM only access tokens, with the holder on one of the customer's own devices or, for the Shelf in the cloud, the service; never a task's VM.
- **Released or revoked, its credentials are rotated:** the app asks the customer to rotate a long-lived token or key a released VM held.

## 10. Threat model

| Risk | On a machine the customer runs | On a VM Kanna runs |
|---|---|---|
| Who holds `device.key` | the customer's daemon, `0600` in its state folder | the VM's daemon, made on its first boot inside the VM; the provisioner never sees it |
| Who can sign with it | the customer and their agents (a single-tenant risk: [identity §4](machine-identity.md#4-risks)) | also the operator: host root reads a guest's disk and memory, and the R720s' CPUs have no memory encryption to stop it |
| What a signature can do | add and revoke peers (with a gesture) | nothing in the customer's peer log, which a Cloud VM is never in; it speaks for one task, while Cloud's voucher lasts |
| The customer's code and credentials | theirs | visible to the operator (§1, §3) |
| Reassignment | — | never: a released VM is destroyed with its disks and snapshots, its voucher withdrawn, and the next task gets a new VM with a new key |
| Other tenants | none | VMs and host-enforced networks between them (§4); build Macs per [isolation](build-mac-isolation.md) |
| The Cloud account key | — | lets whoever holds it run tasks on the account and be billed; it can't add a machine to the customer's or reach their machines |
| Cloud's own key | — | vouches for task VMs; stolen, it could vouch for a VM of the thief's, which would then reach that one task's records and streams on the customer's machines, nothing more |

- **A prompt-injected agent on a Cloud VM can read its `device.key`,** whichever agent it is: Kanna runs Claude with `--dangerously-skip-permissions` as it runs Codex with `--yolo`. Claude's `Read` deny rule stops only its file tools, and its sandbox's deny stops `cat` only while the sandbox is on, which it isn't by default and which a bypassing agent can step outside ([identity §4](machine-identity.md#4-risks)). So the design never relies on the agent not reading the key: a Cloud VM's key speaks only for its own task, through Cloud's voucher, and signs nothing in the customer's peer log.
- **What a task's VM may write** in the customer's replicated Shelf, since its key may be the agent's: only its own task's record (the birth the customer's daemon sent), only writes signed with its own key, and only these fields: `name`, `notes`, `claim`, `state` (`waiting`, `started` or `done`), `owner` naming itself, and its own `run.KEY`. Never `message`, `project`, `agent`, `after` or `on`, another device's `run.` field, or an `owner` naming anyone else. A write stamped more than 30 s ahead of the customer's wall clock waits until that clock catches up, and one whose counter is outside the clock's bound ([machine tasks §1](machine-tasks.md#1-the-replicated-shelf)) is refused, so a VM can't drag the customer's hybrid clock forward, win every later write or overflow its counter. Once its branch has landed, nothing more from it is taken. **A VM relays nothing in another device's name:** every machine takes from a task's VM only the VM's own writes. The account's other machines have the sending Mac's writes from the sending Mac itself, since signing in makes them each other's machines (§1). V1, whose Macs weren't paired, took the sending Mac's description relayed by the VM unsigned, so a hostile VM could forge it there ([service V1 §5](cloud-service-v1.md#5-vouchers)); a relay, if one is ever needed again, takes only writes signed by the device that sent them, checked against a device list Cloud signed. Nor does it choose a ref in the customer's clone: its branch lands under the name the customer's daemon sent the task with, or as `cloud/TASK`.
- **The directory** is the operator's: it can withhold peers or delay revocations, which the customer's devices also carry to each other directly. It can't forge an add to the peer log, or a device on an account: each device checks Apple's proof of another's sign-in itself ([signing in pairs your devices §2](cloud-pairing.md#2-trust)).

## 11. Open questions

- **Where a Cloud task's work lands** when the customer's Macs are all closed. **Proposed:** the branch waits on the service as a bundle; the customer's machines fetch it at their next sync, and their own Kanna pushes it, if anyone does.
- **Agent secrets and git access held by Cloud,** so tasks start while the Mac is closed (§5, the Shelf in the cloud). **Proposed:** the agent account, yes, for accounts that turn the cloud Shelf on, kept by the service, encrypted at rest; a Codex ChatGPT login's holder moves to the service.
- **No git access on task VMs** (review c12). **Proposed:** yes. The repo goes to a task's VM as a bundle and branches come back as bundles. Without the opt-in, nothing on the cloud can push, and Cloud's copy of each repo is kept up to date by the customer's machines. With it, only the cloud planner holds the credential: it fetches (so tasks can merge a newer main mid-task), pushes and opens pull requests for the whole Shelf. Private submodules and packages come through the planner too, which fetches them into the bundle.
- **Where the planner runs** when the Shelf is on the cloud. **Proposed:** on the cloud, as above, so the Shelf is steered with the laptop closed; the alternative, a laptop-only planner, leaves cloud tasks' messages waiting until the laptop opens.
- **Can Cloud's Shelf copy be encrypted from the operator?** **Proposed:** no: Cloud has to read a task to run it, and the VM sees its code anyway; it is encrypted at rest and in transit.
- **The first tenant:** **Decided:** Cloud's VMs go on the host-enforced tenant network (§4) from the first; the network check runs on each host before a second tenant.
- **A customer's own Mac as their private build Mac.** **Proposed:** not in the first Cloud milestone; the pool is Kanna's Macs.
- **Billing:** VM and build-Mac time per account, with the account key; the directory's $5 a month as decided before. Joining and paying are the CLI plus the provider's hosted pages (§3).
- **Kanna v2's accounts:** not copied: signing in with Apple or GitHub needs no password of Kanna's ([the service §3](cloud-service.md#3-accounts-and-devices)).

## 12. Glossary

| Term | Meaning |
|---|---|
| **Operator** | Whoever runs a Kanna Cloud: Kanna, or anyone self-hosting it |
| **Customer** | Someone with a Cloud account, using it from their own Kanna |
| **Cloud task** | A customer's task run on the cloud: on a VM made for it alone, which they never see, destroyed when the task is done |
| **Cloud account key** | What authenticates a customer's Kanna to the service |
| **`kanna-cloud`** | Kanna's internal operator CLI: hosts, VMs, releases; never shipped to customers |
| **Tenant** | One customer (an account), owner of their VMs and peer log |
| **Voucher** | Kanna Cloud's signed statement that a VM's key runs one task of one account, until it expires or is withdrawn |
| **Directory** | Cloud's service that publishes each account's peer log and relays pairing |
| **Incus** | The VM and container manager on the R720 hosts |
