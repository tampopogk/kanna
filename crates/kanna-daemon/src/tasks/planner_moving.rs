use super::*;
use crate::messages::KANNA as FROM_KANNA;
use crate::planner_moves::{self as moves, Move, DONE, FAILED, GIVEN, HELD, IN, INSTALLING, OUT, PACKING, RECEIVING, SENDING, STARTING, STOPPING, WAITING};
use crate::project_import::Stores;
use crate::runtime::off_loop;
use crate::session::{self, clone, Held, Part};

const TURN_LIMIT: f64 = 600.0;

const SEND_LIMIT: f64 = 120.0;

const START_LIMIT: f64 = 60.0;

const HELD_LIMIT: f64 = 3600.0;

const LOOK_LIMIT: Duration = Duration::from_secs(10);

const ASK_EVERY: Duration = Duration::from_secs(3);

const LOOK_AGAIN: Duration = Duration::from_millis(250);

const LISTED: usize = 12;

pub(super) type PeerThen = Box<dyn FnOnce(&Rc<Tasks>, Result<Value, String>)>;

#[derive(Default)]
pub(super) struct Moving {
    busy: RefCell<HashSet<String>>,
    turns: RefCell<HashMap<String, (String, Turn)>>,
    asked: RefCell<HashMap<String, Instant>>,
    passing: RefCell<HashSet<String>>,
    leaving: RefCell<HashSet<String>>,
}

fn limit(name: &str, otherwise: f64) -> f64 {
    std::env::var(name).ok().and_then(|s| s.parse().ok()).unwrap_or(otherwise)
}

fn build() -> String {
    std::env::var("KANNA_PLANNER_MOVE_BUILD").unwrap_or_else(|_| format!("{} ({})", kanna_build::VERSION, kanna_build::COMMIT))
}

fn exits_at(step: &str) {
    if std::env::var("KANNA_PLANNER_MOVE_EXIT").as_deref() == Ok(step) {
        log!("kanna-daemon: exits at {step}, as KANNA_PLANNER_MOVE_EXIT says");
        std::process::exit(75);
    }
}

fn unreachable(why: &str) -> bool {
    why.ends_with("[unreachable]")
}

fn refusal(why: &str) -> KmuxError {
    let (text, code) = why.strip_suffix(']').and_then(|w| w.rsplit_once(" [")).unwrap_or((why, "refused"));
    KmuxError::new(code, text)
}

fn clock(at: f64) -> String {
    Command::new("/bin/date").args(["-r", &format!("{}", at as i64), "+%H:%M"]).output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default()
}

fn day(at: f64) -> String {
    Command::new("/bin/date").args(["-r", &format!("{}", at as i64), "+%e %b"]).output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default()
}

fn some(list: &[String]) -> String {
    let shown = list.iter().take(LISTED).cloned().collect::<Vec<_>>().join(", ");
    match list.len().saturating_sub(LISTED) {
        0 => shown,
        more => format!("{shown} and {more} more"),
    }
}

fn left_in(repo: &Path) -> (Vec<String>, bool) {
    let changes = git(repo, &["status", "--porcelain"]).unwrap_or_default();
    let changed = changes.lines().filter_map(|l| l.trim_start().split_once(' ').map(|(_, path)| path.trim().to_string())).filter(|p| !p.starts_with(".kanna/tmp") && !p.starts_with(".kanna-worktrees")).collect();
    let scratch = fs::read_dir(repo.join(SCRATCH)).is_ok_and(|mut listed| listed.next().is_some());
    (changed, scratch)
}

fn arrival(doc: &Value, me: &str, repo: &str, caught: &str) -> String {
    let from = string(doc, "from").unwrap_or("another machine");
    let mut lines = vec![format!("You're on {me} now, moved from {from}. This is the same conversation.")];
    if let Some(there) = string(doc, "folder").filter(|there| *there != repo) {
        lines.push(format!("- Paths: {there} there is {repo} here."));
    }
    lines.push(format!("- main: {caught}"));
    let running = strings(doc, "running");
    if !running.is_empty() {
        lines.push(format!("- Left running on {from}, and stopped, so don't wait for it: {}.", some(&running.iter().map(|r| format!("`{r}`")).collect::<Vec<_>>())));
    }
    let changes = strings(doc, "changes");
    if !changes.is_empty() {
        lines.push(format!("- Left on {from}: uncommitted changes in {}.", some(&changes)));
    }
    if doc["scratch"] == true {
        lines.push(format!("- Left on {from}: your scratch files in {SCRATCH}."));
    }
    lines.push(format!("- {from}'s tasks still run there. `kanna task list` shows them."));
    lines.push("Tell the user you're here, and carry on.".into());
    lines.join("\n")
}

fn caught_up(caught: &clone::Caught, main: &clone::Main, from: &str) -> String {
    let short = |sha: &str| sha.chars().take(8).collect::<String>();
    match caught {
        clone::Caught::Same => format!("{} here, the same as on {from}.", short(&main.commit)),
        clone::Caught::Forwarded { from: was } => format!("{} here, fast-forwarded from {}.", short(&main.commit), short(was)),
        clone::Caught::Left { at, why } => format!("{} here, left alone because {why}; {from} has {}.", short(at), short(&main.commit)),
    }
}

fn free_name(name: &str, from: &str, taken: &[String]) -> String {
    if !taken.iter().any(|t| t == name) {
        return name.to_string();
    }
    let from: String = from.chars().map(|c| if c.is_whitespace() { '-' } else { c }).collect();
    let named = format!("{name}-{from}");
    (1..).map(|n| if n == 1 { named.clone() } else { format!("{named}-{n}") }).find(|n| !taken.contains(n)).unwrap_or(named)
}

fn schedule_value(s: &db::Schedule) -> Value {
    json!({ "id": s.id, "name": opt(s.name.as_deref()), "rule": s.rule, "prompt": s.prompt, "next": num(s.next), "madeAt": num(s.made_at), "paused": s.paused.map(num), "doc": s.doc })
}

fn schedules_from(doc: &Value, repo: &str, from: &str, mut taken: Vec<String>) -> Vec<db::Schedule> {
    let mut made = vec![];
    for s in doc["schedules"].as_array().into_iter().flatten() {
        let name = string(s, "name").map(String::from);
        if name.as_deref() == Some(crate::schedule::QUIZ) && taken.iter().any(|t| t == crate::schedule::QUIZ) {
            continue;
        }
        let name = name.map(|name| free_name(&name, from, &taken));
        taken.extend(name.clone());
        let (Some(rule), Some(prompt), Some(next)) = (string(s, "rule"), string(s, "prompt"), s["next"].as_f64()) else { continue };
        if crate::schedule::Rule::parse(rule).is_err() {
            continue;
        }
        let doc = if s["doc"].is_object() { s["doc"].clone() } else { json!({}) };
        made.push(db::Schedule { id: 0, repo: Some(repo.into()), name, target: PLANNER.into(), rule: rule.into(), prompt: prompt.into(), next, message: None, made_at: s["madeAt"].as_f64().unwrap_or(next), paused: s["paused"].as_f64(), doc });
    }
    made
}

fn asides(doc: Option<&Value>) -> Vec<Value> {
    doc.and_then(|d| d["aside"].as_array().cloned()).unwrap_or_default()
}

fn set_aside(doc: Option<&Value>) -> Vec<Value> {
    let mut kept = asides(doc);
    if let Some(doc) = doc.filter(|d| d["gone"].is_null()) {
        if let (Some(agent), Some(session)) = (string(doc, "agent"), string(doc, "session")) {
            kept.retain(|k| string(k, "session") != Some(session));
            kept.insert(0, json!({ "agent": agent, "session": session, "at": num(now()) }));
        }
    }
    kept
}

fn main_from(doc: &Value) -> clone::Main {
    clone::Main { branch: string(doc, "branch").unwrap_or_default().into(), commit: string(doc, "commit").unwrap_or_default().into() }
}

fn planner_finds(script: &Path, program: &str, folder: Option<&str>, env: &[(String, Option<String>)]) -> bool {
    let look = format!("exec {} --has {}", quote(&script.to_string_lossy()), quote(program));
    match kanna_keeper::trial::run(&look, folder, env, LOOK_LIMIT) {
        Ok(Some(status)) => status.shell_status() == 0,
        Ok(None) => {
            log!("kanna-daemon: a terminal here took over {LOOK_LIMIT:?} to look for {program}, so the planner's start will say");
            true
        }
        Err(why) => {
            log!("kanna-daemon: couldn't look for {program} as a terminal does, so the planner's start will say: {why}");
            true
        }
    }
}

