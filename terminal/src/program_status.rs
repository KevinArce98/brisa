// The Program Status Protocol (OSC 7501), revision 0.4: programs such as coding agents
// say whether they are working, waiting for the user or done.
// https://www.superlogical.com/rex/docs/build/program-status

use base64::Engine;

use crate::i18n::Language;

pub const OSC: &str = "7501;";
pub const SUPPORTED: &[u8] = b"\x1b]7501;?\x1b\\";

const REPORT_LIMIT: usize = 4096;
const FRAMING: usize = b"\x1b]7501;\x1b\\".len();
const KEY_LIMIT: usize = 16;
// Decoded; the specification also limits the base64 text, to the length these take.
const MESSAGE_LIMIT: usize = 2048;
const TITLE_LIMIT: usize = 192;
const APP_LIMIT: usize = 32;
const ID_LIMIT: usize = 128;
const ID_SEGMENT_LIMIT: usize = 32;
const ID_DEPTH_LIMIT: usize = 8;
const RECORD_LIMIT: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum State {
    Idle,
    Working,
    Done,
    Error,
    Blocked,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Permission,
    Question,
    Auth,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub state: State,
    pub kind: Option<Kind>,
    pub progress: Option<u8>,
    pub app: Option<String>,
    pub title: Option<String>,
    pub message: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    Report { id: String, record: Record },
    Clear { id: String },
    PromptStarted,
    Reset,
}

pub fn is_query(body: &str) -> bool {
    body.trim() == "?"
}

// The body comes after `OSC 7501 ;`. An empty id is the root record.
pub fn parse(body: &str) -> Option<Change> {
    if body.len() + FRAMING > REPORT_LIMIT {
        return None;
    }
    let (mut state, mut id, mut kind, mut progress, mut app, mut title, mut message) = (None, None, None, None, None, None, None);
    for pair in body.split(':') {
        let Some((key, value)) = pair.split_once('=') else { continue };
        let (key, value) = (key.trim(), value.trim());
        if key.len() > KEY_LIMIT {
            return None;
        }
        let known_value = |byte: u8| byte.is_ascii_alphanumeric() || b"_.,+/=-".contains(&byte);
        if key.is_empty() || !key.bytes().all(|byte| byte.is_ascii_lowercase()) || !value.bytes().all(known_value) {
            continue;
        }
        match key {
            "state" => state = Some(value),
            "id" if value.len() <= ID_LIMIT => id = Some(value),
            "kind" => kind = Some(value),
            "progress" => progress = Some(value),
            "app" if value.len() <= APP_LIMIT => app = Some(value),
            "title" => title = Some(decoded(value, TITLE_LIMIT)?),
            "msg" => message = Some(decoded(value, MESSAGE_LIMIT)?),
            "id" | "app" => return None,
            _ => {}
        }
    }
    let id = match id {
        Some(id) if valid_id(id) => id.to_string(),
        Some(_) => return None,
        None => String::new(),
    };
    let state = match state? {
        "idle" => State::Idle,
        "working" => State::Working,
        "done" => State::Done,
        "blocked" => State::Blocked,
        "error" => State::Error,
        "clear" => return Some(Change::Clear { id }),
        _ => return None,
    };
    let kind = match kind.filter(|_| state == State::Blocked) {
        Some("permission") => Some(Kind::Permission),
        Some("question") => Some(Kind::Question),
        Some("auth") => Some(Kind::Auth),
        _ => None,
    };
    let progress = progress
        .filter(|value| matches!(state, State::Working | State::Blocked) && value.bytes().all(|byte| byte.is_ascii_digit()))
        .and_then(|value| value.parse().ok())
        .filter(|percent| *percent <= 100);
    let app = app.filter(|app| valid_segment(app)).map(str::to_string);
    let filled = |text: Option<String>| text.filter(|text| !text.trim().is_empty());
    Some(Change::Report { id, record: Record { state, kind, progress, app, title: filled(title), message: filled(message) } })
}

fn decoded(value: &str, limit: usize) -> Option<String> {
    if value.len() > limit.div_ceil(3) * 4 {
        return None;
    }
    let text = String::from_utf8(crate::images::LENIENT_BASE64.decode(value).ok()?).ok()?;
    (text.len() <= limit && !text.chars().any(char::is_control)).then(|| crate::shell_stream::visible_text(&text, limit))
}

fn valid_segment(segment: &str) -> bool {
    (1..=ID_SEGMENT_LIMIT).contains(&segment.len()) && segment.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"_.+-".contains(&byte))
}

