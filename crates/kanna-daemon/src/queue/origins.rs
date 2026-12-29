use super::*;
use crate::agent_programs::Lookup;
use crate::origin::{self, Fetched, Owed, Pushed, Remote, Standing};
use crate::session::clone::{self, Caught};

const FRESH: Duration = Duration::from_secs(30);

const AWAY_FIRST: Duration = Duration::from_secs(30);

const AWAY_MOST: Duration = Duration::from_secs(300);

const FIRST_IN_LINE: f64 = -1.0e12;

pub enum Landing {
    Landed(String),
    Pushing,
    Wait(String),
    Refused(String),
    Moved,
}

#[derive(Clone, Default)]
struct State {
    busy: bool,
    fetched: Option<Instant>,
    pushed: Option<(String, Pushed)>,
    refused: Option<(String, String)>,
    away: Option<String>,
    wait: Option<Duration>,
    again: Option<Instant>,
    owed: Option<Owed>,
    needs: Option<String>,
    unjoined: Option<(String, String)>,
    told_local: Option<String>,
}

impl State {
    fn answered(&mut self) {
        (self.away, self.wait) = (None, None);
    }

    fn put_off(&mut self) {
        let wait = self.wait.map_or(AWAY_FIRST, |wait| (wait * 2).min(AWAY_MOST));
        self.wait = Some(wait);
        self.again = Some(Instant::now() + wait);
    }

    fn unheard(&self) -> Option<String> {
        self.away.clone().or_else(|| self.refused.as_ref().filter(|(tip, _)| tip.is_empty()).map(|(_, why)| why.clone()))
    }

    fn waits(&self) -> bool {
        self.again.is_some_and(|at| at > Instant::now())
    }
}

#[derive(Default)]
pub struct Origins {
    states: RefCell<BTreeMap<String, State>>,
    pub programs: RefCell<Option<Lookup>>,
    pub wake: RefCell<Option<Box<dyn Fn()>>>,
    answered: tokio::sync::Notify,
}

impl Origins {
    fn of(&self, repo: &str) -> State {
        self.states.borrow().get(repo).cloned().unwrap_or_default()
    }

    fn change<T>(&self, repo: &str, change: impl FnOnce(&mut State) -> T) -> T {
        change(self.states.borrow_mut().entry(repo.to_string()).or_default())
    }

    pub(super) fn remote(&self) -> Remote {
        self.programs.borrow().clone().map_or_else(Remote::default, Remote::new)
    }
}

struct Done {
    owed: Option<Owed>,
    caught: Option<(String, Caught)>,
}

fn settle_down(repo: &Path) -> Done {
    let owed = origin::survey(repo);
    let caught = origin::main_of(repo).filter(origin::Main::from_origin).map(|main| {
        let to = clone::Main { branch: main.branch, commit: main.head };
        (to.branch.clone(), clone::catch_up(repo, None, &to))
    });
    Done { owed, caught }
}

fn landings(n: usize) -> String {
    match n {
        1 => "1 landing isn't on origin yet".into(),
        n => format!("{n} landings aren't on origin yet"),
    }
}

impl Queue {
    pub(super) fn owing(db: &Db) -> Origins {
        let origins = Origins::default();
        let mut repos: Vec<String> = db.queued(false).unwrap_or_default().into_iter().map(|q| q.repo).filter(|repo| !repo.is_empty()).collect();
        repos.sort();
        repos.dedup();
        for repo in repos.into_iter().filter(|repo| origin::stand_in(Path::new(repo)).is_some()) {
            origins.change(&repo, |state| state.again = Some(Instant::now()));
        }
        origins
    }

    pub(super) fn later(&self, at: Instant) {
        self.retry.set(Some(self.retry.get().map_or(at, |was| was.min(at))));
    }

    pub(super) fn based(self: &Rc<Self>, repo: &str) -> bool {
        let state = self.origins.of(repo);
        if state.busy {
            return false;
        }
        let path = Path::new(repo);
        if !origin::has_origin(path) {
            return true;
        }
        let held = (state.away.is_some() || state.refused.is_some()) && origin::heard(path).is_none();
        if let Some(again) = state.again.filter(|_| held && state.waits()) {
            self.later(again);
            return false;
        }
        if held || state.fetched.is_none_or(|at| at.elapsed() > FRESH) {
            self.fetch(repo);
            return false;
        }
        true
    }

    pub(super) fn step_origins(self: &Rc<Self>) {
        let states: Vec<(String, State)> = self.origins.states.borrow().iter().map(|(repo, state)| (repo.clone(), state.clone())).collect();
        for (repo, state) in states {
            if state.busy {
                continue;
            }
            let Some(at) = state.again else { continue };
            if at > Instant::now() {
                self.later(at);
                continue;
            }
            self.origins.change(&repo, |state| state.again = None);
            if state.owed.is_none() && state.fetched.is_some() && !self.live.borrow().iter().any(|q| q.repo == repo) {
                self.origins.change(&repo, |state| (state.away, state.refused, state.needs, state.wait) = (None, None, None, None));
                continue;
            }
            match state.owed {
                Some(Owed { head, standing: Standing::Ahead, .. }) => self.push(&repo, &head),
                _ => self.fetch(&repo),
            }
        }
    }

