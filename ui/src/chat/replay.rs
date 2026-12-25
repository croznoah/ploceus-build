//! A chat played back for the tour: what is asked is typed and sent, and what the agent would
//! answer comes as the events it answers with. No agent runs.

use super::*;

impl ChatState {
    pub(crate) fn for_replay() -> Self {
        Self::new(true)
    }

    /// What is in the box, not sent yet.
    pub(crate) fn drafted(&mut self) -> &mut String {
        &mut self.text
    }

    pub(crate) fn replay_send(&mut self, design: u32, now: f64) {
        let text = std::mem::take(&mut self.text);
        self.send(design, text, now, None);
        if let Some(r) = &mut self.run {
            r.live = true;
            self.live.insert((design, r.thread), Default::default());
        }
    }

    /// One of the agent's events, in the chat of `design` that is shown.
    pub(crate) fn replay(&mut self, design: u32, event: serde_json::Value, now: f64) {
        if let Some(thread) = self.design(design).current {
            self.apply((design, thread), event, now);
        }
    }
}
