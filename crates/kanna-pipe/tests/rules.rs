use kanna_pipe::{load, parse, Context, Rule};

fn context() -> Context {
    let mut context = Context { machine: Some("mbp".into()), machines: vec!["mini".into()], roles: vec!["e2e".into()], ..Context::default() };
    for name in ["plan", "build", "fix", "review", "a", "b", "c", "x", "nap"] {
        context.prompts.insert(name.into(), format!("Do {name}."));
    }
    context
}

fn errors(text: &str) -> Vec<(String, Rule)> {
    match load(text, &context()) {
        Ok(_) => vec![],
        Err(errors) => errors.iter().map(|e| (e.at("t.kojo"), e.rule)).collect(),
    }
}

fn only(text: &str, rule: Rule, expected: &str) {
    let found = errors(text);
    assert_eq!(found, vec![(expected.to_string(), rule)], "for\n{text}");
}

#[test]
fn a_valid_file_has_no_errors() {
    assert_eq!(errors("budget = 4 sessions, 1h\nb = claude\nc = run make test\nb -> c\nc -[fail, max 2]-> b\nc -> done\n"), vec![]);
}

#[test]
fn a_lone_stage_needs_no_flow_line() {
    let pipeline = load("b = claude # just one\n", &context()).unwrap();
    assert_eq!(pipeline.start, "b");
    assert_eq!(pipeline.arrows[0].to, "done");
}

#[test]
fn comments_end_at_hash_but_not_inside_a_question() {
    let pipeline = load("s = ask \"Is #3 right?\" # a gate\ns -> done", &context()).unwrap();
    assert_eq!(pipeline.stages[0].kind, kanna_pipe::Kind::Ask { question: "Is #3 right?".into() });
}

#[test]
fn syntax_errors_name_their_line() {
    only("b = claude\n\nb -> done\nwhat is this\n", Rule::Syntax, "t.kojo:4: expected a stage (`name = …`), a flow (`a -> b`) or the budget (`budget = N sessions, 8h`)");
    only("b = gemini\nb -> done", Rule::Syntax, "t.kojo:1: unknown agent 'gemini'; use claude, codex, opencode, agy, agent for the repo's tasks.agent, or run, ask, merge or settle");
    only("b = claude:max\nb -> done", Rule::Syntax, "t.kojo:1: claude takes the efforts low, medium, high, not 'max'");
    only("b = claude\nb -[fail, sometimes]-> done", Rule::Syntax, "t.kojo:2: unknown or repeated arrow option 'sometimes'; use pass or fail, max N, reset and progress, each once");
    only("b = claude\nb -[max 0]-> done", Rule::Syntax, "t.kojo:2: `max 0`: max takes a whole number above 0");
    only("b = claude x3\nb -> done", Rule::Syntax, "t.kojo:1: x3 needs `by STAGE`: the run stage that scores each attempt");
    only("b = claude x11 by c\nb -> done", Rule::Syntax, "t.kojo:1: xN takes 2 to 10 attempts");
    only("b = claude verdict verdict\nb -> done", Rule::Syntax, "t.kojo:1: verdict is given twice");
    only("budget = 3 tokens\nb = claude\nb -> done", Rule::Syntax, "t.kojo:1: expected `budget = N sessions, DURATION` (DURATION like 8h or 90m), got '3 tokens'");
    only("b = ask Ship?\nb -> done", Rule::Syntax, "t.kojo:1: `ask` needs a question in double quotes: ask \"Is the plan right?\"");
    only("b = claude each a.x\nj = merge b verdict\nb -> j -> done", Rule::Syntax, "t.kojo:2: a merge stage takes only `on PLACEMENT` and `within DURATION` after it, got 'verdict'");
    only("b = merge main\nb -> done", Rule::Syntax, "t.kojo:1: `merge main` isn't a stage: a run hands its branch back to the task's worktree, and you merge from there");
    only("b = claude within soon\nb -> done", Rule::Syntax, "t.kojo:1: within takes a duration like 30m or 2h, got 'soon'");
    only("done = claude\n", Rule::Syntax, "t.kojo:1: 'done' is reserved: it ends the run");
    only("b = claude\nb -> \n", Rule::Syntax, "t.kojo:2: expected a stage name after an arrow");
    only("b = claude\nc = claude\n", Rule::Syntax, "t.kojo:1: a pipeline of several stages needs a flow line (`a -> b`); its first stage starts the run");
}

