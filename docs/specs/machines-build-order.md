# Machines Build Order

**Part of:** [your machines](machines.md) and [Kanna Cloud](kanna-cloud.md) · **Build isolation:** [shared build Macs](build-mac-isolation.md)

Each slice is one agent's task and leaves `main` releasable. **Your machines** come first, then **Kanna Cloud**. Slice numbers are the tasks' names (`Machines 6`, `Cloud 7`), not the order; Cloud's V slices do run in order. The tasks' first messages predate the decisions in these specs and their part specs; where a slice below differs from its task, this spec wins (**Changed**).

**Test rig:** two daemons are two instances on one Mac ([instances](instances.md)), or an instance on this Mac and a Linux VM: a lima VM, or an Incus VM on r720-1 standing in for a Linux machine of the user's. r720-1 is Kanna Cloud's first host (Ubuntu 26.04.1).

**Models first.** Each risky part gets a model before its slice: a throwaway prototype in `references/prototypes/<name>/` or a mockup in `references/mockups/`. Its slice starts once the model shows the risk is handled, and its tests then compare the product with the model. Each model is its own task.

## Your machines

The first milestone: your own machines, LAN first, your own relay or a fixed address. One tenant, so no tenant isolation; it neither includes nor depends on build Macs, a Cloud feature.

| Risk | Model | Shows | Before slices |
|---|---|---|---|
| iroh's reach and speed | [fleet-net](../../references/prototypes/fleet-net/README.md): two endpoints in Rust, LAN discovery, a relay on the e2-micro, `kanna/1` streams of each kind | a direct path on the LAN, hole punching from away, relay fallback; echo delay and throughput for each, the standard slice 8 is held to | 2, 3, 8 |
| Pairing and the peer log | `fleet-pairing`: Python, a PAKE over a code, a signed log between three simulated devices | a forged key refused; mutual revocation; a revoked key never re-added | 2 |
| Desks across machines | `references/mockups/fleet.html` | a Desk per project with tasks on several machines; the Machines tab; a card on a relayed or offline machine | 3 |
| The replicated Shelf | `fleet-backlog`: Python, N simulated daemons with partitions | the store chosen; two runners asking at once; an owner going away; a scheduler taking over | 10 |
| Transfer | `fleet-transfer`: a script between two home folders | bundle, `reset --soft`, the transcript moved, Claude and Codex carrying on (the product moves a handoff instead) | 11 |
| Shared agent accounts | `agent-sign-in`: probes on two VMs | one setup token on many machines at once; Codex on access tokens from a holder | S1 |

