# A Daemon That Loses Its Socket

**Status:** built (2026-12-02) · **Tests:** `crates/kanna-mux` (unit), `crates/kanna-daemon/tests/restart.rs`, `scripts/e2e-kanna.sh` daemon_socket_lost, daemon_unobtainable · **Builds on:** [the app keeps the daemon's socket](daemon-socket.md), [restarting the daemon](daemon-restart.md) · **Why:** the incident of 2026-12-02 below

A daemon makes sure the `kanna.sock` it serves is still its own. If the path is gone or nothing serves it, it binds it again; if another listener has it, it steps down and leaves the keeper and its terminals for the next daemon. A daemon that starts and finds the folder's lock held by a daemon nothing can reach tells that daemon to step down by a signal and takes over. An app that can't get a daemon after three tries says so in a window.

## Contents

1. [What went wrong](#1-what-went-wrong)
2. [The daemon checks its socket](#2-the-daemon-checks-its-socket)
3. [Taking over from a holder nothing reaches](#3-taking-over-from-a-holder-nothing-reaches)
4. [The app says what's wrong](#4-the-app-says-whats-wrong)
5. [Rules](#5-rules)
6. [Rejected](#6-rejected)
7. [Glossary](#7-glossary)

## 1. What went wrong

Kanna Staging, 2026-12-02 10:24–10:56 JST. Daemons of two builds took turns at the folder for a few seconds after a restart. Daemon 16162 got `daemon.lock` and listened, but by then `kanna.sock` was a file another build's daemon had bound and left: connecting to it was refused, so nothing reached 16162. The app saw nothing answer, bound its own socket and started a daemon every 10 s. Each one waited 5 s for the lock and quit ("another daemon (pid 16162) uses …"). The app had no daemon and showed no window until the user ran `kill 16162`. Daemon 34293 then took the 10 live terminals back from the keeper.

```mermaid
sequenceDiagram
    participant O as other build's daemon
    participant D as daemon 16162
    participant S as kanna.sock
    participant A as app
    participant N as next daemon
    O->>S: binds, then goes
    D->>D: holds daemon.lock, serves a listener the path no longer names
    A--xS: refused
    A->>S: binds its own, hello waits in its queue
    loop every 10 s
        A->>N: start
        N--xD: lock held 5 s: quits
    end
```

## 2. The daemon checks its socket

Every 2 s a thread of the daemon (`kanna.socket-watch`, off the main loop) connects to its socket path and sends `{"cmd":"socket.probe"}`. The accept thread answers it at once with the server's **token**, without the main loop, so a busy loop doesn't make the check fail.

| The probe | The path's inode | Verdict | The daemon |
|---|---|---|---|
| answered with its own token | any | ours | carries on |
| refused, or no file | any | gone | binds the path again; a later hello gets the new listener |
| answered with another token, or anything else | any | taken | steps down |
| no answer in 1 s | the one it bound | unsure (its accept queue is full) | carries on |
| no answer in 1 s | another, or never known | taken | steps down |

- **Stepping down** is the stop on SIGTERM ([restarting §2](daemon-restart.md#2-stopping)): the terminals stay in the keeper, the screens and records are saved, and the path is left alone, since it isn't the daemon's. The app sees its link close and starts the next daemon.
- **After binding again,** the copy of the old listener an attached app holds names no path. The daemon no longer counts that app as keeping the socket, so it unlinks the new path when it stops, and the app binds its own then ([daemon socket §6](daemon-socket.md#6-limits)).
- **A listener the app hands over** has no inode the daemon can read, so the daemon probes it once at start: its token coming back is what makes the path its own.

## 3. Taking over from a holder nothing reaches

The holder of `daemon.lock` writes its pid and socket path into it. A daemon that finds the lock still held after 5 s:

```mermaid
flowchart TD
    W["lock held after 5 s"] --> P{"probe the holder's socket"}
    P -->|answered| X1["exit 1: another daemon uses the folder"]
    P -->|refused or silent| M{"daemon.shutdown there?"}
    M -->|yes| X1
    M -->|no| V{"the pid is a kanna-daemon<br/>with this daemon.lock open?"}
    V -->|no| X2["exit 1: the holder is left alone"]
    V -->|yes| G{"has it run 15 s?"}
    G -->|no| L["wait for the lock until it has"] --> P
    G -->|yes| T["SIGTERM, wait 10 s for the lock"]
    T -->|still held| K["SIGKILL, wait 3 s"]
    T -->|got it| S["start: adopt from the keeper"]
    K --> S
```

- **Checking the pid** reads the process's executable (`proc_pidpath`, `/proc/PID/exe`) and its open files (`proc_pidfdinfo`, `/proc/PID/fd`): it must be named `kanna-daemon` and hold this folder's `daemon.lock` (same device and inode). A stale or reused pid, or `kanna instances move` holding the lock, fails it.
- **15 s** covers a holder that took the lock and hasn't bound its socket yet. The holder's own check (§2) usually ends the trouble within 2 s; the signal is for a holder too old or too stuck to check.
- **SIGTERM** works on daemons of every build. SIGKILL costs at most the last second of screen changes, as a crash does.
- **A holder of an older build** records no socket path in the lock: the newcomer probes its own path, and only when the state folder is the socket's folder.

## 4. The app says what's wrong

The app counts the daemons it started that exited before any attach. At the third it logs `can't get a daemon after 3 tries: REASON`, REASON being the last `kanna-daemon:` line of `daemon.log`, and shows a window saying Kanna can't start its daemon, with that line, a Show Log button and Quit Kanna. It keeps starting one every 10 s; the window closes when one attaches, and the app logs `got a daemon again`.

The app also remembers the inode of the path its listener answered on, when it binds the socket or takes the listener from a hello. Before handing its copy to a new daemon, the copy must still be the path's: otherwise it closes the copy and starts no daemon while something else answers there.

## 5. Rules

- **Never the keeper.** Stepping down and taking over end only daemons; the keeper and its terminals stay.
- **Only a verified holder is signalled.** Anything else holding the lock is left alone, and the newcomer exits as before.
- **A path that isn't the daemon's is never unlinked by it,** when it steps down or stops.

## 6. Rejected

- **Asking the holder over the socket to step down:** the socket is what's broken.
- **A signal that asks the holder to check its socket first:** older daemons would ignore it, and the newcomer has already found nothing answering on it.
- **Unlinking a socket someone else listens on:** it may be the app's own, holding connections for the next daemon.

## 7. Glossary

| Term | Meaning |
|---|---|
| holder | the process holding `flock` on the folder's `daemon.lock` |
| token | `PID-TIME-N`, made by each socket server at start and returned by `socket.probe` |
| step down | stop as on SIGTERM, leaving the terminals in the keeper |