#[test]
fn a_stage_defined_twice() {
    only("b = claude\nb = codex\nb -> done", Rule::Redefined, "t.kojo:2: stage 'b' is defined twice (first on line 1)");
}

#[test]
fn every_stage_in_a_flow_is_defined() {
    only("b = claude\nb -> c -> done", Rule::Undefined, "t.kojo:2: no stage named 'c'");
}

#[test]
fn nothing_follows_done() {
    only("b = claude\nb -> done -> b", Rule::AfterDone, "t.kojo:2: nothing can follow 'done': it ends the run");
}

#[test]
fn pass_and_fail_need_a_verdict() {
    only("b = claude\nc = claude\nb -> c\nc -[fail, max 2]-> b\nc -> done", Rule::Verdict, "t.kojo:4: [fail] needs a stage with a verdict, and 'c' gives none: add verdict to it, or make it a run, ask or merge stage");
}

#[test]
fn an_agent_with_verdict_may_fail() {
    assert_eq!(errors("b = claude\nc = claude verdict\nb -> c\nc -[fail, max 2]-> b\nc -> done"), vec![]);
}

#[test]
fn progress_needs_a_run_stage() {
    only("b = claude\nc = ask \"OK?\"\nb -> c\nc -[fail, max 2, progress]-> b\nc -> done", Rule::Progress, "t.kojo:4: [progress] needs a run stage, and 'c' is an ask stage");
}

#[test]
fn reset_reaches_an_agent_stage() {
    only("b = claude\nc = run make\nd = run make lint\nb -> c\nc -[fail, max 2, reset]-> d -> done\nc -> done", Rule::Reset, "t.kojo:5: [reset] must lead to an agent stage, and 'd' is a run stage");
}

#[test]
fn every_stage_is_reachable() {
    only("b = claude\nc = claude\nb -> done", Rule::Unreachable, "t.kojo:2: stage 'c' is never reached from 'b', where the run starts");
}

#[test]
fn done_is_reachable() {
    only("b = claude\nc = run make\nb -> c\nc -[fail, max 2]-> b", Rule::NoDone, "t.kojo:3: no flow from 'b' reaches done, so the run could only end stuck");
}

#[test]
fn every_loop_has_a_max() {
    only("b = claude\nc = run make\nb -> c\nc -[fail]-> b\nc -> done", Rule::Unbounded, "t.kojo:4: this loop has no [max N] on any of its arrows, so the run might never end");
}

#[test]
fn each_names_an_agent_stage_that_runs_before_it() {
    only("plan = claude\nbuild = claude each plan.parts\nbuild -> plan -> done", Rule::Each, "t.kojo:2: each plan.parts needs 'plan' to run before 'build' on every path");
    only("plan = run make\nbuild = claude each plan.parts\nplan -> build -> done", Rule::Each, "t.kojo:2: each plan.parts needs an agent stage's answer, and 'plan' is a run stage");
    only("build = claude each plan.parts\nbuild -> done", Rule::Each, "t.kojo:1: each plan.parts: no stage named 'plan'");
}

#[test]
fn merge_names_a_fanned_out_stage() {
    only("build = claude\njoin = merge build\nbuild -> join -> done", Rule::Merge, "t.kojo:2: merge build needs 'build' to be a stage with each");
}

#[test]
fn by_and_guard_name_run_stages() {
    only("b = claude x2 by c\nc = claude\nb -> c -> done", Rule::Scorer, "t.kojo:1: by c needs a run stage to score the code, and 'c' is an agent stage");
    only("b = claude guard nope\nb -> done", Rule::Scorer, "t.kojo:1: guard nope: no stage named 'nope'");
}

#[test]
fn resume_names_an_agent_stage() {
    only("b = claude\nc = run make\nx = claude resume c\nb -> c -> x -> done", Rule::Resume, "t.kojo:3: resume c needs 'c' to be an agent stage");
}

#[test]
fn prompts_exist() {
    only("b = claude prompt missing\nb -> done", Rule::Prompt, "t.kojo:1: no prompt .kanna/prompts/missing.md");
    only("unprompted = claude\nunprompted -> done", Rule::Prompt, "t.kojo:1: no prompt .kanna/prompts/unprompted.md");
}

