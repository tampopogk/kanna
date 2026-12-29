use super::{caller, repo_here, usage, Call, Command, Flow};
use crate::args::Argv;
use crate::target::Session;
use kanna_client::Failure;
use serde_json::{json, Value};

pub const COMMAND: Command = Command {
    name: "queue",
    group: "Information",
    summary: "The repo's merge queue: its entries, its batch, and all the output of an entry's stages.",
    usage: "kanna queue list [--recent N]\n       kanna queue log [QUEUE|TASK] [--stage STAGE] [--sections]\n       kanna queue batch\n       kanna queue putback TASK WHY\n       kanna queue pick TASK...\n       kanna queue retry",
    options: &[
        ("--recent N", "list: also the last N entries that landed or failed. Default: 8."),
        ("--stage STAGE", "log: only that stage's output (its name, as test, or its label, as testing), every visit of it."),
        ("--sections", "log: the entry's sections, one a line (label, verdict, bytes), instead of their text."),
    ],
    notes: "batch prints the batch the queue is testing: its entries in order with their states, every candidate tested with its verdict, and for a candidate that failed its failure lines, those failing on main too and the new ones. putback and pick are for the batch's judge, an agent stage of the batch's run, before it reports fail: putback TASK WHY has the queue test the candidate again without that entry (WHY is what its task is told if it is handed back, which happens only when the rest pass without it), and pick TASK... has it test only those entries on main. TASK is an entry's task, its branch, or its place in the batch (3). docs/specs/merge-queue-batches.md. log prints an entry's output as the Merge queue tab shows it: the answers of its agent stages first, then each stage that ended, in the order it ran, under its label, whole: a run stage's log, and an agent stage's terminal as it showed it, its scrollback included. A running entry has the stages that ended so far; a paused one has its paused agent's output too. QUEUE is an entry's ID (queue-7f3a1c2e); TASK is any form kanna task list takes, for the task's latest entry; without either, the entry of the task your terminal is in. The output is kept in the repo's git folder (kanna/merge-queue/QUEUE.log) for the queue's last 30 entries. docs/specs/merge-queue-output.md. A landing is a push to origin's main. While origin is away the queue keeps landing and pushes when it is back, and list says how many landings origin doesn't have yet; when origin refuses a push, the entry waits and list says why. retry asks origin again now instead of at the queue's next try. docs/specs/merge-queue-origin.md.",
    examples: &[
        ("kanna queue list", "The entries in line and the last 8 that ended."),
        ("kanna queue log task-3f9a", "All the output of task-3f9a's latest entry, from its first line."),
        ("kanna queue log --stage judge", "What the judge of this task's entry did, its whole terminal."),
        ("kanna queue batch", "The batch under test: entries, candidates, and what fails where."),
        ("kanna queue putback 3 \"parse_old fails: the branch removed its fixture\"", "As the batch's judge: test the rest without the 3rd entry."),
        ("kanna queue retry", "Push again now, after fixing what origin refused."),
    ],
    parse,
    show,
    flow: Flow { after: Some(after), ..Flow::PLAIN },
};

fn parse(args: &mut Argv) -> Result<Value, Failure> {
    let stage = args.option("--stage")?;
    let recent = args.option("--recent")?;
    let sections = args.flag("--sections");
    let action = args.positional().ok_or_else(|| usage("queue", "say what: list, log, batch, putback, pick or retry"))?;
    let mut out = json!({ "action": action });
    match action.as_str() {
        "list" => {
            out["repo"] = json!(repo_here()?);
            out["recent"] = json!(recent.map_or(Ok(8), |r| r.parse::<u64>().map_err(|_| usage("queue", "--recent takes a number")))?);
        }
        "log" => {
            match args.positional() {
                Some(queue) => out["queue"] = json!(queue),
                None => {
                    if let Some(by) = caller() {
                        out["by"] = json!(by);
                    }
                    if let Ok(cwd) = std::env::current_dir() {
                        out["cwd"] = json!(cwd.to_string_lossy());
                    }
                }
            }
            if let Some(stage) = stage {
                out["stage"] = json!(stage);
            }
            if sections {
                out["sections"] = json!(true);
            }
        }
        "retry" => out["repo"] = json!(repo_here()?),
        "batch" | "putback" | "pick" => {
            out["repo"] = json!(repo_here()?);
            if let Some(by) = caller() {
                out["by"] = json!(by);
            }
            let mut named = vec![];
            while let Some(word) = args.positional() {
                named.push(word);
            }
            match action.as_str() {
                "putback" => {
                    let [task, why @ ..] = named.as_slice() else { return Err(usage("queue", "putback takes an entry and why: kanna queue putback TASK \"WHY\"")) };
                    if why.is_empty() {
                        return Err(usage("queue", "say why: kanna queue putback TASK \"WHY\""));
                    }
                    out["task"] = json!(task);
                    out["why"] = json!(why.join(" "));
                }
                "pick" => {
                    if named.is_empty() {
                        return Err(usage("queue", "pick takes the entries to test: kanna queue pick TASK..."));
                    }
                    out["tasks"] = json!(named);
                }
                _ => {}
            }
        }
        other => return Err(usage("queue", &format!("unknown action \"{other}\" (list, log, batch, putback, pick or retry)"))),
    }
    Ok(out)
}

