//! Tracks how many Claude sessions are working, how many sub-agents are in
//! flight, and how many finished sessions are waiting for you to look.
//!
//! Pure bookkeeping with no Tauri types so it can be unit tested. Time is passed
//! in by the caller.

use std::collections::HashMap;
use std::time::{Duration, Instant};

/// A session that has been silent this long is no longer "working" (its Stop
/// hook never arrived: crash, closed terminal) and its agents are dropped.
const STALE_WORKING: Duration = Duration::from_secs(600);
/// An agent that has been in flight this long without its end event is dropped.
const STALE_AGENT: Duration = Duration::from_secs(30 * 60);
/// "Ready for review" flags expire like the review state itself.
const STALE_REVIEW: Duration = Duration::from_secs(900);
/// Idle sessions are forgotten after this.
const FORGET: Duration = Duration::from_secs(3600);

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Counts {
    /// Sub-agents currently running (Task / Agent tool calls in flight).
    pub agents: u32,
    /// Sessions currently working on a reply.
    pub working: u32,
    /// Sessions that finished and have not been looked at yet.
    pub review: u32,
}

struct Session {
    last: Instant,
    working: bool,
    review: bool,
    review_at: Option<Instant>,
    agents: HashMap<String, Instant>,
}

impl Session {
    fn new(now: Instant) -> Self {
        Self {
            last: now,
            working: false,
            review: false,
            review_at: None,
            agents: HashMap::new(),
        }
    }
}

/// What the hook / watchers tell us about one event.
#[derive(Default, Clone, Copy)]
pub struct Event<'a> {
    pub source: &'a str,
    pub state: &'a str,
    /// Claude Code session id. Chat events use the fixed id "chat".
    pub session: Option<&'a str>,
    /// Claude Code hook event name (`PreToolUse`, `Stop`, ...).
    pub event: Option<&'a str>,
    pub tool: Option<&'a str>,
    pub tool_use_id: Option<&'a str>,
}

#[derive(Default)]
pub struct Tracker {
    sessions: HashMap<String, Session>,
    anon: u64,
}

fn is_agent_tool(tool: Option<&str>) -> bool {
    matches!(tool, Some("Task") | Some("Agent"))
}

impl Tracker {
    /// Record an event. Returns true when it ended a sub-agent.
    pub fn record(&mut self, ev: Event, now: Instant) -> bool {
        let sid = match (ev.session, ev.source) {
            (Some(s), _) if !s.is_empty() => s.to_string(),
            (_, "chat") => "chat".to_string(),
            _ => return false,
        };
        if ev.event == Some("SessionEnd") || (ev.source == "chat" && ev.state == "idle") {
            self.sessions.remove(&sid);
            return false;
        }
        let anon = &mut self.anon;
        let s = self
            .sessions
            .entry(sid)
            .or_insert_with(|| Session::new(now));
        s.last = now;

        let mut agent_ended = false;
        if is_agent_tool(ev.tool) {
            match ev.event {
                Some("PreToolUse") => {
                    let id = ev.tool_use_id.map(String::from).unwrap_or_else(|| {
                        *anon += 1;
                        format!("anon-{anon}")
                    });
                    s.agents.insert(id, now);
                }
                Some("PostToolUse") | Some("PostToolUseFailure") => {
                    let removed = match ev.tool_use_id {
                        Some(id) => s.agents.remove(id).is_some(),
                        None => {
                            // No id: drop the oldest.
                            let oldest = s
                                .agents
                                .iter()
                                .min_by_key(|(_, t)| **t)
                                .map(|(k, _)| k.clone());
                            oldest.and_then(|k| s.agents.remove(&k)).is_some()
                        }
                    };
                    agent_ended = removed;
                }
                _ => {}
            }
        }

        match (ev.state, ev.event) {
            ("review", _) => {
                s.working = false;
                s.review = true;
                s.review_at = Some(now);
                s.agents.clear();
            }
            ("error", Some("StopFailure")) => {
                s.working = false;
                s.agents.clear();
            }
            _ => {
                s.working = true;
                s.review = false;
            }
        }
        agent_ended
    }

    /// The user looked: nothing is waiting for review any more.
    pub fn ack(&mut self) {
        for s in self.sessions.values_mut() {
            s.review = false;
        }
    }

    /// Drop stale data. Returns true if anything changed.
    pub fn prune(&mut self, now: Instant) -> bool {
        let before = self.counts();
        let n = self.sessions.len();
        for s in self.sessions.values_mut() {
            if now.duration_since(s.last) > STALE_WORKING {
                s.working = false;
                s.agents.clear();
            }
            s.agents
                .retain(|_, t| now.duration_since(*t) <= STALE_AGENT);
            if s.review
                && s.review_at
                    .is_some_and(|t| now.duration_since(t) > STALE_REVIEW)
            {
                s.review = false;
            }
        }
        self.sessions
            .retain(|_, s| s.working || s.review || now.duration_since(s.last) <= FORGET);
        before != self.counts() || n != self.sessions.len()
    }