struct Packing {
    agent: String,
    repo: PathBuf,
    session: String,
    main: clone::Main,
    theirs: Vec<String>,
    out: PathBuf,
}

fn pack(packing: &Packing) -> Result<(), String> {
    let mut parts = session::parts(&Stores::here(), &packing.agent, &packing.repo, &packing.session)?;
    let bundle = packing.out.with_extension("bundle");
    let _ = fs::remove_file(&bundle);
    if let Some(dir) = packing.out.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("can't make {}: {e}", dir.display()))?;
    }
    if !packing.theirs.contains(&packing.main.commit) {
        crate::transfer::bundle(&packing.repo, &packing.main.branch, &packing.theirs, &bundle)?;
        parts.push(Part { name: session::BUNDLE.into(), source: bundle.clone() });
    }
    let packed = session::pack(&parts, &packing.out);
    let _ = fs::remove_file(&bundle);
    packed
}

struct Installing {
    held: Held,
    agent: String,
    session: String,
    folder: PathBuf,
    name: String,
    url: Option<String>,
    project: String,
    main: clone::Main,
    trusted: bool,
    from: String,
    repos: PathBuf,
    aside: PathBuf,
    repo: Option<String>,
}

async fn install(it: Installing) -> Result<Value, String> {
    let bundle = it.held.bundle();
    let (repo, made, caught) = match &it.repo {
        Some(repo) => {
            let (at, bundle, main) = (PathBuf::from(repo), bundle.clone(), it.main.clone());
            let caught = off_loop(move || clone::catch_up(&at, bundle.as_deref(), &main)).await.ok_or("main's update was cut short")?;
            (PathBuf::from(repo), false, caught_up(&caught, &it.main, &it.from))
        }
        None => {
            let bundle = bundle.ok_or("the package has no commits to clone the project from")?;
            let repo = clone::make(&it.repos, &it.name, &bundle, &it.main, it.url.as_deref(), &it.project).await?;
            let short: String = it.main.commit.chars().take(8).collect();
            let caught = format!("{short}. The project wasn't checked out here, so Kanna made this clone: it has main only, not {}'s other branches or ignored files.", it.from);
            (fs::canonicalize(&repo).unwrap_or(repo), true, caught)
        }
    };
    let at = repo.clone();
    let placed = off_loop(move || {
        let stores = Stores::here();
        session::install(&it.held, &stores, &it.agent, &it.session, &it.folder, &at, &it.aside)?;
        if it.trusted && it.agent == "claude" {
            stores.trust(&at)?;
        }
        Ok::<(), String>(())
    })
    .await
    .unwrap_or_else(|| Err("the conversation's files were cut short".into()));
    if let Err(why) = placed {
        if made {
            clone::unmake(&repo);
        }
        return Err(why);
    }
    Ok(json!({ "repo": repo, "made": made, "caught": caught }))
}

impl Tasks {
    pub(super) fn planner_command(self: &Rc<Self>, args: &Value, responder: Responder) {
        if self.moving_instance.borrow().is_some() {
            return responder.reply(Err(self.moving_refusal()));
        }
        match string(args, "action") {
            Some("move") if args["back"] == true => self.bring_back(args, responder),
            Some("move") => self.planner_moves(args, responder),
            Some("list") => responder.reply(self.planner_listed(args)),
            Some("resume") => responder.reply(self.planner_resumed(args)),
            Some("new") => responder.reply(self.planner_anew(args)),
            Some("page") => responder.reply(self.planner_page(args)),
            _ => responder.reply(Err(bad("planner needs an action: move, list, resume, new or page"))),
        }
    }

    fn planner_repo(&self, args: &Value) -> Result<String, KmuxError> {
        let folder = string(args, "repo").filter(|r| Path::new(r).is_absolute()).ok_or_else(|| bad("say which project: run it in the project"))?;
        Ok(project(Some(folder)).unwrap_or_else(|| PathBuf::from(folder)).to_string_lossy().into_owned())
    }

    fn kept_planner(&self, repo: &str) -> Option<Value> {
        self.db.planner(repo).ok().flatten()
    }

    fn move_of(&self, repo: &str) -> Option<Move> {
        moves::under_way(&self.db).into_iter().find(|m| m.text("repo") == repo && !m.is(IN, &[RECEIVING, HELD]))
    }

    pub(super) fn planner_away(&self, repo: &str) -> Option<String> {
        if let Some(moving) = self.move_of(repo).filter(|m| !m.is(OUT, &[WAITING]) && !m.is(IN, &[STARTING])) {
            return Some(format!("the planner is moving {} {}", if moving.role == OUT { "to" } else { "from" }, self.machines().name_of(&moving.peer)));
        }
        let kept = self.kept_planner(repo)?;
        Some(format!("the planner moved to {}", string(&kept["gone"], "to")?))
    }

    pub(super) fn gone_to(&self, repo: &str) -> Option<String> {
        let kept = self.kept_planner(repo)?;
        string(&kept["gone"], "key").map(String::from)
    }

    fn save_move(&self, moving: &Move) -> bool {
        match self.db.atomically(|conn| moves::save(conn, moving)) {
            Ok(()) => true,
            Err(error) => {
                log!("kanna-daemon: couldn't save the planner's move {} as {}: {error}", moving.id, moving.state);
                false
            }
        }
    }

    fn ask_peer(&self, peer: &str, args: Value, then: impl FnOnce(&Rc<Tasks>, Result<Value, String>) + 'static) {
        self.send_to(peer, args, Asked::Then(Box::new(then)));
    }

    fn planner_moves(self: &Rc<Self>, args: &Value, responder: Responder) {
        let planner = string(args, "pane").and_then(|pane| self.core.upgrade()?.pane(pane)).filter(|p| self.planners().contains(&p.id));
        let Some(pane) = planner else { return responder.reply(Err(KmuxError::new("not_planner", "only a project's planner moves itself: run it from the planning terminal, or ask the planner to move"))) };
        let Some(repo) = project(pane.cwd.as_deref()).map(|r| r.to_string_lossy().into_owned()) else { return responder.reply(Err(KmuxError::new("not_planner", "this planner isn't in a project"))) };
        let Some(to) = string(args, "to").filter(|t| !t.is_empty()) else { return responder.reply(Err(bad("say which machine: kanna planner move MACHINE"))) };
        match self.peer_named(to) {
            Ok(peer) => self.start_move(repo, pane.id, peer, responder),
            Err(error) => responder.reply(Err(error)),
        }
    }

    fn movable_planner(&self, repo: &str, pane: &str) -> Result<Value, KmuxError> {
        if let Some(moving) = moves::under_way(&self.db).into_iter().find(|m| m.text("repo") == repo) {
            return Err(KmuxError::new("moving", format!("the planner is moving {} {} already", if moving.role == OUT { "to" } else { "from" }, self.machines().name_of(&moving.peer))));
        }
        let kept = self.kept_planner(repo).filter(|k| string(k, "pane") == Some(pane) && k["running"] == true).ok_or_else(|| KmuxError::new("agent", "Kanna didn't start the agent in this planning terminal, so it doesn't know its conversation"))?;
        match string(&kept, "agent") {
            Some("claude" | "codex") => Ok(kept),
            other => Err(KmuxError::new("agent", format!("the planner's agent is {}: only claude's and codex's conversations move between machines", other.unwrap_or("unknown")))),
        }
    }