#[test]
fn a_prompt_names_only_stages_that_ran() {
    let mut context = context();
    context.prompts.insert("x".into(), "Follow {{plan.answer}} and {{b.parts}}.".into());
    let text = "b = claude\nplan = claude\nx = claude\nb -> x -> plan -> done";
    let errors = load(text, &context).unwrap_err();
    assert_eq!(errors.iter().map(|e| e.at("t.kojo")).collect::<Vec<_>>(), ["t.kojo:3: prompt x uses {{plan.…}}, but 'plan' doesn't run before 'x' on every path"]);
    assert_eq!(errors[0].rule, Rule::Prompt);
}

#[test]
fn on_names_a_known_place() {
    assert_eq!(errors("b = claude on here\nc = run make on mini\nd = run e2e on e2e within 30m\nx = run t on mbp\na = claude on any\nb -> c -> d -> x -> a -> done"), vec![]);
    only("b = claude\nc = run make test on moon\nb -> c -> done", Rule::Placement, "t.kojo:2: no such machine 'moon': use here, any, or one of your machines or roles");
}

#[test]
fn the_worst_case_fits_the_budget() {
    let text = "budget = 4 sessions\nb = claude x2 by c\nc = run make\nfix = claude\nb -> c\nc -[fail, max 3]-> fix -> c\nc -> done";
    only(text, Rule::Budget, "t.kojo:1: the worst case is 5 sessions, over the budget of 4");
}

#[test]
fn several_errors_come_in_line_order() {
    let found = errors("b = claude\nb -> c\nb -> d -> done");
    assert_eq!(found.iter().map(|(e, _)| e.as_str()).collect::<Vec<_>>(), ["t.kojo:2: no stage named 'c'", "t.kojo:3: no stage named 'd'"]);
}

#[test]
fn parse_alone_skips_the_checks() {
    assert!(parse("b = claude\nb -> c").is_ok());
}

#[test]
fn a_stage_can_end_with_a_label() {
    let pipeline = load("m = run git merge x label \"merging\"\nr = claude prompt a verdict within 30m label \"resolving conflicts\"\ns = ask \"Land it?\" label \"asking you\"\nt = run make test\nm -[pass]-> s\nm -[fail]-> r\nr -> s\ns -[pass]-> t\nt -> done", &context()).unwrap();
    let labels: Vec<Option<&str>> = pipeline.stages.iter().map(|s| s.label.as_deref()).collect();
    assert_eq!(labels, vec![Some("merging"), Some("resolving conflicts"), Some("asking you"), None]);
    assert_eq!(pipeline.stages[0].kind, kanna_pipe::Kind::Run { command: "git merge x".into() });
    assert_eq!(pipeline.stages[1].within, Some(std::time::Duration::from_secs(1800)));
    assert_eq!(pipeline.stages[2].kind, kanna_pipe::Kind::Ask { question: "Land it?".into() });
    assert!(parse("b = claude label \"\"\nb -> done").is_err(), "an empty label");
    assert!(parse("b = claude label \"x\" verdict\nb -> done").is_err(), "a label that isn't last");
}

#[test]
fn agent_names_the_repo_s_agent() {
    let pipeline = load("b = agent:high prompt a verdict\nb -> done", &context()).unwrap();
    let agent = pipeline.stages[0].agent().unwrap();
    assert_eq!((agent.agent.as_str(), agent.effort.as_deref(), agent.verdict), (kanna_pipe::REPO_AGENT, Some("high"), true));
    assert!(parse("b = agent:xhigh\nb -> done").is_err(), "only codex takes xhigh, and agent may not be codex");
}

const BATCH: &str = "batch = 8\nmerge = run git merge \"$KANNA_MERGE_HEAD\" each entry label \"merging\"\nfix = claude prompt fix verdict each entry\ntest = run make test within 30m\nreview = claude verdict\nsettle = settle by halves label \"narrowing\"\nmerge -[pass]-> test\nmerge -[fail]-> fix\nfix -[pass]-> test\ntest -[pass]-> settle\ntest -[fail]-> review\nreview -> settle\nsettle -[fail, max 5]-> merge\nsettle -> done\n";

