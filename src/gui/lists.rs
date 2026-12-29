//! Long lists of files, closed until the user opens them and drawn only where visible.
use eframe::egui;
use std::path::Path;
use wav2flac::plan::{Left, Plan};
use wav2flac::report;

const MAX_HEIGHT: f32 = 220.0;

pub fn plan(ui: &mut egui::Ui, plan: &Plan) {
    let show = |path: &Path| short(&plan.root, path);
    let conversions: Vec<String> = plan
        .conversions
        .iter()
        .map(|file| {
            format!("{}{}", show(&file.source), if file.has_loops { "   (has loop points)" } else { "" })
        })
        .collect();
    lines(ui, "To convert", &conversions);
    if plan.conversions.iter().any(|file| file.has_loops) {
        super::theme::weak(ui, "Loop points are kept, but most samplers read them only from WAV.");
    }
    let moves: Vec<String> =
        plan.moves.iter().map(|file| format!("{}  →  {}", show(&file.from), show(&file.to))).collect();
    lines(ui, "To collect", &moves);
    left(ui, "Left as they are", &plan.root, &plan.left);
    let duplicates: Vec<String> = plan
        .duplicates
        .iter()
        .map(|group| group.iter().map(|path| show(path)).collect::<Vec<_>>().join("  =  "))
        .collect();
    lines(ui, "Identical files", &duplicates);
}

/// The folder is already at the top of the page.
fn short(root: &Path, path: &Path) -> String {
    let inside = path.strip_prefix(root).ok().filter(|inside| !inside.as_os_str().is_empty());
    inside.unwrap_or(path).display().to_string()
}

pub fn left(ui: &mut egui::Ui, title: &str, root: &Path, files: &[Left]) {
    let mut text = Vec::new();
    for (why, files) in report::grouped(files) {
        text.push(format!("{why}:"));
        text.extend(files.iter().map(|left| format!("    {}", short(root, &left.path))));
    }
    titled(ui, title, files.len(), &text);
}

fn lines(ui: &mut egui::Ui, title: &str, text: &[String]) {
    titled(ui, title, text.len(), text);
}

fn titled(ui: &mut egui::Ui, title: &str, count: usize, text: &[String]) {
    if text.is_empty() {
        return;
    }
    egui::CollapsingHeader::new(format!("{title} ({count})")).id_salt(title).show(ui, |ui| {
        let height = ui.text_style_height(&egui::TextStyle::Small);
        egui::ScrollArea::both().id_salt(title).max_height(MAX_HEIGHT).auto_shrink([false, true]).show_rows(
            ui,
            height,
            text.len(),
            |ui, rows| {
                for line in &text[rows] {
                    ui.add(egui::Label::new(egui::RichText::new(line).small()).extend());
                }
            },
        );
    });
}
