//! Clicks in a window without a screen: what must not happen at the first click.
use super::*;
use eframe::egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, Shape, Vec2};
use std::fs;
use std::path::Path;

struct Window {
    ctx: Context,
    app: App,
}

impl Window {
    fn new(folder: &Path) -> Self {
        let ctx = Context::default();
        theme::apply(&ctx);
        let icon = icon::small().unwrap();
        let app = App {
            small_picture: theme::picture(&ctx, "small", &icon),
            large_picture: theme::picture(&ctx, "large", &icon),
            folder: Some(folder.to_path_buf()),
            options: Options::default(),
            can_undo: true,
            asking: None,
            job: None,
            view: View::Empty,
        };
        Self { ctx, app }
    }

    fn frame(&mut self, events: Vec<Event>) -> Vec<Shape> {
        let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, Vec2::from(WINDOW_SIZE)));
        let input = RawInput { screen_rect, events, ..Default::default() };
        let (ctx, app) = (self.ctx.clone(), &mut self.app);
        let mut output = self.ctx.run_ui(input, |ui| app.page(ui, &ctx));
        // nothing is drawn: egui wants to be told that the pictures are not needed
        output.textures_delta.clear();
        output.shapes.into_iter().map(|clipped| clipped.shape).collect()
    }

    /// Where a button with this text is; `None` when the page does not show it.
    fn find(&mut self, text: &str) -> Option<Pos2> {
        self.frame(Vec::new());
        self.frame(Vec::new()).iter().find_map(|shape| match shape {
            Shape::Text(shown) if shown.galley.text() == text => Some(shown.visual_bounding_rect().center()),
            _ => None,
        })
    }

    fn click(&mut self, text: &str) {
        let pos = self.find(text).unwrap_or_else(|| panic!("no {text}"));
        self.frame(vec![Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            let (button, modifiers) = (PointerButton::Primary, Modifiers::NONE);
            self.frame(vec![Event::PointerButton { pos, button, pressed, modifiers }]);
        }
    }
}

#[test]
fn undo_waits_for_a_yes() {
    let folder = tempfile::tempdir().unwrap();
    let removed = folder.path().join("Empty");
    let diary = journal::Journal::start(folder.path()).unwrap();
    diary.write(&journal::Entry::RemoveFolder { path: "Empty".into() }).unwrap();
    let mut window = Window::new(folder.path());

    window.click("Undo the last run…");
    assert!(window.app.job.is_none() && window.find("Undo the last run?").is_some());
    window.click("Cancel");
    assert!(window.app.job.is_none() && window.find("Undo the last run?").is_none());
    assert!(!removed.exists());

    window.click("Undo the last run…");
    window.click("Undo");
    while window.app.job.is_some() {
        window.app.collect_result();
    }
    assert!(removed.exists() && window.app.asking.is_none());
}

#[test]
fn a_rebuild_waits_for_a_yes() {
    let folder = tempfile::tempdir().unwrap();
    fs::write(folder.path().join("a.flac"), "not a FLAC").unwrap();
    let mut window = Window::new(folder.path());
    window.app.asking = Some(Way::Rebuild);
    window.click("Cancel");
    assert!(window.app.job.is_none() && window.app.asking.is_none());
    window.app.asking = Some(Way::Rebuild);
    window.click("Rebuild");
    assert!(window.app.job.is_some());
}