#[test]
fn a_batch_has_each_entry_stages_a_candidate_s_stages_and_a_settle_stage() {
    let pipeline = load(BATCH, &context()).unwrap();
    assert_eq!(pipeline.batch.as_ref().map(|b| b.size), Some(8));
    let merge = pipeline.stage("merge").unwrap();
    assert!(merge.each_entry);
    assert_eq!(merge.kind, kanna_pipe::Kind::Run { command: "git merge \"$KANNA_MERGE_HEAD\"".into() });
    assert_eq!(merge.label.as_deref(), Some("merging"));
    assert!(pipeline.stage("fix").unwrap().each_entry);
    assert!(pipeline.stage("fix").unwrap().agent().unwrap().each.is_none());
    assert!(!pipeline.stage("test").unwrap().each_entry);
    assert_eq!(pipeline.stage("settle").unwrap().kind, kanna_pipe::Kind::Settle { halves: true });
    assert_eq!(pipeline.settle().map(|s| s.name.as_str()), Some("settle"));
    assert_eq!(pipeline.entered("merge"), Some("test"));
    assert_eq!(pipeline.max_sessions(&Default::default()), 6 * (8 + 1));
    let plain = load(&BATCH.replace("settle by halves", "settle"), &context()).unwrap();
    assert_eq!(plain.stage("settle").unwrap().kind, kanna_pipe::Kind::Settle { halves: false });
}

#[test]
fn a_batch_s_size_is_1_to_32_and_given_once() {
    for bad in ["batch = 0", "batch = 33", "batch = many", "batch = 4 at once"] {
        let found = errors(&BATCH.replace("batch = 8", bad));
        assert_eq!(found.len(), 1, "{bad}: {found:?}");
        assert_eq!(found[0].1, Rule::Syntax, "{bad}");
    }
    assert_eq!(errors(&format!("{BATCH}batch = 4\n")).iter().map(|e| e.1).collect::<Vec<_>>(), vec![Rule::Syntax]);
}

#[test]
fn each_entry_and_settle_need_a_batch_and_a_batch_is_the_merge_queue_s() {
    let found = errors(&BATCH.replace("batch = 8\n", "\n"));
    assert_eq!(found.iter().map(|e| e.1).collect::<Vec<_>>(), vec![Rule::Batch, Rule::Batch, Rule::Batch]);
    let mut feature = context();
    feature.name = Some("feature".into());
    assert_eq!(load(BATCH, &feature).unwrap_err().iter().map(|e| e.rule).collect::<Vec<_>>(), vec![Rule::Batch]);
    feature.name = Some("merge-queue".into());
    assert!(load(BATCH, &feature).is_ok());
}

#[test]
fn only_settle_leads_back_to_the_each_entry_stages_and_takes_a_candidate_s_verdict() {
    only(&BATCH.replace("review -> settle", "review -[fail, max 2]-> merge\nreview -> settle"), Rule::Batch, "t.kojo:12: 'review' runs once on the candidate, so it can't lead back to 'merge', which runs for each entry: only a settle stage sets up another candidate");
    only(&BATCH.replace("fix -[pass]-> test", "fix -[pass]-> settle"), Rule::Batch, "t.kojo:9: 'fix' runs for each entry, so it can't lead to 'settle': settle takes the verdict of a stage that ran on the candidate");
    assert_eq!(errors("batch = 2\nmerge = run git merge x each entry\ntest = run make test\ntest -> done\nmerge -> test\n")[0], ("t.kojo:1: a batch's run starts at a stage with each entry, the one that merges each entry, and 'test' has none".to_string(), Rule::Batch));
}

#[test]
fn each_entry_takes_no_placement_attempts_or_guard_and_settle_only_by_halves() {
    only(&BATCH.replace("each entry label", "each entry on mini label"), Rule::Syntax, "t.kojo:2: an `each entry` stage runs where the queue lands, so it takes no `on`");
    only(&BATCH.replace("fix = claude prompt fix verdict each entry", "fix = claude prompt fix verdict each entry x3 by test"), Rule::Syntax, "t.kojo:3: `each entry` doesn't go with xN or guard");
    only(&BATCH.replace("settle by halves", "settle by thirds"), Rule::Syntax, "t.kojo:6: `settle` narrows a failed batch `by halves`, or with no word after it only as its judge says");
}

fn queue(text: &str, holders: &[(&str, &[&str])]) -> Vec<(String, Rule)> {
    let mut context = context();
    context.name = Some("merge-queue".into());
    for (role, machines) in holders {
        context.roles.push(role.to_string());
        context.holders.insert(role.to_string(), machines.iter().map(|m| m.to_string()).collect());
    }
    match load(text, &context) {
        Ok(_) => vec![],
        Err(errors) => errors.iter().map(|e| (e.at("t.kojo"), e.rule)).collect(),
    }
}