    pub(crate) async fn hear(self: Rc<Self>, repo: String, landed: Option<String>) -> Result<(), String> {
        let path = PathBuf::from(&repo);
        let asking = path.clone();
        if crate::runtime::off_loop(move || origin::has_origin(&asking)).await != Some(true) {
            return Ok(());
        }
        let (mut since, mut asked) = (Instant::now(), false);
        loop {
            let answered = self.origins.answered.notified();
            if let Some(landed) = landed.clone() {
                let path = path.clone();
                if crate::runtime::off_loop(move || origin::heard(&path).is_some_and(|main| origin::contains(&path, &landed, &main.head))).await == Some(true) {
                    return Ok(());
                }
            }
            let state = self.origins.of(&repo);
            let unheard = state.unheard();
            let enough = match landed {
                None => state.fetched.is_some_and(|at| at.elapsed() <= FRESH),
                Some(_) => unheard.is_some() && state.fetched.is_some_and(|at| at >= since),
            };
            if enough || (asked && !state.busy) {
                return unheard.map_or(Ok(()), Err);
            }
            if !state.busy {
                (since, asked) = (Instant::now(), true);
                self.fetch(&repo);
            }
            answered.await;
        }
    }

    fn merges(&self, repo: &str) -> bool {
        self.live.borrow().iter().any(|q| q.repo == repo)
    }

    fn fetch(self: &Rc<Self>, repo: &str) {
        let (remote, path) = (self.origins.remote(), PathBuf::from(repo));
        self.ask(repo, "fetch", move || remote.fetch(&path), |this, repo, fetched| {
            this.origins.change(repo, |state| {
                state.fetched = Some(Instant::now());
                match &fetched {
                    Fetched::At(_) | Fetched::NoMain => {
                        state.answered();
                        if state.refused.as_ref().is_some_and(|(tip, _)| tip.is_empty()) {
                            state.refused = None;
                            state.needs = None;
                        }
                    }
                    Fetched::Away(why) => {
                        state.away = Some(why.clone());
                        state.put_off();
                    }
                    Fetched::Refused(why) => {
                        state.refused = Some((String::new(), why.clone()));
                        state.put_off();
                    }
                }
            });
            match fetched {
                Fetched::Away(why) => log!("kanna-daemon: {repo}'s origin is away: {why}"),
                Fetched::Refused(why) => {
                    log!("kanna-daemon: {repo}'s origin refuses a fetch: {why}");
                    if this.merges(repo) && origin::heard(Path::new(repo)).is_none() {
                        this.needs_you(repo, "Origin refuses the merge queue's fetch", &format!("The merge queue can't fetch origin's main, so it can't start: {why}"));
                    }
                }
                _ => {}
            }
        });
    }

    fn push(self: &Rc<Self>, repo: &str, tip: &str) {
        let Some(main) = origin::main_of(Path::new(repo)) else { return };
        let (remote, path, tip, branch) = (self.origins.remote(), PathBuf::from(repo), tip.to_string(), main.branch);
        let pushing = tip.clone();
        self.ask(repo, "push", move || remote.push(&path, &pushing, &branch), move |this, repo, pushed| {
            log!("kanna-daemon: {repo}'s push of {} to origin's main: {pushed:?}", short(&tip));
            this.origins.change(repo, |state| {
                match &pushed {
                    Pushed::Taken | Pushed::Moved => {
                        state.answered();
                        state.fetched = Some(Instant::now());
                        state.refused = None;
                    }
                    Pushed::Away(why) => {
                        state.away = Some(why.clone());
                        state.put_off();
                    }
                    Pushed::Refused(why) => {
                        state.answered();
                        state.refused = Some((tip.clone(), why.clone()));
                        state.again = Some(Instant::now() + AWAY_MOST);
                    }
                }
                state.pushed = Some((tip.clone(), pushed.clone()));
            });
            if let Pushed::Refused(why) = pushed {
                if origin::stand_in(Path::new(repo)).as_deref() == Some(tip.as_str()) {
                    this.needs_you(repo, "Origin refuses what the merge queue landed", &format!("Tasks landed while origin was away, and now it refuses them: {why}"));
                }
            }
        });
    }

