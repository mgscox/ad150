use serde_json::Value;
use std::sync::Mutex;

/// Where the app reports what it did. Request events name hosts, so they are
/// off unless asked for (PRD S6).
#[derive(Clone, Copy, Default)]
pub struct Events {
    pub requests: bool,
    /// Also keeps what is not about requests, for a program that cannot read the output.
    pub kept: Option<&'static Kept>,
}

/// The last few events, until they are taken.
pub struct Kept(Mutex<Vec<Value>>);

impl Kept {
    const MOST: usize = 50;

    pub const fn new() -> Self {
        Self(Mutex::new(Vec::new()))
    }

    pub fn take(&self) -> Vec<Value> {
        std::mem::take(&mut self.0.lock().unwrap())
    }
}

impl Default for Kept {
    fn default() -> Self {
        Self::new()
    }
}

impl Events {
    pub fn lifecycle(&self, event: Value) {
        println!("{event}");
        if let Some(kept) = self.kept {
            let mut events = kept.0.lock().unwrap();
            if events.len() == Kept::MOST {
                events.remove(0);
            }
            events.push(event);
        }
    }

    pub fn request(&self, event: impl FnOnce() -> Value) {
        if self.requests {
            println!("{}", event());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn keeps_the_last_few_events_and_never_requests() {
        static KEPT: Kept = Kept::new();
        let events = Events { requests: true, kept: Some(&KEPT) };
        events.request(|| json!({"event": "request", "host": "site.test"}));
        assert!(KEPT.take().is_empty());
        for number in 0..60 {
            events.lifecycle(json!(number));
        }
        let taken = KEPT.take();
        assert_eq!((taken.len(), &taken[0]), (Kept::MOST, &json!(10)));
        assert!(KEPT.take().is_empty());
    }
}
