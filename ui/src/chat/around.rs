//! The card round the cards of a chat: those in a row share one, and one by itself has its own.

use super::*;

/// How round a card in the chat is.
pub(super) const ROUND: f32 = 16.0;
/// Between it and the cards on it, and between those.
pub(super) const PAD: f32 = 5.0;

/// What remembers when an entry of the chat appeared, if it is a card.
pub(super) fn card(items: &[Item], s: &Seg) -> Option<String> {
    let Seg::Item(i) = s else { return None };
    match &items[*i] {
        Item::Shown { id, .. } => Some(format!("v-{id}")),
        Item::Found { id, .. } => Some(format!("f-{id}")),
        Item::Notice { id, error: true, .. } => Some(format!("n-{id}")),
        _ => None,
    }
}

/// One while the cards on it are laid out. It is drawn behind them, once it is known how tall they are.
pub(super) struct Around {
    shape: egui::layers::ShapeIdx,
    at: Pos2,
    w: f32,
    /// How much of its edge there is.
    pad: f32,
    /// Where the last card ends, and how far down it has come so far: it grows to hold a new one.
    low: f32,
    drawn: f32,
    /// When its first card appeared.
    born: Option<f64>,
}

impl Around {
    /// `k`: how far it has come out of what is in its place (a pill that opens).
    pub fn new(ui: &Ui, at: Pos2, w: f32, k: f32) -> Around {
        Around { shape: ui.painter().add(egui::Shape::Noop), at, w, pad: PAD * k, low: at.y, drawn: at.y, born: None }
    }

    /// Where the next card goes and how wide it is. `here`: how much of it there is, as it comes or goes.
    pub fn next(&self, here: f32) -> (Pos2, f32) {
        (pos2(self.at.x + self.pad, self.low + self.pad * here), self.w - 2.0 * self.pad)
    }

    /// The card that went there is `h` tall, and appeared at `born`.
    pub fn took(&mut self, ui: &Ui, h: f32, here: f32, born: f64) {
        let first = *self.born.get_or_insert(born);
        let grown = if born > first { played(ui.ctx(), born, 0.35, EASE).clamp(0.0, 1.0) } else { 1.0 };
        let step = self.pad * here + h;
        self.low += step;
        self.drawn += step * grown;
    }

    /// Draw it, `here` of it. Returns where it ends.
    pub fn close(self, ui: &Ui, here: f32) -> f32 {
        let q = self.born.map_or(1.0, |b| played(ui.ctx(), b, 0.35, EASE)).clamp(0.0, 1.0);
        let end = self.pad * here;
        // (It rises in with its first card.)
        let r = Rect::from_min_max(self.at, pos2(self.at.x + self.w, self.drawn + end)).translate(vec2(0.0, 6.0 * (1.0 - q)));
        let line = Stroke::new(1.0, alpha(theme(ui.ctx()).line2, q * here));
        ui.painter().set(self.shape, egui::epaint::RectShape::stroke(r, cr(ROUND + self.pad), line, StrokeKind::Inside));
        self.low + end
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cards_in_a_row_share_the_card_round_them() {
        let _ = egui::Context::default().run_ui(Default::default(), |ui| {
            let mut a = Around::new(ui, pos2(10.0, 100.0), 300.0, 1.0);
            assert_eq!(a.next(1.0), (pos2(10.0 + PAD, 100.0 + PAD), 300.0 - 2.0 * PAD));
            a.took(ui, 40.0, 1.0, 0.0);
            assert_eq!(a.next(1.0).0.y, 140.0 + 2.0 * PAD);
            a.took(ui, 60.0, 1.0, 0.0);
            assert_eq!(a.close(ui, 1.0), 200.0 + 3.0 * PAD);
        });
    }
}