    fn start_move(self: &Rc<Self>, repo: String, pane: String, peer: replica::Peer, responder: Responder) {
        let kept = match self.movable_planner(&repo, &pane) {
            Ok(kept) => kept,
            Err(error) => return responder.reply(Err(error)),
        };
        let agent = string(&kept, "agent").unwrap_or_default().to_string();
        let this = Rc::downgrade(self);
        crate::runtime::spawn("a moving planner's project", async move {
            let folder = PathBuf::from(&repo);
            let Some(project) = crate::projects::identity_now(&folder).await else { return responder.reply(Err(KmuxError::new("no_commits", "the project has no commits yet, so the other machine can't tell which it is"))) };
            let (at, claude) = (folder.clone(), agent == "claude");
            let looked = off_loop(move || {
                let main = clone::main_of(&at)?;
                let url = git(&at, &["remote", "get-url", "origin"]).ok().map(|url| clone::without_secret(&url)).filter(|url| clone::plain_url(url));
                let (changes, scratch) = left_in(&at);
                let trusted = claude && Stores::here().trusts(&at);
                Ok::<Value, String>(json!({ "branch": main.branch, "commit": main.commit, "url": url, "changes": changes, "scratch": scratch, "trusted": trusted }))
            })
            .await
            .unwrap_or_else(|| Err("the project couldn't be read".into()));
            let Some(this) = this.upgrade() else { return responder.reply(Err(gone())) };
            let mut doc = match looked {
                Ok(doc) => doc,
                Err(why) => return responder.reply(Err(KmuxError::new("failed", why))),
            };
            doc["repo"] = json!(repo);
            doc["folder"] = json!(repo);
            doc["name"] = json!(addressing::name_of(&repo));
            doc["agent"] = json!(agent);
            doc["pane"] = json!(pane);
            doc["to"] = json!(peer.name);
            let ask = json!({ "action": "planner-ask", "project": project, "name": doc["name"], "url": doc["url"], "agent": agent, "build": build() });
            let key = peer.key.clone();
            this.ask_peer(&key, ask, move |this, reply| this.move_agreed(project, peer, doc, reply, responder));
        });
    }

    fn move_agreed(self: &Rc<Self>, project: String, peer: replica::Peer, mut doc: Value, reply: Result<Value, String>, responder: Responder) {
        let reply = match reply {
            Ok(reply) => reply,
            Err(why) => return responder.reply(Err(refusal(&why))),
        };
        let (repo, pane) = (string(&doc, "repo").unwrap_or_default().to_string(), string(&doc, "pane").unwrap_or_default().to_string());
        if let Err(error) = self.movable_planner(&repo, &pane) {
            return responder.reply(Err(error));
        }
        doc["theirs"] = reply["heads"].clone();
        doc["by"] = json!(now() + limit("KANNA_PLANNER_MOVE_TURN", TURN_LIMIT));
        let moving = Move { id: format!("planner-{}-{}", replica::wall(), uuid().unwrap_or_default().chars().take(8).collect::<String>()), project, role: OUT.into(), peer: peer.key, state: WAITING.into(), doc };
        if !self.save_move(&moving) {
            return responder.reply(Err(KmuxError::new("failed", format!("couldn't save the move in {}", db::FILE))));
        }
        self.watch_turn(&moving);
        log!("kanna-daemon: {repo}'s planner moves to {} when its turn ends ({})", peer.name, moving.id);
        let left = json!({ "changes": moving.doc["changes"], "scratch": moving.doc["scratch"], "running": self.planner_runs(&pane) });
        responder.reply(Ok(Map::from_iter([("to".to_string(), json!(peer.name)), ("whenTurnEnds".to_string(), json!(true)), ("cloned".to_string(), reply["clone"].clone()), ("left".to_string(), left)])));
        self.changed();
    }

    fn planner_runs(&self, pane: &str) -> Vec<String> {
        let found = self.background.borrow().as_ref().and_then(|background| background(pane)).unwrap_or_default();
        found.iter().map(command_of).filter(|c| !c.contains("kanna planner move") && !c.contains("--codex-remote")).collect()
    }

    fn watch_turn(&self, moving: &Move) {
        let pane = moving.text("pane").to_string();
        let mut turn = Turn::underway();
        turn.see(self.pane_status(&pane).as_deref().and_then(Status::parse), Instant::now());
        self.planner_moving.turns.borrow_mut().insert(moving.id.clone(), (pane, turn));
    }

    pub(super) fn planner_turn(&self, pane: &str, status: Option<Status>, ended: bool, now: Instant) {
        for (_, turn) in self.planner_moving.turns.borrow_mut().values_mut().filter(|(p, _)| p == pane) {
            if ended {
                turn.see(Some(Status::Working), now);
            }
            turn.see(status, now);
        }
    }

    pub(super) fn tick_planner_moves(self: &Rc<Self>, now: Instant) -> Option<Instant> {
        let under_way = moves::under_way(&self.db);
        self.pass_messages_on();
        if under_way.is_empty() {
            return None;
        }
        let mut next = None;
        for moving in under_way {
            if self.planner_moving.busy.borrow().contains(&moving.id) {
                continue;
            }
            let at = match (moving.role.as_str(), moving.state.as_str()) {
                (OUT, WAITING) => self.turn_awaited(moving, now),
                (OUT, SENDING | GIVEN) => self.asked_again_in(&moving.id, now).or_else(|| {
                    self.planner_moving.asked.borrow_mut().insert(moving.id.clone(), now);
                    if moving.state == GIVEN {
                        self.say_go(moving);
                    } else if crate::tasks::now() > moving.number("by") {
                        self.call_planner_off(moving, "it couldn't be reached to send the conversation");
                    } else {
                        self.send_planner(moving);
                    }
                    Some(now + ASK_EVERY)
                }),
                (OUT, _) => {
                    self.call_planner_off(moving, "Kanna was restarted while it packed the conversation");
                    None
                }
                (_, RECEIVING) => {
                    self.let_go_of(&moving, "it was cut off as it came");
                    None
                }
                (_, HELD) => {
                    if crate::tasks::now() > moving.number("until") {
                        self.let_go_of(&moving, "it was never told to start");
                    }
                    Some(now + Duration::from_secs(60))
                }
                (_, STARTING) => self.started_there(moving, now),
                _ => {
                    self.undo_arrival(moving, "Kanna was restarted as it arrived");
                    None
                }
            };
            next = [next, at].into_iter().flatten().min();
        }
        next.or(Some(now + ASK_EVERY))
    }

    fn asked_again_in(&self, id: &str, now: Instant) -> Option<Instant> {
        self.planner_moving.asked.borrow().get(id).map(|at| *at + ASK_EVERY).filter(|at| *at > now)
    }

    fn turn_awaited(self: &Rc<Self>, moving: Move, now: Instant) -> Option<Instant> {
        let (repo, pane) = (moving.text("repo").to_string(), moving.text("pane").to_string());
        let runs = self.core.upgrade().is_some_and(|core| alive(&core, &pane)) && self.kept_planner(&repo).is_some_and(|k| k["running"] == true && string(&k, "pane") == Some(pane.as_str()));
        if !runs {
            self.call_planner_off(moving, "the planner quit before it moved");
            return None;
        }
        if crate::tasks::now() > moving.number("by") {
            self.call_planner_off(moving, "its turn didn't end in time, and a move doesn't cut one short");
            return None;
        }
        if !self.planner_moving.turns.borrow().contains_key(&moving.id) {
            self.watch_turn(&moving);
        }
        let (ended, due) = {
            let turns = self.planner_moving.turns.borrow();
            let (_, turn) = turns.get(&moving.id)?;
            (turn.ended(now) == Some(Status::Idle), turn.due())
        };
        if ended {
            self.quit_to_move(moving);
            return None;
        }
        Some(due.filter(|at| *at > now).unwrap_or(now + Duration::from_secs(1)).min(now + Duration::from_secs(1)))
    }

    fn quit_to_move(self: &Rc<Self>, moving: Move) {
        self.planner_moving.turns.borrow_mut().remove(&moving.id);
        let pane = moving.text("pane").to_string();
        let running = self.planner_runs(&pane);
        let moving = moving.at(PACKING).with("running", json!(running));
        if !self.save_move(&moving) {
            return;
        }
        self.planner_moving.busy.borrow_mut().insert(moving.id.clone());
        let agent = moving.text("agent").to_string();
        log!("kanna-daemon: {}'s planner moves to {}, so {agent} in {pane} quits", moving.text("repo"), moving.text("to"));
        let this = Rc::downgrade(self);
        self.end_planner(&pane, &agent, move |said| {
            if let Some(this) = this.upgrade() {
                this.pack_planner(moving, said);
            }
        });
    }

    fn end_planner(self: &Rc<Self>, pane: &str, agent: &str, then: impl FnOnce(Option<String>) + 'static) {
        self.planner_moving.leaving.borrow_mut().insert(pane.to_string());
        let (this, left) = (Rc::downgrade(self), pane.to_string());
        self.end_agent(pane, agent, move |session| {
            if let Some(this) = this.upgrade() {
                this.planner_moving.leaving.borrow_mut().remove(&left);
            }
            then(session)
        });
    }

    pub(super) fn planner_leaving(&self, pane: &str) -> bool {
        self.planner_moving.leaving.borrow().contains(pane)
    }