fn valid_id(id: &str) -> bool {
    id.split('/').count() <= ID_DEPTH_LIMIT && id.split('/').all(valid_segment)
}

fn is_under(id: &str, ancestor: &str) -> bool {
    ancestor.is_empty() || id == ancestor || id.strip_prefix(ancestor).is_some_and(|rest| rest.starts_with('/'))
}

// The records of one terminal, the one updated last at the end.
#[derive(Debug, Default)]
pub struct Records(Vec<(String, Record)>);

impl Records {
    // Returns the record when it starts waiting for the user, or waits for something else.
    pub fn apply(&mut self, change: Change) -> Option<Record> {
        match change {
            Change::Report { id, record } => {
                let known = self.0.iter().position(|(known, _)| *known == id);
                let previous = known.map(|index| self.0.remove(index).1);
                let waits = record.state == State::Blocked && previous.as_ref() != Some(&record);
                let waiting = waits.then(|| Record { app: self.app_of(&id, &record), ..record.clone() });
                if self.0.len() >= RECORD_LIMIT {
                    self.0.remove(0);
                }
                self.0.push((id, record));
                waiting
            }
            Change::Clear { id } => {
                self.0.retain(|(known, _)| !is_under(known, &id));
                None
            }
            Change::PromptStarted => {
                self.0.retain(|(_, record)| matches!(record.state, State::Done | State::Error));
                None
            }
            Change::Reset => {
                self.0.clear();
                None
            }
        }
    }

    fn app_of(&self, id: &str, record: &Record) -> Option<String> {
        let ancestors = id.rmatch_indices('/').map(|(end, _)| &id[..end]).chain((!id.is_empty()).then_some(""));
        let inherited = || ancestors.into_iter().find_map(|ancestor| self.0.iter().find(|(known, _)| known == ancestor)?.1.app.clone());
        record.app.clone().or_else(inherited)
    }

    // What matters most to the user: waiting, failed, done, working and then idle.
    pub fn summary(&self) -> Option<&Record> {
        self.0.iter().map(|(_, record)| record).max_by_key(|record| record.state)
    }
}