| # | Task | Slice | After |
|---|---|---|---|
| 1 | Machines 1: Kanna on Linux, headless | **Built.** Daemon, keeper and CLI on Linux x86_64; `server-setup.sh` and the unit ([setup](machine-setup.md)). | — |
| 2 | Machines 2: iroh endpoint and pairing | **Built** (`crates/kanna-net`): [identity §5](machine-identity.md#5-interfaces). Relays stay off until slice 8 sets one up. | 1 |
| 3 | Machines 3: The app connects to a remote daemon | **Built** ([one link per machine](machine-links.md); tested against a second daemon and an Ubuntu 26.04 VM). A link per machine through `kanna-net`, with the app's certified endpoint key; `app.hello` with `client`, `protocols` (now one `protocol`), `commit` (the `cert` in the stream header); `other_protocol`; views keyed by (machine, ID); Desks on a project, with the planner on any machine that has it; the Machines tab and path indicator, matching `references/mockups/fleet.html` without its build-job scene. **Changed:** iroh, not TCP; no machine picker or per-machine Desks. | 2, e044 |
| 4 | Machines 4: Files and threads through the daemon | **Built** ([files and threads](files-and-threads.md)): `file.read`, `markup.*`, screenshot bytes, the diff base and `app.snap`'s text ([machines §7](machines.md#7-terminals-and-panes)); local panes read through the daemon too. **Changed:** the PNG comes back in the app's reply, not on a stream of its own. | 3 |
| 5 | Machines 5: Port tunnels for web panes | **Built** ([port tunnels](port-tunnels.md)). `port.open`, a `port` stream per tunnelled connection. **Changed:** streams on the one connection, not a second connection. | 3 |
| 6 | Machines 6: Machine update | **Built** ([versions](machine-versions.md)): the Linux tarball, the app's `other_protocol` message. **Changed:** `kanna machine update` and daemons updating themselves (6b) were removed: you install Kanna on your Linux machines yourself, and Kanna Cloud's servers get an internal tool. The range of protocols became one protocol per build, and a machine of another shows as Incompatible. | 1, 2 |
| 8 | Machines 8: Remote terminals measured | Bounded snapshots, reconnect by offset, an echo-delay table from the LAN and through the relay. **Changed:** also sets up the user's own `iroh-relay` on the GCP e2-micro and the setting that names it ([machines §3](machines.md#3-reach-lan-first-relay-second)). **Deployed and measured:** [remote terminals §3–4](remote-terminals.md#3-your-relay). | 3 |
| 10 | Machines 10: A replicated Shelf | **Built** ([tasks §1–2](machine-tasks.md)): every daemon holds every record, hybrid-clock order, owners that grant, `--on` preferences; tested with two and three daemons on a Mac (a shared Shelf oldest first, two asks at once, a grant lost on the way, a runner and an owner away) and between two Ubuntu 26.04 VMs. **Changed:** it needs only 3; records are an op log in `kanna.db` over `sync` streams, not iroh-docs; no home machine, and no `needs:` (Cloud's V7). | 3 |
| 11 | Machines 11: Task transfer | **Built** ([task transfer](task-transfer.md)): `kanna task move TASK MACHINE` between any daemons; a git bundle over a `transfer` stream, not a push; no `/kanna/repos`; the handoff lists the tabs that were open, none reopened (2026-11-03); durable on both ends. Tested with two daemons with different home folders (mock claude and codex, a receiver gone before it answers, a move back). **Changed:** the agent carries on from a handoff its predecessor wrote, not by resuming its session (decided with the user, 2026-11-02), so done is a stopped claude task and a stopped codex task each carrying on their work on another machine: done with real agents from a MacBook Pro to a Mac Studio (2026-11-03). | 10 |
| S1 | Machines: agent sign-in | **Built** ([agent sign-in](agent-sign-in.md)): accounts added on the Mac (`kanna accounts`, the Kanna menu), kept in the Keychain; tokens and keys supplied by version on adding and joining; the Codex holder through each Codex's own app-server, which the terminal command uses; `kanna accounts sign-in` as the fallback; removal everywhere, revocation taking back what a machine was given. Split out of slice 9. | 3 |

**After the first milestone:** the phone, first on the LAN ([its build order](mobile-app.md#9-build-order)). It has a stream of its own, not an app link. More than one app per daemon is built ([links §2](machine-links.md#2-the-hello)).

## Kanna Cloud

After your machines' first milestone. Kanna Cloud is Kanna's product ([Cloud](kanna-cloud.md)): customers ask from their own Kanna, Kanna provisions with its internal `kanna-cloud`. Each V slice is something you can try, on top of the last, towards [the real shape](kanna-cloud.md). Kanna is the only tenant until V8; a second tenant needs the tenant isolation models to pass.

| Risk | Model | Shows | Before slices |
|---|---|---|---|
| The xcodebuild shim | `xcodebuild-shim`: a Python shim from a Linux VM to a Mac | a dirty worktree built, diagnostics mapped, a console UI test; the owner-account experiment proves forwarding only | 7, 12, V7 |
| Shared build-Mac isolation | `build-mac-isolation`: two tenant-exclusive macOS VMs, per [isolation spec](build-mac-isolation.md) | concurrent guest UI tests; host/cross-tenant access refused; safe artifact handling, guest reassignment and resource limits | 7, 12, V7 |
| Linux tenant VMs | [cloud-tenant-vms](../../references/prototypes/cloud-tenant-vms/README.md): two users' Incus VMs on r720-1 | neither reaches the other, the host's management or the LAN, enforced on the host for IPv4 and IPv6; a released VM leaves nothing; a `hosted` key admits no one | V8 |

| # | Task | You can try | Adds | After |
|---|---|---|---|---|
| 9 | Cloud 9: Provisioning | `kanna-cloud provision` and `release` by hand | **Built** (2026-11-03, R720 backend). Kanna's internal CLI ([how Kanna provisions](cloud-vms.md)): host setup, a VM with Kanna running in it, a release that leaves nothing. **Changed:** provisioning is Kanna's, never a customer command; the `hosted` mark and token enrollment were dropped (review, 2026-11-03). | 6 |
| V0 | Cloud: Prototype | `kanna task new … --cloud` on your Mac: the task on your Desk, Done brings its branch home | **Built** ([the Prototype](cloud-prototype.md)). A VM per task on r720-1, a voucher for that task, your daemon's link to the VM, repo and branch as bundles, no git credential on the VM. Skips everything below; `kanna-cloud` on your Mac plays the service, with one hard-coded account. LAN only, through a door on the host. | 9, 10, 11 |
| V1 | Cloud: sign in | The same from a Mac with no `kanna-cloud`: `kanna cloud join EMAIL`, then `--cloud` | **Built** ([the service](cloud-service.md)). **Changed:** the service runs at home on r720-1, not on the edge, while every host is on that LAN; the edge waits for hosts elsewhere (decided with the user, 2026-12-10); a key per Mac on the account. The provisioning service on Kanna's edge, holding Cloud's key and running the steps of `kanna-cloud`; accounts by emailed code, the account key in the Keychain; the customer's daemon's link to the service, its key pinned per build ([Cloud §3, §6](kanna-cloud.md#6-the-link-to-kanna-cloud)); vouchers issued, renewed and withdrawn by the service, the account's other devices with them. LAN still. | V0 |
| V2 | Cloud: from anywhere | A Cloud task from a café: terminal, diffs and Done work off the LAN | Kanna's relays for tenants, VMs and the customer's daemon meeting through them, the host's door removed; the directory publishing peer logs and relaying the PAKE, so your machines find each other away too ([Cloud §7](kanna-cloud.md#7-directory-and-relays)). | V1 |
| V3 | Cloud: any task | `kanna task move TASK --cloud` and back, mid-task | [Task transfer](task-transfer.md) both ways with its handoff; the Codex holder over the link, so a ChatGPT login works on a VM; a VM that's gone no longer holds its task. | V2 |
| V4 | Cloud: laptop closed | Close the laptop: the task carries on, and its branch is there when you open it | The VM dialling out so it runs without the customer's daemon; the agent account held by the service; a finished branch waiting on the service as a bundle ([Cloud §11](kanna-cloud.md#11-open-questions)). | V3 |
| V5 | Cloud: the Shelf in the cloud | Turn it on: your Shelf works through on the cloud, many tasks at once | Cloud's replica of the Shelf and its runner (`shelf.cloud`), each task on its own VM; a copy of each repo kept by your machines' bundles; messages as Shelf records, delivered wherever the recipient runs ([Cloud §5](kanna-cloud.md#the-shelf-in-the-cloud)). | V4, 10 |
| V6 | Cloud: the cloud planner | Merged branches pushed and PRs opened with the laptop closed | The project's planner on a VM of its own, the only holder of opt-in git access (a GitHub App), fetching, pushing and opening PRs for the Shelf. | V5 |
| V7 | Cloud: placement | A task with `needs: xcode` builds on a build Mac; `needs:` sends tasks where they can run | A task's `needs:` against each machine's capabilities, for runners and a scheduler ([Cloud §7](kanna-cloud.md#7-directory-and-relays)). | V5, 12 |
| V8 | Cloud: other tenants | Someone else joins, pays and is kept apart | Quotas, billing per account (the provider's hosted checkout and portal, `kanna cloud billing`), the network check on every host, more backends. | V2, Linux tenant model |

Build Macs run beside these: Kanna's own builds first.

| # | Task | Slice | After |
|---|---|---|---|
| 7 | Cloud 7: xcodebuild redirect to a build Mac | The shim's first version ([build Macs §8](build-macs.md#8-build-order)): worktree sync over a daemon stream, a durable supervisor in the guest (`kanna-guest`), tenant-exclusive macOS VMs (`kanna-vm`, `kanna guests`) on the Mac Studio, later the mini, no host execution, mapped diagnostics, `kanna build -- SCRIPT`. **Changed:** Cloud's; a `job` stream, not `sync`; whole changed files, not changed blocks; it goes ahead for the operator as the only tenant while the isolation model's guest-root probes are still to run, and they gate a second tenant (decided with the user, 2026-11-03); each guest gets a data disk for its builds. Kanna.app and a Swift test built from a Linux VM on 2026-11-03 ([results](build-macs.md#8-build-order)). | 2, both build-Mac models |
| 12 | Cloud 12: Build jobs and iOS from remote tasks | **Built** ([build queue](build-queue.md)): the queue in the build Mac's daemon, slots, `kanna builds`, the Builds tab, matching across build Macs by capability, the `.app` fetched to the MBP's iOS pane after the user approves it. Tested from an Ubuntu 24.04 VM through the Mac Studio's guest to this MacBook's Simulator (2026-11-04). **Changed:** Cloud's; Simulator leases and the restricted host VM manager split into tasks of their own (decided with the user, 2026-11-04). | 7, 5 |

**Later, not yet tasks:** push. The phone away from the LAN isn't Cloud's: it uses your own relay ([slice A](mobile-app.md#9-build-order)).