    pub(super) fn planner_left(&self, pane: &str, session: Option<String>) {
        if !self.planner_leaving(pane) {
            return;
        }
        let Some(quitting) = self.quitting.borrow_mut().remove(pane) else { return };
        quitting.then.into_iter().for_each(|then| then(session.clone()));
    }

    fn pack_planner(self: &Rc<Self>, moving: Move, said: Option<String>) {
        let repo = PathBuf::from(moving.text("repo"));
        let kept = self.kept_planner(moving.text("repo")).unwrap_or(Value::Null);
        let known = said.or_else(|| string(&kept, "session").map(String::from));
        let started = UNIX_EPOCH + Duration::from_secs_f64(kept["started"].as_f64().unwrap_or(0.0));
        let (agent, out, theirs) = (moving.text("agent").to_string(), moves::package(&self.state, OUT, &moving.id), strings(&moving.doc, "theirs"));
        let this = Rc::downgrade(self);
        crate::runtime::spawn("packing a planner", async move {
            let packed = off_loop(move || {
                let session = known.or_else(|| first_session_since(&agent, &repo, started)).ok_or("its conversation can't be found")?;
                let main = clone::main_of(&repo)?;
                pack(&Packing { agent, repo, session: session.clone(), main: main.clone(), theirs, out })?;
                Ok::<_, String>((session, main))
            })
            .await
            .unwrap_or_else(|| Err("packing was cut short".into()));
            let Some(this) = this.upgrade() else { return };
            this.planner_moving.busy.borrow_mut().remove(&moving.id);
            match packed {
                Ok((session, main)) => {
                    let schedules: Vec<Value> = this.db.schedules().unwrap_or_default().iter().filter(|s| s.target == PLANNER && s.repo.as_deref() == Some(moving.text("repo"))).map(schedule_value).collect();
                    let moving = moving.at(SENDING).with("session", json!(session)).with("branch", json!(main.branch)).with("commit", json!(main.commit)).with("schedules", json!(schedules)).with("by", json!(now() + limit("KANNA_PLANNER_MOVE_SEND", SEND_LIMIT)));
                    match this.save_move(&moving) {
                        true => this.send_planner(moving),
                        false => this.call_planner_off(moving, "the move couldn't be saved"),
                    }
                }
                Err(why) => this.call_planner_off(moving, &why),
            }
        });
    }

    fn send_planner(self: &Rc<Self>, moving: Move) {
        let path = moves::package(&self.state, OUT, &moving.id);
        let mut args = Map::from_iter([("planner".to_string(), json!(true)), ("project".to_string(), json!(moving.project)), ("build".to_string(), json!(build()))]);
        for key in ["name", "url", "agent", "session", "folder", "branch", "commit", "changes", "scratch", "running", "trusted", "schedules"] {
            args.insert(key.to_string(), moving.doc[key].clone());
        }
        self.planner_moving.busy.borrow_mut().insert(moving.id.clone());
        let token = self.next.get() + 1;
        self.next.set(token);
        let (peer, id) = (moving.peer.clone(), moving.id.clone());
        self.asked.borrow_mut().insert(token, Asked::Then(Box::new(move |this, reply| this.planner_sent(moving, reply))));
        if let Some(send) = self.payload.borrow().as_ref() {
            send(peer, id, Value::Object(args), path, token);
        }
    }

    fn planner_sent(self: &Rc<Self>, moving: Move, reply: Result<Value, String>) {
        self.planner_moving.busy.borrow_mut().remove(&moving.id);
        let Some(moving) = moves::found(&self.db, &moving.id).filter(|m| m.is(OUT, &[SENDING])) else { return };
        match reply {
            Ok(reply) if reply["held"] == true => {
                let given = moving.at(GIVEN);
                if !self.save_move(&given) {
                    return;
                }
                log!("kanna-daemon: {} holds the planner of {}, so it's {}'s now", given.text("to"), given.text("repo"), given.text("to"));
                exits_at("given");
                self.planner_moving.asked.borrow_mut().insert(given.id.clone(), Instant::now());
                self.say_go(given);
            }
            Ok(_) => self.call_planner_off(moving, "it didn't say it holds the conversation"),
            Err(why) if unreachable(&why) => log!("kanna-daemon: the planner of {} waits to be sent to {}: {why}", moving.text("repo"), moving.text("to")),
            Err(why) => self.call_planner_off(moving, &refusal(&why).message),
        }
    }

    fn say_go(self: &Rc<Self>, moving: Move) {
        self.planner_moving.busy.borrow_mut().insert(moving.id.clone());
        let peer = moving.peer.clone();
        self.ask_peer(&peer, json!({ "action": "planner-go", "id": moving.id }), move |this, reply| {
            this.planner_moving.busy.borrow_mut().remove(&moving.id);
            let Some(moving) = moves::found(&this.db, &moving.id).filter(|m| m.is(OUT, &[GIVEN])) else { return };
            match reply {
                Ok(reply) => match string(&reply, "state") {
                    Some("running") => this.planner_gone(moving),
                    Some("failed") => this.call_planner_off(moving, string(&reply, "why").unwrap_or("it didn't start there")),
                    _ => {}
                },
                Err(why) => log!("kanna-daemon: waiting for {} to say whether the planner of {} runs there: {why}", moving.text("to"), moving.text("repo")),
            }
        });
    }

    fn planner_gone(self: &Rc<Self>, moving: Move) {
        let repo = moving.text("repo").to_string();
        let kept = self.kept_planner(&repo);
        let doc = json!({ "agent": moving.text("agent"), "running": false, "pane": kept.as_ref().map_or(Value::Null, |k| k["pane"].clone()), "aside": asides(kept.as_ref()), "gone": { "to": moving.text("to"), "key": moving.peer, "at": num(now()) } });
        let done = moving.at(DONE);
        let left: Vec<i64> = moving.doc["schedules"].as_array().into_iter().flatten().filter_map(|s| s["id"].as_i64()).collect();
        let saved = self.db.atomically(|conn| {
            moves::save(conn, &done)?;
            db::put_planner_in(conn, &repo, &doc)?;
            left.iter().try_for_each(|id| db::drop_schedule_in(conn, *id))
        });
        if let Err(error) = saved {
            return log!("kanna-daemon: couldn't save that the planner of {repo} runs on {}: {error}", moving.text("to"));
        }
        log!("kanna-daemon: the planner of {repo} runs on {} now", moving.text("to"));
        self.set_planner(&moving.project, &moving.peer);
        self.schedules_moved(&repo);
        let (agent, session, folder) = (moving.text("agent").to_string(), moving.text("session").to_string(), PathBuf::from(&repo));
        let (aside, package) = (moves::aside(&self.state, &moving.project), moves::package(&self.state, OUT, &moving.id));
        std::thread::spawn(move || {
            let put = session::parts(&Stores::here(), &agent, &folder, &session).and_then(|parts| session::put_aside(&parts, &aside));
            if let Err(why) = put {
                log!("kanna-daemon: the copy of a planner that moved stays where it was: {why}");
            }
            let _ = fs::remove_file(package);
        });
        match (self.core.upgrade(), string(&done.doc, "pane").map(String::from)) {
            (Some(core), Some(pane)) if self.windowless.borrow().as_ref().is_some_and(|panes| panes().contains(&pane)) => core.handle(json!({ "cmd": "close", "args": { "task": pane } }), |_| {}),
            (Some(core), Some(pane)) if self.planners().contains(&pane) && !alive(&core, &pane) => self.revive(&pane, None, |_| {}),
            _ => {}
        }
        self.changed();
    }

    fn call_planner_off(self: &Rc<Self>, moving: Move, why: &str) {
        let (repo, to) = (moving.text("repo").to_string(), moving.text("to").to_string());
        log!("kanna-daemon: the planner of {repo} stays here, and didn't move to {to}: {why}");
        self.planner_moving.turns.borrow_mut().remove(&moving.id);
        if !self.save_move(&moving.at(FAILED).with("why", json!(why))) {
            return;
        }
        let _ = fs::remove_file(moves::package(&self.state, OUT, &moving.id));
        if moving.state == SENDING {
            self.ask_peer(&moving.peer, json!({ "action": "planner-drop", "id": moving.id }), |_, _| {});
        }
        let me = self.machines().me.name;
        if let Err(error) = self.queue(PLANNER, &repo, FROM_KANNA, &format!("You're still on {me}: the move to {to} was called off, because {why}. Tell the user."), None, None) {
            log!("kanna-daemon: couldn't tell the planner of {repo} its move was called off: {}", error.message);
        }
        if moving.state != WAITING {
            if let Some(mut kept) = self.kept_planner(&repo) {
                kept["running"] = json!(false);
                kept["chosen"] = json!(true);
                let _ = self.db.put_planner(&repo, &kept);
            }
            self.open_planner(&repo);
        }
        self.changed();
    }

