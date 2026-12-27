use crate::db::Db;
use crate::stats::{day_name, local_day};
use kanna_net::{Bytes, Traffic};
use serde_json::{json, Map, Value};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

pub const KEPT_DAYS: i64 = 35;

pub const SHOWN_DAYS: i64 = 30;

pub type Key = (i64, String, String);

#[derive(Default)]
pub struct Ledger {
    days: RefCell<BTreeMap<Key, Bytes>>,
    unsaved: RefCell<BTreeSet<Key>>,
}

fn sum<'a>(rows: impl Iterator<Item = &'a Bytes>) -> Bytes {
    rows.fold(Bytes::default(), |mut total, bytes| {
        total += *bytes;
        total
    })
}

fn shown(bytes: Bytes) -> Map<String, Value> {
    Map::from_iter([("relayed".to_string(), json!(bytes.relayed)), ("direct".to_string(), json!(bytes.direct))])
}

impl Ledger {
    pub fn load(db: &Db, now: f64) -> Ledger {
        let rows = db.traffic(local_day(now) - KEPT_DAYS + 1).unwrap_or_else(|error| {
            log!("kanna-daemon: can't read the traffic in kanna.db: {error}");
            vec![]
        });
        Ledger { days: RefCell::new(rows.into_iter().collect()), unsaved: RefCell::default() }
    }

    pub fn add(&self, traffic: Traffic, now: f64) {
        let day = local_day(now);
        for ((peer, kind), bytes) in traffic {
            let key = (day, peer, kind);
            *self.days.borrow_mut().entry(key.clone()).or_default() += bytes;
            self.unsaved.borrow_mut().insert(key);
        }
    }

    pub fn save(&self, db: &Db, now: f64) {
        let first = local_day(now) - KEPT_DAYS + 1;
        self.days.borrow_mut().retain(|(day, _, _), _| *day >= first);
        let rows: Vec<(Key, Bytes)> = {
            let days = self.days.borrow();
            self.unsaved.borrow().iter().filter_map(|key| days.get(key).map(|bytes| (key.clone(), *bytes))).collect()
        };
        if rows.is_empty() {
            return;
        }
        match db.put_traffic(&rows, first) {
            Ok(()) => self.unsaved.borrow_mut().clear(),
            Err(error) => log!("kanna-daemon: can't save the traffic in kanna.db: {error}"),
        }
    }

    pub fn of(&self, peer: &str, now: f64) -> Value {
        let first = local_day(now) - SHOWN_DAYS + 1;
        let days = self.days.borrow();
        let mine: Vec<(&Key, &Bytes)> = days.iter().filter(|((day, key, _), _)| *day >= first && key == peer).collect();
        let kinds: BTreeSet<&String> = mine.iter().map(|((_, _, kind), _)| kind).collect();
        let by_kind = |rows: &[(&Key, &Bytes)]| -> Map<String, Value> {
            kinds.iter().map(|kind| (kind.to_string(), sum(rows.iter().filter(|((_, _, k), _)| k == *kind).map(|(_, b)| *b)))).filter(|(_, b)| *b != Bytes::default()).map(|(kind, b)| (kind, Value::Object(shown(b)))).collect()
        };
        let dates: BTreeSet<i64> = mine.iter().map(|((day, _, _), _)| *day).collect();
        let by_day: Vec<Value> = dates
            .into_iter()
            .map(|date| {
                let rows: Vec<(&Key, &Bytes)> = mine.iter().filter(|((day, _, _), _)| *day == date).copied().collect();
                let mut out = shown(sum(rows.iter().map(|(_, b)| *b)));
                out.insert("day".into(), json!(day_name(date)));
                out.insert("kinds".into(), Value::Object(by_kind(&rows)));
                Value::Object(out)
            })
            .collect();
        let mut out = shown(sum(mine.iter().map(|(_, b)| *b)));
        out.insert("days".into(), json!(SHOWN_DAYS));
        out.insert("kinds".into(), Value::Object(by_kind(&mine)));
        out.insert("by_day".into(), json!(by_day));
        Value::Object(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: f64 = 86400.0;

    fn moved(kind: &str, relayed: u64, direct: u64) -> Traffic {
        Traffic::from([(("k1".to_string(), kind.to_string()), Bytes { relayed, direct })])
    }

    #[test]
    fn a_peers_bytes_add_up_by_day_and_kind_and_outlive_a_restart() {
        let dir = std::env::temp_dir().join(format!("kanna-traffic-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db = Db::open(&dir).unwrap();
        let now = 1_798_000_000.0;
        let ledger = Ledger::load(&db, now);
        ledger.add(moved("app", 100, 5), now - DAY);
        ledger.add(moved("app", 20, 0), now);
        ledger.add(moved("sync", 0, 7), now);
        ledger.save(&db, now);
        ledger.add(moved("app", 1, 0), now);
        ledger.save(&db, now);
        let again = Ledger::load(&db, now);
        let told = again.of("k1", now);
        assert_eq!((told["relayed"].clone(), told["direct"].clone(), told["days"].clone()), (json!(121), json!(12), json!(30)));
        assert_eq!(told["kinds"], json!({ "app": { "relayed": 121, "direct": 5 }, "sync": { "relayed": 0, "direct": 7 } }));
        assert_eq!(told["by_day"].as_array().unwrap().len(), 2);
        assert_eq!(told["by_day"][1]["kinds"]["app"]["relayed"], 21);
        assert_eq!(again.of("k2", now)["relayed"], 0);
        let later = now + 40.0 * DAY;
        assert_eq!(again.of("k1", later)["relayed"], 0);
        again.add(moved("app", 9, 0), later);
        again.save(&db, later);
        assert_eq!(db.traffic(0).unwrap().len(), 1, "days past the {KEPT_DAYS} kept are deleted");
    }
}
