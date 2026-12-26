use super::*;

pub const PLANNER_OF: &str = "planner:";

#[derive(Clone, Debug, PartialEq)]
pub struct Here {
    pub path: String,
    pub identity: Option<String>,
    pub name: String,
}

pub(super) struct Origin {
    pub identity: String,
    pub name: String,
}

impl Origin {
    pub fn of(repo: &str) -> Origin {
        Origin { identity: identity(repo).unwrap_or_else(|| repo.to_string()), name: name_of(repo) }
    }
}

pub(super) struct Sending {
    pub from: String,
    pub repo: Option<String>,
    pub mode: Option<String>,
    pub origin: Option<Origin>,
    pub client: Option<String>,
}

impl Sending {
    pub fn vouched(&self, to: &str, text: &str) -> Value {
        let origin = self.origin.as_ref();
        json!({ "action": "send", "to": to, "text": text, "from": self.from, "repo": opt(self.repo.as_deref()), "mode": opt(self.mode.as_deref()), "origin": opt(origin.map(|o| o.name.as_str())), "originIdentity": opt(origin.map(|o| o.identity.as_str())), "client": opt(self.client.as_deref()) })
    }
}

pub fn name_of(path: &str) -> String {
    Path::new(path).file_name().map_or_else(|| path.to_string(), |n| n.to_string_lossy().into_owned())
}

pub fn bare(identity: &str) -> &str {
    identity.strip_prefix("url:").unwrap_or(identity)
}

fn matches(word: &str, identity: Option<&str>, name: &str) -> bool {
    let word = word.trim_end_matches('/');
    name.eq_ignore_ascii_case(word) || identity.is_some_and(|id| id == word || bare(id).eq_ignore_ascii_case(bare(word)))
}

pub fn planner_address(to: &str) -> Option<&str> {
    to.strip_prefix(PLANNER_OF).map(str::trim).filter(|p| !p.is_empty())
}

impl Tasks {
    pub(crate) fn projects_here(&self) -> Vec<Here> {
        let mut paths: Vec<String> = self.db.projects().unwrap_or_default().into_iter().map(|(path, _)| path).collect();
        paths.extend(self.open_tasks().into_iter().map(|e| e.repo));
        if let Some(core) = self.core.upgrade() {
            paths.extend(self.planners().iter().filter_map(|pane| core.pane(pane)).filter_map(|p| project(p.cwd.as_deref())).map(|r| r.to_string_lossy().into_owned()));
        }
        let mut seen: Vec<Here> = vec![];
        for path in paths {
            if !Path::new(&path).is_dir() || seen.iter().any(|h| same_folder(Path::new(&h.path), Path::new(&path))) {
                continue;
            }
            seen.push(Here { identity: identity(&path), name: name_of(&path), path });
        }
        seen
    }

    pub(crate) fn project_here(&self, word: &str) -> Result<Option<Here>, KmuxError> {
        let found: Vec<Here> = self.projects_here().into_iter().filter(|h| matches(word, h.identity.as_deref(), &h.name)).collect();
        let open = |h: &Here| self.planner_of(&h.path, &self.planners()).is_some();
        let mut ids: Vec<String> = found.iter().map(|h| h.identity.clone().unwrap_or_else(|| h.path.clone())).collect();
        ids.sort();
        ids.dedup();
        if ids.len() > 1 {
            return Err(KmuxError::new("ambiguous", format!("more than one project is called {word}: say which by its identity ({}) [ambiguous]", ids.iter().map(|id| bare(id).to_string()).collect::<Vec<_>>().join(", "))));
        }
        Ok(found.iter().find(|h| open(h)).or(found.first()).cloned())
    }

    fn project_elsewhere(&self, word: &str) -> Result<Option<phone::ProjectRecord>, KmuxError> {
        let found: Vec<phone::ProjectRecord> = self.project_records().into_iter().filter(|r| matches(word, Some(&r.repo), &r.name)).collect();
        if found.len() > 1 {
            return Err(KmuxError::new("ambiguous", format!("more than one project is called {word}: say which by its identity ({}) [ambiguous]", found.iter().map(|r| bare(&r.repo).to_string()).collect::<Vec<_>>().join(", "))));
        }
        Ok(found.into_iter().next())
    }