    fn open_planner(self: &Rc<Self>, repo: &str) {
        let pane = self.planner_terminal(repo, &self.planners()).or_else(|| {
            let kept = self.kept_planner(repo)?;
            let pane = string(&kept, "pane")?;
            self.planners().into_iter().find(|p| p == pane)
        });
        let Some(pane) = pane else {
            if let Err(error) = self.start_windowless(repo) {
                log!("kanna-daemon: couldn't start the planner of {repo}: {}", error.message);
            }
            return;
        };
        let (this, repo) = (Rc::downgrade(self), repo.to_string());
        self.revive(&pane, None, move |result| {
            let (Err(error), Some(this)) = (result, this.upgrade()) else { return };
            log!("kanna-daemon: couldn't start the planner of {repo} in its terminal: {}", error.message);
            let _ = this.start_windowless(&repo);
        });
    }

    pub(super) fn planner_from(self: &Rc<Self>, peer: &str, args: &Value, responder: Responder) {
        if !self.machines().peers.iter().any(|p| p.key == peer) {
            return responder.reply(Err(KmuxError::new("refused", "a planner moves only between your own machines")));
        }
        self.came_back(peer);
        match string(args, "action") {
            Some("planner-ask") => self.can_take_planner(args, responder),
            Some("planner-go") => responder.reply(self.told_to_go(peer, args)),
            Some("planner-drop") => {
                let id = string(args, "id").unwrap_or_default();
                if let Some(moving) = moves::found(&self.db, id).filter(|m| m.is(IN, &[HELD]) && m.peer == peer) {
                    self.let_go_of(&moving, "the move was called off");
                }
                responder.reply(Ok(Map::new()))
            }
            Some("planner-back") => self.asked_back(peer, args, responder),
            Some("planner-message") => responder.reply(self.take_passed_on(args)),
            _ => self.take_planner(peer, args, responder),
        }
    }

    fn other_build(&self, args: &Value) -> Option<KmuxError> {
        let (theirs, mine) = (string(args, "build").unwrap_or("an older Kanna"), build());
        (theirs != mine).then(|| KmuxError::new("other_version", format!("{} runs Kanna {mine} and this machine {theirs}: a planner moves only between the same Kanna, so update the older one", self.machines().me.name)))
    }

    fn receiving_place(&self, project: &str, url: Option<&str>, name: &str) -> Result<Option<String>, KmuxError> {
        if let Some(repo) = self.clone_of(project) {
            return Ok(Some(fs::canonicalize(&repo).map_or(repo, |real| real.to_string_lossy().into_owned())));
        }
        let refuse = |why: String| KmuxError::new("in_the_way", format!("{} has no clone of the project, and can't make one: {why}", self.machines().me.name));
        if project.starts_with("url:") && url.is_none() {
            return Err(refuse("its origin isn't one Kanna clones from".into()));
        }
        let repos = self.repos.borrow().clone().unwrap_or_else(crate::projects::repos);
        clone::place(&repos, url, name).and_then(|place| clone::free(&place)).map_err(refuse)?;
        Ok(None)
    }

    fn planner_in_the_way(&self, repo: &str) -> Option<KmuxError> {
        let pane = self.planner_pane(repo)?;
        let runs = self.kept_planner(repo).is_some_and(|k| k["running"] == true);
        let doing = match self.pane_status(&pane).as_deref().and_then(Status::parse) {
            Some(Status::Idle) => return None,
            None if !runs => return None,
            Some(Status::NeedsYou) => "is asking you something",
            _ => "is working",
        };
        Some(KmuxError::new("busy", format!("the planner on {} {doing}: move when its turn is over", self.machines().me.name)))
    }

    fn can_take_planner(self: &Rc<Self>, args: &Value, responder: Responder) {
        if let Some(error) = self.other_build(args) {
            return responder.reply(Err(error));
        }
        let project = string(args, "project").unwrap_or_default().to_string();
        let agent = string(args, "agent").unwrap_or_default().to_string();
        let me = self.machines().me.name;
        if moves::under_way(&self.db).iter().any(|m| m.project == project && !m.is(IN, &[HELD])) {
            return responder.reply(Err(KmuxError::new("moving", format!("a planner of this project is moving on {me} already"))));
        }
        let repo = match self.receiving_place(&project, string(args, "url"), string(args, "name").unwrap_or_default()) {
            Ok(repo) => repo,
            Err(error) => return responder.reply(Err(error)),
        };
        if let Some(error) = repo.as_deref().and_then(|repo| self.planner_in_the_way(repo)) {
            return responder.reply(Err(error));
        }
        let context = planning_context(&config_files(Path::new(repo.as_deref().unwrap_or("/"))));
        let program = ["claude", "codex"].contains(&agent.as_str()).then(|| planner_program(&agent, context)).flatten();
        let Some(script) = planner_script() else { return responder.reply(Err(KmuxError::new("agent", format!("Kanna's planner script is missing on {me}, so it can't start a planner")))) };
        let env = self.terminal_env.borrow().clone();
        crate::runtime::spawn("a planner's place", async move {
            let found = off_loop(move || {
                let there = program.is_some_and(|program| planner_finds(&script, &program, repo.as_deref(), &env));
                (there, repo.as_deref().map(|repo| crate::transfer::heads(Path::new(repo))), repo)
            })
            .await;
            responder.reply(match found {
                Some((true, heads, repo)) => Ok(Map::from_iter([("heads".to_string(), json!(heads.unwrap_or_default())), ("clone".to_string(), json!(repo.is_none()))])),
                Some((false, ..)) => Err(KmuxError::new("agent", format!("{agent} isn't installed on {me}: a terminal there doesn't find it"))),
                None => Err(gone()),
            });
        });
    }

    fn take_planner(self: &Rc<Self>, peer: &str, args: &Value, responder: Responder) {
        let (id, file) = (string(args, "id").unwrap_or_default().to_string(), PathBuf::from(string(args, "file").unwrap_or_default()));
        let drop_file = |file: &Path| {
            let _ = fs::remove_file(file);
        };
        let held = || Ok(Map::from_iter([("held".to_string(), json!(true))]));
        if !moves::valid_id(&id) {
            drop_file(&file);
            return responder.reply(Err(bad("a planner's move needs its ID")));
        }
        if let Some(moving) = moves::found(&self.db, &id) {
            drop_file(&file);
            return responder.reply(match moving.peer == peer && moving.role == IN && moving.state != FAILED && moving.state != RECEIVING {
                true => held(),
                false => Err(KmuxError::new("refused", "this move was called off here")),
            });
        }
        let project = string(args, "project").unwrap_or_default().to_string();
        let agent = string(args, "agent").unwrap_or_default();
        let refused = self.other_build(args).or_else(|| self.receiving_place(&project, string(args, "url"), string(args, "name").unwrap_or_default()).err()).or_else(|| (!["claude", "codex"].contains(&agent) || !string(args, "session").is_some_and(session::valid_id)).then(|| bad("a planner's move needs its agent and session")));
        if let Some(error) = refused {
            drop_file(&file);
            return responder.reply(Err(error));
        }
        for old in moves::under_way(&self.db).into_iter().filter(|m| m.project == project && m.is(IN, &[HELD])) {
            self.let_go_of(&old, "a newer move came");
        }
        let mut doc = args.clone();
        if let Some(fields) = doc.as_object_mut() {
            for key in ["file", "action", "id", "planner", "project", "build"] {
                fields.remove(key);
            }
        }
        doc["from"] = json!(self.machines().name_of(peer));
        doc["until"] = json!(now() + HELD_LIMIT);
        let moving = Move { id: id.clone(), project, role: IN.into(), peer: peer.into(), state: RECEIVING.into(), doc };
        if !self.save_move(&moving) {
            drop_file(&file);
            return responder.reply(Err(KmuxError::new("failed", format!("couldn't save the move in {}", db::FILE))));
        }
        self.planner_moving.busy.borrow_mut().insert(id.clone());
        let (this, dir) = (Rc::downgrade(self), moves::holding(&self.state, &id));
        crate::runtime::spawn("a planner's package", async move {
            let checked = off_loop(move || {
                let checked = session::hold(&file, &dir);
                let _ = fs::remove_file(&file);
                checked
            })
            .await
            .unwrap_or_else(|| Err("the package's check was cut short".into()));
            let Some(this) = this.upgrade() else { return responder.reply(Err(gone())) };
            this.planner_moving.busy.borrow_mut().remove(&id);
            match checked {
                Ok(files) => {
                    if !this.save_move(&moving.at(HELD).with("files", json!(files.names))) {
                        return responder.reply(Err(KmuxError::new("failed", "couldn't save the move")));
                    }
                    log!("kanna-daemon: holds the planner of {} from {}", moving.project, moving.text("from"));
                    exits_at("held");
                    responder.reply(held());
                }
                Err(why) => {
                    this.let_go_of(&moving, &why);
                    responder.reply(Err(KmuxError::new("damaged", why)));
                }
            }
        });
    }

