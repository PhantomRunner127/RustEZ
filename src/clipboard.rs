
use three_d::egui;

pub fn begin(ctx: &egui::Context) {
    if !ctx.egui_wants_keyboard_input() {
        return;
    }
    let (copy, cut, paste) = ctx.input(|i| {
        let ctrl = i.modifiers.command;
        let already = |f: fn(&egui::Event) -> bool| i.events.iter().any(f);
        (
            ctrl && i.key_pressed(egui::Key::C) && !already(|e| matches!(e, egui::Event::Copy)),
            ctrl && i.key_pressed(egui::Key::X) && !already(|e| matches!(e, egui::Event::Cut)),
            ((ctrl && i.key_pressed(egui::Key::V)) || (i.modifiers.shift && i.key_pressed(egui::Key::Insert)))
                && !already(|e| matches!(e, egui::Event::Paste(_))),
        )
    });
    let text = if paste { get_text() } else { None };
    if copy || cut || text.is_some() {
        ctx.input_mut(|i| {
            if copy {
                i.events.push(egui::Event::Copy);
            }
            if cut {
                i.events.push(egui::Event::Cut);
            }
            if let Some(t) = text {
                i.events.push(egui::Event::Paste(t));
            }
        });
    }
}

pub fn end(ctx: &egui::Context) {
    let copied = ctx.output(|o| {
        o.commands.iter().rev().find_map(|c| match c {
            egui::OutputCommand::CopyText(t) => Some(t.clone()),
            _ => None,
        })
    });
    if let Some(t) = copied {
        set_text(&t);
    }
}

fn get_text() -> Option<String> {
    let t = arboard::Clipboard::new().ok()?.get_text().ok()?;
    Some(t.replace("\r\n", "\n"))
}

fn set_text(text: &str) {
    if let Ok(mut c) = arboard::Clipboard::new() {
        let _ = c.set_text(text.to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(k: egui::Key) -> egui::Event {
        egui::Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::COMMAND }
    }

    fn frame(ctx: &egui::Context, keys: Vec<egui::Event>, focus: bool) -> Vec<egui::Event> {
        let input = egui::RawInput { events: keys, modifiers: egui::Modifiers::COMMAND, ..Default::default() };
        let mut seen = Vec::new();
        let _ = ctx.run_ui(input, |ui| {
            begin(ui.ctx());
            seen = ui.input(|i| i.events.clone());
            let mut text = String::from("hello");
            let r = ui.text_edit_singleline(&mut text);
            if focus {
                r.request_focus();
            }
        });
        seen
    }

    #[test]
    fn ctrl_c_and_x_become_copy_and_cut_while_typing() {
        let ctx = egui::Context::default();
        frame(&ctx, vec![], true);
        frame(&ctx, vec![], true);
        let seen = frame(&ctx, vec![key(egui::Key::C), key(egui::Key::X)], true);
        assert!(seen.iter().any(|e| matches!(e, egui::Event::Copy)), "{seen:?}");
        assert!(seen.iter().any(|e| matches!(e, egui::Event::Cut)), "{seen:?}");
    }

    #[test]
    fn not_while_nothing_is_focused() {
        let ctx = egui::Context::default();
        frame(&ctx, vec![], false);
        let seen = frame(&ctx, vec![key(egui::Key::C)], false);
        assert!(!seen.iter().any(|e| matches!(e, egui::Event::Copy)), "{seen:?}");
    }
}
