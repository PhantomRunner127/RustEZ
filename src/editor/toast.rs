
use std::cell::RefCell;

use three_d::egui::{self, Color32, RichText};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Ok,
    Info,
    Error,
}

impl Kind {
    fn icon(self) -> &'static str {
        match self {
            Kind::Ok => "✔",
            Kind::Info => "ℹ",
            Kind::Error => "⚠",
        }
    }
    fn color(self) -> Color32 {
        match self {
            Kind::Ok => Color32::from_rgb(90, 200, 110),
            Kind::Info => Color32::from_rgb(100, 170, 240),
            Kind::Error => Color32::from_rgb(235, 85, 75),
        }
    }
    fn lifetime(self) -> f64 {
        if self == Kind::Error { 8.0 } else { 3.5 }
    }
}

thread_local! {
    static QUEUE: RefCell<Vec<(String, Kind)>> = const { RefCell::new(Vec::new()) };
}

pub fn ok(text: impl Into<String>) {
    push(text.into(), Kind::Ok);
}

pub fn info(text: impl Into<String>) {
    push(text.into(), Kind::Info);
}

pub fn error(text: impl Into<String>) {
    push(text.into(), Kind::Error);
}

pub fn push(text: String, kind: Kind) {
    QUEUE.with(|q| q.borrow_mut().push((text, kind)));
}

struct Toast {
    text: String,
    kind: Kind,
    born: f64,
    count: u32,
}

#[derive(Default)]
pub struct Toasts {
    list: Vec<Toast>,
}

impl Toasts {
    fn update(&mut self, now: f64) {
        for (text, kind) in QUEUE.with(|q| std::mem::take(&mut *q.borrow_mut())) {
            if let Some(t) = self.list.last_mut().filter(|t| t.text == text && t.kind == kind) {
                t.count += 1;
                t.born = now;
            } else {
                self.list.push(Toast { text, kind, born: now, count: 1 });
            }
        }
        self.list.retain(|t| now - t.born < t.kind.lifetime());
        if self.list.len() > 5 {
            self.list.drain(..self.list.len() - 5);
        }
    }

    pub fn ui(&mut self, ctx: &egui::Context, area: egui::Rect) {
        let now = ctx.input(|i| i.time);
        self.update(now);
        if self.list.is_empty() || !area.is_positive() {
            return;
        }
        let mut dismiss = None;
        egui::Area::new(egui::Id::new("toasts"))
            .order(egui::Order::Foreground)
            .pivot(egui::Align2::RIGHT_BOTTOM)
            .fixed_pos(area.right_bottom() - egui::vec2(12.0, 34.0))
            .interactable(true)
            .show(ctx, |ui| {
                ui.with_layout(egui::Layout::top_down(egui::Align::Max), |ui| {
                    for (i, t) in self.list.iter().enumerate() {
                        let left = t.kind.lifetime() - (now - t.born);
                        let fade = ((left / 0.4).min((now - t.born) / 0.15)).clamp(0.0, 1.0) as f32;
                        ui.set_opacity(fade);
                        let frame = egui::Frame::popup(ui.style())
                            .fill(Color32::from_rgb(32, 34, 38))
                            .stroke(egui::Stroke::new(1.0f32, t.kind.color().gamma_multiply(0.7)))
                            .inner_margin(egui::Margin::symmetric(12, 8));
                        let r = frame
                            .show(ui, |ui| {
                                ui.set_max_width(420.0);
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(t.kind.icon()).color(t.kind.color()).strong());
                                    let mut text = t.text.clone();
                                    if t.count > 1 {
                                        text += &format!("  ×{}", t.count);
                                    }
                                    ui.add(egui::Label::new(RichText::new(text).color(Color32::from_gray(225))).wrap());
                                });
                            })
                            .response
                            .interact(egui::Sense::click())
                            .on_hover_text("Click to dismiss");
                        if r.clicked() {
                            dismiss = Some(i);
                        }
                        ui.add_space(6.0);
                    }
                });
            });
        if let Some(i) = dismiss {
            self.list.remove(i);
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeats_bump_and_old_ones_go() {
        let mut t = Toasts::default();
        ok("Saved a.ron");
        ok("Saved a.ron");
        error("Couldn't save b.ron");
        t.update(0.0);
        assert_eq!(t.list.len(), 2);
        assert_eq!(t.list[0].count, 2);
        t.update(5.0);
        assert_eq!(t.list.len(), 1);
        assert_eq!(t.list[0].kind, Kind::Error);
        t.update(20.0);
        assert!(t.list.is_empty());
    }
}
