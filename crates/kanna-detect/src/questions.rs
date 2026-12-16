use serde_json::{Value, json};

const CLAUDE_TOOL: &str = "AskUserQuestion";

const CODEX_TOOL: &str = "request_user_input";

const CODEX_NOTE: &str = "user_note: ";

const CODEX_OTHER: &str = "None of the above";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Agent {
    Claude,
    Codex,
}

impl Agent {
    pub fn of(program: &str) -> Option<Agent> {
        match program {
            "claude" => Some(Agent::Claude),
            "codex" => Some(Agent::Codex),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Agent::Claude => "claude",
            Agent::Codex => "codex",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub label: String,
    pub description: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub id: String,
    pub header: String,
    pub question: String,
    pub multi: bool,
    pub options: Vec<Choice>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dialog {
    pub agent: Agent,
    pub call: String,
    pub questions: Vec<Question>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Answered(Vec<Vec<String>>),
    Declined,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Answer {
    pub choices: Vec<String>,
    pub text: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    Key(String),
    Paste(String),
}

fn text(value: &Value, key: &str) -> String {
    value[key].as_str().unwrap_or_default().to_string()
}

fn questions(input: &Value) -> Vec<Question> {
    input["questions"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .filter_map(|(at, asked)| {
            let question = asked["question"].as_str().filter(|q| !q.trim().is_empty())?.to_string();
            let options = asked["options"].as_array().into_iter().flatten().filter_map(|o| Some(Choice { label: o["label"].as_str()?.to_string(), description: text(o, "description") })).collect();
            let id = asked["id"].as_str().map_or_else(|| at.to_string(), String::from);
            Some(Question { id, header: text(asked, "header"), question, multi: asked["multiSelect"] == true, options })
        })
        .collect()
}

fn rows_of(lines: &str) -> impl Iterator<Item = Value> + '_ {
    lines.lines().filter_map(|line| serde_json::from_str(line).ok())
}

pub fn claude(lines: &str) -> Option<Dialog> {
    let mut pending: Option<Dialog> = None;
    for row in rows_of(lines).filter(|row| row["isSidechain"] != true) {
        for block in row["message"]["content"].as_array().into_iter().flatten() {
            match (row["type"].as_str(), block["type"].as_str()) {
                (Some("assistant"), Some("tool_use")) if block["name"] == CLAUDE_TOOL => {
                    let found = questions(&block["input"]);
                    pending = (!found.is_empty()).then(|| Dialog { agent: Agent::Claude, call: text(block, "id"), questions: found });
                }
                (Some("user"), Some("tool_result")) if pending.as_ref().is_some_and(|d| block["tool_use_id"].as_str() == Some(d.call.as_str())) => pending = None,
                _ => {}
            }
        }
    }
    pending
}

pub fn claude_outcome(lines: &str, dialog: &Dialog) -> Option<Outcome> {
    for row in rows_of(lines).filter(|row| row["type"] == "user") {
        for block in row["message"]["content"].as_array().into_iter().flatten() {
            if block["type"] != "tool_result" || block["tool_use_id"].as_str() != Some(dialog.call.as_str()) {
                continue;
            }
            if block["is_error"] == true {
                return Some(Outcome::Declined);
            }
            let answers = &row["toolUseResult"]["answers"];
            return Some(Outcome::Answered(dialog.questions.iter().map(|q| answers[&q.question].as_str().map(|a| split(a, q)).unwrap_or_default()).collect()));
        }
    }
    None
}

fn split(answer: &str, question: &Question) -> Vec<String> {
    if !question.multi {
        return vec![answer.to_string()];
    }
    let mut rest = answer;
    let mut parts = vec![];
    while !rest.is_empty() {
        let known = question.options.iter().map(|o| o.label.as_str()).find(|label| rest == *label || rest.starts_with(&format!("{label}, ")));
        let (part, after) = match known {
            Some(label) => (label.to_string(), rest[label.len()..].trim_start_matches(", ")),
            None => (unquoted(rest).to_string(), ""),
        };
        parts.push(part);
        rest = after;
    }
    parts
}

fn unquoted(text: &str) -> &str {
    text.strip_prefix('"').and_then(|t| t.strip_suffix('"')).unwrap_or(text)
}

pub fn codex(lines: &str) -> Option<Dialog> {
    let mut pending: Option<Dialog> = None;
    for row in rows_of(lines).filter(|row| row["type"] == "response_item") {
        let payload = &row["payload"];
        match payload["type"].as_str() {
            Some("function_call") if payload["name"] == CODEX_TOOL => {
                let input = payload["arguments"].as_str().and_then(|a| serde_json::from_str::<Value>(a).ok()).unwrap_or(Value::Null);
                let found: Vec<Question> = questions(&input).into_iter().map(|q| Question { multi: false, ..q }).collect();
                pending = (!found.is_empty()).then(|| Dialog { agent: Agent::Codex, call: text(payload, "call_id"), questions: found });
            }
            Some("function_call_output") if pending.as_ref().is_some_and(|d| payload["call_id"].as_str() == Some(d.call.as_str())) => pending = None,
            _ => {}
        }
    }
    pending
}

pub fn codex_outcome(lines: &str, dialog: &Dialog) -> Option<Outcome> {
    let output = rows_of(lines).filter(|row| row["type"] == "response_item").map(|row| row["payload"].clone()).find(|p| p["type"] == "function_call_output" && p["call_id"].as_str() == Some(dialog.call.as_str()))?;
    let Some(answers) = output["output"].as_str().and_then(|o| serde_json::from_str::<Value>(o).ok()).filter(|o| o["answers"].is_object()) else { return Some(Outcome::Declined) };
    Some(Outcome::Answered(
        dialog
            .questions
            .iter()
            .map(|q| answers["answers"][&q.id]["answers"].as_array().into_iter().flatten().filter_map(Value::as_str).filter_map(|a| if a == CODEX_OTHER { None } else { Some(a.strip_prefix(CODEX_NOTE).unwrap_or(a).to_string()) }).collect())
            .collect(),
    ))
}

fn speaks(agent: Agent, row: &Value) -> bool {
    match agent {
        Agent::Claude => row["isSidechain"] != true && row["type"] == "assistant",
        Agent::Codex => row["type"] == "response_item" && row["payload"]["type"] == "message" && row["payload"]["role"] == "assistant",
    }
}

pub fn unanswered(agent: Agent, lines: &str) -> Option<Dialog> {
    let rows: Vec<&str> = lines.lines().collect();
    let last = rows.iter().rposition(|line| serde_json::from_str::<Value>(line).is_ok_and(|row| pending(agent, &row.to_string()).is_some()))?;
    let dialog = pending(agent, rows[last])?;
    let after = rows[last + 1..].join("\n");
    let moved_on = rows_of(&after).any(|row| speaks(agent, &row));
    (!moved_on && !matches!(outcome(&after, &dialog), Some(Outcome::Answered(_)))).then_some(dialog)
}

pub fn pending(agent: Agent, lines: &str) -> Option<Dialog> {
    match agent {
        Agent::Claude => claude(lines),
        Agent::Codex => codex(lines),
    }
}

pub fn outcome(lines: &str, dialog: &Dialog) -> Option<Outcome> {
    match dialog.agent {
        Agent::Claude => claude_outcome(lines, dialog),
        Agent::Codex => codex_outcome(lines, dialog),
    }
}

impl Answer {
    pub fn of(value: &Value) -> Answer {
        let choices = value["choices"].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect();
        let text = value["text"].as_str().unwrap_or_default().split(|c: char| c.is_whitespace() || c.is_control()).filter(|word| !word.is_empty()).collect::<Vec<_>>().join(" ");
        Answer { choices, text: (!text.is_empty()).then_some(text) }
    }

    pub fn shown(&self) -> Vec<String> {
        self.choices.iter().cloned().chain(self.text.clone()).collect()
    }
}

fn key(name: impl Into<String>) -> Step {
    Step::Key(name.into())
}

fn downs(steps: &mut Vec<Step>, count: usize) {
    steps.extend((0..count).map(|_| key("down")));
}

pub fn keys(dialog: &Dialog, answers: &[Answer]) -> Result<Vec<Step>, String> {
    if answers.len() != dialog.questions.len() {
        return Err(format!("{} answers for {} questions", answers.len(), dialog.questions.len()));
    }
    let mut steps = vec![];
    for (question, answer) in dialog.questions.iter().zip(answers) {
        let n = question.options.len();
        let index = |label: &String| question.options.iter().position(|o| &o.label == label).ok_or_else(|| format!("\"{label}\" isn't a choice of \"{}\"", question.question));
        let picked = answer.choices.iter().map(index).collect::<Result<Vec<usize>, String>>()?;
        if picked.iter().enumerate().any(|(at, pick)| picked[..at].contains(pick)) {
            return Err(format!("a choice of \"{}\" is there twice", question.question));
        }
        if n + 1 > 9 {
            return Err(format!("\"{}\" has more choices than digits", question.question));
        }
        match (dialog.agent, question.multi, picked.as_slice(), &answer.text) {
            (_, false, [], None) | (_, false, [_, _, ..], _) | (_, false, [_], Some(_)) => return Err(format!("\"{}\" takes one answer", question.question)),
            (_, true, [], None) => return Err(format!("\"{}\" has no answer", question.question)),
            (_, false, [at], None) => steps.push(key((at + 1).to_string())),
            (Agent::Claude, false, [], Some(text)) => steps.extend([key((n + 1).to_string()), Step::Paste(text.clone()), key("enter")]),
            (Agent::Codex, false, [], Some(text)) => {
                downs(&mut steps, n);
                steps.extend([key("tab"), Step::Paste(text.clone()), key("enter")]);
            }
            (Agent::Codex, true, _, _) => return Err("codex asks for one answer at a time".into()),
            (Agent::Claude, true, picked, text) => {
                steps.extend(picked.iter().map(|at| key((at + 1).to_string())));
                downs(&mut steps, n);
                if let Some(text) = text {
                    steps.push(Step::Paste(text.clone()));
                }
                downs(&mut steps, 1);
                steps.push(key("enter"));
            }
        }
    }
    if dialog.agent == Agent::Claude && !(dialog.questions.len() == 1 && !dialog.questions[0].multi) {
        steps.push(key("1"));
    }
    Ok(steps)
}

pub fn value(dialog: &Dialog) -> Value {
    json!({
        "agent": dialog.agent.name(),
        "call": dialog.call,
        "questions": dialog.questions.iter().map(|q| json!({ "id": q.id, "header": q.header, "question": q.question, "multi": q.multi, "options": q.options.iter().map(|o| json!({ "label": o.label, "description": o.description })).collect::<Vec<_>>() })).collect::<Vec<_>>(),
    })
}

pub fn from_value(doc: &Value) -> Option<Dialog> {
    let agent = Agent::of(doc["agent"].as_str()?)?;
    let questions = questions(&json!({ "questions": doc["questions"].as_array()?.iter().map(|q| json!({ "id": q["id"], "header": q["header"], "question": q["question"], "multiSelect": q["multi"], "options": q["options"] })).collect::<Vec<_>>() }));
    Some(Dialog { agent, call: doc["call"].as_str()?.to_string(), questions })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jsonl(rows: &[Value]) -> String {
        rows.iter().map(Value::to_string).collect::<Vec<_>>().join("\n")
    }

    fn asked() -> Value {
        json!({ "type": "assistant", "message": { "content": [{ "type": "tool_use", "name": "AskUserQuestion", "id": "q1", "input": { "questions": [
            { "header": "Approach", "question": "Which approach?", "multiSelect": false, "options": [{ "label": "Native", "description": "SwiftUI" }, { "label": "Web", "description": "Safari" }] },
            { "header": "Billing", "question": "Which billing?", "multiSelect": true, "options": [{ "label": "Trials", "description": "Free" }, { "label": "Coupons", "description": "Codes" }, { "label": "Invoices", "description": "PDFs" }] },
        ] } }] } })
    }

    fn answer(choices: &[&str], text: Option<&str>) -> Answer {
        Answer { choices: choices.iter().map(|c| c.to_string()).collect(), text: text.map(String::from) }
    }

    fn names(steps: &[Step]) -> Vec<String> {
        steps.iter().map(|s| match s { Step::Key(k) => k.clone(), Step::Paste(t) => format!("[{t}]") }).collect()
    }

    #[test]
    fn a_pending_claude_dialog_has_its_questions_until_its_result() {
        let dialog = claude(&jsonl(&[asked()])).unwrap();
        assert_eq!((dialog.call.as_str(), dialog.questions.len()), ("q1", 2));
        assert_eq!(dialog.questions[1].options[2], Choice { label: "Invoices".into(), description: "PDFs".into() });
        assert!(dialog.questions[1].multi && !dialog.questions[0].multi);
        let result = json!({ "type": "user", "message": { "content": [{ "type": "tool_result", "tool_use_id": "q1", "content": "…" }] }, "toolUseResult": { "answers": { "Which approach?": "Web", "Which billing?": "Trials, Invoices, \"Gift cards, too\"" } } });
        assert_eq!(claude(&jsonl(&[asked(), result.clone()])), None);
        assert_eq!(claude_outcome(&jsonl(&[asked(), result]), &dialog), Some(Outcome::Answered(vec![vec!["Web".into()], vec!["Trials".into(), "Invoices".into(), "Gift cards, too".into()]])));
        let declined = json!({ "type": "user", "message": { "content": [{ "type": "tool_result", "tool_use_id": "q1", "is_error": true }] } });
        assert_eq!(claude_outcome(&jsonl(&[asked(), declined]), &dialog), Some(Outcome::Declined));
        assert_eq!(claude_outcome(&jsonl(&[asked()]), &dialog), None);
    }

    #[test]
    fn a_pending_codex_dialog_and_its_answers() {
        let call = json!({ "type": "response_item", "payload": { "type": "function_call", "name": "request_user_input", "call_id": "c1", "arguments": "{\"questions\":[{\"id\":\"q0\",\"header\":\"Approach\",\"question\":\"Which?\",\"options\":[{\"label\":\"A\",\"description\":\"a\"},{\"label\":\"B\",\"description\":\"b\"}]},{\"id\":\"q1\",\"header\":\"Bill\",\"question\":\"Bill?\",\"options\":[{\"label\":\"C\",\"description\":\"c\"}]}]}" } });
        let dialog = codex(&jsonl(&[call.clone()])).unwrap();
        assert_eq!((dialog.call.as_str(), dialog.questions[1].id.as_str()), ("c1", "q1"));
        let output = json!({ "type": "response_item", "payload": { "type": "function_call_output", "call_id": "c1", "output": "{\"answers\":{\"q0\":{\"answers\":[\"B\"]},\"q1\":{\"answers\":[\"None of the above\",\"user_note: Gift cards\"]}}}" } });
        assert_eq!(codex(&jsonl(&[call.clone(), output.clone()])), None);
        assert_eq!(codex_outcome(&jsonl(&[call, output]), &dialog), Some(Outcome::Answered(vec![vec!["B".into()], vec!["Gift cards".into()]])));
    }

    #[test]
    fn claude_keys_pick_by_digit_tick_and_type_then_submit() {
        let dialog = claude(&jsonl(&[asked()])).unwrap();
        let steps = keys(&dialog, &[answer(&["Web"], None), answer(&["Trials", "Invoices"], Some("Gift cards"))]).unwrap();
        assert_eq!(names(&steps), ["2", "1", "3", "down", "down", "down", "[Gift cards]", "down", "enter", "1"]);
        let steps = keys(&dialog, &[answer(&[], Some("Both")), answer(&["Coupons"], None)]).unwrap();
        assert_eq!(names(&steps), ["3", "[Both]", "enter", "2", "down", "down", "down", "down", "enter", "1"]);
        assert!(keys(&dialog, &[answer(&["Nope"], None), answer(&["Trials"], None)]).is_err());
        assert!(keys(&dialog, &[answer(&["Web", "Native"], None), answer(&["Trials"], None)]).is_err());
        assert!(keys(&dialog, &[answer(&["Web"], None)]).is_err());
    }

    #[test]
    fn one_single_answer_claude_question_has_no_review() {
        let mut dialog = claude(&jsonl(&[asked()])).unwrap();
        dialog.questions.truncate(1);
        assert_eq!(names(&keys(&dialog, &[answer(&["Native"], None)]).unwrap()), ["1"]);
    }

    #[test]
    fn codex_keys_pick_by_digit_or_note_under_none_of_the_above() {
        let dialog = Dialog { agent: Agent::Codex, call: "c".into(), questions: claude(&jsonl(&[asked()])).unwrap().questions.into_iter().map(|q| Question { multi: false, ..q }).collect() };
        let steps = keys(&dialog, &[answer(&["Web"], None), answer(&[], Some("Gift cards"))]).unwrap();
        assert_eq!(names(&steps), ["2", "down", "down", "down", "tab", "[Gift cards]", "enter"]);
    }

    #[test]
    fn a_dialog_that_was_declined_is_unanswered_until_the_agent_goes_on() {
        let declined = json!({ "type": "user", "message": { "content": [{ "type": "tool_result", "tool_use_id": "q1", "is_error": true }] } });
        let answered = json!({ "type": "user", "message": { "content": [{ "type": "tool_result", "tool_use_id": "q1" }] }, "toolUseResult": { "answers": {} } });
        let on = json!({ "type": "assistant", "message": { "content": [{ "type": "text", "text": "Carrying on" }] } });
        assert!(unanswered(Agent::Claude, &jsonl(&[asked()])).is_some());
        assert!(unanswered(Agent::Claude, &jsonl(&[asked(), declined.clone()])).is_some());
        assert!(unanswered(Agent::Claude, &jsonl(&[asked(), answered])).is_none());
        assert!(unanswered(Agent::Claude, &jsonl(&[asked(), declined, on])).is_none());
    }

    #[test]
    fn your_own_words_are_one_line_with_nothing_a_terminal_acts_on() {
        assert_eq!(Answer::of(&json!({ "choices": [], "text": " both,\n\u{1b}[201~web  first\r" })).text.as_deref(), Some("both, [201~web first"));
        assert_eq!(Answer::of(&json!({ "choices": ["A"], "text": " \n" })), answer(&["A"], None));
        let dialog = claude(&jsonl(&[asked()])).unwrap();
        assert!(keys(&dialog, &[answer(&["Web"], None), answer(&["Trials", "Trials"], None)]).is_err());
    }

    #[test]
    fn a_dialog_survives_its_stored_form() {
        let dialog = claude(&jsonl(&[asked()])).unwrap();
        assert_eq!(from_value(&value(&dialog)), Some(dialog));
    }
}