    pub fn counts(&self) -> Counts {
        let mut c = Counts::default();
        for s in self.sessions.values() {
            c.agents += s.agents.len() as u32;
            c.working += s.working as u32;
            c.review += s.review as u32;
        }
        c
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev<'a>(
        session: &'a str,
        event: &'a str,
        state: &'a str,
        tool: Option<&'a str>,
        id: Option<&'a str>,
    ) -> Event<'a> {
        Event {
            source: "code",
            state,
            session: Some(session),
            event: Some(event),
            tool,
            tool_use_id: id,
        }
    }

    #[test]
    fn counts_parallel_agents() {
        let t0 = Instant::now();
        let mut t = Tracker::default();
        t.record(ev("a", "UserPromptSubmit", "thinking", None, None), t0);
        for id in ["t1", "t2", "t3"] {
            t.record(
                ev("a", "PreToolUse", "delegating", Some("Task"), Some(id)),
                t0,
            );
        }
        assert_eq!(
            t.counts(),
            Counts {
                agents: 3,
                working: 1,
                review: 0
            }
        );
        let ended = t.record(
            ev("a", "PostToolUse", "thinking", Some("Task"), Some("t2")),
            t0,
        );
        assert!(ended);
        assert_eq!(t.counts().agents, 2);
        // A repeated end event for the same agent is harmless.
        assert!(!t.record(
            ev("a", "PostToolUse", "thinking", Some("Task"), Some("t2")),
            t0
        ));
        assert_eq!(t.counts().agents, 2);
    }

    #[test]
    fn non_agent_tools_are_not_agents() {
        let mut t = Tracker::default();
        let n = Instant::now();
        t.record(ev("a", "PreToolUse", "reading", Some("Read"), Some("x")), n);
        assert_eq!(t.counts().agents, 0);
        assert_eq!(t.counts().working, 1);
    }

    #[test]
    fn stop_ends_work_clears_agents_and_flags_review() {
        let n = Instant::now();
        let mut t = Tracker::default();
        t.record(
            ev("a", "PreToolUse", "delegating", Some("Agent"), Some("t1")),
            n,
        );
        t.record(ev("a", "Stop", "review", None, None), n);
        assert_eq!(
            t.counts(),
            Counts {
                agents: 0,
                working: 0,
                review: 1
            }
        );
        // New work in the same session clears the review flag.
        t.record(ev("a", "UserPromptSubmit", "thinking", None, None), n);
        assert_eq!(
            t.counts(),
            Counts {
                agents: 0,
                working: 1,
                review: 0
            }
        );
    }

    #[test]
    fn several_sessions_and_ack() {
        let n = Instant::now();
        let mut t = Tracker::default();
        t.record(ev("a", "UserPromptSubmit", "thinking", None, None), n);
        t.record(ev("b", "UserPromptSubmit", "thinking", None, None), n);
        t.record(ev("b", "Stop", "review", None, None), n);
        assert_eq!(
            t.counts(),
            Counts {
                agents: 0,
                working: 1,
                review: 1
            }
        );
        t.ack();
        assert_eq!(t.counts().review, 0);
    }

    #[test]
    fn session_end_forgets_the_session() {
        let n = Instant::now();
        let mut t = Tracker::default();
        t.record(ev("a", "UserPromptSubmit", "thinking", None, None), n);
        t.record(ev("a", "SessionEnd", "idle", None, None), n);
        assert_eq!(t.counts(), Counts::default());
    }

    #[test]
    fn events_without_a_session_are_ignored_but_chat_is_tracked() {
        let n = Instant::now();
        let mut t = Tracker::default();
        t.record(
            Event {
                source: "code",
                state: "coding",
                ..Default::default()
            },
            n,
        );
        assert_eq!(t.counts(), Counts::default());
        t.record(
            Event {
                source: "chat",
                state: "thinking",
                ..Default::default()
            },
            n,
        );
        assert_eq!(t.counts().working, 1);
        t.record(
            Event {
                source: "chat",
                state: "review",
                ..Default::default()
            },
            n,
        );
        assert_eq!(
            t.counts(),
            Counts {
                agents: 0,
                working: 0,
                review: 1
            }
        );
        t.record(
            Event {
                source: "chat",
                state: "idle",
                ..Default::default()
            },
            n,
        );
        assert_eq!(t.counts(), Counts::default());
    }

    #[test]
    fn silent_sessions_and_old_agents_expire() {
        let n = Instant::now();
        let mut t = Tracker::default();
        t.record(
            ev("a", "PreToolUse", "delegating", Some("Task"), Some("t1")),
            n,
        );
        assert!(!t.prune(n + Duration::from_secs(60)));
        assert!(t.prune(n + Duration::from_secs(601)));
        assert_eq!(t.counts(), Counts::default());
    }

    #[test]
    fn failure_keeps_session_working_but_stop_failure_ends_it() {
        let n = Instant::now();
        let mut t = Tracker::default();
        t.record(
            ev("a", "PostToolUseFailure", "error", Some("Bash"), None),
            n,
        );
        assert_eq!(t.counts().working, 1);
        t.record(ev("a", "StopFailure", "error", None, None), n);
        assert_eq!(t.counts().working, 0);
    }
}
