use super::{caller, repo_here, usage, Command, Flow};
use crate::args::Argv;
use kanna_client::Failure;
use serde_json::{json, Value};

pub const COMMAND: Command = Command {
    name: "planner",
    group: "Information",
    summary: "Move a project's planning agent to another of your machines as the same conversation, or switch between its conversations.",
    usage: "kanna planner move MACHINE\n       kanna planner move --back [--repo DIR]\n       kanna planner list [--repo DIR]\n       kanna planner resume N [--repo DIR]",
    options: &[
        ("--back", "move: bring the planner that left this machine back to it, once its turn there is over."),
        ("--repo DIR", "The project. Default: the one you're in."),
    ],
    notes: "move is for the planner itself, from its own terminal: it answers at once, and the planner moves when its turn ends, so end the turn. The other machine needs the same Kanna, and claude or codex as the planner runs; the project needn't be checked out or open there. The conversation, main's commits, waiting messages and the planner's schedules go with it; background commands, scratch files and uncommitted changes stay, and the reply lists them. If anything fails, the planner carries on here and is told why. A planner already there is kept aside: list shows them, and resume N makes one the planner again.",
    examples: &[
        ("kanna planner move studio", "From the planner: carry on this conversation on studio."),
        ("kanna planner move --back", "On the machine it left: bring it back."),
        ("kanna planner list", "Where this project's planner is, and the conversations kept aside here."),
        ("kanna planner resume 1", "Make the first of them this machine's planner again."),
    ],
    parse,
    show,
    flow: Flow::PLAIN,
};

fn parse(args: &mut Argv) -> Result<Value, Failure> {
    let back = args.flag("--back");
    let repo = args.option("--repo")?;
    let action = args.positional().ok_or_else(|| usage("planner", "say what: move, list or resume"))?;
    let mut out = json!({ "action": action });
    if let Some(repo) = repo.map(|r| super::absolute(&r)).or_else(|| repo_here().ok()) {
        out["repo"] = json!(repo);
    }
    if back && action != "move" {
        return Err(usage("planner", "--back is for planner move"));
    }
    match action.as_str() {
        "move" if back => out["back"] = json!(true),
        "move" => {
            out["to"] = json!(args.positional().ok_or_else(|| usage("planner", "move needs a MACHINE (see `kanna machine`): kanna planner move MACHINE"))?);
            if let Some(pane) = caller() {
                out["pane"] = json!(pane);
            }
        }
        "list" => {}
        "resume" => {
            let n = args.positional().and_then(|n| n.parse::<u64>().ok()).filter(|n| *n > 0);
            out["n"] = json!(n.ok_or_else(|| usage("planner", "resume needs the conversation's number (see `kanna planner list`)"))?);
        }
        other => return Err(usage("planner", &format!("unknown action \"{other}\": move, list or resume"))),
    }
    Ok(out)
}

fn listed(value: &Value) -> Vec<&str> {
    value.as_array().into_iter().flatten().filter_map(Value::as_str).collect()
}

fn stays(left: &Value) -> Vec<String> {
    let mut lines = vec![];
    let running = listed(&left["running"]);
    if !running.is_empty() {
        lines.push(format!("  running, and stops: {}", running.join(", ")));
    }
    let changes = listed(&left["changes"]);
    if !changes.is_empty() {
        lines.push(format!("  uncommitted: {}", changes.join(", ")));
    }
    if left["scratch"] == true {
        lines.push("  your scratch files in .kanna/tmp".into());
    }
    if !lines.is_empty() {
        lines.insert(0, "Stays behind:".into());
    }
    lines
}

fn show(args: &Value, reply: &Value) -> String {
    match args["action"].as_str() {
        Some("move") => {
            let first = match reply["to"].as_str() {
                Some(to) => format!("Moving to {to} when this turn ends: say so, and end your turn."),
                None => "Asked: it comes back when its turn there is over.".to_string(),
            };
            let cloned = (reply["cloned"] == true).then(|| "The project isn't checked out there, so Kanna clones it, with main only.".to_string());
            std::iter::once(first).chain(cloned).chain(stays(&reply["left"])).collect::<Vec<_>>().join("\n")
        }
        Some("resume") => format!("{} carries on with that conversation", reply["agent"].as_str().unwrap_or("the planner")),
        _ => {
            let project = reply["project"].as_str().unwrap_or("this project");
            let here = reply["machine"].as_str().unwrap_or("this machine");
            let mut lines = vec![match (reply["moving"]["with"].as_str(), reply["gone"]["to"].as_str()) {
                (Some(peer), _) if reply["moving"]["out"] == true => format!("{project}'s planner is moving to {peer}"),
                (Some(peer), _) => format!("{project}'s planner is arriving from {peer}"),
                (_, Some(to)) => format!("{project}'s planner moved to {to}"),
                _ if reply["open"] == true => format!("{project}'s planner is open on {here}"),
                _ => format!("no planner is open for {project} on {here}"),
            }];
            let aside = reply["aside"].as_array().cloned().unwrap_or_default();
            if !aside.is_empty() {
                lines.push("Kept aside here (kanna planner resume N):".into());
                lines.extend(aside.iter().map(|a| format!("  {}  {}, {}", a["n"], a["agent"].as_str().unwrap_or("?"), a["day"].as_str().unwrap_or("?"))));
            }
            lines.join("\n")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_move_says_to_end_the_turn_and_what_stays_behind() {
        let reply = json!({ "to": "studio", "cloned": true, "left": { "running": ["npm run dev"], "changes": ["a.md"], "scratch": true } });
        let text = show(&json!({ "action": "move" }), &reply);
        for part in ["Moving to studio when this turn ends", "end your turn", "clones it", "npm run dev", "a.md", ".kanna/tmp"] {
            assert!(text.contains(part), "{part}: {text}");
        }
        let bare = show(&json!({ "action": "move" }), &json!({ "to": "studio", "left": { "running": [], "changes": [], "scratch": false } }));
        assert!(!bare.contains("behind") && !bare.contains("clones"), "{bare}");
    }
}