    fn planner_found(&self, word: &str) -> Result<(Option<Here>, Option<phone::ProjectRecord>), KmuxError> {
        let here = self.project_here(word)?;
        let record = match &here {
            Some(h) => h.identity.as_deref().and_then(|id| self.project_record(id)),
            None => self.project_elsewhere(word)?,
        };
        Ok((here, record))
    }

    fn planner_key(&self, here: Option<&Here>, record: Option<&phone::ProjectRecord>) -> Option<String> {
        if here.is_some_and(|h| self.planner_of(&h.path, &self.planners()).is_some()) {
            return None;
        }
        let roster = self.machines();
        let live = |key: &str| key == roster.me.key || roster.peers.iter().any(|p| p.key == key);
        record.and_then(|r| r.planner_machine(&roster.me.key, &live)).filter(|key| *key != roster.me.key)
    }

    pub(super) fn planner_elsewhere(&self, word: &str) -> Option<String> {
        let (here, record) = self.planner_found(word).ok()?;
        self.planner_key(here.as_ref(), record.as_ref())
    }

    pub(crate) fn where_planner(&self, args: &Value) -> Result<Map, KmuxError> {
        let word = string(args, "project").ok_or_else(|| bad("say which project: planner:NAME"))?;
        let (here, record) = self.planner_found(word)?;
        let roster = self.machines();
        let mut out = Map::from_iter([("me".to_string(), json!(roster.me.name))]);
        let name = here.as_ref().map(|h| h.name.clone()).or_else(|| record.as_ref().map(|r| r.name.clone())).unwrap_or_else(|| word.to_string());
        let identity = here.as_ref().and_then(|h| h.identity.clone()).or_else(|| record.as_ref().map(|r| r.repo.clone()));
        out.insert("name".into(), json!(name));
        out.insert("identity".into(), opt(identity.as_deref()));
        if let Some(h) = here.as_ref().filter(|h| self.planner_of(&h.path, &self.planners()).is_some()) {
            out.insert("repo".into(), json!(h.path));
            out.insert("open".into(), json!(true));
            return Ok(out);
        }
        if let Some(key) = self.planner_key(here.as_ref(), record.as_ref()) {
            let peer = roster.peers.iter().find(|p| p.key == key);
            out.insert("machine".into(), json!(roster.name_of(&key)));
            out.insert("host".into(), opt(peer.map(|p| if p.name.is_empty() { p.key.as_str() } else { p.name.as_str() })));
            return Ok(out);
        }
        match here {
            Some(h) => {
                out.insert("repo".into(), json!(h.path));
                out.insert("open".into(), json!(false));
                Ok(out)
            }
            None => {
                let mut names: Vec<String> = self.projects_here().into_iter().map(|h| h.name).chain(self.project_records().into_iter().map(|r| r.name)).filter(|n| !n.is_empty()).collect();
                names.sort();
                names.dedup();
                Err(KmuxError::new("not_found", format!("no project called {word} on any of your machines (known: {})", names.join(", "))))
            }
        }
    }

    pub(super) fn origin_of(&self, sender: Option<Origin>, recipient_repo: &str) -> Option<String> {
        let Origin { identity: mine, name } = sender?;
        let theirs = identity(recipient_repo).unwrap_or_else(|| recipient_repo.to_string());
        (mine != theirs && !same_folder(Path::new(&mine), Path::new(&theirs))).then_some(name)
    }