fn after(request: &Value, reply: &mut Value, mux: &mut Session, _: &mut Call) -> Result<(), Failure> {
    if request["action"] != "log" || request["sections"] == true {
        return Ok(());
    }
    let ranges: Vec<(u64, u64)> = match request["stage"].as_str() {
        Some(stage) => reply["sections"].as_array().into_iter().flatten().filter(|s| s["stage"].as_str() == Some(stage) || s["label"].as_str() == Some(stage)).filter_map(|s| Some((s["from"].as_u64()?, s["to"].as_u64()?))).collect(),
        None => vec![(0, reply["size"].as_u64().unwrap_or(0))],
    };
    let mut text = String::new();
    for (from, to) in ranges {
        let mut at = from;
        while at < to {
            let page = mux.call("queue", json!({ "action": "log", "queue": reply["queue"], "from": at, "to": to }))?;
            text.push_str(page["text"].as_str().unwrap_or(""));
            let next = page["to"].as_u64().unwrap_or(to);
            if next <= at {
                break;
            }
            at = next;
        }
    }
    reply["text"] = json!(text);
    Ok(())
}

fn show(request: &Value, reply: &Value) -> String {
    match request["action"].as_str() {
        Some("list") => {
            let origins: Vec<String> = reply["origins"].as_array().into_iter().flatten().map(origin).collect();
            let batches: Vec<String> = reply["batches"].as_array().into_iter().flatten().filter(|b| b["state"] == "open").map(batch).collect();
            let rows: Vec<String> = match reply["view"]["groups"].as_array() {
                Some(groups) => groups.iter().flat_map(group).chain(reply["view"]["recent"].as_array().into_iter().flatten().map(line)).collect(),
                None => reply["queue"].as_array().into_iter().flatten().map(line).collect(),
            };
            if rows.is_empty() && origins.is_empty() {
                return "nothing is in the merge queue, and nothing ended lately".into();
            }
            origins.into_iter().chain(batches).chain(rows).collect::<Vec<_>>().join("\n")
        }
        Some("retry") if reply["trying"] == true => "asking origin again: kanna queue list says how it went".into(),
        Some("retry") => "the merge queue has nothing waiting on origin".into(),
        Some("batch" | "putback" | "pick") => reply["said"].as_str().unwrap_or("").trim_end().to_string(),
        Some("log") if request["sections"] == true => {
            let sections = reply["sections"].as_array().cloned().unwrap_or_default();
            if sections.is_empty() {
                return format!("{} kept no output yet", reply["queue"].as_str().unwrap_or("?"));
            }
            sections.iter().map(|s| format!("{:<20} {:<12} {} bytes", s["label"].as_str().or(s["stage"].as_str()).unwrap_or("?"), s["verdict"].as_str().unwrap_or("-"), s["to"].as_u64().unwrap_or(0) - s["from"].as_u64().unwrap_or(0))).collect::<Vec<_>>().join("\n")
        }
        Some("log") => match reply["text"].as_str().filter(|t| !t.is_empty()) {
            Some(text) => text.trim_end().to_string(),
            None => format!("{} kept no output yet", reply["queue"].as_str().unwrap_or("?")),
        },
        _ => String::new(),
    }
}

fn group(group: &Value) -> Vec<String> {
    let rows = group["rows"].as_array().cloned().unwrap_or_default();
    let mut lines = Vec::new();
    if group["here"] != true {
        let machine = group["machine"].as_str().unwrap_or("another machine");
        lines.push(match group["away"] == true {
            true => format!("lands on {machine} · {machine} is offline: the queue as it last said"),
            false => format!("lands on {machine}"),
        });
    }
    lines.extend(rows.iter().map(line));
    lines
}

