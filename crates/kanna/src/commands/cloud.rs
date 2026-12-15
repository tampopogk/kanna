use super::{usage, Flow, Invocation};
use crate::args::Argv;
use crate::target::Session;
use kanna_client::{exit, fail, Failure};
use serde_json::{json, Value};
use std::io::Write;
use std::time::Duration;

pub const COMMAND: super::Command = super::Command {
    name: "cloud",
    group: "Information",
    summary: "Your Kanna Cloud account: sign this machine in, see the account, remove a device or a passkey from it, or leave it.",
    usage: "kanna cloud [status]\n       kanna cloud join\n       kanna cloud remove NAME\n       kanna cloud leave\n       kanna cloud passkey remove NAME",
    options: &[],
    notes: "join shows a code and a web address: open it in any browser, your phone's say, type the code, sign in with Apple or a passkey and confirm that this is your machine. join waits until you have, for up to 10 minutes. Every machine signed in to the same account is on it, and they are each other's machines with no pairing: each one checks Apple's proof of the others' sign-ins itself. remove signs a removal of another device on the account: your machines drop it now, and its sign-in no longer counts (signing in again on it brings it back, and every device shows it joining). leave takes this machine off the account. kanna cloud lists the account's passkeys; passkey remove takes one off, signed by this machine, by its name or the start of its ID. Add a passkey from the phone or the Mac app. A dev build talks to the Worker that cloud.service in ~/.kanna-v4/config.json names (scripts/cloud/dev-worker.sh runs one). See docs/specs/cloud-service.md.",
    examples: &[
        ("kanna cloud join", "Sign this machine in to Kanna Cloud from a browser."),
        ("kanna cloud", "The account, how it signed in, and its devices."),
        ("kanna cloud remove air", "Take the device air off the account; your machines drop it now."),
        ("kanna cloud leave", "Take this machine off the account."),
        ("kanna cloud passkey remove \"iPhone, 13 Dec\"", "Take a passkey off the account."),
    ],
    parse,
    show,
    flow: Flow { offline: Some(offline), ..Flow::PLAIN },
};

const POLL_EVERY: Duration = Duration::from_secs(2);

fn offline(request: &Value, invocation: &Invocation) -> Option<Result<(), Failure>> {
    let action = request["action"].as_str()?;
    (action == "join" || action == "passkey_remove").then(|| {
        let mut mux = Session::connect(invocation.target, invocation.env)?;
        mux.host = invocation.host.clone();
        if action == "join" {
            return join(&mut |cmd, args| mux.call(cmd, args), &mut || std::thread::sleep(POLL_EVERY), invocation.json_output);
        }
        let removed = remove_passkey(&mut |cmd, args| mux.call(cmd, args), request["passkey"].as_str().unwrap_or_default())?;
        match invocation.json_output {
            true => println!("{removed}"),
            false => println!("the passkey is off the account"),
        }
        Ok(())
    })
}

pub fn remove_passkey(call: &mut dyn FnMut(&str, Value) -> Result<Value, Failure>, which: &str) -> Result<Value, Failure> {
    let account = call("cloud", json!({ "action": "status" }))?;
    if account["joined"] != true {
        return Err(fail(exit::FAILED, "this machine isn't on Kanna Cloud: kanna cloud join"));
    }
    let live: Vec<&Value> = account["passkeys"].as_array().into_iter().flatten().filter(|p| p["removed"].is_null()).collect();
    let named: Vec<&&Value> = live.iter().filter(|p| p["name"] == which || p["credential"].as_str().is_some_and(|c| !which.is_empty() && c.starts_with(which))).collect();
    let passkey = match named.as_slice() {
        [one] => one,
        [] => return Err(fail(exit::NOT_FOUND, format!("the account has no passkey \"{which}\": kanna cloud lists them"))),
        _ => return Err(fail(exit::USAGE, format!("more than one passkey is \"{which}\": give more of its ID"))),
    };
    call("cloud", json!({ "action": "passkey_remove", "account": account["account"], "credential": passkey["credential"] }))
}

fn parse(args: &mut Argv) -> Result<Value, Failure> {
    Ok(match args.positional().as_deref() {
        None | Some("status") => json!({ "action": "status" }),
        Some("join") => json!({ "action": "join" }),
        Some("leave") => json!({ "action": "leave" }),
        Some("remove") => match args.positional() {
            Some(host) => json!({ "action": "remove", "host": host }),
            None => return Err(usage("cloud", "remove needs the device's name")),
        },
        Some("passkey") => match (args.positional().as_deref(), args.positional()) {
            (Some("remove"), Some(which)) => json!({ "action": "passkey_remove", "passkey": which }),
            _ => return Err(usage("cloud", "kanna cloud passkey remove NAME")),
        },
        Some(other) => return Err(usage("cloud", &format!("unknown action \"{other}\" (status, join, remove, leave or passkey)"))),
    })
}