    fn ask<T: Send + 'static>(self: &Rc<Self>, repo: &str, what: &'static str, work: impl FnOnce() -> T + Send + 'static, then: impl FnOnce(&Rc<Self>, &str, T) + 'static) {
        self.origins.change(repo, |state| state.busy = true);
        let (this, repo) = (Rc::downgrade(self), repo.to_string());
        crate::runtime::spawn("the merge queue's origin", async move {
            let path = PathBuf::from(&repo);
            let answer = crate::runtime::off_loop(move || (work(), settle_down(&path))).await;
            let Some(this) = this.upgrade() else { return };
            this.origins.change(&repo, |state| state.busy = false);
            match answer {
                Some((answer, done)) => {
                    then(&this, &repo, answer);
                    this.stands(&repo, done);
                }
                None => {
                    log!("kanna-daemon: the merge queue's {what} for {repo} was cut short");
                    this.origins.change(&repo, |state| state.put_off());
                }
            }
            this.origins.answered.notify_waiters();
            this.soon.set(true);
            if let Some(tasks) = this.tasks.upgrade() {
                tasks.queue_moved();
            }
            let wake = this.origins.wake.borrow();
            if let Some(wake) = wake.as_ref() {
                wake();
            }
        });
    }

    fn stands(self: &Rc<Self>, repo: &str, done: Done) {
        if let Some((branch, Caught::Left { at, why })) = &done.caught {
            if matches!(why.as_str(), "it's ahead" | "the two have diverged") && self.origins.of(repo).told_local.as_ref() != Some(at) {
                self.origins.change(repo, |state| state.told_local = Some(at.clone()));
                self.says(repo, &format!("The main checkout's {branch} has commits that origin's {branch} doesn't. The merge queue merges to origin's {branch}, so tasks don't get them: `git log origin/{branch}..{branch}` lists them. They get in as a task, or as a push."));
            }
        }
        if !matches!(&done.owed, Some(Owed { standing: Standing::Apart { conflicts, .. }, .. }) if conflicts.is_empty()) {
            self.unqueue_join(repo);
        }
        let owed = done.owed.filter(|owed| owed.standing != Standing::Settled);
        let was = self.origins.change(repo, |state| std::mem::replace(&mut state.owed, owed.clone()));
        let Some(owed) = owed else {
            if was.is_some() {
                log!("kanna-daemon: origin has everything {repo}'s merge queue landed");
                self.origins.change(repo, |state| (state.needs, state.unjoined) = (None, None));
            }
            return;
        };
        self.origins.change(repo, |state| {
            if state.again.is_none() {
                let push = owed.standing == Standing::Ahead && state.away.is_none() && state.refused.is_none();
                state.again = Some(Instant::now() + if push { Duration::ZERO } else { AWAY_MOST });
            }
        });
        match owed.standing {
            Standing::Ahead | Standing::Settled => {}
            Standing::Rewritten { theirs } => self.needs_you(
                repo,
                "Origin's main was rewritten",
                &format!("Origin's main was force-pushed to {} while {}. Pushing them would put back what was removed, so the merge queue keeps them in {} until you choose: push that to origin's main yourself, or drop them with `git update-ref -d {}`.", short(&theirs), landings(owed.landings.len()), origin::STAND_IN, origin::STAND_IN),
            ),
            Standing::Apart { conflicts, .. } if !conflicts.is_empty() => self.needs_you(
                repo,
                "Origin's main conflicts with what landed",
                &format!("Origin's main moved while it was away from the merge queue: {}, and the two conflict in {}. Merge `origin/main` into a branch made from {}, resolve them there, and merge that as a task.", landings(owed.landings.len()), conflicts.join(", "), origin::STAND_IN),
            ),
            Standing::Apart { theirs, .. } => self.join(repo, &owed.head, &theirs),
        }
    }

    fn join(self: &Rc<Self>, repo: &str, ours: &str, theirs: &str) {
        let here: Vec<QueueRow> = self.live.borrow().iter().filter(|q| q.repo == repo).cloned().collect();
        if let Some(mut row) = here.into_iter().find(|q| is_join(q)) {
            if row.state == "queued" && row.head != theirs {
                row.head = theirs.to_string();
                self.save(&row);
            }
            return;
        }
        if self.origins.of(repo).unjoined.as_ref().is_some_and(|(_, their)| their == theirs) {
            return;
        }
        let last = self.db.queued(false).unwrap_or_default().into_iter().filter(|q| q.repo == repo && q.state == "landed").max_by(|a, b| a.ended_at.unwrap_or(0.0).total_cmp(&b.ended_at.unwrap_or(0.0)));
        let branch = origin::heard(Path::new(repo)).map_or_else(|| "main".into(), |main| main.branch);
        let id = match self.db.new_queue_id() {
            Ok(id) => id,
            Err(error) => return log!("kanna-daemon: can't queue the merge of {repo}'s two mains: {error}"),
        };
        let doc = json!({ "message": format!("Merge origin's {branch}: it moved while origin was away from the merge queue"), "by": "queue", "branch": format!("origin/{branch}"), "name": format!("Origin's {branch}"), "attempt": 1, "settled": true, "join": true, "line": FIRST_IN_LINE });
        let row = QueueRow { id: id.clone(), repo: repo.to_string(), task: last.map(|q| q.task).unwrap_or_default(), head: theirs.to_string(), state: "queued".into(), queued_at: now(), ended_at: None, run: None, doc };
        if let Err(error) = self.db.put_queued(&row) {
            return log!("kanna-daemon: can't queue the merge of {repo}'s two mains: {error}");
        }
        log!("kanna-daemon: origin's {branch} at {} and {repo}'s landings at {} part, so {id} merges them", short(theirs), short(ours));
        self.live.borrow_mut().push(row);
        self.soon.set(true);
    }

    fn unqueue_join(&self, repo: &str) {
        let found = self.live.borrow().iter().find(|q| q.repo == repo && q.state == "queued" && is_join(q)).cloned();
        if let Some(mut row) = found {
            log!("kanna-daemon: {} has nothing to merge any more", row.id);
            row.state = "cancelled".into();
            row.ended_at = Some(now());
            self.save(&row);
        }
    }

    pub(super) fn origins_moved(&self) {
        let gone: Vec<String> = self.origins.states.borrow().iter().filter(|(repo, state)| state.owed.is_some() && !state.busy && origin::stand_in(Path::new(repo)).is_none()).map(|(repo, _)| repo.clone()).collect();
        for repo in gone {
            self.origins.change(&repo, |state| state.again = Some(Instant::now()));
            self.soon.set(true);
        }
    }

    pub(super) fn unjoined(&self, row: &QueueRow, why: &str, said: &str) {
        let owed = self.origins.of(&row.repo).owed.map(|owed| owed.head).unwrap_or_default();
        self.origins.change(&row.repo, |state| state.unjoined = Some((owed, row.head.clone())));
        self.needs_you(&row.repo, "Origin's main and what landed don't work together", &format!("Origin's main moved while it was away from the merge queue, and it doesn't pass together with what landed here: {why}. {said}"));
    }

    fn needs_you(&self, repo: &str, title: &str, why: &str) {
        if self.origins.change(repo, |state| state.needs.replace(why.to_string())).as_deref() == Some(why) {
            return;
        }
        log!("kanna-daemon: {repo}'s merge queue needs you: {why}");
        self.says(repo, why);
        if let Some(on_needs) = self.on_needs.borrow().as_ref() {
            on_needs(repo, title, why);
        }
    }

    pub(super) fn says(&self, repo: &str, text: &str) {
        if let Some(tasks) = self.tasks.upgrade() {
            tasks.queue_says(repo, WORKER, text);
        }
    }

    pub(super) fn land_on_main(self: &Rc<Self>, repo: &str, base: &str, tip: &str) -> Landing {
        let path = Path::new(repo);
        let Some(main) = origin::main_of(path) else { return Landing::Wait("the main checkout has no branch checked out".into()) };
        if !main.from_origin() {
            return land_here(path, &main, base, tip);
        }
        let state = self.origins.of(repo);
        if state.busy {
            return Landing::Pushing;
        }
        if origin::contains(path, tip, &main.head) {
            return Landing::Landed(main.head);
        }
        if !origin::contains(path, &main.head, tip) {
            return Landing::Moved;
        }
        let standing_in = main.refname == origin::STAND_IN;
        if standing_in && state.owed.is_none() {
            self.fetch(repo);
            return Landing::Pushing;
        }
        let theirs = origin::heard(path).map(|main| main.head).unwrap_or_default();
        let rewritten = matches!(state.owed.as_ref().map(|owed| &owed.standing), Some(Standing::Rewritten { .. }));
        if standing_in && (rewritten || !origin::contains(path, &theirs, tip)) {
            return self.stand_in(repo, tip);
        }
        let answer = self.origins.change(repo, |state| state.pushed.take()).filter(|(pushed, _)| pushed == tip).map(|(_, answer)| answer);
        match answer {
            Some(Pushed::Away(_)) => return self.stand_in(repo, tip),
            Some(Pushed::Moved) if standing_in => return self.stand_in(repo, tip),
            Some(Pushed::Moved) => return Landing::Moved,
            _ => {}
        }
        let waits = state.waits();
        match state.refused.filter(|(refused, _)| refused == tip) {
            Some((_, why)) if waits => {
                if let Some(again) = state.again {
                    self.later(again);
                }
                Landing::Refused(why)
            }
            _ => {
                self.push(repo, tip);
                Landing::Pushing
            }
        }
    }

    fn stand_in(self: &Rc<Self>, repo: &str, tip: &str) -> Landing {
        let path = Path::new(repo);
        if let Err(error) = origin::stand_in_at(path, tip) {
            return Landing::Wait(format!("the queue can't keep the landing while origin is away: {error}"));
        }
        let owed = origin::survey(path);
        log!("kanna-daemon: {repo} lands {} without origin: {}", short(tip), landings(owed.as_ref().map_or(0, |owed| owed.landings.len())));
        let (following, main) = (path.to_path_buf(), origin::main_of(path));
        self.origins.change(repo, |state| {
            state.owed = owed;
            if state.again.is_none() {
                state.again = Some(Instant::now());
            }
        });
        if let Some(main) = main {
            crate::runtime::spawn("the checkout after a landing", async move {
                let to = clone::Main { branch: main.branch, commit: main.head };
                crate::runtime::off_loop(move || clone::catch_up(&following, None, &to)).await;
            });
        }
        Landing::Landed(tip.to_string())
    }

    pub(super) fn try_again(&self, args: &Value) -> Result<Map, KmuxError> {
        let repo = string(args, "repo").map(same_folder).ok_or_else(|| bad("which repo?"))?;
        let found: Vec<String> = self.origins.states.borrow().keys().filter(|key| same_folder(key) == repo).cloned().collect();
        for repo in &found {
            self.origins.change(repo, |state| {
                (state.refused, state.wait, state.unjoined, state.fetched) = (None, None, None, None);
                state.again = state.owed.is_some().then(Instant::now);
            });
        }
        self.soon.set(true);
        Ok(Map::from_iter([("trying".to_string(), json!(!found.is_empty()))]))
    }

    pub(super) fn off_origin(&self, row: &QueueRow) -> bool {
        let landed = string(&row.doc, "landed").filter(|_| row.state == "landed");
        landed.is_some_and(|landed| self.origins.states.borrow().get(&row.repo).and_then(|state| state.owed.as_ref()).is_some_and(|owed| owed.landings.iter().any(|commit| commit == landed)))
    }

    pub(super) fn origins_value(&self, repo: Option<&Path>) -> Vec<Value> {
        let states = self.origins.states.borrow();
        states
            .iter()
            .filter(|(key, _)| repo.is_none_or(|repo| same_folder(key) == *repo))
            .filter(|(key, state)| state.owed.is_some() || state.needs.is_some() || (self.merges(key) && (state.away.is_some() || state.refused.is_some())))
            .map(|(key, state)| {
                let owed = state.owed.as_ref().map_or(0, |owed| owed.landings.len());
                let told = told(state, origin::heard(Path::new(key)).is_some());
                json!({ "repo": key, "owed": owed, "away": opt(state.away.as_deref()), "refused": opt(state.refused.as_ref().map(|(_, why)| why.as_str())), "needs": opt(state.needs.as_deref()), "says": if owed > 0 { json!(landings(owed)) } else { Value::Null }, "told": told.map_or(Value::Null, |told| json!({ "title": told.title, "detail": told.detail, "needs": told.needs, "retry": told.retry })) })
            })
            .collect()
    }
}