    pub(crate) fn message_state(&self, args: &Value) -> Result<Map, KmuxError> {
        let id = args.get("message").and_then(Value::as_i64).ok_or_else(|| bad("say which message"))?;
        let message = self.db.message(id).map_err(|error| KmuxError::new("failed", format!("couldn't read the message: {error}")))?.ok_or_else(|| not_found(&id.to_string()))?;
        let to = self.addressed(&message);
        let mut out = Map::from_iter([("message".to_string(), json!(id)), ("to".to_string(), json!(to)), ("machine".to_string(), json!(self.machines().me.name)), ("read".to_string(), message.delivered.map_or(Value::Null, num))]);
        let mut say = |state: &str, why: Option<String>| {
            out.insert("state".into(), json!(state));
            out.insert("why".into(), opt(why.as_deref()));
        };
        if message.delivered.is_some() {
            say("read", None);
        } else if let Some(why) = message.held.clone() {
            say("held", Some(why));
        } else if self.unread.borrow().values().any(|(_, list)| list.iter().any(|m| m.id == id)) {
            say("next-step", None);
        } else if self.queued.borrow().values().any(|q| q.list.iter().any(|m| m.id == id)) {
            say("queued", None);
        } else {
            match self.recipient_pane(&message, &self.planners()) {
                None if message.recipient == PLANNER => say("no-planner", self.planner_away(&message.repo)),
                None if self.known(&message.recipient).is_some_and(|e| e.asked.is_some()) => say("stopped", Some("asking".into())),
                None => say("stopped", Some(if self.is_on_desk(&message.recipient) { "desk" } else { "shelf" }.into())),
                Some(pane) => match self.warned.borrow().get(&pane).cloned() {
                    Some(why) => say("held", Some(why)),
                    None => match self.core.upgrade().and_then(|core| core.pane(&pane)).and_then(|p| p.status).as_deref() {
                        Some("needs-you") => say("needs-you", None),
                        _ => say("handing", None),
                    },
                },
            }
        }
        Ok(out)
    }

    fn is_on_desk(&self, id: &str) -> bool {
        self.running.borrow().iter().any(|r| r.entry.id == id && r.place == Place::Desk)
    }

    pub(crate) fn addressed(&self, message: &Message) -> String {
        if let Some(to) = message.remote.as_ref().and_then(|r| r["to"].as_str()) {
            return to.to_string();
        }
        match message.recipient.as_str() {
            PLANNER => format!("{PLANNER_OF}{}", name_of(&message.repo)),
            id => self.label(id),
        }
    }

    pub(crate) fn sent_copy(&self, args: &Value) -> Result<Map, KmuxError> {
        let remote = args.get("remote").filter(|r| r.is_object()).cloned().ok_or_else(|| bad("say where the message went"))?;
        let delivered = remote.get("read").and_then(Value::as_f64);
        let held = remote["state"].as_str().filter(|s| *s == "held").and(remote["why"].as_str());
        if let Some(copy) = args.get("copy").and_then(Value::as_i64) {
            self.db.settle_copy(copy, &remote, delivered, held).map_err(|error| KmuxError::new("failed", format!("couldn't keep the message in {}: {error}", db::FILE)))?;
            return Ok(Map::from_iter([("copy".to_string(), json!(copy))]));
        }
        let text = string(args, "text").ok_or_else(|| bad("say what was sent"))?;
        let recipient = string(args, "recipient").ok_or_else(|| bad("say who it went to"))?;
        let (from, repo) = self.sender(args);
        let copy = self.db.put_sent_copy(recipient, repo.as_deref().unwrap_or(""), &from, text, &remote).map_err(|error| KmuxError::new("failed", format!("couldn't keep the message in {}: {error}", db::FILE)))?;
        self.db.settle_copy(copy.id, &remote, delivered, held).map_err(|error| KmuxError::new("failed", format!("couldn't keep the message in {}: {error}", db::FILE)))?;
        Ok(Map::from_iter([("copy".to_string(), json!(copy.id))]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_project_is_named_by_its_folder_or_its_identity_with_or_without_url() {
        let id = Some("url:github.com/tampopogk/tabo");
        for word in ["tabo", "TABO", "github.com/tampopogk/tabo", "url:github.com/tampopogk/tabo", "github.com/tampopogk/tabo/"] {
            assert!(matches(word, id, "tabo"), "{word}");
        }
        for word in ["tab", "tampopogk/tabo", "github.com/tampopogk"] {
            assert!(!matches(word, id, "tabo"), "{word}");
        }
        assert!(matches("commit:abc", Some("commit:abc"), "local"));
    }

    #[test]
    fn only_planner_colon_and_a_name_is_another_projects_planner() {
        assert_eq!(planner_address("planner:tabo"), Some("tabo"));
        assert_eq!(planner_address("planner:github.com/x/tabo"), Some("github.com/x/tabo"));
        assert_eq!(planner_address("planner:"), None);
        assert_eq!(planner_address("planner"), None);
        assert_eq!(planner_address("task-1dfb"), None);
    }
}
