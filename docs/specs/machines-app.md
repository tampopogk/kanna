# Machines: The Desk Across Machines

**Status:** built in Machines 3 ([one link per machine](machine-links.md)); the project's Desk is one, with machine names on its rows, since [one Desk](one-desk.md) · **Part of:** [machines §6](machines.md#6-one-app-several-machines) · **Models:** [one-desk.html](../../references/mockups/one-desk.html) for the Desk, [fleet.html](../../references/mockups/fleet.html) for paths and offline ([run and scope](../../references/mockups/fleet/README.md))

A Desk belongs to a project, whichever machines its tasks run on, and is the same on all of them. Making a task active changes what this Mac shows, while its agent and jobs keep running where they are.

## 1. Project, Desk and Shelf

![The Desk view on both Macs: the same three tasks and the same Shelf, each row naming its machine](one-desk.png)

- **A Desk is on a project.** A project is known across machines by its remote URL or first commit ([tasks §4](machine-tasks.md#4-repos-and-credentials)); one with neither is its own machine's alone ([one Desk §7](one-desk.md#7-a-project-on-only-one-machine)). Its planning terminal runs on a machine that has the project, placed like a task. The new-Desk prompt and Open Recent show projects, not paths on a machine. Opening an already-open project brings its Desk window forward.
- **Its tasks and its Shelf are the project's:** three on the Desk, all machines together, oldest first, from the replicated records. Which one is active, and when each was last active, is each Mac's ([the app and the Desk](app-desk.md)).
- **Rows name the machine** (`on jeremys-mac-studio`) once you have more than one, on the Desk and the Shelf, and the agent header says `branch · MACHINE`. How this Mac reaches the machine is in a tooltip, on hover or keyboard focus.
- **Toasts** go to the Mac you used last ([remote workspaces §2](remote-workspaces.md#2-which-app-answers)). Those held while no app was attached arrive when one connects, for up to a minute ([toasts](toasts.md)).
- **A job on another machine:** in the fleet model, the **Keep terminal output** agent runs on `dev-1`, and its macOS UI test job runs on `mbp`, shown in the task's UI tests pane with its machine in a tooltip, without another task. That's a [Kanna Cloud build Mac](build-macs.md) scene; Machines 3 doesn't depend on it.

## 2. The Machines tab and paths

The mockup still labels this tab **Fleet**; the product calls it **Machines**.

![Machines shows the local Mac, a direct LAN peer, a relayed peer and an offline peer](machines-page.png)

The Machines tab is app-wide: each peer's path **from this Mac** and connection state. It has no Work column; task details stay with the task, and build jobs have their own [Builds tab](build-queue.md#3-the-builds-tab). A host such as r720-1 is context for a VM, not an additional peer. The relay is a path, not a task-running machine.

Each row distinguishes **This Mac**, **Direct · LAN**, **Direct · internet**, **Relayed**, and **Offline**. Desk, Machines, [Builds](build-queue.md#3-the-builds-tab), [Stats](stats.md), [Schedules](schedules-tab.md) and [Merge queue](merge-queue-tab.md) are fixed, non-closeable tabs at the start of the Desk view's right-hand tab strip. Desk shows the project's Desk tasks and Shelf; Machines shows the machine inventory. The active task has neither: its tab strip holds only the task's document tabs, and the strip along the bottom shows the Desk's other tasks. Switching tabs preserves the planning agent, its input and the Desk. Hovering or keyboard-focusing a path indicator within Machines reveals its connection explanation as a tooltip. There is no persistent connection-detail panel. Select Desk or the task’s document tab to return.

Machines offers no machine picker or manual path switch; the switches above the window are model controls only.

A relay-to-direct transition updates the task's tooltip automatically. It does not move the task, replace its workspace, or create a second Desk. A direct internet path is not labeled LAN or relayed. Example paths and work in the screenshots are fixtures, not measurements or a report of deployed machines.

![The relayed path explains its connection on hover or keyboard focus](machines-path-tooltip.png)

## 3. Relayed and offline tasks

A relayed task remains interactive. Hover or focus its card, strip item or agent header to see **tests-1 · Relayed**; direct and local tasks show their machine and path the same way. Escape dismisses the tooltip. Connectivity is separate from the agent’s working / needs-you state.

![Hovering a task reveals its machine and connection path in a tooltip](machines-tooltip.png)

![jeremys-mac-studio is away: its tasks keep their rows, with their last known state; one was picked meanwhile](one-desk-away.png)

An offline machine's task remains on the Desk, its row saying since when and its last known state. Opening it shows its last received workspace, marked stale, with input disabled. There is no transfer or typed-input queue. You can pick and shelve its tasks meanwhile: the Desk changes at once, and the machine follows when it's back ([one Desk §5](one-desk.md#5-away-and-two-machines-edits)). A waiting Shelf task of a machine away 2 minutes is taken over ([tasks §2](machine-tasks.md#2-owners-and-grants)).

On reconnection, the same task and panes become interactive again. The Desk's order and which task is active here survive. Each pane is keyed by (machine, content ID); the model deliberately gives its three Desk tasks the same daemon-local terminal ID to expose accidental cross-machine reuse.

## 4. What Machines 3 should copy

The Desk's rows and headers follow [one-desk.html](../../references/mockups/one-desk.html) now: the fleet model shows no machine names on them. For paths, identity and offline, compare the product against these scenes and transitions, using the model's fixture names and the same viewport (1360 × 850; Machines tab 1360 × 920). The model's URL fragments make each starting scene repeatable.

| Scene / action | Expected result |
|---|---|
| Default / `#picture` | One Kanna Desk, three tasks across three peers; one project Shelf; no machine picker |
| Desk → Machines, then make a task active | Fixed tabs stay first in the Desk view and have no close controls; agent, input and the Desk are unchanged; arrow keys switch tabs; the active task shows only its own tabs |
| File → New Desk / Open Recent → Kanna twice | Existing project Desk comes forward; its task selection survives; no duplicate Desk |
| Open Recipe Box, then Kanna | Separate project Desks with their own tasks and active task; names, not clone paths |
| Make **Keep terminal output** then **Review build output** active | Correct agent and tabs despite matching terminal IDs; task input cannot leak between peers |
| `#picture,fleet` | Machine and path columns only; last-seen information; no task or job listing |
| `#picture,relay-task`, hover or focus its header | Tooltip gives the machine and Relayed state; no path badge; no Desk or Machines tab beside the active task |
| `#picture,offline-task` | Its place on the Desk and last view kept; stale labels; disabled input; other tasks remain available |
| Mixed paths → All on LAN | Tooltip changes to Direct · LAN; input returns; task, owner, the Desk's count and order unchanged |
| Internet direct | Direct internet path in Machines; updated tooltip, no connection badge on the task card |
| Remote offline | Remote planner and remote task input disabled; local tasks and the Machines inventory remain available |

**Machine names:** a review of this model first kept them in tooltips. [One Desk](one-desk.md#1-decisions) reversed that, so rows name their machine; paths stay in tooltips. Machines remains the machine inventory. Stale-output notices and disabled input remain visible so loss of reach is not mistaken for a live agent.

**What the model exposed:** a connection failure is not an agent stop. Reusing a plain “working” card during disconnection falsely claims fresh knowledge; clearing the card loses the task's place. Keep the card and explicitly age its state. Similarly, a build job's machine is not necessarily the agent's machine, so it doesn't multiply tasks or add a work inventory to Machines; the [Builds tab](build-queue.md#3-the-builds-tab) lists jobs across tasks (changed in Cloud 12).

**Limits:** fixed fixture data and timestamps; in-memory views and text input; no real link, peer discovery, repo-identity normalization, disk persistence, background work, transfer, pairing or toast queue. The model switches between project windows inside one HTML page. The product must prove those real boundaries separately; this model establishes the presentation and state transitions, not network performance.
