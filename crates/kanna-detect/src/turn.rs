use crate::agents::Status;
use std::time::{Duration, Instant};

pub const GRACE: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Background {
    #[default]
    Unseen,
    None,
    Running,
    Exited,
    Ended(Instant),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Turn {
    worked: bool,
    told: bool,
    quiet: Option<(Instant, Status)>,
    background: Background,
}

impl Turn {
    pub fn underway() -> Turn {
        Turn { worked: true, ..Turn::default() }
    }

    pub fn told() -> Turn {
        Turn { told: true, ..Turn::default() }
    }

    pub fn unbegun(&self) -> bool {
        self.told
    }

    pub fn see(&mut self, status: Option<Status>, at: Instant) {
        match status {
            Some(Status::Working) => *self = Turn::underway(),
            Some(status) if self.worked => self.quiet = Some((self.quiet.map_or(at, |(since, _)| since), status)),
            _ => {
                self.quiet = None;
                self.background = Background::Unseen;
            }
        }
    }

    pub fn quiet(&self, now: Instant) -> bool {
        self.quiet.is_some_and(|(since, _)| since <= now)
    }

    pub fn to_look(&self, now: Instant) -> bool {
        self.quiet(now) && matches!(self.background, Background::Unseen | Background::Exited)
    }

    pub fn looked(&mut self, running: bool, at: Instant) -> bool {
        let before = self.background;
        self.background = match (running, before) {
            (true, _) => Background::Running,
            (false, Background::Running | Background::Exited) => Background::Ended(at),
            (false, Background::Unseen) => Background::None,
            (false, kept) => kept,
        };
        running && matches!(before, Background::Unseen | Background::None)
    }

    pub fn exited(&mut self) {
        if self.background == Background::Running {
            self.background = Background::Exited;
        }
    }

    pub fn waiting(&self) -> bool {
        matches!(self.background, Background::Running | Background::Exited)
    }

    pub fn ended(&self, now: Instant) -> Option<Status> {
        let free = match self.background {
            Background::Unseen | Background::None => true,
            Background::Running | Background::Exited => false,
            Background::Ended(at) => at + GRACE <= now,
        };
        self.quiet.filter(|(since, _)| *since <= now && free).map(|(_, status)| status)
    }

    pub fn due(&self) -> Option<Instant> {
        let (since, _) = self.quiet?;
        match self.background {
            Background::Unseen | Background::None => Some(since),
            Background::Running | Background::Exited => None,
            Background::Ended(at) => Some(since.max(at + GRACE)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_turn_ends_when_its_agent_reports_idle_or_blocked_after_working() {
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        let mut turn = Turn::default();
        turn.see(Some(Status::Idle), at(0));
        assert_eq!(turn.ended(at(5000)), None, "idle before any work is the agent starting");
        turn.see(Some(Status::Working), at(100));
        assert_eq!(turn.ended(at(5000)), None);
        turn.see(Some(Status::NeedsYou), at(200));
        assert_eq!(turn.ended(at(200)), Some(Status::NeedsYou), "blocked ends it at once");
        turn.see(Some(Status::Working), at(300));
        turn.see(Some(Status::Idle), at(400));
        assert_eq!(turn.due(), Some(at(400)));
        assert!(turn.to_look(at(400)));
        assert!(!turn.looked(false, at(400)), "nothing running");
        assert!(!turn.to_look(at(400)), "looked at once per turn's end");
        assert_eq!(turn.ended(at(400)), Some(Status::Idle));
        turn.see(None, at(500));
        assert_eq!(turn.ended(at(9000)), None, "no agent in the pane");
        let mut known = Turn::underway();
        known.see(Some(Status::Idle), at(0));
        assert_eq!(known.ended(at(0)), Some(Status::Idle), "an agent running when Kanna started has worked");
    }

    #[test]
    fn an_agent_told_what_to_do_is_unbegun_until_it_is_seen_working() {
        let t0 = Instant::now();
        let mut turn = Turn::told();
        assert!(turn.unbegun());
        turn.see(None, t0);
        assert!(turn.unbegun(), "no report yet");
        turn.see(Some(Status::Idle), t0);
        assert!(turn.unbegun(), "idle before any work is the agent starting");
        turn.see(Some(Status::Working), t0);
        assert!(!turn.unbegun());
        assert!(!Turn::default().unbegun(), "an agent told nothing owes no turn");
        assert!(!Turn::underway().unbegun());
    }

    #[test]
    fn a_turn_given_time_to_start_ends_only_once_that_time_is_up() {
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        let mut turn = Turn::underway();
        turn.see(Some(Status::Idle), at(5000));
        assert_eq!(turn.ended(at(4000)), None);
        assert_eq!(turn.ended(at(5000)), Some(Status::Idle));
        turn.see(Some(Status::Working), at(1000));
        assert_eq!(turn.ended(at(9000)), None, "it started on it");
    }

    #[test]
    fn background_work_holds_a_turns_end_until_it_exits_and_the_grace_passes() {
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        let mut turn = Turn::underway();
        turn.see(Some(Status::Idle), at(0));
        assert!(turn.to_look(at(0)), "its end is looked at once");
        assert!(turn.looked(true, at(0)), "the wait starts");
        assert!(!turn.to_look(at(1000)), "and isn't looked at again while what it found runs");
        assert!(turn.waiting());
        assert_eq!(turn.ended(at(60_000)), None, "no time limit while it runs");
        assert_eq!(turn.due(), None, "no deadline: the exit wakes it");
        turn.exited();
        assert!(turn.to_look(at(4000)), "the last exit has it looked at again");
        assert!(!turn.looked(true, at(4000)), "children left behind keep it waiting, without a new start");
        assert!(turn.waiting());
        turn.exited();
        assert_eq!(turn.ended(at(5000)), None, "not until the look again");
        turn.looked(false, at(5000));
        assert!(!turn.waiting());
        assert!(!turn.to_look(at(6000)));
        assert_eq!(turn.due(), Some(at(5000) + GRACE));
        assert_eq!(turn.ended(at(5000) + GRACE - Duration::from_millis(1)), None, "the grace");
        assert_eq!(turn.ended(at(5000) + GRACE), Some(Status::Idle));
        turn.looked(false, at(9000));
        assert_eq!(turn.due(), Some(at(5000) + GRACE), "a later look without work doesn't move it");
    }

    #[test]
    fn a_working_report_in_the_grace_cancels_the_stop() {
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        let mut turn = Turn::underway();
        turn.see(Some(Status::Idle), at(0));
        turn.looked(true, at(0));
        turn.exited();
        turn.looked(false, at(3000));
        turn.see(Some(Status::Working), at(3050));
        assert_eq!(turn.ended(at(3000) + GRACE), None, "the agent woke for it");
        turn.see(Some(Status::Idle), at(8000));
        assert!(turn.to_look(at(8000)), "a new turn's end is looked at afresh");
        assert_eq!(turn.ended(at(8000)), Some(Status::Idle), "its next turn ends at once with nothing running");
        let mut blocked = Turn::underway();
        blocked.see(Some(Status::NeedsYou), at(0));
        blocked.looked(true, at(0));
        assert_eq!(blocked.ended(at(9000)), None, "asking with work running waits too");
    }
}