struct Told {
    title: String,
    detail: String,
    needs: bool,
    retry: bool,
}

fn told(state: &State, heard: bool) -> Option<Told> {
    let you = |title: String, detail: String| Some(Told { title: format!("Needs you: {title}."), detail, needs: true, retry: true });
    let refused = state.refused.as_ref().map(|(_, why)| why.trim_end_matches('.'));
    let Some(owed) = &state.owed else {
        if state.away.is_some() {
            let detail = if heard { "Merging goes on, and what lands is pushed when it's back." } else { "The queue has never had its main, so nothing merges until it's back." };
            return Some(Told { title: "Origin is away.".into(), detail: detail.into(), needs: false, retry: true });
        }
        let why = state.refused.as_ref().filter(|(tip, _)| tip.is_empty()).and(refused)?;
        if !heard {
            return you(format!("origin refuses the queue's fetch: {why}"), "Nothing merges until it's allowed.".into());
        }
        return Some(Told { title: format!("Origin refuses the queue's fetch: {why}."), detail: "Merging goes on from origin's main as last heard.".into(), needs: false, retry: true });
    };
    let count = owed.landings.len();
    let lacks = landings(count);
    match &owed.standing {
        Standing::Settled => None,
        Standing::Rewritten { theirs } => {
            let (them, wait) = if count == 1 { ("the landing", "it waits for you to push or drop it") } else { ("the landings", "they wait for you to push or drop them") };
            you(format!("origin's main was force-pushed to {}", short(theirs)), format!("{lacks}. Pushing {them} would put back what was removed, so {wait}. The planner has how."))
        }
        Standing::Apart { conflicts, .. } if !conflicts.is_empty() => you(format!("origin's main conflicts with what landed, in {}", conflicts.join(", ")), format!("{lacks}. The planner has what to merge; merging goes on here meanwhile.")),
        Standing::Apart { theirs, .. } if state.unjoined.as_ref().is_some_and(|(_, tried)| tried == theirs) => you("origin's main and what landed don't work together".into(), format!("{lacks}. The planner has why; merging goes on here meanwhile.")),
        Standing::Apart { .. } => Some(Told { title: "Origin's main moved while it was away.".into(), detail: format!("{lacks}. The queue merges the two first, then pushes."), needs: false, retry: false }),
        Standing::Ahead => match (refused, &state.away) {
            (Some(why), _) => you(format!("origin refuses what landed: {why}"), format!("{lacks}. The push is tried again every 5 minutes; merging goes on here meanwhile.")),
            (None, Some(_)) => Some(Told { title: "Origin is away.".into(), detail: format!("{lacks}. Merging goes on, and {} pushed when it's back.", if count == 1 { "it's" } else { "they're" }), needs: false, retry: true }),
            (None, None) => Some(Told { title: format!("{lacks}."), detail: "The queue is pushing.".into(), needs: false, retry: false }),
        },
    }
}

