use serde_json::{json, Value};

pub const CONNECTING_LIMIT_MS: u64 = 20_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Path {
    Lan,
    Net,
    Relay,
}

impl Path {
    pub fn word(self) -> &'static str {
        match self {
            Path::Lan => "lan",
            Path::Net => "net",
            Path::Relay => "relay",
        }
    }

    pub fn parse(word: &str) -> Option<Path> {
        match word {
            "lan" => Some(Path::Lan),
            "net" => Some(Path::Net),
            "relay" => Some(Path::Relay),
            _ => None,
        }
    }

    pub fn of(path: &Value) -> Option<Path> {
        match (path["path"].as_str(), path["lan"].as_bool()) {
            (Some("direct"), Some(true)) => Some(Path::Lan),
            (Some("direct"), _) => Some(Path::Net),
            (Some("relay"), _) => Some(Path::Relay),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    NoNetwork,
    Unreachable,
    TimedOut,
}

impl Why {
    pub fn word(self) -> &'static str {
        match self {
            Why::NoNetwork => "no_network",
            Why::Unreachable => "unreachable",
            Why::TimedOut => "timed_out",
        }
    }

    fn parse(word: &str) -> Option<Why> {
        match word {
            "no_network" => Some(Why::NoNetwork),
            "unreachable" => Some(Why::Unreachable),
            "timed_out" => Some(Why::TimedOut),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Connected { path: Path, since: u64 },
    Connecting { since: u64, until: u64 },
    Offline { why: Why, since: u64 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Dial { at: u64 },
    Retry { at: u64 },
    Answered { at: u64, path: Path },
    Failed { at: u64 },
    Tick { at: u64 },
    NetworkDown { at: u64 },
    NetworkUp { at: u64 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LinkState {
    pub state: State,
    pub seen: Option<u64>,
}

impl LinkState {
    pub fn start(at: u64, seen: Option<u64>) -> LinkState {
        LinkState { state: connecting(at), seen }
    }

    pub fn step(self, event: Event) -> LinkState {
        let LinkState { state, seen } = self;
        let state = match (state, event) {
            (_, Event::Answered { at, path }) => {
                let since = match state {
                    State::Connected { since, .. } => since,
                    _ => at,
                };
                return LinkState { state: State::Connected { path, since }, seen: Some(at) };
            }
            (_, Event::NetworkDown { at }) => match state {
                State::Offline { why: Why::NoNetwork, .. } => state,
                _ => State::Offline { why: Why::NoNetwork, since: at },
            },
            (State::Connecting { .. }, Event::Dial { .. } | Event::Retry { .. } | Event::NetworkUp { .. }) => state,
            (State::Connected { .. }, Event::NetworkUp { .. }) => state,
            (State::Offline { why: Why::NoNetwork, .. }, Event::Dial { .. } | Event::Retry { .. }) => state,
            (State::Offline { .. }, Event::Retry { .. }) => state,
            (_, Event::Dial { at } | Event::Retry { at } | Event::NetworkUp { at }) => connecting(at),
            (State::Connecting { .. } | State::Connected { .. }, Event::Failed { at }) => State::Offline { why: Why::Unreachable, since: at },
            (State::Offline { .. }, Event::Failed { .. }) => state,
            (State::Connecting { until, .. }, Event::Tick { at }) if at >= until => State::Offline { why: Why::TimedOut, since: until },
            (_, Event::Tick { .. }) => state,
        };
        LinkState { state, seen }
    }

    pub fn connected(&self) -> bool {
        matches!(self.state, State::Connected { .. })
    }

    pub fn connecting(&self) -> bool {
        matches!(self.state, State::Connecting { .. })
    }

    pub fn offline(&self) -> bool {
        matches!(self.state, State::Offline { .. })
    }

    pub fn to_json(&self) -> Value {
        let mut value = match self.state {
            State::Connected { path, since } => json!({ "state": "connected", "path": path.word(), "since": since }),
            State::Connecting { since, until } => json!({ "state": "connecting", "since": since, "until": until }),
            State::Offline { why, since } => json!({ "state": "offline", "why": why.word(), "since": since }),
        };
        value["seen"] = self.seen.map_or(Value::Null, Value::from);
        value
    }

    pub fn from_json(value: &Value) -> Option<LinkState> {
        let since = value["since"].as_u64()?;
        let state = match value["state"].as_str()? {
            "connected" => State::Connected { path: Path::parse(value["path"].as_str()?)?, since },
            "connecting" => State::Connecting { since, until: value["until"].as_u64()? },
            "offline" => State::Offline { why: Why::parse(value["why"].as_str()?)?, since },
            _ => return None,
        };
        Some(LinkState { state, seen: value["seen"].as_u64() })
    }
}

impl Event {
    pub fn from_json(value: &Value) -> Option<Event> {
        let at = value["at"].as_u64()?;
        Some(match value["event"].as_str()? {
            "dial" => Event::Dial { at },
            "retry" => Event::Retry { at },
            "answered" => Event::Answered { at, path: Path::parse(value["path"].as_str()?)? },
            "failed" => Event::Failed { at },
            "tick" => Event::Tick { at },
            "network_down" => Event::NetworkDown { at },
            "network_up" => Event::NetworkUp { at },
            _ => return None,
        })
    }
}

fn connecting(at: u64) -> State {
    State::Connecting { since: at, until: at + CONNECTING_LIMIT_MS }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(state: State) -> LinkState {
        LinkState { state, seen: Some(100) }
    }

    const LIVE: State = State::Connected { path: Path::Lan, since: 50 };

    #[test]
    fn a_launch_is_connecting_not_offline() {
        let start = LinkState::start(1_000, Some(100));
        assert_eq!(start.state, State::Connecting { since: 1_000, until: 1_000 + CONNECTING_LIMIT_MS });
        assert_eq!(start.seen, Some(100));
    }

    #[test]
    fn a_resume_is_connecting_until_the_dial_answers() {
        let resumed = link(LIVE).step(Event::Dial { at: 1_000 });
        assert!(resumed.connecting());
        let back = resumed.step(Event::Tick { at: 5_000 }).step(Event::Answered { at: 6_000, path: Path::Relay });
        assert_eq!(back.state, State::Connected { path: Path::Relay, since: 6_000 });
        assert_eq!(back.seen, Some(6_000));
    }

    #[test]
    fn a_dial_that_fails_says_offline_with_last_seen() {
        let failed = link(LIVE).step(Event::Dial { at: 1_000 }).step(Event::Failed { at: 11_000 });
        assert_eq!(failed.state, State::Offline { why: Why::Unreachable, since: 11_000 });
        assert_eq!(failed.seen, Some(100));
    }

    #[test]
    fn a_dial_that_hangs_times_out_at_the_limit() {
        let dialing = link(LIVE).step(Event::Dial { at: 1_000 });
        let until = 1_000 + CONNECTING_LIMIT_MS;
        assert!(dialing.step(Event::Tick { at: until - 1 }).connecting());
        assert_eq!(dialing.step(Event::Tick { at: until + 400 }).state, State::Offline { why: Why::TimedOut, since: until });
    }

    #[test]
    fn a_redial_while_connecting_keeps_the_deadline() {
        let dialing = link(LIVE).step(Event::Dial { at: 1_000 });
        let again = dialing.step(Event::Dial { at: 4_000 }).step(Event::Retry { at: 7_000 }).step(Event::NetworkUp { at: 8_000 });
        assert_eq!(again.state, dialing.state);
    }

    #[test]
    fn background_retries_while_offline_stay_offline() {
        let down = link(State::Offline { why: Why::Unreachable, since: 9 });
        assert_eq!(down.step(Event::Retry { at: 20 }).state, down.state);
        assert_eq!(down.step(Event::Failed { at: 30 }).state, down.state);
        assert!(down.step(Event::Answered { at: 40, path: Path::Lan }).connected());
    }

    #[test]
    fn a_dial_from_offline_is_connecting_again() {
        let down = link(State::Offline { why: Why::TimedOut, since: 9 });
        assert!(down.step(Event::Dial { at: 20 }).connecting());
    }

    #[test]
    fn no_network_is_offline_at_once_and_a_dial_does_not_hide_it() {
        let down = link(LIVE).step(Event::NetworkDown { at: 10 });
        assert_eq!(down.state, State::Offline { why: Why::NoNetwork, since: 10 });
        assert_eq!(down.step(Event::Dial { at: 11 }).state, down.state);
        assert_eq!(down.step(Event::Retry { at: 12 }).state, down.state);
        assert_eq!(down.step(Event::NetworkDown { at: 13 }).state, down.state);
        assert!(down.step(Event::NetworkUp { at: 14 }).connecting());
    }

    #[test]
    fn network_up_leaves_a_live_link_alone() {
        assert_eq!(link(LIVE).step(Event::NetworkUp { at: 10 }).state, LIVE);
    }

    #[test]
    fn a_new_path_keeps_connected_since() {
        let moved = link(LIVE).step(Event::Answered { at: 70, path: Path::Relay });
        assert_eq!(moved.state, State::Connected { path: Path::Relay, since: 50 });
        assert_eq!(moved.seen, Some(70));
    }

    #[test]
    fn a_tick_does_nothing_but_time_out() {
        assert_eq!(link(LIVE).step(Event::Tick { at: u64::MAX }).state, LIVE);
        let down = link(State::Offline { why: Why::Unreachable, since: 9 });
        assert_eq!(down.step(Event::Tick { at: u64::MAX }).state, down.state);
    }

    #[test]
    fn it_round_trips_through_json() {
        for state in [LIVE, State::Connecting { since: 1, until: 2 }, State::Offline { why: Why::NoNetwork, since: 3 }] {
            for seen in [None, Some(7)] {
                let held = LinkState { state, seen };
                assert_eq!(LinkState::from_json(&held.to_json()), Some(held));
            }
        }
        assert_eq!(Event::from_json(&json!({ "event": "answered", "at": 5, "path": "net" })), Some(Event::Answered { at: 5, path: Path::Net }));
        assert_eq!(Event::from_json(&json!({ "event": "nope", "at": 5 })), None);
    }

    #[test]
    fn a_path_reads_from_the_clients_report() {
        assert_eq!(Path::of(&json!({ "path": "direct", "lan": true })), Some(Path::Lan));
        assert_eq!(Path::of(&json!({ "path": "direct", "lan": false })), Some(Path::Net));
        assert_eq!(Path::of(&json!({ "path": "relay" })), Some(Path::Relay));
        assert_eq!(Path::of(&Value::Null), None);
    }
}