    fn let_go_of(&self, moving: &Move, why: &str) {
        log!("kanna-daemon: lets go of the planner of {} from {}: {why}", moving.project, moving.text("from"));
        self.save_move(&moving.at(FAILED).with("why", json!(why)));
        let _ = fs::remove_dir_all(moves::holding(&self.state, &moving.id));
    }

    fn told_to_go(self: &Rc<Self>, peer: &str, args: &Value) -> Result<Map, KmuxError> {
        let id = string(args, "id").unwrap_or_default();
        let answer = |state: &str, why: Option<&str>| Ok(Map::from_iter([("state".to_string(), json!(state)), ("why".to_string(), opt(why))]));
        let Some(moving) = moves::found(&self.db, id).filter(|m| m.role == IN && m.peer == peer) else { return answer("failed", Some("the conversation isn't held there")) };
        match moving.state.as_str() {
            DONE => answer("running", None),
            FAILED => answer("failed", Some(moving.text("why"))),
            HELD => {
                self.arrive(moving);
                answer("starting", None)
            }
            _ => answer("starting", None),
        }
    }

    fn arrive(self: &Rc<Self>, moving: Move) {
        let repo = match self.receiving_place(&moving.project, string(&moving.doc, "url"), moving.text("name")) {
            Ok(repo) => repo,
            Err(error) => return self.let_go_of(&moving, &error.message),
        };
        if let Some(error) = repo.as_deref().and_then(|repo| self.planner_in_the_way(repo)) {
            return self.let_go_of(&moving, &error.message);
        }
        let moving = moving.at(INSTALLING).with("repo", opt(repo.as_deref()));
        if !self.save_move(&moving) {
            return;
        }
        exits_at("installing");
        self.planner_moving.busy.borrow_mut().insert(moving.id.clone());
        let there = repo.as_deref().and_then(|repo| self.planner_pane(repo).zip(self.kept_planner(repo))).filter(|(_, kept)| kept["running"] == true);
        let Some((pane, kept)) = there else { return self.install_planner(moving, repo) };
        let agent = string(&kept, "agent").unwrap_or_default().to_string();
        log!("kanna-daemon: a planner arrives from {}, so the one in {pane} quits and is kept aside", moving.text("from"));
        let this = Rc::downgrade(self);
        self.end_planner(&pane, &agent, move |said| {
            let Some(this) = this.upgrade() else { return };
            if let (Some(said), Some(repo)) = (said, repo.as_deref()) {
                if let Some(mut kept) = this.kept_planner(repo) {
                    kept["session"] = json!(said);
                    let _ = this.db.put_planner(repo, &kept);
                }
            }
            this.install_planner(moving, repo);
        });
    }

    fn install_planner(self: &Rc<Self>, moving: Move, repo: Option<String>) {
        let it = Installing {
            held: Held { dir: moves::holding(&self.state, &moving.id), names: strings(&moving.doc, "files") },
            agent: moving.text("agent").into(),
            session: moving.text("session").into(),
            folder: PathBuf::from(moving.text("folder")),
            name: moving.text("name").into(),
            url: string(&moving.doc, "url").map(String::from),
            project: moving.project.clone(),
            main: main_from(&moving.doc),
            trusted: moving.doc["trusted"] == true,
            from: moving.text("from").into(),
            repos: self.repos.borrow().clone().unwrap_or_else(crate::projects::repos),
            aside: moves::aside(&self.state, &moving.project),
            repo,
        };
        let this = Rc::downgrade(self);
        crate::runtime::spawn("a planner's arrival", async move {
            let installed = install(it).await;
            let Some(this) = this.upgrade() else { return };
            this.planner_moving.busy.borrow_mut().remove(&moving.id);
            match installed {
                Ok(made) => this.start_arrived(moving, &made),
                Err(why) => this.undo_arrival(moving, &why),
            }
        });
    }

    fn start_arrived(self: &Rc<Self>, moving: Move, made: &Value) {
        let repo = string(made, "repo").unwrap_or_default().to_string();
        let before = self.kept_planner(&repo);
        let doc = json!({ "agent": moving.text("agent"), "session": moving.text("session"), "started": num(now()), "pane": before.as_ref().map_or(Value::Null, |b| b["pane"].clone()), "running": false, "aside": set_aside(before.as_ref()), "arriving": moving.id });
        let starting = moving.at(STARTING).with("repo", json!(repo)).with("made", made["made"].clone()).with("caught", made["caught"].clone()).with("before", before.unwrap_or(Value::Null)).with("by", json!(now() + limit("KANNA_PLANNER_MOVE_START", START_LIMIT)));
        let saved = self.db.atomically(|conn| {
            moves::save(conn, &starting)?;
            db::put_planner_in(conn, &repo, &doc)
        });
        if let Err(error) = saved {
            return self.undo_arrival(moving, &format!("it couldn't be saved: {error}"));
        }
        let _ = self.db.touch_project(&repo);
        log!("kanna-daemon: the planner of {repo} arrives from {}, and starts", moving.text("from"));
        self.open_planner(&repo);
    }

    fn started_there(self: &Rc<Self>, moving: Move, now: Instant) -> Option<Instant> {
        let repo = moving.text("repo").to_string();
        let kept = self.kept_planner(&repo).filter(|k| string(k, "arriving") == Some(moving.id.as_str()));
        let Some(kept) = kept else {
            self.undo_arrival(moving, "another planner was started in its place");
            return None;
        };
        if kept["quit"] == true {
            self.undo_arrival(moving, &format!("{} quit there as it started", string(&kept, "agent").unwrap_or("the agent")));
            return None;
        }
        let pane = string(&kept, "pane").filter(|_| kept["running"] == true);
        let status = pane.and_then(|pane| self.pane_status(pane)).as_deref().and_then(Status::parse);
        if matches!(status, Some(Status::Idle | Status::Working)) {
            self.arrived(moving, kept);
            return None;
        }
        if crate::tasks::now() > moving.number("by") {
            let why = if status == Some(Status::NeedsYou) { "it stopped at a question there before it started" } else { "it didn't get to its prompt there in time" };
            self.undo_arrival(moving, why);
            return None;
        }
        Some(now + LOOK_AGAIN)
    }

    fn arrived(self: &Rc<Self>, moving: Move, mut kept: Value) {
        let (repo, from, me) = (moving.text("repo").to_string(), moving.text("from").to_string(), self.machines().me);
        if let Some(fields) = kept.as_object_mut() {
            fields.remove("arriving");
        }
        self.schedules_moved(&repo);
        let taken: Vec<String> = self.db.schedules().unwrap_or_default().into_iter().filter(|s| s.repo.as_deref() == Some(repo.as_str())).filter_map(|s| s.name).collect();
        let schedules = schedules_from(&moving.doc, &repo, &from, taken);
        let saved = self.db.atomically(|conn| {
            moves::save(conn, &moving.at(DONE))?;
            db::put_planner_in(conn, &repo, &kept)?;
            schedules.iter().try_for_each(|s| db::insert_schedule(conn, s).map(|_| ()))
        });
        if let Err(error) = saved {
            return log!("kanna-daemon: couldn't save that the planner of {repo} arrived: {error}");
        }
        log!("kanna-daemon: the planner of {repo} runs here now, moved from {from}");
        self.set_planner(&moving.project, &me.key);
        self.schedules_moved(&repo);
        if let Err(error) = self.queue(PLANNER, &repo, FROM_KANNA, &arrival(&moving.doc, &me.name, &repo, moving.text("caught")), None, None) {
            log!("kanna-daemon: couldn't tell the planner of {repo} it moved: {}", error.message);
        }
        if self.db.phone_items(&repo, 0).is_ok_and(|items| !items.is_empty()) {
            let said = json!({ "text": format!("The planner moved here from {from}. It's the same conversation.") });
            let _ = self.db.put_phone_item(&repo, "sys", None, None, &said);
        }
        let _ = fs::remove_dir_all(moves::holding(&self.state, &moving.id));
        self.changed();
    }