impl Record {
    pub fn describe(&self, language: Language) -> Option<String> {
        let text = match (self.state, self.kind) {
            (State::Blocked, Some(Kind::Permission)) => language.tr("Waiting for your approval"),
            (State::Blocked, Some(Kind::Question)) => language.tr("Waiting for your answer"),
            (State::Blocked, Some(Kind::Auth)) => language.tr("Waiting for you to sign in"),
            (State::Blocked, None) => language.tr("Waiting for you"),
            (State::Done, _) => language.tr("Done"),
            (State::Error, _) => language.tr("Failed"),
            (State::Idle | State::Working, _) => return None,
        };
        Some(text.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encoded(text: &str) -> String {
        base64::engine::general_purpose::STANDARD.encode(text)
    }

    fn report(body: &str) -> (String, Record) {
        match parse(body) {
            Some(Change::Report { id, record }) => (id, record),
            other => panic!("{body}: {other:?}"),
        }
    }

    fn records(bodies: &[&str]) -> Records {
        let mut records = Records::default();
        for body in bodies {
            records.apply(parse(body).unwrap());
        }
        records
    }

    fn states(records: &Records) -> Vec<(&str, State)> {
        records.0.iter().map(|(id, record)| (id.as_str(), record.state)).collect()
    }

    #[test]
    fn reports_follow_the_specification() {
        let message = encoded("Apply 3 to add, 1 to change, 0 to destroy?");
        let (id, record) = report(&format!("state=blocked:kind=permission:app=terraform:msg={message}"));
        assert_eq!(id, "");
        assert_eq!((record.state, record.kind), (State::Blocked, Some(Kind::Permission)));
        assert_eq!(record.app.as_deref(), Some("terraform"));
        assert_eq!(record.message.as_deref(), Some("Apply 3 to add, 1 to change, 0 to destroy?"));
        let (id, record) = report(" state = working : id = build/test : progress = 40 : later = x : broken : =y : KIND=auth");
        assert_eq!((id.as_str(), record.state, record.progress, record.kind), ("build/test", State::Working, Some(40), None));
        assert_eq!(report("state=idle:state=done:progress=10:kind=auth").1.state, State::Done);
        assert_eq!(report("state=done:progress=10").1.progress, None);
        assert_eq!(report("state=working:kind=auth").1.kind, None);
        for progress in ["101", "-1", "1.5", "999999999999", ""] {
            assert_eq!(report(&format!("state=working:progress={progress}")).1.progress, None, "{progress}");
        }
        assert_eq!(report("state=idle:app=a/b").1.app, None);
        assert_eq!(report(&format!("state=done:msg={}", encoded("ñandú").trim_end_matches('='))).1.message.as_deref(), Some("ñandú"));
        assert_eq!(parse("state=clear:id=a/b"), Some(Change::Clear { id: "a/b".into() }));
        assert!(is_query("?") && !is_query("state=?"));
    }

    #[test]
    fn reports_that_break_a_rule_are_ignored_whole() {
        let long = |length: usize| "a".repeat(length);
        for body in [
            String::new(),
            "app=x".into(),
            "state=paused".into(),
            "state=idle:id=".into(),
            "state=idle:id=a//b".into(),
            format!("state=idle:id={}", long(33)),
            format!("state=idle:id={}", ["a"; 9].join("/")),
            format!("state=idle:app={}", long(33)),
            format!("state=idle:{}=x", long(17)),
            "state=idle:msg=a".into(),
            format!("state=idle:msg={}", encoded("two\nlines")),
            format!("state=idle:title={}", encoded("\u{9b}31m")),
            format!("state=idle:msg={}", encoded(&long(2049))),
            format!("state=idle:title={}", encoded(&long(193))),
            format!("state=idle:{}", "x=y:".repeat(1100)),
        ] {
            assert_eq!(parse(&body), None, "{body}");
        }
        assert!(parse(&format!("state=idle:msg={}:title={}", encoded(&long(2048)), encoded(&long(192)))).is_some());
        // Only the pair is skipped when its value has a byte outside the set.
        assert_eq!(report("state=idle:id=a b:msg=%%%%").0, "");
        assert_eq!(report(&format!("state=idle:msg={}", encoded("safe\u{202e}txt"))).1.message.as_deref(), Some("safetxt"));
    }

    #[test]
    fn clearing_removes_a_record_and_the_ones_beneath_it() {
        let mut all = records(&["state=working", "state=working:id=a", "state=done:id=a/b", "state=idle:id=ab"]);
        all.apply(parse("state=clear:id=a").unwrap());
        assert_eq!(states(&all), [("", State::Working), ("ab", State::Idle)]);
        all.apply(parse("state=clear").unwrap());
        assert!(all.summary().is_none());
    }

    #[test]
    fn a_new_prompt_keeps_only_results() {
        let mut all = records(&["state=working", "state=blocked:id=a", "state=done:id=b", "state=error:id=c", "state=idle:id=d"]);
        all.apply(Change::PromptStarted);
        assert_eq!(states(&all), [("b", State::Done), ("c", State::Error)]);
        all.apply(Change::Reset);
        assert!(all.summary().is_none());
    }

    #[test]
    fn the_summary_puts_what_needs_the_user_first() {
        let summary = |bodies: &[&str]| records(bodies).summary().map(|record| record.state);
        assert_eq!(summary(&["state=blocked:id=a", "state=error:id=b", "state=working"]), Some(State::Blocked));
        assert_eq!(summary(&["state=done:id=a", "state=error:id=b", "state=working"]), Some(State::Error));
        assert_eq!(summary(&["state=done:id=a", "state=working"]), Some(State::Done));
        assert_eq!(summary(&["state=blocked", "state=working"]), Some(State::Working));
        assert_eq!(summary(&[]), None);
    }

    #[test]
    fn only_a_new_wait_is_reported_and_it_names_its_program() {
        let mut all = records(&["state=working:app=deploy"]);
        let wait = format!("state=blocked:id=eu/west:kind=question:msg={}", encoded("Deploy?"));
        let waiting = all.apply(parse(&wait).unwrap()).unwrap();
        assert_eq!((waiting.app.as_deref(), waiting.message.as_deref()), (Some("deploy"), Some("Deploy?")));
        assert_eq!(all.apply(parse(&wait).unwrap()), None);
        assert!(all.apply(parse("state=blocked:id=eu/west:kind=auth").unwrap()).is_some());
        assert_eq!(all.apply(parse("state=working:id=eu/west").unwrap()), None);
        assert!(all.apply(parse(&wait).unwrap()).is_some());
    }

    #[test]
    fn the_oldest_record_makes_room_for_a_new_one() {
        let mut all = Records::default();
        for number in 0..RECORD_LIMIT {
            all.apply(parse(&format!("state=idle:id=r{number}")).unwrap());
        }
        all.apply(parse("state=working:id=r0").unwrap());
        all.apply(parse("state=working:id=new").unwrap());
        assert_eq!(all.0.len(), RECORD_LIMIT);
        assert!(all.0.iter().any(|(id, _)| id == "r0") && !all.0.iter().any(|(id, _)| id == "r1"));
    }
}
