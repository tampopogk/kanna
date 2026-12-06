# Crashes

**Status:** built · **Tested:** e2e `crash_app_draw`, `crash_app_abort`, `crash_daemon_panic`, `crash_report_unheld` (a bypassing mock Claude planner takes the report unheld); `crates/kanna/tests/cli.rs` (`crashes`); `kanna-crash` unit tests · **Mockup:** [`references/mockups/crashes.html`](../../references/mockups/crashes.html) · **Builds on:** [app link](app-link.md), [toasts](toasts.md), [agent messaging](agent-messaging.md)

Kanna catches its own crashes. Each Kanna process that dies of a bug (the app, the daemon, the keeper) first writes a **crash record** in its state folder; the daemon relaunches a crashed app with its windows, the relaunched app shows a banner, `kanna crashes` lists the records with the matching macOS crash report, and dev and staging builds tell the repo's planning agent about each new kind of crash.

Why: on 2026-10-31 at 08:31:19 the dev app died of an uncaught `NSException` in a draw. AppKit logged it and the process quit: no `.ips`, nobody told, and the user relaunched it by hand.

## Contents

1. [The crash record](#1-the-crash-record)
2. [Capture](#2-capture)
3. [Detect and relaunch](#3-detect-and-relaunch)
4. [Surface](#4-surface)
5. [Report](#5-report)
6. [Tests](#6-tests)
7. [Glossary](#7-glossary)

```mermaid
flowchart LR
    subgraph APP["Kanna app"]
        H["exception and signal handlers<br/>(NSApplicationCrashOnExceptions)"]
    end
    subgraph DAEMON["daemon"]
        DP["panic hook"]
        CR["crashes.rs<br/>scan · relaunch · banner · report"]
    end
    subgraph KEEPER["keeper"]
        KP["panic hook"]
    end
    H -->|"kanna-crash (via kanna-ffi)"| F[("state folder<br/>crashes/TIME-PROCESS.json")]
    DP -->|kanna-crash| F
    KP -->|kanna-crash| F
    H -. "abort" .-> IPS[("~/Library/Logs/DiagnosticReports<br/>Kanna-….ips")]
    F --> CR
    IPS -. "matched by pid" .-> CR
    CR -->|"relaunch (no goodbye, a record)"| APP
    CR -->|"toast: Kanna crashed: REASON"| APP
    CR -->|"tasks send planner (dev, staging)"| PL["the repo's planning agent"]
    CLI["kanna crashes"] -->|crashes| CR
    classDef kanna fill:#2f6f4f,stroke:#6fcf97,color:#ffffff
    classDef os fill:#4a4a55,stroke:#9a9aa8,color:#ffffff
    classDef ext fill:#6b4f2f,stroke:#e0a960,color:#ffffff
    class H,DP,KP,CR,PL kanna
    class F,IPS os
    class CLI ext
```

## 1. The crash record

One JSON file per crash, `<state folder>/crashes/<time>-<process>.json`, such as `crashes/20261031T083119.412Z-app.json`. The time is UTC to the millisecond; the process is `app`, `daemon` or `keeper`. A record is written once, atomically (a temporary file renamed), and never changed.

```json
{
  "version": 1,
  "process": "app",
  "executable": "Kanna",
  "pid": 4242,
  "time": "2026-10-31T08:31:19.412Z",
  "kind": "exception",
  "reason": "NSInternalInconsistencyException: debug.crash in a draw",
  "stack": [{ "image": "Kanna", "symbol": "Kanna.CrashView.draw(__C.CGRect) -> ()", "offset": 112 }],
  "signature": "a41c09e2d7f3b815",
  "build": { "id": "5d1f…", "channel": "dev", "commit": "26e83e2c", "version": "4.1.1-dev" },
  "panes": [{ "id": "term-41", "name": "agent", "type": "term" }]
}
```

| Field | Holds |
|---|---|
| `process`, `executable`, `pid` | which Kanna process (`app`, `daemon`, `keeper`), its executable's name and pid, which find its `.ips` |
| `kind` | `exception` (an uncaught Objective-C exception), `signal` (SIGSEGV, SIGABRT, a Swift trap's SIGTRAP, …), `panic` (Rust) |
| `reason` | `NAME: reason` of an exception, the signal's name, or a panic's message and `file:line` |
| `stack` | the crashing thread's frames, innermost first, symbolised (Swift demangled): `image`, `symbol`, and `offset` or `at` (a Rust `file:line`) |
| `signature` | the first 16 hex digits of SHA-256 over the process and the symbols of the crash's own top 5 frames ([the signature](#the-signature)): the same bug gives the same signature across builds |
| `build` | the build ID (the SHA-256 of the bundle's `kanna-daemon`, as in the [app link](app-link.md#1-the-wire)), channel, commit and version |
| `panes` | the panes open: the app's views, the daemon's panes; the keeper writes none |

### The signature

A crash's stack starts with frames every crash of its kind shares: the C library aborting, a language runtime's panic or fatal error, the unwinder, Kanna's own handlers. They say how the process died, not where the bug is, so the signature skips them and hashes the next 5 frames, the first that are the crash's own.

| Skipped | Frames |
|---|---|
| macOS | the images `libsystem_kernel`, `libsystem_pthread`, `libsystem_platform`, `libsystem_c`, `libc++abi`, `libunwind`, `CoreFoundation`, `libobjc`; `_sigtramp`, `abort`, `__assert_rtn` |
| Objective-C | `objc_exception_throw`, `-[NSException raise]` |
| Zig (GhosttyKit) | `process.abort`, `posix.abort`, `debug.defaultPanic`, `debug.panic…`, `debug.FullPanic(…)…`, `debug.simple_panic`, `builtin.default_panic` |
| Rust | `std::panicking`, `core::panicking`, `std::process::abort`, `rust_begin_unwind`, `rust_panic`, `__rust_start_panic`, `panic_unwind`, `_Unwind_…`, `unwrap_failed`, `expect_failed`, `std::backtrace` |
| Swift | `Swift._assertionFailure`, `Swift.fatalError`, `Swift._fatalErrorMessage`, `Swift.preconditionFailure`, `swift_unexpectedError`, `swift::fatalError` |
| Kanna | `Kanna.CrashHandlers.…`, `kanna_crash::install`, `kanna_ffi::crash`, frames in `crates/kanna-crash/` |

The same list gives the stack `kanna crashes` and the planner's message start at (`kanna_crash::site`). Two GhosttyKit panics, a click on an ended terminal and typing Japanese, both start `__pthread_kill`, `pthread_kill`, `abort`, `process.abort`, `debug.defaultPanic`; the signature starts at `Surface.mouseButtonCallback` and `Renderer.rebuildRow`, so they're two signatures.

**Records already written keep their signature.** A record is never changed, and the signature is the writer's; the daemon's database, the planner's "already reported" and `release.sh --status` all read the field as written. The records this was found with can't be re-signed anyway: before the app took its stack from the signal's context ([capture](#2-capture)), every signal record had an empty stack, so each was signed by its process alone (`app` gives `a172cedcae47474b`), and only its `.ips` has its frames. So `a172cedcae47474b` stays in the 4.1.4 soak's count as one signature for those records, and the same bug recorded by a newer build has a new signature, reported to the planner once more. A rule change later does the same: the signature is a build's, compared within a version.

**One format, one writer.** The record is made by one Rust crate, `crates/kanna-crash`: the daemon and keeper link it, and the app calls it through `kanna-ffi` (`kanna_crash_write`, a JSON request in, the record's path out). Each process gives it what only it knows (reason, stack, panes, build); the crate adds the time, file name and signature, and reads records back for the daemon and the CLI.

## 2. Capture

| Process | How it catches a crash | Then |
|---|---|---|
| app | `NSApplicationCrashOnExceptions` (registered at launch), so an exception AppKit would log and swallow, in an event or a draw or layer display, ends in `+[NSApplication _crashOnException:]`, which traps (SIGTRAP). An exception preprocessor (`objc_setExceptionPreprocessor`) keeps the last exception thrown, so that SIGTRAP, or a SIGABRT, within 5 s of one is recorded as the exception, with its own stack; `NSSetUncaughtExceptionHandler` and `reportException:` record the others. Handlers for SIGSEGV, SIGBUS, SIGILL, SIGTRAP, SIGFPE and SIGABRT, on an alternate stack, record the rest, on whichever thread the signal came: their stack is the interrupted thread's, walked from the signal's context (`SA_SIGINFO`: its `pc`, its `lr` when that is in another function, then the frame-pointer chain within the thread's stack) and symbolised with `backtrace_symbols`. `Thread.callStackSymbols` there would walk the handler's own alternate stack and give nothing. A Rust panic in the app's library goes through the same hook as the daemon's. | the default handler runs again: the process dies of the signal and macOS writes its `.ips` |
| daemon | a panic hook | on the main thread, whether in the loop or in any task on it, the hook ends the process with status 101 after the record is written, and the app starts another ([app link §4](app-link.md#4-the-app-starts-the-daemon)); nothing unwinds ([daemon runtime §6](daemon-runtime.md#6-decisions)). On any other thread the panic goes on as before: that thread ends and the daemon carries on |
| keeper | a panic hook | as before; a crash never restarts the keeper |

**GhosttyKit is built without Sentry** (`-Dsentry=false` in `scripts/build-ghosttykit.sh`). Ghostty's own crash reporter starts on a thread of its own from `ghostty_init`, takes over the crash signals, writes a `.ghosttycrash` minidump in `~/.local/state/ghostty/crash` and exits with status 6. That is what happened at 08:31:19: no handler of Kanna's ran and macOS wrote no `.ips`. The build store keys GhosttyKit by that script's hash, so the flag rebuilds it everywhere ([build store](build-store.md)).

Writing a record from a signal handler isn't async-signal-safe; it is best effort, and the `.ips` stays the full evidence.

## 3. Detect and relaunch

**The app says goodbye.** When it quits (⌘Q, SIGTERM, the daemon's `quit`), the app sends `app.goodbye` and waits for it to be written before closing the link. Its `app.hello` carries `relaunch`: its executable, arguments (without `--fresh`) and `KANNA_*` variables.

**The app going away without goodbye** starts a watch on its pid. When the pid is gone, the app **crashed** if a record of that pid is in `crashes/`, or within 5 s a `.ips` of that pid appears (then the daemon writes the record itself, `kind: signal`, from the `.ips`'s exception). With neither (SIGKILL, Force Quit), it was killed: logged, not relaunched. A pid still alive after 30 s only lost its link; another app attaching ends the watch.

```mermaid
stateDiagram-v2
    [*] --> Attached: app.hello
    Attached --> Quit: app.goodbye, then gone
    Attached --> Watching: gone without goodbye
    Watching --> Attached: an app says hello
    Watching --> Killed: pid gone, no record, no .ips
    Watching --> Crashed: pid gone, a record or .ips
    Crashed --> Relaunching: fewer than 4 crashes in 10 min
    Crashed --> GivenUp: the 4th in 10 min
    Relaunching --> Attached: after 1 s, 10 s, 60 s
    Quit --> [*]
    Killed --> [*]
    GivenUp --> [*]
```

- **Relaunch:** the daemon starts the app's executable with its arguments and variables, in a session of its own, output appended to `app.log` in the state folder. The app restores its windows from `app-state.json` and the daemon's layout, as on any launch.
- **Backing off:** the 1st, 2nd and 3rd crash within 10 minutes wait 1 s, 10 s and 60 s; the 4th stops: `kanna-daemon: the app crashed 4 times in 10 minutes; not relaunching it (last: REASON, RECORD)`. Every step is logged with the reason and the record.
- **Never:** while the daemon is shutting down, for an app attached from another machine, or for the keeper.

## 4. Surface

**The banner.** On every `app.hello`, the daemon sends the newest crash record not yet dismissed as a toast that doesn't fade (`sticky`), titled `Kanna crashed: REASON`, with the whole reason, the process, its local time and how many others wait below. Clicking it opens the record in a code pane in a new window; ×, or the click, dismisses it and every older one (`crashes dismiss`).

![The crash banner below the title bar: "Kanna crashed: NSInternalInconsistencyException: debug.crash in a draw", "NSInternalInconsistencyException: debug.crash in a draw · Kanna.app at 11:24:07", "Open the crash record"](crashes.png)

**`kanna crashes`** (protocol `crashes {action: list|dismiss}`) lists the records, newest first, each with its reason, record, matching `.ips` (the file in `~/Library/Logs/DiagnosticReports` of the process's name whose `pid` is the record's) and stack; `--json` prints them as the daemon gives them, `--all` lists dismissed ones too.

```text
2026-10-31 08:31:19  app (pid 4242, dev 26e83e2c)  NSInternalInconsistencyException: debug.crash in a draw
  record  ~/Library/Application Support/kanna-dev/crashes/20261031T083119.412Z-app.json
  report  ~/Library/Logs/DiagnosticReports/Kanna-2026-10-31-083119.ips
  0  Kanna  Kanna.CrashView.draw(__C.CGRect) -> () + 112
  1  AppKit  -[NSView _drawRect:clip:] + 3012
```

## 5. Report

**Dev and staging builds tell the repo's planning agent** about each new signature, once for the instance's life: a message from `kanna` to `planner` in the build's checkout's repo (`Build::checkout`, as `kanna task send planner` from there), held until a planner runs ([agent messaging](agent-messaging.md)). It says the process, reason, build, record and `.ips` paths, the signature and the top 15 frames. What the planner does with it: the `kanna-planning` skill.

**In the envelope, as the planner's own:** a crash report is Kanna telling you about itself, so it goes out in agent messaging's envelope with `from-mode` the planner's own class, as a message from you, your schedules or the [Desk news](desk-news.md) does ([agent messaging §2](agent-messaging.md#2-delivery)). Without it, a Claude planner that bypasses prompts holds the report for your approval. `kanna` is one of `messages::yours`, so `Tasks::hand_over` gives it the planner's class; `main.rs` wires `Crashes::post` to `Tasks::post` with `messages::KANNA`.

**Release builds keep records locally only** and send nothing: what may leave the Mac, to whom and with what consent is not decided. A policy comes before any sending.

**kanna.db** keeps a row per record seen, `crashes (file, signature, at, dismissed, reported)` ([database](database.md)); the daemon scans `crashes/` when it starts and after each crash it detects.

## 6. Tests

- **Debug commands** (with `KANNA_DEBUG=1`): `debug.crash` makes the app raise an `NSException` in a view's `draw(_:)` on its next display, and with `{"abort": true}` abort on a thread of its own; `debug.panic` panics the daemon's main loop in a request's handler, and with `{"task": true}` answers, then panics in a local task.
- **e2e** `crash_app_abort`: `debug.crash {"abort": true}` aborts on a thread of its own; the record is `signal`, `SIGABRT`, its stack the aborting thread's from `__pthread_kill` down to `CrashOnAThread.abortHere`, with no handler frames.
- **e2e** `crash_app_draw`: `debug.crash` on a private instance in the background; checks the record (kind, reason, stack, panes), the relaunch, the banner, `kanna crashes` with the `.ips`, and the planner's message. `crash_daemon_panic`: the record, the app starting a daemon again, the banner and the message. `crash_report_unheld`: a mock Claude planner started with `--dangerously-skip-permissions`, in a scratch repo's Desk and `cd`'d into the build's checkout (the planner's repo is its pane's cwd, and a private instance opens only projects in its own `~/.kanna-v4/repos`), gets the `debug.crash` report as a peer message rather than `held peer message`.
- **Unit** `kanna-crash`: the two GhosttyKit stacks of 2026-11-29 and 2026-12-01 give two signatures, each the same without its runtime frames; Rust and Swift failures and the unwinder are skipped.
- **CLI** `crates/kanna/tests/cli.rs`: both forms of `debug.panic` end the daemon with a failing status and leave one record whose top frame is the panic's site.
- **Every test run fails on a crash:** after each e2e scenario, and when a CLI test's private daemon is dropped, a record in the instance's `crashes/` fails it and is printed. The crash scenarios take away the records (and `.ips`) they made once they've checked them.

## 7. Glossary

| Term | Meaning |
|---|---|
| **Crash record** | Kanna's own JSON account of one crash, in the state folder. |
| **.ips** | The crash report macOS's ReportCrash writes for a process killed by a signal, in `~/Library/Logs/DiagnosticReports`. |
| **Signature** | A short hash of a crash's own top frames, after the runtime's abort and panic frames: which bug it is, whatever the build or time. |
| **Goodbye** | `app.goodbye`, the app's last message when it quits on purpose. |
