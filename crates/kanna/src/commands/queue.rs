use super::{caller, repo_here, usage, Call, Command, Flow};
use crate::args::Argv;
use crate::target::Session;
use kanna_client::Failure;
use serde_json::{json, Value};

pub const COMMAND: Command = Command {
    name: "queue",
    group: "Information",
    summary: "The repo's merge queue: its entries, and all the output of an entry's stages.",
    usage: "kanna queue list [--recent N]\n       kanna queue log [QUEUE|TASK] [--stage STAGE] [--sections]",
    options: &[
        ("--recent N", "list: also the last N entries that landed or failed. Default: 8."),
        ("--stage STAGE", "log: only that stage's output (its name, as test, or its label, as testing), every visit of it."),
        ("--sections", "log: the entry's sections, one a line (label, verdict, bytes), instead of their text."),
    ],
    notes: "log prints an entry's output as the Merge queue tab shows it: the answers of its agent stages first, then each stage that ended, in the order it ran, under its label, whole: a run stage's log, and an agent stage's terminal as it showed it, its scrollback included. A running entry has the stages that ended so far; a paused one has its paused agent's output too. QUEUE is an entry's ID (queue-7f3a1c2e); TASK is any form kanna task list takes, for the task's latest entry; without either, the entry of the task your terminal is in. The output is kept in the repo's git folder (kanna/merge-queue/QUEUE.log) for the queue's last 30 entries. docs/specs/merge-queue-output.md.",
    examples: &[
        ("kanna queue list", "The entries in line and the last 8 that ended."),
        ("kanna queue log task-3f9a", "All the output of task-3f9a's latest entry, from its first line."),
        ("kanna queue log --stage judge", "What the judge of this task's entry did, its whole terminal."),
    ],
    parse,
    show,
    flow: Flow { after: Some(after), ..Flow::PLAIN },
};

fn parse(args: &mut Argv) -> Result<Value, Failure> {
    let stage = args.option("--stage")?;
    let recent = args.option("--recent")?;
    let sections = args.flag("--sections");
    let action = args.positional().ok_or_else(|| usage("queue", "say what: list or log"))?;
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
        other => return Err(usage("queue", &format!("unknown action \"{other}\" (list or log)"))),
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
            let rows = reply["queue"].as_array().cloned().unwrap_or_default();
            if rows.is_empty() {
                return "nothing is in the merge queue, and nothing ended lately".into();
            }
            rows.iter().map(line).collect::<Vec<_>>().join("\n")
        }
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

fn line(row: &Value) -> String {
    let doc = &row["doc"];
    let state = row["state"].as_str().unwrap_or("?");
    let doing = match state {
        "testing" => doc["needs"].as_str().map(|n| format!("needs you · {n}")).or_else(|| doc["label"].as_str().or(doc["stage"].as_str()).map(String::from)).unwrap_or_default(),
        "failed" => doc["why"].as_str().unwrap_or("").to_string(),
        _ => String::new(),
    };
    format!("{}  {}  {:<24} {:<8} {doing}", row["id"].as_str().unwrap_or("?"), row["task"].as_str().unwrap_or("?").chars().take(9).collect::<String>(), doc["name"].as_str().unwrap_or("?"), state).trim_end().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(line: &str) -> Value {
        let words: Vec<String> = line.split_whitespace().skip(2).map(String::from).collect();
        parse(&mut Argv::new(words)).unwrap()
    }

    #[test]
    fn log_takes_an_entry_or_a_task_and_a_stage() {
        assert_eq!(parsed("kanna queue log queue-1 --stage judge"), json!({ "action": "log", "queue": "queue-1", "stage": "judge" }));
        assert_eq!(parsed("kanna queue log task-3f9a --sections"), json!({ "action": "log", "queue": "task-3f9a", "sections": true }));
    }

    #[test]
    fn sections_read_one_a_line() {
        let reply = json!({ "queue": "queue-1", "sections": [{ "label": "answers", "from": 0, "to": 10 }, { "stage": "test", "label": "testing", "verdict": "fail", "from": 10, "to": 110 }] });
        assert_eq!(show(&json!({ "action": "log", "sections": true }), &reply), "answers              -            10 bytes\ntesting              fail         100 bytes");
    }
}
