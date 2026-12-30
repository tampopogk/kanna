# Agent Sign-In Across Machines

**Status:** built for your own machines (slice S1) and verified against real accounts on 2026-11-03 ([§6](#6-verification)); Codex through Codex 0.163.0's app-server, including the terminal command Kanna starts · **Tests:** `cargo test -p kanna-daemon` (accounts, codex_remote, agents; a refused delete: `a_secret_the_keychain_will_not_delete_keeps_its_account`), `cargo test -p kanna` (accounts, `tests/machine.rs`), e2e `machine_remote_task` · **Part of:** [your machines](machines.md) · **On Kanna-run machines:** [Cloud §9](kanna-cloud.md#9-agent-sign-in-on-kanna-run-machines) · **Builds on:** [agent setup](agent-setup.md), [Codex's app-server](codex-app-server.md) · **Model:** [agent-sign-in](../../references/prototypes/agent-sign-in/README.md)

Agents run on the user's own Claude or Codex accounts, subscriptions or API keys. **A machine's own login wins:** where its `claude` or `codex` is signed in, its agents use that. **Accounts are the user's, not a machine's:** one is added once, on the Mac, and fills in on every machine whose agent isn't signed in. Where an account can't be shared, a machine signs in by itself, with the sign-in page opened where the user is.

## Contents

1. [Accounts](#1-accounts)
2. [How a machine gets them](#2-how-a-machine-gets-them)
3. [Rules](#3-rules)
4. [Keeping and removing secrets](#4-keeping-and-removing-secrets)
5. [How it's built](#5-how-its-built)
6. [Verification](#6-verification)

## 1. Accounts

You add an account in the app (Kanna menu → Agent Accounts) or with `kanna accounts add`: Kanna runs the agent's own sign-in and keeps what it yields as a **secret**. Each agent uses one account; adding another replaces it.

| Account | Kanna runs | What Kanna keeps | What a machine gets |
|---|---|---|---|
| Claude subscription | `claude setup-token` | its one-year token | the token, as `CLAUDE_CODE_OAUTH_TOKEN` |
| Claude Console | a hidden prompt | the API key | `ANTHROPIC_API_KEY` |
| Codex, ChatGPT subscription | `codex login` in a folder of Kanna's, never your `~/.codex` | the login, on the Mac only: this Mac is its **holder** | short-lived access token and account ID, through its Codex's app-server |
| Codex, API key | a hidden prompt | the API key | the key, through its Codex's app-server |

- **The token Claude prints is read from its output** and shown back as `sk-ant-oat01-…last4` to confirm; the screen and scrollback are cleared after. If it can't be read, Kanna asks you to paste it at a hidden prompt.
- **`kanna accounts`** lists your accounts, the machine that holds each, the machines that get them, and those received from another machine. A secret is never listed.

## 2. How a machine gets them

```mermaid
sequenceDiagram
    participant H as holder (the Mac you added it on)
    participant W as another machine's daemon
    participant X as kanna-daemon --codex-remote
    participant S as codex app-server
    participant U as codex TUI
    H->>W: accounts supply with a version, tokens, keys and which machine holds a ChatGPT login
    X->>W: accounts token
    W->>H: accounts token for the account
    H-->>W: access token and account ID
    X->>S: start, keeping auth in memory only
    X->>S: account/login/start chatgptAuthTokens
    X->>U: codex --remote unix://SOCKET
    S->>X: account/chatgptAuthTokens/refresh, reason unauthorized
    X->>W: accounts token, with the rejected one
    W->>H: accounts token for the account, with the rejected one
    H-->>W: the current token, or one refresh shared by every renewal of the same token
    X-->>S: the new token, and Codex retries in the same process and thread
```

- **A token that lasts** (Claude's setup token, API keys) goes to every machine when it's added and when a machine joins, and stays there. The holder's daemon supplies each machine it trusts the whole set with a version number; a machine keeps the newest and drops an older one. A machine that's offline gets it when it next answers (retried every minute, backing off to 15).
- **A login that refreshes** stays on its holder. A worker's Codex asks its daemon, which asks the holder over the link. The holder refreshes one login at a time, and a renewal of a token that's already been replaced gets the new one without another refresh. It refreshes ahead of time a token that ends within five minutes. A worker never gets the refresh credential, the ID token or the login file.
- **The machine's own login comes first.** Each helper asks the agent's own program, the one the agent command runs, whether it's signed in, bounded by 5 seconds; only when it isn't, or the answer is garbage or late, does it read the shared account. A signed-in Claude or Codex keeps its login for weeks and refreshes it itself, so the Keychain is read only where there's nothing else.
- **Claude** starts as `kanna-daemon --with-account STATE claude …` when there's a Claude account. The helper runs `claude auth status` (JSON; it reads Claude's own Keychain item through `/usr/bin/security`). `loggedIn: true` runs `claude` as it is, with no Kanna secret read and the environment untouched; a `CLAUDE_CODE_OAUTH_TOKEN` or `ANTHROPIC_API_KEY` already set counts as the machine's own login, since Claude reports it as signed in. Otherwise it sets the account's one variable, removes the other, and runs `claude` in its place (same process). `loginExpiresAt` is ignored: Claude refreshes by itself.
- **Codex** starts as it always does, through its helper ([Codex's app-server](codex-app-server.md)). The helper first runs `codex login status`, with the agent's `-c` settings (so a `cli_auth_credentials_store` override is honoured). Codex 0.166.0 exits 0 when signed in, by ChatGPT ("Logged in using ChatGPT") or an API key ("API key configured"), and 1 when signed out ("Not logged in") or its `auth.json` can't be read; the exit code is what counts. Signed in, the app-server starts on that login and no account is read. Otherwise, with an account, the helper starts the app-server with `cli_auth_credentials_store="ephemeral"`, signs it in on its private connection before the TUI attaches, and answers its renewal requests. Your own `auth.json` is never read or written.
- **Integration boundary, decided:** this is Codex's experimental app-server auth (`chatgptAuthTokens`), which the 0.163.0 schema labels internal-only. Kanna's terminal command already runs the TUI attached to an app-server, so the TUI uses it: the [TUI probe](../../references/prototypes/agent-sign-in/tui-results.json) ran the real TUI on holder tokens, recovered from an injected invalid token twice in the same process and thread, and the renewal requests came to the helper's connection, not the TUI's. If the helper can't start the app-server, or can't reach the holder, Codex runs on the machine's own sign-in, and the terminal says so.
- **The fallback** is `kanna accounts sign-in claude|codex`, run on the machine (from a terminal of it on your Desk): it runs `claude auth login` or `codex login --device-auth`, and asks the app to open the sign-in page in your browser, on the Mac you're at (`app.open_sign_in`, which opens only Claude's and OpenAI's own sign-in hosts). That machine then owns and refreshes its own login.
- **A broken account** (a refresh refused: revoked, expired, a plan that ended) shows one toast on the holder, "Sign in to Codex again", and isn't retried for a minute. Adding the account again repairs every machine.

## 3. Rules

- **The machine's own login wins; the shared account fills in where there's none. Decided (2026-11-08) by the user,** replacing the earlier rule that your account is used on every machine: a machine's `claude` or `codex`, once signed in, keeps its own login for weeks, so reading a Kanna secret at every start is needless risk ([§4.1](#41-when-the-keychain-doesnt-answer)). An account added in Kanna therefore doesn't override a machine that's signed in to another one; sign that machine out (`claude auth logout`, `codex logout`) to use the shared one.
- **Terms** (checked 2026-10-26; these pages change):
  - **Anthropic** ([legal and compliance](https://code.claude.com/docs/en/legal-and-compliance)): "developers may not collect, store, or intermediate Claude.ai credentials or session tokens — sign-in to a Claude account must complete through Anthropic's own flow." API keys kept in "a development environment, secrets manager, or machine image for use by the customer's own authorized users" are allowed, and so is "an end user … signing in to the unmodified Claude Code binary with their own Claude subscription". Pro and Max limits "assume ordinary, individual usage". So a Claude API key may be shared; Kanna keeping and handing out a subscription's setup token is what that sentence forbids. The per-machine sign-in is allowed. **Decided (2026-11-03):** Kanna shares the setup token anyway, because a sign-in per machine is worse to use; the per-machine sign-in stays as the fallback.
  - **OpenAI** ([app-server](https://learn.chatgpt.com/docs/app-server), [auth](https://learn.chatgpt.com/docs/auth)): external tokens are "experimental and intended for host apps that already own the user's ChatGPT auth lifecycle". App-server auth "has never been permitted for commercial or hosted services", while a local or open-source app may keep using it (OpenAI recommends Sign in with ChatGPT). One refresher per login, never one `auth.json` on several machines, matches the auth guide. The [Terms of Use](https://openai.com/policies/terms-of-use/) forbid making an account available to others and bypassing limits; that page refused automated reads (403).
- **Secrets** are kept in the Mac's Keychain, and in the state folder's `agent-secrets/` (0700, files 0600) on a machine without one ([§4](#4-keeping-and-removing-secrets)). A holder is always one of your devices. Kanna Cloud keeps no copy (proposed: [Cloud §11](kanna-cloud.md#11-open-questions)). What isn't secret (which accounts there are, their agent, kind, label and holder, own and received) is in the book, `agent-accounts.json`; a secret is read only when it's handed to an agent, supplied to a machine, or refreshed. When the Keychain can't answer, see [§4.1](#41-when-the-keychain-doesnt-answer).
- **Login files are never copied** between machines (`~/.claude/.credentials.json`, `~/.codex/auth.json`): their refresh tokens rotate, so two machines sharing one sign each other out.
- **Removing an account** removes it from every machine. **Revoking a machine** ([identity §3](machine-identity.md#3-the-peer-log)) first tells it to drop what it was given, then revokes it; a machine that learns it's revoked drops everything, and every machine drops what a revoked machine gave it. A setup token or key it held is worth rotating, and `kanna machine revoke` says so.
- **A token goes only to a machine that was given the account.** The endpoint already drops anything but a trusted machine or its certified app before each request ([identity](machine-identity.md)). `accounts` then checks again, on the log as it stands when the request runs: a revoked holder answers nothing, the asker must be a trusted machine, and for `token` the book must show the account was sent to it. Each account keeps the book version it arrived in (`since`), and a machine qualifies once its delivery or a supply in flight reaches that version, so one behind on a later account for another agent keeps the one it has; an account from before `since` counts any delivery. A supply in flight counts because the peer can hold the account before the holder sees its reply. Only a machine's daemon speaks for it: its app gets `not_a_daemon` on the control stream and `local_only` over an app link. Every trusted machine is supplied, so this limits when a machine is served, not which: a trusted machine runs commands on the others ([links](machine-links.md)).
- **An agent sees only its own credential,** in its environment or its Codex's private app-server connection. Access JWTs carry identity claims; withholding a separate email or ID token does not hide those claims. The secrets folder is on Claude's deny lists with `device.key` ([agent setup](agent-setup.md)), which stop only Claude's file tools: any agent Kanna runs can read it from a shell, as it can read `device.key` ([identity §4](machine-identity.md#4-risks)).

## 4. Keeping and removing secrets

- **One item per secret.** The daemon keeps each secret as a generic password in the login Keychain: service "Kanna agent accounts", account `STATE_DIR/NAME`, where NAME is the account's ID, or `received` for what other machines gave this one. Each Kanna (production, staging, dev, a test instance) has its own items. Without a Keychain (Linux, or `KANNA_KEYCHAIN=0`) a secret is a file in `agent-secrets/`.
- **The partition decides who reads.** macOS makes an item with the daemon as its trusted app and the signer's partition: `teamid:TEAMID` for an Apple Development or Developer ID daemon, `cdhash:…` for an ad-hoc or Kanna Dev Signing one ([privacy prompts](privacy-prompts.md#4-how-dev-builds-are-signed)).
- **Deleting takes the same partition and file name.** macOS lets a process delete an item when it is in the item's partition and its executable has the file name of the one that made it. The daemon is always `kanna-daemon`, so a rebuild or a release update deletes what an earlier build made. A binary of the same team under another name reads and updates the item, and its delete fails with `errSecInvalidOwnerEdit` (-25244).
- **Removing deletes first.** `remove`, and `add` replacing an agent's account, delete the old secret before the book changes. If the Keychain refuses, or doesn't answer within `Bounded`'s 5 seconds ([§4.1](#41-when-the-keychain-doesnt-answer)), the command fails naming the item, the account stays listed and a new one isn't added, so no secret is left behind unnoticed: delete the item in Keychain Access and run it again. A secret that is already gone counts as deleted.

| Daemon using the item | Read | Update | Delete |
|---|---|---|---|
| A rebuild, or a release update (same team, `kanna-daemon`) | yes, silently | yes | yes |
| Team-signed, on an item an ad-hoc or Kanna Dev Signing build made | asks once (Always Allow); refused headless | yes | yes |
| Same team, another file name | yes | yes | refused (-25244) |
| Ad hoc, on a team item | not found | not tried | not found |

Measured on 2026-11-08 (macOS 26.2) with a C program calling `SecItemAdd`, `SecItemCopyMatching`, `SecItemUpdate` and `SecItemDelete`, and with a copy of `Keychain` built three times as `kanna-daemon` with different bytes, each in a new `Kanna.app/Contents/Helpers/`: signed by `kanna_sign_helper` with `KANNA_SIGN_TEAM`, then the release's way (Developer ID, `--options runtime`). The first build wrote, the second and third read, updated and deleted; interaction was off, so nothing prompted.

- **Rejected: the data protection Keychain.** It needs a `keychain-access-groups` entitlement, which a helper without a provisioning profile can't have: `SecItemAdd` returns `errSecMissingEntitlement` (-34018).
- **Rejected: an ACL of our own** (`SecAccessCreate` granting delete to the team). Deleting already works for the daemon, and the `SecAccess` API is deprecated.

### 4.1 When the Keychain doesn't answer

On 2026-11-08 the Studio's daemon froze for nine hours: deciding how to start a task's Claude, its main loop read the received accounts' secret from the Keychain, and the Keychain waited on an "allow" dialog nobody could click on the headless Studio. Stable signing ([build channels](build-channels.md)) stops the prompts; this keeps the daemon safe whatever the Keychain does, a locked login keychain after a reboot included.

```mermaid
flowchart LR
    L[daemon loop: start an agent] -->|book only| B[(agent-accounts.json)]
    L --> T[agent's terminal: kanna-daemon --with-account / --codex-remote]
    T -->|read, bounded| S[Bounded secrets thread]
    S -->|no dialog| K[(Keychain)]
    S -- "error or no answer in 5s" --> T
    T -- "unreadable {agent, why}" --> D[daemon: log, one toast]
    T --> A[agent on this machine's own sign-in]
```

- **The loop reads no secret.** Whether a Claude start goes through `--with-account` comes from the book (`has_credential`); an old book that lists received sources without their accounts counts as having one, which costs nothing: the helper then runs Claude as it is.
- **A signed-in machine doesn't touch Kanna's secrets at all.** The helper asks the agent's own status first ([§2](#2-how-a-machine-gets-them)), in the agent's terminal, off the daemon's loop, bounded by 5 seconds (killed past that); only a machine that isn't signed in reads the shared account. The status check reads the agent's own Keychain item, not Kanna's, and is the agent's own program doing what it does at every start anyway.
- **No dialog, ever.** The daemon and its helpers turn off Keychain user interaction for their process (`SecKeychainSetUserInteractionAllowed(false)`), so a locked keychain or an "allow" prompt fails at once with `errSecInteractionNotAllowed` instead of waiting.
- **Every read, write and delete is bounded.** `Bounded` runs it on a thread of its own and waits 5 seconds. Past that it fails with what it was asked and why ("can't read acct-… : the Keychain didn't answer in 5s (a dialog nobody can click, or a locked login keychain)"), and while that call is still stuck every other call fails at once, naming it, rather than piling up threads.
- **An agent whose secret can't be read starts anyway,** on the machine's own sign-in. Its helper prints why in the agent's terminal and sends `accounts unreadable` to the daemon, which logs it each time and toasts once per agent ("Claude started without your account") until the account is added again.
- **An unreadable secret is never taken for a missing one.** A supply isn't sent when an own secret can't be read (it would remove that account from the other machines), a received supply is refused when the received set can't be read (it would drop the other sources' accounts), and a Codex token request answers `failed` with the reason.
- **No read on a timer.** The supply thread checks your machines every minute but prunes what revoked machines gave only when the machines you trust change, reading the received set once then; a failed prune is tried again the next minute. A supply drops any source that isn't trusted when it writes, so nothing a revoked machine gave is carried forward between prunes.
- **What needs no secret keeps working:** `kanna accounts` lists own and received accounts from the book, and the holder of a ChatGPT login is found there.

## 5. How it's built

| Part | Where |
|---|---|
| Accounts, secrets, the holder | `crates/kanna-daemon/src/accounts.rs`: `Accounts` (the book in `agent-accounts.json`, secrets behind `Secrets`: `Keychain` or `Files`, each wrapped in `Bounded`), `Service` (the `accounts` command, peers' requests, the supply thread), `CodexRefresher` (runs the `codex` [a terminal finds](task-transfer.md#4-the-handoff), `codex app-server` over stdio on the login in a private folder, `account/read {refreshToken: true}`) |
| Peers' requests | `machines.rs`: a peer's `accounts` request arrives as `Event::PeerRequest` with the peer's name; peers may only `supply` and ask for a `token`, both behind `accounts::answer`; an app's `accounts` request is refused in `kanna-net`'s `serve` and by `refuse_link`. `Caller` makes a call to a peer from a plain thread; revoking runs `Service::withdraw` first |
| Own login first | `accounts::status_of` (runs a status command bounded, kills it past the wait), `claude_signed_in` and `claude_command` (`--with-account`), `codex_remote::signed_in`; both take the agent's program |
| Codex | `codex_remote.rs`: `supplied`, `sign_in`, `renew`; `messages::Rpc` is the WebSocket client both use |
| CLI | `crates/kanna/src/accounts.rs`: the sign-ins in a pty, the token read from Claude's output, hidden prompts, the fallback |
| App | the Kanna menu's Agent Accounts runs `kanna accounts …` in a new window; `app.open_sign_in` |

| `accounts` action | From | Does |
|---|---|---|
| `list` | this machine | accounts here, received ones, the machines they go to |
| `add {kind, secret, label?, program?}` | this machine | keeps it, replaces the agent's old one, supplies every machine |
| `remove {account}` | this machine | an ID, or `claude`/`codex` |
| `token {account?, previous?}` | this machine or a trusted peer it was sent to | the Codex access token, from here if this is the holder, else from the holder |
| `supply {version, accounts}` | a trusted peer only | replaces what that peer gave this machine |
| `unreadable {agent, why}` | this machine | a helper started the agent without its account: logged, and told to the user once |

## 6. Verification

Run on 2026-11-03 against real accounts: a test Kanna on this Mac (secrets in its Keychain) and an Incus VM on r720-1 running this branch, paired over the LAN. Codex 0.163.0, Claude Code 2.1.310 on the VM.

| Check | Result |
|---|---|
| A machine that joins gets the accounts | the VM listed both on pairing; its `agent-secrets/received` holds the setup token and the holder's name, and no refresh token, ID token or JWT |
| One setup token, concurrent inference | `kanna-daemon --with-account … claude -p` on the Mac and the VM, started together, both answered (4.9 s and 16.5 s); without `--with-account` the Mac's Claude was signed out |
| Codex through the holder, injected invalid token | the holder's access token had its signature changed; the VM's Codex, started by `kanna-daemon --codex-remote`, answered two turns in the same process and thread; the holder's token was then a new one from a real refresh; no `~/.codex/auth.json` on the VM |
| A refused refresh | three requests from the VM, all refused, raised one toast on the Mac: "Sign in to Codex again" |
| Removing an account | `kanna accounts remove codex` took it off the VM |
| Revoking a machine | `kanna machine revoke s1-vm`: the VM dropped every account and its Claude was signed out; the Mac kept its own |

**Done when** (the slice's verification): one Claude setup token runs concurrent inference on this Mac and a paired Linux VM; Codex runs through the holder on the VM with an injected invalid token recovered in the same process and thread, and no refresh credential on the worker. Keep the model's negative regression too: ordinary ChatGPT OAuth tokens are refused by `codex login --with-access-token`.