pub fn join(call: &mut dyn FnMut(&str, Value) -> Result<Value, Failure>, wait: &mut dyn FnMut(), json_output: bool) -> Result<(), Failure> {
    let link = call("cloud", json!({ "action": "join" }))?;
    let (code, url) = (link["code"].as_str().unwrap_or("?"), link["url"].as_str().unwrap_or("?"));
    match json_output {
        true => println!("{link}"),
        false => println!("Open {url} in a browser, type {code}, and sign in.\nWaiting for you to confirm this machine there…"),
    }
    let _ = std::io::stdout().flush();
    loop {
        wait();
        let polled = call("cloud", json!({ "action": "poll" }))?;
        if polled["status"] == "joined" {
            match json_output {
                true => println!("{polled}"),
                false => println!("{}", show(&json!({ "action": "joined" }), &polled)),
            }
            return Ok(());
        }
    }
}

fn short(key: &str) -> String {
    key.chars().take(10).collect()
}

pub fn show(request: &Value, reply: &Value) -> String {
    match request["action"].as_str() {
        Some("joined") => "this machine is on Kanna Cloud: kanna cloud shows the account".to_string(),
        Some("leave") => "this machine has left Kanna Cloud".to_string(),
        Some("remove") => format!("{} is off your Kanna Cloud account; your machines drop it now{}", reply["removed"].as_str().unwrap_or("?"), if reply["told"] == false { " (Kanna Cloud wasn't told yet: it will be when it can be reached)" } else { "" }),
        _ if reply["unreachable"].is_string() => format!("Kanna Cloud at {} can't be reached: {}", reply["service"].as_str().unwrap_or("?"), reply["unreachable"].as_str().unwrap_or_default()),
        _ if reply["joined"] != true => "not on Kanna Cloud: kanna cloud join".to_string(),
        _ => {
            let me = reply["me"].as_str().unwrap_or_default();
            let names: Vec<&str> = reply["identities"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            let mut out = vec![format!("on Kanna Cloud{}", if names.is_empty() { String::new() } else { format!(", signed in with {}", names.join(", ")) })];
            let devices = reply["devices"].as_array().cloned().unwrap_or_default();
            out.push(format!("{} device{}:", devices.len(), if devices.len() == 1 { "" } else { "s" }));
            for device in &devices {
                let key = device["key"].as_str().unwrap_or("?");
                let this = if key == me { "  (this one)" } else { "" };
                let called = device["machine"].as_str().filter(|m| Some(*m) != device["name"].as_str()).map(|m| format!("  as {m}")).unwrap_or_default();
                let unchecked = match (device["checked"].as_bool(), device["why"].as_str()) {
                    (Some(false), Some(why)) => format!("  can't be checked: {why}"),
                    _ => String::new(),
                };
                out.push(format!("  {:<20} {:<6} {}{this}{called}{unchecked}", device["name"].as_str().unwrap_or("?"), device["kind"].as_str().unwrap_or("?"), short(key)));
            }
            if let Some(trust) = reply["trust"].as_str() {
                out.push(format!("its devices can't be checked here: {trust}"));
            }
            for app in reply["apps_refused"].as_array().into_iter().flatten() {
                out.push(format!("Kanna's relay won't take this machine's app {}: {}", short(app["key"].as_str().unwrap_or("?")), app["message"].as_str().unwrap_or("refused")));
            }
            let passkeys: Vec<&Value> = reply["passkeys"].as_array().into_iter().flatten().filter(|p| p["removed"].is_null()).collect();
            if !passkeys.is_empty() {
                out.push(format!("{} passkey{}:", passkeys.len(), if passkeys.len() == 1 { "" } else { "s" }));
                for passkey in passkeys {
                    out.push(format!("  {:<27} {}", passkey["name"].as_str().unwrap_or("?"), short(passkey["credential"].as_str().unwrap_or("?"))));
                }
            }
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
    fn join_and_leave_take_nothing_more() {
        assert_eq!(parsed(&[]).ok().unwrap()["action"], "status");
        assert_eq!(parsed(&["join"]).ok().unwrap()["action"], "join");
        assert_eq!(parsed(&["leave"]).ok().unwrap()["action"], "leave");
        assert_eq!(parsed(&["remove", "air"]).ok().unwrap(), json!({ "action": "remove", "host": "air" }));
        assert!(parsed(&["remove"]).is_err());
        assert!(parsed(&["pay"]).is_err());
    }

    #[test]
    fn joining_shows_the_code_then_waits_for_the_browser() {
        let mut calls = vec![];
        let mut polls = 0;
        join(&mut |cmd, args| {
            calls.push((cmd.to_string(), args.clone()));
            Ok(match args["action"].as_str() {
                Some("join") => json!({ "code": "BCDF-GHJK", "url": "http://127.0.0.1:8790/link", "expires": 1 }),
                _ => {
                    polls += 1;
                    json!({ "status": if polls < 3 { "pending" } else { "joined" } })
                }
            })
        }, &mut || {}, true).ok().unwrap();
        assert_eq!(calls.len(), 4);
        assert_eq!(calls[0].1, json!({ "action": "join" }));
        assert!(calls[1..].iter().all(|(_, args)| *args == json!({ "action": "poll" })));
    }

    #[test]
    fn a_lapsed_code_ends_the_wait() {
        let failed = join(&mut |_, args| match args["action"].as_str() {
            Some("join") => Ok(json!({ "code": "BCDF-GHJK", "url": "u" })),
            _ => Err(kanna_client::fail(kanna_client::exit::FAILED, "the code has expired: kanna cloud join again")),
        }, &mut || {}, true);
        assert!(failed.is_err());
    }

    #[test]
    fn removes_a_passkey_by_name_with_the_account_it_is_on() {
        let account = json!({ "joined": true, "account": "acct-1", "passkeys": [
            { "credential": "AAAA1", "name": "iPhone, 13 Dec", "removed": null },
            { "credential": "BBBB2", "name": "Mac", "removed": null },
            { "credential": "CCCC3", "name": "iPhone, 13 Dec", "removed": 5 },
        ] });
        let mut asked = Vec::new();
        let mut call = |_cmd: &str, args: Value| -> Result<Value, Failure> {
            asked.push(args.clone());
            Ok(if args["action"] == "status" { account.clone() } else { json!({ "removed": args["credential"] }) })
        };
        assert_eq!(remove_passkey(&mut call, "iPhone, 13 Dec").unwrap()["removed"], "AAAA1");
        assert_eq!(remove_passkey(&mut call, "BB").unwrap()["removed"], "BBBB2");
        assert_eq!(remove_passkey(&mut call, "nope").unwrap_err().code, exit::NOT_FOUND);
        assert_eq!(asked[1], json!({ "action": "passkey_remove", "account": "acct-1", "credential": "AAAA1" }));
        assert_eq!(parsed(&["passkey", "remove", "Mac"]).ok().unwrap(), json!({ "action": "passkey_remove", "passkey": "Mac" }));
        assert!(parsed(&["passkey"]).is_err());
    }

    #[test]
    fn the_account_shows_its_devices() {
        let me = "a".repeat(64);
        let reply = json!({ "joined": true, "me": me, "identities": ["apple:001234.abcd"], "devices": [{ "key": me, "name": "studio", "kind": "mac", "checked": true }, { "key": "b".repeat(64), "name": "box", "kind": "linux", "checked": false, "why": "its sign-in was made for another device's key" }] });
        let shown = show(&json!({ "action": "status" }), &reply);
        assert!(shown.contains("signed in with apple:001234.abcd") && shown.contains("2 devices") && shown.contains("(this one)") && shown.contains("box"), "{shown}");
        assert!(shown.lines().any(|l| l.contains("box") && l.contains("can't be checked: its sign-in was made for another device's key")), "{shown}");
        assert_eq!(show(&json!({ "action": "remove" }), &json!({ "removed": "air", "told": true })), "air is off your Kanna Cloud account; your machines drop it now");
        assert_eq!(show(&json!({ "action": "status" }), &json!({ "joined": false })), "not on Kanna Cloud: kanna cloud join");
        assert!(show(&json!({ "action": "status" }), &json!({ "unreachable": "refused", "service": "http://127.0.0.1:1" })).contains("can't be reached"));
    }

    #[test]
    fn an_app_key_the_service_refused_is_shown() {
        let me = "a".repeat(64);
        let reply = json!({ "joined": true, "me": me, "identities": [], "devices": [{ "key": me, "name": "studio", "kind": "mac" }], "apps_refused": [{ "key": "c".repeat(64), "error": "app_elsewhere", "message": "the app's key is registered to a device on another Kanna Cloud account" }] });
        let shown = show(&json!({ "action": "status" }), &reply);
        assert!(shown.contains("Kanna's relay won't take this machine's app cccccccccc: the app's key is registered to a device on another Kanna Cloud account"), "{shown}");
    }
}