pub fn is_join(row: &QueueRow) -> bool {
    row.doc.get("join") == Some(&Value::Bool(true))
}

fn land_here(repo: &Path, main: &origin::Main, base: &str, tip: &str) -> Landing {
    if origin::contains(repo, tip, &main.head) {
        return Landing::Landed(main.head.clone());
    }
    if main.head != base {
        return Landing::Moved;
    }
    match git(repo, &["merge", "--ff-only", tip]) {
        Ok(_) => Landing::Landed(git(repo, &["rev-parse", "--verify", "HEAD"]).unwrap_or_else(|_| tip.to_string())),
        Err(error) => {
            let files: Vec<&str> = error.lines().filter(|l| l.starts_with('\t')).map(str::trim).collect();
            Landing::Wait(match files.is_empty() {
                true => format!("the main checkout can't fast-forward: {}", error.lines().next().unwrap_or("")),
                false => format!("the main checkout has local changes to {}", files.join(", ")),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::origin::tests::{lab, sh, Lab};

    struct Rig {
        lab: Lab,
        queue: Rc<Queue>,
        told: Rc<RefCell<Vec<String>>>,
        repo: String,
    }

    fn rig(name: &str) -> Rig {
        let lab = lab(&format!("queue-{name}"));
        fs::create_dir_all(lab.dir.join("state")).unwrap();
        let db = Rc::new(Db::open(&lab.dir.join("state")).unwrap());
        rig_on(lab, db)
    }

    fn rig_on(lab: Lab, db: Rc<Db>) -> Rig {
        let queue = Rc::new(Queue::open(db, Weak::new(), Weak::new()));
        let told = Rc::new(RefCell::new(vec![]));
        let telling = told.clone();
        *queue.on_needs.borrow_mut() = Some(Box::new(move |_, _, why| telling.borrow_mut().push(why.to_string())));
        let repo = lab.repo.to_string_lossy().into_owned();
        Rig { lab, queue, told, repo }
    }

    impl Rig {
        fn git(&self, script: &str) -> String {
            sh(&self.lab.repo, script)
        }

        fn main(&self) -> String {
            origin::main_of(&self.lab.repo).unwrap().head
        }

        fn origin(&self) -> String {
            self.git("git -C ../origin.git rev-parse main")
        }

        fn merge(&self, base: &str, name: &str) -> String {
            self.git(&format!("git worktree add -q --detach ../w {base} && cd ../w && echo {name} >{name} && git add {name} && git commit -q -m {name} && git rev-parse HEAD && cd ../repo && git worktree remove ../w"))
        }

        fn theirs(&self, script: &str) -> String {
            self.git(&format!("rm -rf ../other && git clone -q ../origin.git ../other && cd ../other && {script} >/dev/null && git push -q -f origin main && git rev-parse HEAD"))
        }

        fn away(&self) {
            self.git("git config url.http://127.0.0.1:1/.insteadOf \"$(git config remote.origin.url)\"");
        }

        fn back(&self) {
            self.git("git config --unset url.http://127.0.0.1:1/.insteadOf");
        }

        fn land(&self, base: &str, tip: &str) -> Landing {
            for _ in 0..4 {
                match self.queue.land_on_main(&self.repo, base, tip) {
                    Landing::Pushing => {}
                    landing => return landing,
                }
            }
            panic!("still pushing");
        }

        fn again(&self) {
            self.queue.origins.change(&self.repo, |state| state.again = Some(Instant::now()));
            self.queue.step_origins();
        }

        fn joins(&self) -> Vec<QueueRow> {
            self.queue.live.borrow().iter().filter(|q| is_join(q)).cloned().collect()
        }
    }

    fn landed(landing: Landing) -> bool {
        matches!(landing, Landing::Landed(_))
    }

    #[test]
    fn a_batch_starts_from_origin_s_main_as_just_fetched_and_a_landing_is_on_origin() {
        let rig = rig("lands");
        let theirs = rig.theirs("git commit -q --allow-empty -m theirs");
        rig.git("echo mine >mine && git add mine && git commit -q -m local");
        assert!(!rig.queue.based(&rig.repo), "it fetches first");
        assert!(rig.queue.based(&rig.repo));
        assert_eq!(rig.main(), theirs, "a commit only on the local main isn't in it");
        rig.git("git reset -q --hard HEAD~1 && echo dirty >a && git add a");
        let tip = rig.merge(&theirs, "a");
        assert!(landed(rig.land(&theirs, &tip)), "changes in the checkout don't hold a landing up");
        assert_eq!((rig.origin(), rig.main()), (tip.clone(), tip.clone()));
        rig.git("git reset -q --hard");
        let next = rig.merge(&tip, "b");
        assert!(landed(rig.land(&tip, &next)));
        assert_eq!(rig.git("git rev-parse main"), next, "a clean checkout follows");
        assert!(rig.told.borrow().is_empty());
    }

    #[test]
    fn a_landing_that_lost_the_race_is_built_again_on_the_new_main() {
        let rig = rig("race");
        let base = rig.main();
        let tip = rig.merge(&base, "a");
        let theirs = rig.theirs("git commit -q --allow-empty -m theirs");
        assert!(matches!(rig.land(&base, &tip), Landing::Moved));
        assert_eq!((rig.main(), rig.origin()), (theirs.clone(), theirs));
    }

    #[test]
    fn while_origin_is_away_landings_stand_in_for_it_and_reach_it_when_it_s_back() {
        let rig = rig("away");
        let base = rig.main();
        rig.away();
        assert!(!rig.queue.based(&rig.repo));
        assert!(rig.queue.based(&rig.repo), "the queue goes on from what it last fetched");
        let a = rig.merge(&base, "a");
        assert!(landed(rig.land(&base, &a)));
        let b = rig.merge(&a, "b");
        assert!(landed(rig.land(&a, &b)));
        assert_eq!((rig.main(), rig.origin()), (b.clone(), base.clone()));
        let value = &rig.queue.origins_value(None)[0];
        assert_eq!(value["says"], "2 landings aren't on origin yet");
        assert_eq!(value["told"], json!({ "title": "Origin is away.", "detail": "2 landings aren't on origin yet. Merging goes on, and they're pushed when it's back.", "needs": false, "retry": true }));
        let row = |landed: &str| QueueRow { id: "queue-1".into(), repo: rig.repo.clone(), task: "task-1".into(), head: a.clone(), state: "landed".into(), queued_at: 0.0, ended_at: None, run: None, doc: json!({ "landed": landed }) };
        assert_eq!([&base, &a, &b].map(|landed| rig.queue.off_origin(&row(landed))), [false, true, true]);
        let again = rig.queue.origins.of(&rig.repo).again.unwrap();
        assert!(again > Instant::now() && again <= Instant::now() + AWAY_MOST);
        rig.back();
        let reopened = Rc::new(Queue::open(rig.queue.db.clone(), Weak::new(), Weak::new()));
        assert_eq!(reopened.origins.states.borrow().len(), 0, "no task was queued here, so nothing is known to be owed");
        rig.again();
        assert_eq!((rig.origin(), rig.main(), origin::stand_in(&rig.lab.repo)), (b.clone(), b, None));
        assert!(rig.queue.origins_value(None).is_empty() && rig.told.borrow().is_empty());
    }

    #[test]
    fn a_main_that_moved_while_landings_were_owed_is_merged_as_the_queue_s_first_entry() {
        let rig = rig("apart");
        let base = rig.main();
        rig.away();
        let a = rig.merge(&base, "a");
        assert!(landed(rig.land(&base, &a)));
        rig.back();
        let theirs = rig.theirs("echo t >t && git add t && git commit -q -m theirs");
        rig.again();
        rig.again();
        let joins = rig.joins();
        assert_eq!((joins.len(), joins[0].head.as_str(), joins[0].state.as_str()), (1, theirs.as_str(), "queued"));
        assert!(batch::line(&joins[0]) < now() - 2.0e9);
        assert_eq!(rig.main(), a, "what landed is main until the two are merged and tested");
        let b = rig.merge(&a, "b");
        assert!(landed(rig.land(&a, &b)), "a candidate without the join lands here meanwhile");
        assert_eq!(rig.origin(), theirs);
        let both = rig.git(&format!("git worktree add -q --detach ../w {b} && cd ../w && git merge -q -m both {theirs} && git rev-parse HEAD && cd ../repo && git worktree remove ../w"));
        assert!(landed(rig.land(&b, &both)));
        assert_eq!((rig.origin(), rig.main(), origin::stand_in(&rig.lab.repo)), (both.clone(), both, None));
        assert!(rig.joins().is_empty() && rig.told.borrow().is_empty());
    }

    #[test]
    fn two_mains_that_conflict_or_a_rewritten_one_need_you_once() {
        let rig = rig("conflict");
        let base = rig.main();
        rig.away();
        let a = rig.merge(&base, "a");
        assert!(landed(rig.land(&base, &a)));
        rig.back();
        rig.theirs("echo theirs >a && git add a && git commit -q -m theirs");
        rig.again();
        rig.again();
        assert_eq!(rig.told.borrow().len(), 1);
        assert!(rig.told.borrow()[0].contains("conflict in a"), "{:?}", rig.told.borrow());
        assert!(rig.joins().is_empty());
        let removed = rig.theirs("git reset -q --hard HEAD~1");
        rig.again();
        assert!(rig.told.borrow().last().unwrap().contains("force-pushed"));
        let b = rig.merge(&a, "b");
        assert!(landed(rig.land(&a, &b)));
        assert_eq!(rig.origin(), removed, "nothing puts back what was removed");
        rig.git("git update-ref -d refs/kanna/stand-in");
        rig.queue.origins_moved();
        rig.queue.step_origins();
        assert_eq!((rig.main(), rig.queue.origins_value(None).len()), (removed, 0));
    }

    #[test]
    fn a_refused_landing_waits_with_origin_s_words_until_it_s_tried_again() {
        let rig = rig("refused");
        let base = rig.main();
        let tip = rig.merge(&base, "a");
        rig.git("printf '#!/bin/sh\necho main is protected >&2; exit 1\n' >../origin.git/hooks/pre-receive && chmod +x ../origin.git/hooks/pre-receive");
        assert!(matches!(rig.land(&base, &tip), Landing::Refused(why) if why == "main is protected"));
        assert_eq!((rig.main(), origin::stand_in(&rig.lab.repo)), (base.clone(), None), "nothing lands");
        rig.git("rm ../origin.git/hooks/pre-receive");
        assert!(matches!(rig.queue.land_on_main(&rig.repo, &base, &tip), Landing::Refused(_)), "it doesn't push on every step");
        rig.queue.try_again(&json!({ "repo": rig.repo })).unwrap();
        assert!(landed(rig.land(&base, &tip)));
        assert_eq!(rig.origin(), tip);
    }

    #[test]
    fn a_repo_with_no_origin_or_no_main_there_lands_in_its_checkout() {
        let rig = rig("local");
        rig.git("git remote remove origin");
        let base = rig.main();
        assert!(rig.queue.based(&rig.repo), "nothing to fetch");
        let a = rig.merge(&base, "a");
        assert!(landed(rig.land(&base, &a)));
        assert_eq!(rig.git("git rev-parse main"), a);
        rig.git("git init -q --bare ../empty.git && git remote add origin \"$PWD/../empty.git\"");
        rig.queue.origins.change(&rig.repo, |state| state.fetched = None);
        assert!(!rig.queue.based(&rig.repo) && rig.queue.based(&rig.repo));
        let b = rig.merge(&a, "b");
        assert!(landed(rig.land(&a, &b)));
        assert_eq!(rig.git("git rev-parse main"), b);
    }

    #[test]
    fn a_queue_that_never_heard_from_its_origin_waits_for_it() {
        let rig = rig("never");
        rig.git("git update-ref -d refs/remotes/origin/main");
        rig.away();
        assert!(!rig.queue.based(&rig.repo));
        assert!(!rig.queue.based(&rig.repo), "it can't tell what main is");
        assert!(rig.queue.retry.get().is_some());
        rig.back();
        rig.queue.origins.change(&rig.repo, |state| state.again = None);
        assert!(!rig.queue.based(&rig.repo) && rig.queue.based(&rig.repo));
    }

    #[test]
    fn the_tab_is_told_what_stands_between_origin_and_what_landed() {
        let owed = |standing| State { owed: Some(Owed { head: "b".repeat(40), landings: vec!["a".repeat(40), "b".repeat(40)], standing }), ..State::default() };
        let theirs = "9ad4c770".repeat(5);
        let said = |state: &State, heard| told(state, heard).map(|told| (told.title, told.needs, told.retry));
        let line = |title: &str, needs, retry| Some((title.to_string(), needs, retry));
        let refused = |tip: &str| Some((tip.to_string(), "main is protected.".to_string()));
        assert_eq!(said(&State::default(), true), None);
        assert_eq!(said(&State { refused: refused("b"), ..State::default() }, true), None, "a push the batch waits on is said on its entries");
        assert_eq!(said(&State { away: Some("no route".into()), ..State::default() }, false), line("Origin is away.", false, true));
        assert_eq!(said(&State { refused: refused(""), ..State::default() }, false), line("Needs you: origin refuses the queue's fetch: main is protected.", true, true));
        assert_eq!(said(&State { refused: refused("b"), ..owed(Standing::Ahead) }, true), line("Needs you: origin refuses what landed: main is protected.", true, true));
        assert_eq!(said(&owed(Standing::Ahead), true), line("2 landings aren't on origin yet.", false, false));
        assert_eq!(said(&owed(Standing::Rewritten { theirs: theirs.clone() }), true), line("Needs you: origin's main was force-pushed to 9ad4c770.", true, true));
        assert_eq!(said(&owed(Standing::Apart { theirs: theirs.clone(), conflicts: vec!["TabBar.swift".into()] }), true), line("Needs you: origin's main conflicts with what landed, in TabBar.swift.", true, true));
        let apart = owed(Standing::Apart { theirs: theirs.clone(), conflicts: vec![] });
        assert_eq!(said(&apart, true), line("Origin's main moved while it was away.", false, false));
        assert_eq!(said(&State { unjoined: Some(("b".repeat(40), theirs)), ..apart }, true), line("Needs you: origin's main and what landed don't work together.", true, true));
    }

    fn heard<T>(work: impl std::future::Future<Output = T>) -> T {
        tokio::task::LocalSet::new().block_on(&crate::runtime::build(), work)
    }

    fn counted(rig: &Rig, first: &str) -> impl Fn() -> usize {
        let fetches = rig.lab.dir.join("fetches");
        rig.git(&format!("git config remote.origin.uploadpack \"echo one >>'{}'; {first} git-upload-pack\"", fetches.display()));
        move || fs::read_to_string(&fetches).map_or(0, |lines| lines.lines().count())
    }

    #[test]
    fn starts_at_once_share_one_fetch_and_a_fresh_one_is_enough() {
        let rig = rig("hear-shared");
        let fetches = counted(&rig, "sleep 0.3;");
        let theirs = rig.theirs("touch a && git add a && git commit -qm a");
        let hear = || rig.queue.clone().hear(rig.repo.clone(), None);
        assert_eq!(heard(async { tokio::join!(hear(), hear(), hear()) }), (Ok(()), Ok(()), Ok(())));
        assert_eq!(rig.git("git rev-parse origin/main"), theirs);
        assert_eq!(fetches(), 1, "three starts, one fetch");
        assert_eq!(heard(hear()), Ok(()));
        assert_eq!(fetches(), 1, "still fresh");
    }

    #[test]
    fn a_start_is_told_why_origin_wasn_t_heard_and_the_queue_s_tab_and_the_user_aren_t() {
        let rig = rig("hear-away");
        let hear = || heard(rig.queue.clone().hear(rig.repo.clone(), None));
        rig.away();
        assert!(hear().is_err());
        assert!(rig.queue.origins_value(None).is_empty(), "nothing is merging, so the tab has nothing to say");
        rig.back();
        rig.queue.origins.change(&rig.repo, |state| *state = State::default());
        rig.git("git update-ref -d refs/remotes/origin/main; git symbolic-ref -d refs/remotes/origin/HEAD || true; git config remote.origin.uploadpack 'echo denied >&2; false'");
        assert!(hear().is_err());
        assert!(rig.told.borrow().is_empty(), "no queue to need the user: {:?}", rig.told.borrow());
        rig.git("git config --unset remote.origin.uploadpack");
        rig.queue.origins.change(&rig.repo, |state| *state = State::default());
        assert_eq!(hear(), Ok(()));
        rig.git("git remote remove origin");
        rig.queue.origins.change(&rig.repo, |state| *state = State::default());
        assert_eq!(hear(), Ok(()), "a repo with no origin has nothing to fetch");
    }

    #[test]
    fn a_landing_elsewhere_is_fetched_unless_main_has_it_however_fresh_the_last_fetch_is() {
        let rig = rig("hear-landed");
        let fetches = counted(&rig, "");
        let hear = |landed: &str| heard(rig.queue.clone().hear(rig.repo.clone(), Some(landed.to_string())));
        assert_eq!(heard(rig.queue.clone().hear(rig.repo.clone(), None)), Ok(()));
        let landed = rig.theirs("touch b && git add b && git commit -qm b");
        assert_eq!((hear(&landed), fetches()), (Ok(()), 2));
        assert_eq!(rig.git("git rev-parse origin/main"), landed);
        assert_eq!((hear(&landed), fetches()), (Ok(()), 2), "main has it");
        let other = rig.theirs("touch c && git add c && git commit -qm c");
        rig.away();
        assert!(hear(&other).is_err());
    }
}
