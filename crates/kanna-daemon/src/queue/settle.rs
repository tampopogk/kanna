#[derive(Clone, Debug, PartialEq)]
pub struct Tried {
    pub entries: Vec<String>,
    pub pass: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    Next { entries: Vec<String>, by: &'static str },
    Settled { back: Option<String>, solo: Vec<String>, line: Vec<String> },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Decision {
    pub land: Vec<String>,
    pub suspects: Vec<String>,
    pub outcome: Outcome,
}

pub const JUDGE: &str = "judge";

pub const HALVES: &str = "halves";

pub fn suspects(tried: &[Tried], live: &[String]) -> Vec<String> {
    let mut found: Option<Vec<String>> = None;
    for failed in tried.iter().filter(|t| !t.pass) {
        let left: Vec<String> = live.iter().filter(|e| failed.entries.contains(e)).cloned().collect();
        if !left.is_empty() && found.as_ref().is_none_or(|f| left.len() <= f.len()) {
            found = Some(left);
        }
    }
    found.unwrap_or_default()
}

pub fn decide(live: &[String], candidate: &[String], verdict: Option<bool>, earlier: &[Tried], choice: Option<&[String]>, halves: bool) -> Decision {
    let land: Vec<String> = if verdict == Some(true) { candidate.to_vec() } else { vec![] };
    let mut tried = earlier.to_vec();
    if let Some(pass) = verdict.filter(|_| !candidate.is_empty()) {
        tried.push(Tried { entries: candidate.to_vec(), pass });
    }
    let left: Vec<String> = live.iter().filter(|e| !land.contains(e)).cloned().collect();
    let suspects = suspects(&tried, &left);
    let without = |gone: &[String]| -> Vec<String> { left.iter().filter(|e| !gone.contains(e)).cloned().collect() };
    let outcome = match suspects.as_slice() {
        [] => Outcome::Settled { back: None, solo: vec![], line: left.clone() },
        [one] => Outcome::Settled { back: Some(one.clone()), solo: vec![], line: without(std::slice::from_ref(one)) },
        several => {
            let chosen: Vec<String> = choice.filter(|_| verdict == Some(false)).map_or(vec![], |choice| left.iter().filter(|e| choice.contains(e)).cloned().collect());
            if !chosen.is_empty() && !tried.iter().any(|t| t.entries == chosen) {
                Outcome::Next { entries: chosen, by: JUDGE }
            } else if halves {
                Outcome::Next { entries: several[..(several.len() / 2).max(1)].to_vec(), by: HALVES }
            } else {
                Outcome::Settled { back: None, solo: several.to_vec(), line: without(several) }
            }
        }
    };
    Decision { land, suspects, outcome }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(list: &[u32]) -> Vec<String> {
        list.iter().map(|n| n.to_string()).collect()
    }

    struct Batch {
        live: Vec<String>,
        tried: Vec<Tried>,
        candidate: Vec<String>,
        halves: bool,
        tests: u32,
        landed: Vec<String>,
    }

    impl Batch {
        fn of(n: u32, halves: bool) -> Batch {
            let all = ids(&(1..=n).collect::<Vec<_>>());
            Batch { live: all.clone(), tried: vec![], candidate: all, halves, tests: 0, landed: vec![] }
        }

        fn test(&mut self, bad: &[u32], choose: impl Fn(&[String]) -> Option<Vec<String>>) -> Option<Outcome> {
            self.tests += 1;
            let pass = !self.candidate.iter().any(|e| ids(bad).contains(e));
            let choice = if pass { None } else { choose(&self.candidate) };
            let decision = decide(&self.live, &self.candidate, Some(pass), &self.tried, choice.as_deref(), self.halves);
            self.tried.push(Tried { entries: self.candidate.clone(), pass });
            self.landed.extend(decision.land.iter().cloned());
            self.live.retain(|e| !decision.land.contains(e));
            match decision.outcome {
                Outcome::Next { entries, .. } => {
                    self.candidate = entries;
                    None
                }
                settled => Some(settled),
            }
        }

        fn run(&mut self, bad: &[u32], choose: impl Fn(&[String]) -> Option<Vec<String>>) -> Outcome {
            loop {
                if let Some(settled) = self.test(bad, &choose) {
                    return settled;
                }
                assert!(self.tests < 20, "it never settles");
            }
        }
    }

    #[test]
    fn a_batch_that_passes_lands_whole_on_one_test() {
        let mut batch = Batch::of(8, true);
        assert_eq!(batch.run(&[], |_| None), Outcome::Settled { back: None, solo: vec![], line: vec![] });
        assert_eq!((batch.tests, batch.landed), (1, ids(&[1, 2, 3, 4, 5, 6, 7, 8])));
    }

    #[test]
    fn by_halves_the_6th_of_8_is_found_in_4_tests_and_the_two_behind_it_return_to_the_line() {
        let mut batch = Batch::of(8, true);
        assert_eq!(batch.run(&[6], |_| None), Outcome::Settled { back: Some("6".into()), solo: vec![], line: ids(&[7, 8]) });
        assert_eq!((batch.tests, batch.landed.clone()), (4, ids(&[1, 2, 3, 4, 5])));
        assert_eq!(batch.tried.iter().map(|t| t.entries.len()).collect::<Vec<_>>(), vec![8, 4, 2, 1]);
    }

    #[test]
    fn the_judge_putting_the_right_entry_back_settles_in_2_tests_and_the_rest_land() {
        let mut batch = Batch::of(8, true);
        let outcome = batch.run(&[6], |candidate| Some(candidate.iter().filter(|e| *e != "6").cloned().collect()));
        assert_eq!(outcome, Outcome::Settled { back: Some("6".into()), solo: vec![], line: vec![] });
        assert_eq!((batch.tests, batch.landed), (2, ids(&[1, 2, 3, 4, 5, 7, 8])));
    }

    #[test]
    fn a_wrong_putback_is_set_aside_unblamed_and_halving_goes_on_among_the_rest() {
        let mut batch = Batch::of(4, true);
        let outcome = batch.run(&[3], |candidate| (candidate.len() == 4).then(|| ids(&[1, 3, 4])));
        assert_eq!(outcome, Outcome::Settled { back: Some("3".into()), solo: vec![], line: ids(&[2, 4]) });
        assert_eq!(batch.landed, ids(&[1]));
        assert_eq!(batch.tried.iter().map(|t| t.entries.clone()).collect::<Vec<_>>(), vec![ids(&[1, 2, 3, 4]), ids(&[1, 3, 4]), ids(&[1]), ids(&[3])]);
    }

    #[test]
    fn an_entry_is_handed_back_only_with_a_candidate_that_failed_with_it_and_its_others_landed() {
        for n in 1..=9u32 {
            for bad in 1..=n {
                for halves in [true, false] {
                    let mut batch = Batch::of(n, halves);
                    let outcome = batch.run(&[bad], |_| None);
                    let Outcome::Settled { back, solo, line } = outcome else { unreachable!() };
                    if let Some(back) = &back {
                        assert_eq!(back, &bad.to_string(), "{n} {bad}");
                        assert!(batch.tried.iter().any(|t| !t.pass && t.entries.contains(back) && t.entries.iter().all(|e| e == back || batch.landed.contains(e))), "{n} {bad}: no proof");
                    } else {
                        assert!(!halves && solo.contains(&bad.to_string()), "{n} {bad}: nobody blamed, and it isn't tried alone");
                    }
                    assert!(!batch.landed.contains(&bad.to_string()));
                    let mut all = batch.landed.clone();
                    all.extend(back.clone());
                    all.extend(solo);
                    all.extend(line);
                    all.sort();
                    let mut every = ids(&(1..=n).collect::<Vec<_>>());
                    every.sort();
                    assert_eq!(all, every, "{n} {bad}: every entry lands, is handed back or returns to the line");
                }
            }
        }
    }

    #[test]
    fn halving_takes_at_most_one_test_more_than_log2_of_the_batch() {
        for n in 2..=32u32 {
            for bad in 1..=n {
                let mut batch = Batch::of(n, true);
                batch.run(&[bad], |_| None);
                let most = (n as f64).log2().ceil() as u32 + 1;
                assert!(batch.tests <= most, "{n} {bad}: {} tests, over {most}", batch.tests);
            }
        }
    }

    #[test]
    fn without_halves_a_failure_the_judge_leaves_alone_sends_the_suspects_to_run_one_at_a_time() {
        let mut batch = Batch::of(4, false);
        assert_eq!(batch.run(&[3], |_| None), Outcome::Settled { back: None, solo: ids(&[1, 2, 3, 4]), line: vec![] });
        assert_eq!(batch.tests, 1);
        let mut alone = Batch::of(1, false);
        assert_eq!(alone.run(&[1], |_| None), Outcome::Settled { back: Some("1".into()), solo: vec![], line: vec![] });
    }

    #[test]
    fn a_pick_tests_only_those_and_a_choice_already_tried_falls_back_to_halves() {
        let mut batch = Batch::of(8, true);
        assert_eq!(batch.test(&[6], |_| Some(ids(&[6]))), None);
        assert_eq!(batch.candidate, ids(&[6]));
        assert_eq!(batch.test(&[6], |_| None), Some(Outcome::Settled { back: Some("6".into()), solo: vec![], line: ids(&[1, 2, 3, 4, 5, 7, 8]) }));
        let mut again = Batch::of(4, true);
        assert_eq!(again.test(&[3], |all| Some(all.to_vec())), None);
        assert_eq!(again.candidate, ids(&[1, 2]));
    }

    #[test]
    fn two_bad_entries_are_found_one_batch_after_the_other() {
        let mut batch = Batch::of(8, true);
        let Outcome::Settled { back, line, .. } = batch.run(&[3, 6], |_| None) else { unreachable!() };
        assert_eq!(back, Some("3".into()));
        assert_eq!(batch.landed, ids(&[1, 2]));
        assert_eq!(line, ids(&[4, 5, 6, 7, 8]));
    }

    #[test]
    fn an_empty_candidate_tests_nothing_and_what_was_set_aside_returns_to_the_line() {
        let decision = decide(&ids(&[2, 3]), &[], None, &[], None, true);
        assert_eq!(decision.outcome, Outcome::Settled { back: None, solo: vec![], line: ids(&[2, 3]) });
    }
}