    fn undo_arrival(self: &Rc<Self>, moving: Move, why: &str) {
        let stopping = moving.at(STOPPING).with("why", json!(why));
        log!("kanna-daemon: the planner from {} didn't start here: {why}", moving.text("from"));
        if !self.save_move(&stopping) {
            return;
        }
        self.planner_moving.busy.borrow_mut().insert(moving.id.clone());
        let repo = moving.text("repo").to_string();
        let ours = self.kept_planner(&repo).filter(|k| string(k, "arriving") == Some(moving.id.as_str()));
        let pane = ours.as_ref().filter(|k| k["running"] == true).and_then(|k| string(k, "pane")).map(String::from);
        let this = Rc::downgrade(self);
        let ended = move |_: Option<String>| {
            let Some(this) = this.upgrade() else { return };
            let put_back = ours.is_some();
            let (agent, session, folder, made) = (stopping.text("agent").to_string(), stopping.text("session").to_string(), PathBuf::from(&repo), stopping.doc["made"] == true);
            let (holding, installed) = (moves::holding(&this.state, &stopping.id), !repo.is_empty());
            let weak = Rc::downgrade(&this);
            crate::runtime::spawn("undoing a planner's arrival", async move {
                off_loop(move || {
                    if installed {
                        for part in session::parts(&Stores::here(), &agent, &folder, &session).unwrap_or_default() {
                            let _ = fs::remove_file(part.source);
                        }
                    }
                    if made {
                        clone::unmake(&folder);
                    }
                    let _ = fs::remove_dir_all(holding);
                })
                .await;
                if let Some(this) = weak.upgrade() {
                    this.arrival_undone(stopping, put_back);
                }
            });
        };
        match pane {
            Some(pane) => self.end_planner(&pane, moving.text("agent"), ended),
            None => ended(None),
        }
    }

    fn arrival_undone(self: &Rc<Self>, moving: Move, put_back: bool) {
        let repo = moving.text("repo").to_string();
        let before = moving.doc["before"].clone();
        let saved = self.db.atomically(|conn| {
            moves::save(conn, &moving.at(FAILED))?;
            match (put_back, before.is_null()) {
                (true, true) => db::drop_planner_in(conn, &repo),
                (true, false) => db::put_planner_in(conn, &repo, &before),
                _ => Ok(()),
            }
        });
        self.planner_moving.busy.borrow_mut().remove(&moving.id);
        if let Err(error) = saved {
            return log!("kanna-daemon: couldn't save that a planner didn't start here: {error}");
        }
        if let (Some(core), Some(pane)) = (self.core.upgrade(), self.windowless_pane(&repo)) {
            core.handle(json!({ "cmd": "close", "args": { "task": pane } }), |_| {});
        } else if !repo.is_empty() && self.planner_pane(&repo).is_some() {
            self.open_planner(&repo);
        }
        self.changed();
    }

    fn bring_back(self: &Rc<Self>, args: &Value, responder: Responder) {
        let repo = match self.planner_repo(args) {
            Ok(repo) => repo,
            Err(error) => return responder.reply(Err(error)),
        };
        let Some(key) = self.gone_to(&repo) else { return responder.reply(Err(KmuxError::new("here", "this project's planner didn't move away from this machine"))) };
        let this = Rc::downgrade(self);
        crate::runtime::spawn("bringing a planner back", async move {
            let project = crate::projects::identity_now(Path::new(&repo)).await;
            let Some(this) = this.upgrade() else { return responder.reply(Err(gone())) };
            this.ask_peer(&key, json!({ "action": "planner-back", "project": project }), move |_, reply| {
                responder.reply(reply.map_err(|why| refusal(&why)).map(|reply| Map::from_iter([("asked".to_string(), json!(true)), ("left".to_string(), reply["left"].clone()), ("whenTurnEnds".to_string(), json!(true))])));
            });
        });
    }

    fn asked_back(self: &Rc<Self>, peer: &str, args: &Value, responder: Responder) {
        let me = self.machines();
        let Some(peer) = me.peers.iter().find(|p| p.key == peer).cloned() else { return responder.reply(Err(gone())) };
        let Some(repo) = string(args, "project").and_then(|project| self.clone_of(project)) else { return responder.reply(Err(KmuxError::new("no_clone", format!("{} has no clone of the project", me.me.name)))) };
        if let Some(on) = self.kept_planner(&repo).and_then(|k| string(&k["gone"], "to").map(String::from)) {
            return responder.reply(Err(KmuxError::new("gone", format!("the planner moved on from {} to {on}: ask for it there", me.me.name))));
        }
        match self.planner_pane(&repo) {
            Some(pane) => self.start_move(repo, pane, peer, responder),
            None => responder.reply(Err(KmuxError::new("no_planner", format!("no planner runs for the project on {}: open the project there once", me.me.name)))),
        }
    }

    fn planner_listed(&self, args: &Value) -> Result<Map, KmuxError> {
        let repo = self.planner_repo(args)?;
        let kept = self.kept_planner(&repo);
        let aside: Vec<Value> = asides(kept.as_ref()).iter().enumerate().map(|(n, a)| json!({ "n": n + 1, "agent": a["agent"], "at": a["at"], "day": day(a["at"].as_f64().unwrap_or(0.0)) })).collect();
        let gone = kept.as_ref().filter(|k| !k["gone"].is_null()).map(|k| json!({ "to": k["gone"]["to"], "at": k["gone"]["at"] }));
        let moving = self.move_of(&repo).map(|m| json!({ "with": self.machines().name_of(&m.peer), "out": m.role == OUT, "state": m.state }));
        Ok(Map::from_iter([("machine".to_string(), json!(self.machines().me.name)), ("project".to_string(), json!(addressing::name_of(&repo))), ("open".to_string(), json!(self.planner_pane(&repo).is_some() && gone.is_none())), ("agent".to_string(), kept.as_ref().map_or(Value::Null, |k| k["agent"].clone())), ("gone".to_string(), gone.unwrap_or(Value::Null)), ("moving".to_string(), moving.unwrap_or(Value::Null)), ("aside".to_string(), Value::Array(aside))]))
    }

