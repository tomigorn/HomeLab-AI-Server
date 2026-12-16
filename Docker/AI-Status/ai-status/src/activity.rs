use serde::Serialize;

/// Presence of open tabs, without any id: a counter and the time of the last /ai-status poll.
#[derive(Default)]
pub struct Activity {
    polls: u64,
    last: Option<u64>,
}

#[derive(Serialize, Debug, PartialEq, Default)]
pub struct ActivityOut {
    pub status_polls: u64,
    pub last_poll_age_s: Option<u64>,
}

impl Activity {
    pub fn record(&mut self, now: u64) {
        self.polls += 1;
        self.last = Some(now);
    }

    pub fn out(&self, now: u64) -> ActivityOut {
        ActivityOut { status_polls: self.polls, last_poll_age_s: self.last.map(|t| now.saturating_sub(t)) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_poll_yet() {
        assert_eq!(Activity::default().out(100), ActivityOut { status_polls: 0, last_poll_age_s: None });
    }

    #[test]
    fn counts_polls_and_ages_the_last() {
        let mut a = Activity::default();
        a.record(100);
        a.record(105);
        assert_eq!(a.out(112), ActivityOut { status_polls: 2, last_poll_age_s: Some(7) });
    }

    #[test]
    fn clock_going_back_never_underflows() {
        let mut a = Activity::default();
        a.record(100);
        assert_eq!(a.out(90).last_poll_age_s, Some(0));
    }

    #[test]
    fn json_holds_only_the_two_numbers() {
        let mut a = Activity::default();
        a.record(1);
        assert_eq!(serde_json::to_string(&a.out(3)).unwrap(), r#"{"status_polls":1,"last_poll_age_s":2}"#);
    }
}
