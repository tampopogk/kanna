# New GitHub project

**Status:** built (2026-12-01) · **Tests:** `crates/kanna-daemon/src/tasks.rs` (unit, `planner.sh` with a stand-in `gh`), `projects.rs` (unit), `scripts/e2e-kanna.sh` `new_github_project` · **Part of:** [New Desk](new-desk.md#2-its-planning-terminal), [project folder](project-folder.md) · **Code:** `apps/kanna/Resources/planner.sh` (`clone`, `unmade`), `.agents/kanna-skills/skills/kanna-new-project`

Start a project that's meant to live on GitHub as `OWNER/NAME` before the repo is there: type `OWNER/NAME` at a new Desk's where prompt, and Kanna makes it in its place, `~/.kanna-v4/repos/OWNER/NAME`, not `local/NAME`.

## 1. At the where prompt

```
Folder, repo or name: tampopogk/tampopomyoko-stay
Cloning tampopogk/tampopomyoko-stay into ~/.kanna-v4/repos/tampopogk/tampopomyoko-stay…
GraphQL: Could not resolve to a Repository with the name 'tampopogk/tampopomyoko-stay'. (repository)
tampopogk/tampopomyoko-stay isn't on GitHub, or it's private and LOGIN can't see it. Start it as a new project? [Y/n]
Made ~/.kanna-v4/repos/tampopogk/tampopomyoko-stay, meant for github.com/tampopogk/tampopomyoko-stay (origin https://github.com/tampopogk/tampopomyoko-stay.git, not made on GitHub yet)
```

```mermaid
flowchart TD
    T["OWNER/NAME, not a folder"] --> C{"gh repo clone"}
    C -->|"cloned"| D["moves there, as before"]
    C -->|"failed"| A{"gh api repos/OWNER/NAME<br/>says HTTP 404?"}
    A -->|"no: no network, no gh login, …"| F["Couldn't clone OWNER/NAME.<br/>asks again, as before"]
    A -->|"yes"| W{"OWNER is"}
    W -->|"your gh login"| Q1["OWNER/NAME isn't on GitHub.<br/>Start it as a new project? [Y/n]"]
    W -->|"an org you're in"| Q2["… isn't on GitHub, or it's private<br/>and LOGIN can't see it. Start it …? [Y/n]"]
    W -->|"another account"| P["OWNER/NAME isn't a repo LOGIN can see:<br/>it's private to OWNER, or it isn't there,<br/>and LOGIN can't make repos under OWNER.<br/>asks again"]
    Q1 & Q2 -->|"Y, Return"| M["git init repos/OWNER/NAME,<br/>origin = github.com/OWNER/NAME<br/>moves there, the planner starts"]
    Q1 & Q2 -->|"n"| R["asks again"]
```

- **Not found, told apart from the rest:** after `gh repo clone` fails, `gh api repos/OWNER/NAME` is asked; only its `HTTP 404` offers a new project. No network, no `gh` login, a rate limit or anything else is said as `Couldn't clone OWNER/NAME.`, as before.
- **GitHub's 404 can mean private:** it answers the same for a repo that isn't there and for one your login can't see. So the question says which it can be: under your own login it isn't there (you'd see your own); under an org you're a member of (`gh api user/memberships/orgs/OWNER`) it may be private to you; under any other account you couldn't make it anyway, so it says it's private to OWNER or isn't there, and asks again without offering.
- **Yes** (`Y`, Return, anything not starting with n): `git init` in `repos/OWNER/NAME`, `origin` set to `https://github.com/OWNER/NAME.git`, or `git@github.com:OWNER/NAME.git` when `gh config get git_protocol` says `ssh`, and the planner moves there and goes on as for any project (which agent, the agent). **No** asks again; nothing is left behind.
- **Typed again,** `OWNER/NAME` opens it (`Opened … (already cloned)`): its origin is the one asked for.
- **A recent-projects entry, `kanna PATH` and the Shelf** take it as any project in its place, labelled `OWNER/NAME`.

## 2. Where the intended origin is kept

**In the repo itself: `git init` with `origin` set to the GitHub URL at once,** before the GitHub repo exists.

- **Everything already reads the place from `origin`:** the daemon (`projects::home_place`, `outside`, the recent-projects labels), `planner.sh` (`place`, `misplaced`) and `kanna project import`. With `origin` set, the project is `OWNER/NAME` from the first second, and nothing new reads or writes a record.
- **It has an identity before its first commit:** a project's identity is its origin, else its first commit ([project folder](project-folder.md)); a `local/NAME` project has none until it's committed, this one has `github.com/OWNER/NAME` at once.
- **It travels with the repo:** to another machine, a copy, or an import, with no Kanna state to carry.
- **It's what `gh repo create` would leave anyway:** creating the repo and pushing later changes nothing local but the remote's contents.

The cost: until the repo is made on GitHub, `origin` names a repo that isn't there, so `git fetch` and `git push` fail. Nothing in Kanna fetches `origin`; the planning agent offers to make it ([3](#3-the-planning-agent)).

## 3. The planning agent

The planner starts in a repo with no commits and an `origin` on github.com, and uses the `kanna-new-project` skill as in an empty folder:

- **It skips `git init`** (done) and knows the project is meant for `github.com/OWNER/NAME`.
- **After the first commit, it offers to make it there:** `gh repo create OWNER/NAME --private`, then `git push -u origin HEAD`, only when you agree; public only if you say so.
- **If `gh repo create` says the name is taken,** the repo exists but is private to an account your `gh` login can't see: it says so plainly, naming the login, and asks what you want (access to that repo, to clone it instead, or another name, which changes `origin` and so the project's place: `kanna project import`).

## 4. Tests

- **Unit (`tasks.rs`):** `planner.sh` with a stand-in `gh` whose clone says GraphQL's not found: no asks again and leaves nothing; Return makes `repos/someone/fresh` with its origin and starts the planner there, never offering the import; typed again it opens; an org you're in says it may be private; `ssh` protocol and a login in another case; another account's says private and doesn't offer; no network and no login are a failed clone. A recent entry for such a project opens without the import offer.
- **Unit (`projects.rs`):** a repo in `repos/someone/fresh` with that origin and no commit is in place, known by its origin, and labelled `someone/fresh`.
- **e2e `new_github_project`:** a fake `gh` (`KANNA_PLANNER_GH`, which the daemon hands `planner.sh` as `--gh`), `someone/fresh` not found, yes: the repo is made with its origin, the Desk follows, the planner starts there, the recent project is `someone/fresh`, and `kanna PATH` brings its Desk forward.

## 5. Rejected

- **A record Kanna keeps** (the intended origin in `kanna.db`): every reader of a project's place would need to consult it, the planner script without the daemon couldn't, and it wouldn't travel with the repo to another machine or an import.
- **Making the GitHub repo at the where prompt:** it's public-facing and not yet named or described; the planning agent asks once you've decided what the project is.
- **Parsing `gh repo clone`'s message** for "Could not resolve": it's GraphQL's wording and goes with git's own output; the REST 404 is one status.