    fn free_to_change(&self, repo: &str) -> Result<(), KmuxError> {
        if self.move_of(repo).is_some() {
            return Err(KmuxError::new("moving", "the planner is moving: wait until it's over"));
        }
        match self.planner_in_the_way(repo) {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }

    fn planner_resumed(self: &Rc<Self>, args: &Value) -> Result<Map, KmuxError> {
        let repo = self.planner_repo(args)?;
        self.free_to_change(&repo)?;
        let kept = self.kept_planner(&repo);
        let n = args["n"].as_u64().unwrap_or(0) as usize;
        let chosen = n.checked_sub(1).and_then(|i| asides(kept.as_ref()).get(i).cloned()).ok_or_else(|| KmuxError::new("not_found", format!("no conversation {n} is kept aside (see kanna planner list)")))?;
        let mut aside = set_aside(kept.as_ref());
        aside.retain(|a| a["session"] != chosen["session"]);
        self.planner_becomes(&repo, json!({ "agent": chosen["agent"], "session": chosen["session"], "started": num(now()), "pane": kept.as_ref().map_or(Value::Null, |k| k["pane"].clone()), "running": false, "chosen": true, "aside": aside }))?;
        Ok(Map::from_iter([("agent".to_string(), chosen["agent"].clone())]))
    }

    fn planner_anew(self: &Rc<Self>, args: &Value) -> Result<Map, KmuxError> {
        let repo = self.planner_repo(args)?;
        self.free_to_change(&repo)?;
        let kept = self.kept_planner(&repo).filter(|k| !k["gone"].is_null()).ok_or_else(|| KmuxError::new("here", "this project's planner didn't move away from this machine"))?;
        self.planner_becomes(&repo, json!({ "pane": kept["pane"], "running": false, "aside": asides(Some(&kept)) }))?;
        Ok(Map::new())
    }

    fn planner_becomes(self: &Rc<Self>, repo: &str, doc: Value) -> Result<(), KmuxError> {
        let running = self.kept_planner(repo).filter(|k| k["running"] == true).and_then(|k| string(&k, "agent").map(String::from)).zip(self.planner_pane(repo));
        let save = |this: &Tasks, repo: &str| this.db.put_planner(repo, &doc).map_err(|e| KmuxError::new("failed", format!("couldn't save the planner in {}: {e}", db::FILE)));
        if let Some((agent, pane)) = running {
            let (this, repo, doc) = (Rc::downgrade(self), repo.to_string(), doc.clone());
            self.end_planner(&pane, &agent, move |_| {
                let Some(this) = this.upgrade() else { return };
                if let Err(error) = this.db.put_planner(&repo, &doc) {
                    return log!("kanna-daemon: couldn't save the planner of {repo}: {error}");
                }
                this.open_planner(&repo);
            });
            return Ok(());
        }
        save(self, repo)?;
        self.open_planner(repo);
        Ok(())
    }

    fn planner_page(&self, args: &Value) -> Result<Map, KmuxError> {
        let repo = self.planner_repo(args)?;
        let name = addressing::name_of(&repo);
        let page = |state: &str, text: String| Ok(Map::from_iter([("state".to_string(), json!(state)), ("text".to_string(), json!(text))]));
        if let Some(moving) = self.move_of(&repo).filter(|m| !m.is(OUT, &[WAITING])) {
            let peer = self.machines().name_of(&moving.peer);
            let waited = self.planner_moving.asked.borrow().contains_key(&moving.id) && moving.state == GIVEN;
            return page("moving", match (moving.role.as_str(), waited) {
                (OUT, true) => format!("Waiting for {peer} to answer…"),
                (OUT, false) => format!("{name}'s planner is moving to {peer}…"),
                _ => format!("{name}'s planner is arriving from {peer}…"),
            });
        }
        let kept = self.kept_planner(&repo);
        let Some(to) = kept.as_ref().and_then(|k| string(&k["gone"], "to")) else { return page("here", String::new()) };
        let at = kept.as_ref().and_then(|k| k["gone"]["at"].as_f64()).unwrap_or(0.0);
        let mut out = page("gone", format!("{name}'s planner moved to {to} at {}.\nOpen {name} on {to} to carry on with it.", clock(at)))?;
        let aside: Vec<Value> = asides(kept.as_ref()).iter().map(|a| json!(format!("{} (kept aside {})", string(a, "agent").unwrap_or("a conversation"), day(a["at"].as_f64().unwrap_or(0.0))))).collect();
        out.insert("aside".into(), Value::Array(aside));
        Ok(out)
    }

    fn pass_messages_on(self: &Rc<Self>) {
        let waiting: Vec<Message> = self.waiting.borrow().iter().filter(|m| m.recipient == PLANNER).cloned().collect();
        let now = Instant::now();
        for message in waiting {
            if self.planner_moving.passing.borrow().contains(&message.repo) {
                continue;
            }
            let Some(key) = self.gone_to(&message.repo).filter(|key| !self.is_away(key, now)) else { continue };
            let Some(project) = identity(&message.repo) else { continue };
            self.planner_moving.passing.borrow_mut().insert(message.repo.clone());
            let me = self.machines().me.key;
            let args = json!({ "action": "planner-message", "project": project, "client": format!("passed-{}-{}", me, message.id), "from": message.sender, "text": message.text, "mode": opt(message.mode.as_deref()), "origin": opt(message.origin.as_deref()) });
            let peer = key.clone();
            self.ask_peer(&peer, args, move |this, reply| {
                this.planner_moving.passing.borrow_mut().remove(&message.repo);
                match reply {
                    Ok(_) => {
                        let remote = json!({ "machine": this.machines().name_of(&key), "to": PLANNER, "state": "passed-on" });
                        if let Err(error) = this.db.passed_on(message.id, &remote) {
                            return log!("kanna-daemon: couldn't save that a message was passed on: {error}");
                        }
                        this.waiting.borrow_mut().retain(|m| m.id != message.id);
                    }
                    Err(why) if unreachable(&why) => this.went_away(key),
                    Err(why) => {
                        log!("kanna-daemon: a message for the planner of {} wasn't taken on {}: {why}", message.repo, this.machines().name_of(&key));
                        this.went_away(key);
                    }
                }
            });
        }
    }

    fn take_passed_on(&self, args: &Value) -> Result<Map, KmuxError> {
        let (Some(project), Some(client), Some(from), Some(text)) = (string(args, "project"), string(args, "client").filter(|c| c.starts_with("passed-")), string(args, "from"), string(args, "text")) else { return Err(bad("a message passed on needs its project, ID, sender and text")) };
        if self.sent_already(client).is_some() {
            return Ok(Map::new());
        }
        let repo = self.clone_of(project).ok_or_else(|| KmuxError::new("no_clone", format!("{} has no clone of {project}", self.machines().me.name)))?;
        let mode = [messages::BYPASS, messages::PROMPTING].into_iter().find(|mode| string(args, "mode") == Some(*mode)).filter(|_| from != USER);
        let message = self.queue_from(PLANNER, &repo, from, text, mode, string(args, "origin"))?;
        self.db.set_message_client(message.id, client).map_err(|error| KmuxError::new("failed", format!("couldn't save the message in {}: {error}", db::FILE)))?;
        Ok(Map::new())
    }

    pub(super) fn planner_hears(&self, repo: &str, planners: &[String]) -> bool {
        self.planner_of(repo, planners).is_some() || self.gone_to(repo).is_some() || self.move_of(repo).is_some()
    }

    pub(super) fn news_from_here(&self, repo: &str, text: String) -> String {
        match self.gone_to(repo).is_some() || self.move_of(repo).is_some_and(|m| m.role == OUT) {
            true => format!("On {}: {text}", self.machines().me.name),
            false => text,
        }
    }

    pub(super) fn message_waits_here(&self, word: &str) -> bool {
        self.project_here(word).ok().flatten().is_some_and(|here| self.planner_away(&here.path).is_some())
    }

    fn schedules_moved(&self, repo: &str) {
        if let Some(changed) = self.on_schedules.borrow().as_ref() {
            changed(repo);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_arrival_message_says_what_stayed_and_only_what_stayed() {
        let doc = json!({ "from": "mbp", "folder": "/Users/a/notes", "running": ["npm run dev"], "changes": ["docs/notes.md"], "scratch": true });
        let text = arrival(&doc, "studio", "/Users/b/notes", "abc12345 here, the same as on mbp.");
        for part in ["on studio now, moved from mbp", "/Users/a/notes there is /Users/b/notes here", "abc12345", "`npm run dev`", "docs/notes.md", "scratch files", "mbp's tasks still run there"] {
            assert!(text.contains(part), "{part}: {text}");
        }
        let bare = arrival(&json!({ "from": "mbp", "folder": "/n", "running": [], "changes": [], "scratch": false }), "studio", "/n", "same.");
        assert!(!bare.contains("Paths") && !bare.contains("Left"), "{bare}");
    }

    #[test]
    fn schedules_keep_their_names_unless_taken_and_the_quiz_stays_single() {
        let schedule = |name: &str| json!({ "name": name, "rule": "daily 09:00", "prompt": "p", "next": 5.0, "doc": {} });
        let doc = json!({ "schedules": [schedule("evening"), schedule(crate::schedule::QUIZ), schedule("weekly"), { "name": "broken", "rule": "sometimes", "prompt": "p", "next": 1.0 }] });
        let names: Vec<_> = schedules_from(&doc, "/r", "my mbp", vec!["evening".into(), crate::schedule::QUIZ.into()]).into_iter().filter_map(|s| s.name).collect();
        assert_eq!(names, ["evening-my-mbp", "weekly"]);
        assert_eq!(schedules_from(&doc, "/r", "mbp", vec![]).len(), 3);
    }

    #[test]
    fn a_planner_is_set_aside_once_and_one_that_moved_away_isnt() {
        let kept = json!({ "agent": "claude", "session": "s1", "aside": [{ "agent": "claude", "session": "s1", "at": 1.0 }, { "agent": "codex", "session": "s0", "at": 0.5 }] });
        let sessions = |list: Vec<Value>| list.iter().map(|a| string(a, "session").unwrap().to_string()).collect::<Vec<_>>();
        assert_eq!(sessions(set_aside(Some(&kept))), ["s1", "s0"]);
        let gone = json!({ "agent": "claude", "session": "s1", "gone": { "to": "studio" }, "aside": [] });
        assert!(set_aside(Some(&gone)).is_empty() && set_aside(None).is_empty());
    }
}