fn line(row: &Value) -> String {
    let doc = &row["doc"];
    let state = row["state"].as_str().unwrap_or("?");
    let doing = match state {
        "testing" if doc["batch"].is_string() => {
            let place = doc["place"].as_u64().map(|n| ordinal(n as usize)).unwrap_or_default();
            let held = match doc["in"].as_str() {
                Some("putback") => " · put back by the judge",
                Some("aside") => " · set aside",
                _ => "",
            };
            let suspect = match (doc["suspect"].as_bool(), doc["suspects"].as_u64()) {
                (Some(true), Some(n)) if n > 1 => format!(" · one of {n} it could be"),
                _ => String::new(),
            };
            let doing = doc["needs"].as_str().map(|n| format!(" · needs you · {n}")).or_else(|| doc["label"].as_str().or(doc["stage"].as_str()).map(|s| format!(" · {s}"))).unwrap_or_default();
            format!("in the batch · {place} of {}{held}{suspect}{doing}", doc["of"].as_u64().unwrap_or(0))
        }
        "testing" => doc["needs"].as_str().map(|n| format!("needs you · {n}")).or_else(|| doc["label"].as_str().or(doc["stage"].as_str()).map(String::from)).unwrap_or_default(),
        "queued" => doc["waits"].as_str().unwrap_or("").to_string(),
        "failed" => doc["why"].as_str().unwrap_or("").to_string(),
        _ => String::new(),
    };
    let doing = match (row["from"].as_str(), row["lands"].as_str()) {
        (Some(from), Some(lands)) if from != lands => format!("from {from} · {doing}"),
        _ => doing,
    };
    format!("{}  {}  {:<24} {:<8} {doing}", row["id"].as_str().unwrap_or("?"), row["task"].as_str().unwrap_or("?").chars().take(9).collect::<String>(), doc["name"].as_str().unwrap_or("?"), state).trim_end().to_string()
}

fn origin(origin: &Value) -> String {
    let said = [origin["says"].as_str().map(String::from), origin["away"].as_str().map(|why| format!("origin is away: {why}")), origin["needs"].as_str().map(|why| format!("needs you · {why}")), origin["refused"].as_str().filter(|_| origin["needs"].is_null()).map(|why| format!("origin refuses: {why}"))];
    format!("origin  {}", said.into_iter().flatten().collect::<Vec<_>>().join(" · "))
}

