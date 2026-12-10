use super::{usage, Flow, Invocation};
use crate::args::Argv;
use crate::target::Session;
use kanna_client::{exit, fail, Failure};
use serde_json::{json, Value};
use std::io::{BufRead, Write};

pub const COMMAND: super::Command = super::Command {
    name: "cloud",
    group: "Information",
    summary: "Your Kanna Cloud account: join it by email, see it, or leave it from this Mac.",
    usage: "kanna cloud [status]\n       kanna cloud join EMAIL [--code CODE]\n       kanna cloud leave",
    options: &[("--code CODE", "join: the code that was emailed, instead of typing it when asked.")],
    notes: "join sends a code to EMAIL and asks for it; the account key this Mac makes is kept in its Keychain, and works only from this Mac's daemon. Another Mac joins the same account the same way. Then kanna task new … --cloud runs a task on a VM of Kanna Cloud's, which every Mac on the account can reach. leave takes this Mac off the account once none of its tasks is on the cloud. See docs/specs/cloud-service.md.",
    examples: &[
        ("kanna cloud join you@example.com", "Join Kanna Cloud: a code arrives by email, and you type it."),
        ("kanna cloud", "The account, its Macs and its Cloud tasks."),
        ("kanna cloud leave", "Take this Mac off the account."),
    ],
    parse,
    show,
    flow: Flow { offline: Some(offline), ..Flow::PLAIN },
};

fn offline(request: &Value, invocation: &Invocation) -> Option<Result<(), Failure>> {
    (request["action"] == "join").then(|| {
        let mut mux = Session::connect(invocation.target, invocation.env)?;
        mux.host = invocation.host.clone();
        join(request, &mut |cmd, args| mux.call(cmd, args), &mut || read_code(request["email"].as_str().unwrap_or_default()), invocation.json_output)
    })
}

fn parse(args: &mut Argv) -> Result<Value, Failure> {
    let code = args.option("--code")?;
    let request = match args.positional().as_deref() {
        None | Some("status") => json!({ "action": "status" }),
        Some("join") => json!({ "action": "join", "email": args.positional().ok_or_else(|| usage("cloud", "cloud join needs your EMAIL"))?, "code": code }),
        Some("leave") => json!({ "action": "leave" }),
        Some(other) => return Err(usage("cloud", &format!("unknown action \"{other}\" (status, join or leave)"))),
    };
    if code.is_some() && request["action"] != "join" {
        return Err(usage("cloud", "--code goes with join"));
    }
    Ok(request)
}

fn read_code(email: &str) -> Result<String, Failure> {
    print!("A code is on its way to {email}. Type it here: ");
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    std::io::stdin().lock().read_line(&mut line).map_err(|e| fail(exit::FAILED, format!("can't read the code: {e}")))?;
    Ok(line.trim().to_string())
}

pub fn join(request: &Value, call: &mut dyn FnMut(&str, Value) -> Result<Value, Failure>, code: &mut dyn FnMut() -> Result<String, Failure>, json_output: bool) -> Result<(), Failure> {
    let email = request["email"].as_str().unwrap_or_default();
    call("cloud", json!({ "action": "join", "email": email }))?;
    let code = match request["code"].as_str() {
        Some(given) => given.to_string(),
        None => code()?,
    };
    if code.is_empty() {
        return Err(fail(exit::FAILED, "no code: nothing was joined"));
    }
    let reply = call("cloud", json!({ "action": "confirm", "email": email, "code": code }))?;
    match json_output {
        true => println!("{reply}"),
        false => println!("{}", show(&json!({ "action": "confirm" }), &reply)),
    }
    Ok(())
}

pub fn show(request: &Value, reply: &Value) -> String {
    match request["action"].as_str() {
        Some("confirm") => format!("joined Kanna Cloud as {}: kanna task new … --cloud runs a task there", reply["email"].as_str().unwrap_or("?")),
        Some("leave") => "this Mac has left Kanna Cloud".to_string(),
        _ if reply["joined"] != true => "not on Kanna Cloud: kanna cloud join EMAIL".to_string(),
        _ => {
            let mut out = vec![format!("{} on Kanna Cloud", reply["email"].as_str().unwrap_or("?"))];
            if let Some(why) = reply["unreachable"].as_str() {
                out.push(format!("the service can't be reached: {why}"));
                return out.join("\n");
            }
            let devices = reply["devices"].as_array().cloned().unwrap_or_default();
            out.push(format!("{} Mac{}:", devices.len(), if devices.len() == 1 { "" } else { "s" }));
            for device in &devices {
                let key = device["key"].as_str().unwrap_or("?");
                let short: String = key.chars().take(10).collect();
                out.push(format!("  {short}{}", if device["me"] == true { "  (this one)" } else { "" }));
            }
            let tasks: Vec<String> = reply["tasks"].as_array().into_iter().flatten().chain(reply["starting"].as_array().into_iter().flatten()).filter_map(Value::as_str).map(String::from).collect();
            out.push(match tasks.is_empty() {
                true => "no tasks on the cloud".to_string(),
                false => format!("on the cloud: {}", tasks.join(", ")),
            });
            out.join("\n")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(words: &[&str]) -> Result<Value, Failure> {
        let mut argv = Argv::new(words.iter().map(|w| w.to_string()).collect());
        parse(&mut argv)
    }

    #[test]
    fn join_takes_an_email_and_maybe_the_code() {
        assert_eq!(parsed(&[]).ok().unwrap()["action"], "status");
        let join = parsed(&["join", "a@b.co", "--code", "123456"]).ok().unwrap();
        assert_eq!((join["email"].as_str(), join["code"].as_str()), (Some("a@b.co"), Some("123456")));
        assert!(parsed(&["join"]).is_err());
        assert!(parsed(&["leave", "--code", "1"]).is_err());
        assert!(parsed(&["pay"]).is_err());
    }

    #[test]
    fn joining_asks_for_a_code_then_confirms_it() {
        let mut calls = vec![];
        let request = json!({ "action": "join", "email": "a@b.co", "code": null });
        join(&request, &mut |cmd, args| {
            calls.push((cmd.to_string(), args.clone()));
            Ok(json!({ "email": "a@b.co", "account": "acct-1" }))
        }, &mut || Ok("654321".into()), true).ok().unwrap();
        assert_eq!(calls[0].1, json!({ "action": "join", "email": "a@b.co" }));
        assert_eq!(calls[1].1, json!({ "action": "confirm", "email": "a@b.co", "code": "654321" }));
    }

    #[test]
    fn the_account_shows_its_macs_and_tasks() {
        let reply = json!({ "joined": true, "email": "a@b.co", "devices": [{ "key": "aaaaaaaaaaaaaa", "me": true }, { "key": "bbbbbbbbbbbbbb" }], "tasks": ["task-0000beef"], "starting": [] });
        let shown = show(&json!({ "action": "status" }), &reply);
        assert!(shown.contains("a@b.co on Kanna Cloud") && shown.contains("aaaaaaaaaa  (this one)") && shown.contains("on the cloud: task-0000beef"), "{shown}");
        assert_eq!(show(&json!({ "action": "status" }), &json!({ "joined": false })), "not on Kanna Cloud: kanna cloud join EMAIL");
    }
}