#[test]
fn lands_names_one_machine_by_name_or_by_a_role_one_machine_declares() {
    let pipeline = load(&format!("lands = on mini\n{BATCH}"), &Context { name: Some("merge-queue".into()), ..context() }).unwrap();
    assert_eq!(pipeline.lands.as_ref().map(|l| (l.on.as_str(), l.line)), Some(("mini", 1)));
    assert_eq!(queue(&format!("lands = on mbp\n{BATCH}"), &[]), vec![]);
    assert_eq!(queue(&format!("lands = on release\n{BATCH}"), &[("release", &["mini"])]), vec![]);
    assert_eq!(queue(&format!("lands = on release\n{BATCH}"), &[("release", &["mini", "mbp"])]), vec![("t.kojo:1: lands on release: mini, mbp all declare it, and one machine lands the queue".to_string(), Rule::Lands)]);
    assert_eq!(queue(&format!("lands = on studio\n{BATCH}"), &[]), vec![("t.kojo:1: no such machine 'studio': lands takes one of your machines, or a role one of them declares".to_string(), Rule::Lands)]);
    assert!(load(&BATCH.replace("batch = 8", ""), &context()).is_err());
}

#[test]
fn lands_is_one_machine_given_once_and_only_in_the_merge_queue() {
    for (bad, message) in [
        ("lands = on mini, mbp", "lands takes one machine, since one machine merges and pushes: got the list 'mini, mbp'"),
        ("lands = on any", "lands takes a machine's name or a role one machine declares, not any: the queue lands on the same machine every time"),
        ("lands = on here", "lands takes a machine's name or a role one machine declares, not here: the queue lands on the same machine every time"),
        ("lands = mini", "expected `lands = on MACHINE`, the machine that lands the queue's entries on origin's main, got 'mini'"),
        ("lands = on", "expected `lands = on MACHINE`, the machine that lands the queue's entries on origin's main, got 'on'"),
    ] {
        assert_eq!(queue(&format!("{bad}\n{BATCH}"), &[]), vec![(format!("t.kojo:1: {message}"), Rule::Syntax)], "{bad}");
    }
    assert_eq!(queue(&format!("lands = on mini\nlands = on mbp\n{BATCH}"), &[]), vec![("t.kojo:2: lands is given twice (first on line 1)".to_string(), Rule::Syntax)]);
    let mut feature = context();
    feature.name = Some("feature".into());
    let found: Vec<(String, Rule)> = load("lands = on mini\nb = claude\n", &feature).unwrap_err().iter().map(|e| (e.at("t.kojo"), e.rule)).collect();
    assert_eq!(found, vec![("t.kojo:1: lands is for merge-queue.kojo only: it says which machine lands the merge queue's entries".to_string(), Rule::Lands)]);
}

#[test]
fn on_takes_a_list_in_order_of_preference() {
    let pipeline = load("test = run make test on mini, e2e, here within 2h label \"testing\"\n", &context()).unwrap();
    let test = &pipeline.stages[0];
    assert_eq!(test.on, vec!["mini", "e2e", "here"]);
    assert_eq!(test.within, Some(std::time::Duration::from_secs(7200)));
    assert_eq!(test.kind, kanna_pipe::Kind::Run { command: "make test".into() });
    assert_eq!(test.placement(), "mini, e2e, here");
    assert_eq!(load("b = claude on mini,here verdict\n", &context()).unwrap().stages[0].on, vec!["mini", "here"]);
    assert_eq!(load("q = ask \"Ship?\" on e2e, here\n", &context()).unwrap().stages[0].on, vec!["e2e", "here"]);
    only("test = run make test on mini, nowhere\n", Rule::Placement, "t.kojo:1: no such machine 'nowhere': use here, any, or one of your machines or roles");
    only("test = run make test on mini, mini\n", Rule::Syntax, "t.kojo:1: on names 'mini' twice");
    assert_eq!(load("test = run echo a, b\n", &context()).unwrap().stages[0].kind, kanna_pipe::Kind::Run { command: "echo a, b".into() });
}

#[test]
fn settle_takes_no_placement() {
    only(&BATCH.replace("settle by halves", "settle by halves on mini"), Rule::Batch, "t.kojo:6: 'settle' lands the candidate where the queue lands, so it takes no `on`");
}
