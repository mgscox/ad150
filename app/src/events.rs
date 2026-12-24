use serde_json::Value;

/// Where the app reports what it did. Request events name hosts, so they are
/// off unless asked for (PRD S6).
#[derive(Clone, Copy)]
pub struct Events {
    pub requests: bool,
}

impl Events {
    pub fn lifecycle(&self, event: Value) {
        println!("{event}");
    }

    pub fn request(&self, event: impl FnOnce() -> Value) {
        if self.requests {
            println!("{}", event());
        }
    }
}