fn ordinal(n: usize) -> String {
    let suffix = match (n % 10, n % 100) {
        (_, 11..=13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    format!("{n}{suffix}")
}

fn batch(batch: &Value) -> String {
    let short = |commit: &Value| commit.as_str().unwrap_or("").chars().take(8).collect::<String>();
    let count = batch["entries"].as_array().map_or(0, Vec::len);
    let mut out = vec![format!("{}  {count} {} on {} {} · {} · {}", batch["id"].as_str().unwrap_or("?"), if count == 1 { "task" } else { "tasks" }, batch["main"].as_str().unwrap_or("main"), short(&batch["base"]), batch["run"].as_str().unwrap_or("no run"), batch["needs"].as_str().map_or_else(|| batch["doing"].as_str().unwrap_or("").to_string(), |n| format!("needs you · {n}")))];
    for candidate in batch["candidates"].as_array().into_iter().flatten() {
        let (mark, said) = match (candidate["verdict"].as_str(), candidate["landed"].as_bool()) {
            (Some("pass"), Some(true)) => ("\u{2713}", "passed and landed".to_string()),
            (Some("pass"), _) => ("\u{2713}", "passed".to_string()),
            (Some(_), _) => ("\u{2717}", "failed".to_string()),
            (None, _) => ("\u{25cf}", match candidate["tip"].is_string() {
                true => "under test".to_string(),
                false => "being built".to_string(),
            }),
        };
        let lines = candidate["tests"].as_array().into_iter().flatten().rev().find(|t| t["verdict"] == "fail").and_then(|t| t["lines"].as_array().map(Vec::len)).filter(|n| *n > 0).map_or(String::new(), |n| format!(" · {n} failure lines"));
        out.push(format!("  {mark} {:<24} {:<8}  {said}{lines}", candidate["shown"].as_str().unwrap_or("?"), short(&candidate["tip"])));
    }
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(line: &str) -> Value {
        let words: Vec<String> = line.split_whitespace().skip(2).map(String::from).collect();
        parse(&mut Argv::new(words)).unwrap()
    }

    #[test]
    fn list_names_where_the_queue_lands_and_each_entry_s_machine() {
        let reply = json!({ "queue": [], "view": { "live": 1, "groups": [{ "machine": "studio", "here": false, "away": true, "rows": [{ "id": "queue-1", "task": "task-94d9aaaa", "state": "testing", "lands": "studio", "from": "mbp", "doc": { "name": "Sender mode", "label": "testing" } }] }], "recent": [] } });
        assert_eq!(show(&json!({ "action": "list" }), &reply), "lands on studio · studio is offline: the queue as it last said\nqueue-1  task-94d9  Sender mode              testing  from mbp · testing");
        let empty = json!({ "queue": [], "view": { "live": 0, "groups": [], "recent": [] } });
        assert_eq!(show(&json!({ "action": "list" }), &empty), "nothing is in the merge queue, and nothing ended lately");
    }

    #[test]
    fn list_says_what_origin_doesn_t_have_yet() {
        assert_eq!(parsed("kanna queue retry")["action"], "retry");
        let reply = json!({ "queue": [], "origins": [{ "says": "2 landings aren't on origin yet", "away": "no route to host", "needs": null, "refused": null }] });
        assert_eq!(show(&json!({ "action": "list" }), &reply), "origin  2 landings aren't on origin yet · origin is away: no route to host");
    }

    #[test]
    fn log_takes_an_entry_or_a_task_and_a_stage() {
        assert_eq!(parsed("kanna queue log queue-1 --stage judge"), json!({ "action": "log", "queue": "queue-1", "stage": "judge" }));
        assert_eq!(parsed("kanna queue log task-3f9a --sections"), json!({ "action": "log", "queue": "task-3f9a", "sections": true }));
    }

    #[test]
    fn the_judge_s_commands_take_entries_and_a_reason() {
        let putback = parsed("kanna queue putback 3 parse_old fails: the branch removed its fixture");
        assert_eq!((putback["action"].as_str(), putback["task"].as_str(), putback["why"].as_str()), (Some("putback"), Some("3"), Some("parse_old fails: the branch removed its fixture")));
        assert_eq!(parsed("kanna queue pick 5 task-2d6e")["tasks"], json!(["5", "task-2d6e"]));
        let words = |line: &str| line.split_whitespace().skip(2).map(String::from).collect::<Vec<_>>();
        assert!(parse(&mut Argv::new(words("kanna queue putback 3"))).is_err());
        assert!(parse(&mut Argv::new(words("kanna queue pick"))).is_err());
    }

    #[test]
    fn a_batch_lists_with_its_candidates_and_its_entries_say_their_place() {
        let reply = json!({ "batches": [{ "id": "batch-5d21", "state": "open", "main": "main", "base": "a3f2c1d9aa", "run": "run-62d6", "doing": "testing 2: the 5th to the 6th", "entries": [{}, {}, {}, {}, {}, {}, {}, {}], "candidates": [
            { "shown": "all 8", "tip": "e58c3b44ff", "verdict": "fail", "tests": [{ "verdict": "fail", "lines": ["a", "b"] }] },
            { "shown": "4: the 1st to the 4th", "tip": "4e11b08c00", "verdict": "pass", "landed": true, "tests": [] },
            { "shown": "2: the 5th to the 6th", "tip": "3be1f07a11", "tests": [] }] }],
            "queue": [{ "id": "queue-1", "task": "task-94d9aaaa", "state": "testing", "doc": { "name": "Sender mode", "batch": "batch-5d21", "place": 5, "of": 8, "in": "candidate", "suspect": true, "suspects": 4, "label": "testing" } },
                      { "id": "queue-2", "task": "task-0a61aaaa", "state": "testing", "doc": { "name": "Phone merging", "batch": "batch-5d21", "place": 8, "of": 8, "in": "aside", "suspect": true, "suspects": 4 } }] });
        let shown = show(&json!({ "action": "list" }), &reply);
        let lines: Vec<&str> = shown.lines().collect();
        assert_eq!(lines[0], "batch-5d21  8 tasks on main a3f2c1d9 · run-62d6 · testing 2: the 5th to the 6th");
        assert_eq!(lines[1], "  \u{2717} all 8                    e58c3b44  failed · 2 failure lines");
        assert_eq!(lines[2], "  \u{2713} 4: the 1st to the 4th    4e11b08c  passed and landed");
        assert_eq!(lines[3], "  \u{25cf} 2: the 5th to the 6th    3be1f07a  under test");
        assert_eq!(lines[4], "queue-1  task-94d9  Sender mode              testing  in the batch · 5th of 8 · one of 4 it could be · testing");
        assert_eq!(lines[5], "queue-2  task-0a61  Phone merging            testing  in the batch · 8th of 8 · set aside · one of 4 it could be");
    }

    #[test]
    fn sections_read_one_a_line() {
        let reply = json!({ "queue": "queue-1", "sections": [{ "label": "answers", "from": 0, "to": 10 }, { "stage": "test", "label": "testing", "verdict": "fail", "from": 10, "to": 110 }] });
        assert_eq!(show(&json!({ "action": "log", "sections": true }), &reply), "answers              -            10 bytes\ntesting              fail         100 bytes");
    }
}
