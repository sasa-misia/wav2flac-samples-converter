//! Window of wav2flac: choose a folder, look at the preview, convert. Nothing changes before the click.
#![cfg_attr(windows, windows_subsystem = "windows")]
mod icon;
mod job;
mod lists;
#[cfg(test)]
mod tests;
mod theme;

use eframe::egui;
use job::Job;
use std::path::PathBuf;
use wav2flac::files::human_size;
use wav2flac::journal;
use wav2flac::plan::{self, Options, Plan};
use wav2flac::report::{self, counted};
use wav2flac::run::{self, Outcome};
use wav2flac::undo::{self, Undone, Way};

const TITLE: &str = "wav2flac";
const WINDOW_SIZE: [f32; 2] = [820.0, 720.0];
const MIN_WINDOW_SIZE: [f32; 2] = [560.0, 480.0];
const PAGE_WIDTH: f32 = 720.0;
const MARGIN: f32 = 24.0;
const HEADER_PICTURE: f32 = 52.0;
const EMPTY_PICTURE: f32 = 112.0;
const TITLE_SIZE: f32 = 18.0;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(TITLE)
            .with_icon(icon::window().map_err(eframe::Error::AppCreation)?)
            .with_inner_size(WINDOW_SIZE)
            .with_min_inner_size(MIN_WINDOW_SIZE),
        ..Default::default()
    };
    // a folder dropped on the program's icon arrives as its first argument
    let folder = std::env::args_os().nth(1).map(PathBuf::from);
    eframe::run_native(
        TITLE,
        options,
        Box::new(|creation| {
            theme::apply(&creation.egui_ctx);
            let mut app = App {
                small_picture: theme::picture(&creation.egui_ctx, "small", &icon::small()?),
                large_picture: theme::picture(&creation.egui_ctx, "large", &icon::large()?),
                folder: None,
                options: Options::default(),
                can_undo: false,
                asking: None,
                job: None,
                view: View::Empty,
            };
            if let Some(folder) = folder {
                app.open(&creation.egui_ctx, folder);
            }
            Ok(Box::new(app))
        }),
    )
}

/// What a finished operation brings back.
enum Done {
    Previewed(anyhow::Result<Plan>),
    Converted(anyhow::Result<Outcome>),
    Undone(anyhow::Result<Undone>),
}

/// What the page shows under the folder.
#[derive(Default)]
enum View {
    #[default]
    Empty,
    Preview(Plan),
    Finished(Outcome),
    Undone(Undone),
    Failed(String),
}

struct App {
    small_picture: egui::TextureHandle,
    large_picture: egui::TextureHandle,
    folder: Option<PathBuf>,
    options: Options,
    can_undo: bool,
    /// Waits for a yes: nothing changes on the first click.
    asking: Option<Way>,
    job: Option<Job<Done>>,
    view: View,
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.collect_result();
        let dropped =
            ctx.input(|input| input.raw.dropped_files.iter().map(|file| file.path().to_path_buf()).next());
        if let Some(path) = dropped.filter(|_| self.job.is_none()) {
            self.open(&ctx, path);
        }
        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                let width = PAGE_WIDTH.min(ui.available_width() - 2.0 * MARGIN);
                let side = (ui.available_width() - width) / 2.0;
                ui.add_space(MARGIN);
                ui.horizontal_top(|ui| {
                    ui.add_space(side);
                    ui.vertical(|ui| {
                        ui.set_width(width);
                        ui.spacing_mut().item_spacing.y = 14.0;
                        self.page(ui, &ctx);
                    });
                });
                ui.add_space(MARGIN);
            });
        });
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        // the diary keeps every finished file safe: a run stopped here can be undone or resumed
        if let Some(job) = &self.job {
            job.stop();
        }
    }
}

impl App {
    fn open(&mut self, ctx: &egui::Context, folder: PathBuf) {
        self.folder = Some(folder);
        self.preview(ctx);
    }

    fn preview(&mut self, ctx: &egui::Context) {
        let Some(folder) = self.folder.clone() else { return };
        self.can_undo = journal::last(&folder).is_ok_and(|diary| diary.is_some());
        let options = self.options.clone();
        self.asking = None;
        self.view = View::Empty;
        self.job = Some(Job::start(ctx, "Looking at the files…", move |control| {
            Done::Previewed(plan::make(&folder, &options, control))
        }));
    }

    fn convert(&mut self, ctx: &egui::Context, plan: Plan) {
        self.job = Some(Job::start(ctx, "Converting and checking…", move |control| {
            Done::Converted(run::run(&plan, control))
        }));
    }

    fn undo(&mut self, ctx: &egui::Context) {
        let Some(folder) = self.folder.clone() else { return };
        self.job = Some(Job::start(ctx, "Putting everything back…", move |control| {
            Done::Undone(undo::undo(&folder, control))
        }));
    }

    fn restore(&mut self, ctx: &egui::Context) {
        let Some(folder) = self.folder.clone() else { return };
        self.job = Some(Job::start(ctx, "Rebuilding the originals…", move |control| {
            Done::Undone(undo::flac_files(&folder).map(|flacs| undo::restore(&flacs, false, control)))
        }));
    }

    fn collect_result(&mut self) {
        let Some(result) = self.job.as_ref().and_then(Job::poll) else { return };
        self.job = None;
        self.view = match result {
            Ok(Done::Previewed(Ok(plan))) => View::Preview(plan),
            Ok(Done::Converted(Ok(outcome))) => View::Finished(outcome),
            Ok(Done::Undone(Ok(undone))) => View::Undone(undone),
            Ok(Done::Previewed(Err(error)) | Done::Converted(Err(error)) | Done::Undone(Err(error))) => {
                View::Failed(format!("{error:#}"))
            }
            Err(error) => View::Failed(error),
        };
        self.can_undo = self
            .folder
            .as_ref()
            .is_some_and(|folder| journal::last(folder).is_ok_and(|diary| diary.is_some()));
    }

    fn page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        self.header(ui);
        self.folder_card(ui, ctx);
        if let Some(job) = &self.job {
            theme::card(ui, |ui| job.show(ui));
            return;
        }
        if let Some(way) = self.asking {
            self.question(ui, ctx, way);
            return;
        }
        let root = self.folder.clone().unwrap_or_default();
        match std::mem::take(&mut self.view) {
            View::Empty => {}
            View::Preview(plan) => self.preview_page(ui, ctx, plan),
            View::Finished(outcome) => {
                theme::card(ui, |ui| {
                    report::summary(&outcome).iter().for_each(|line| {
                        ui.label(line);
                    });
                    lists::left(ui, "Errors: these files are still in their place", &root, &outcome.errors);
                    if let Some(report) = &outcome.report {
                        theme::weak(ui, format!("Report: {}", report.display()));
                    }
                });
                self.view = View::Finished(outcome);
            }
            View::Undone(undone) => {
                theme::card(ui, |ui| {
                    let words = report::way_back(&undone);
                    words.lines.iter().for_each(|line| {
                        ui.label(line);
                    });
                    lists::left(ui, words.gone, &root, &undone.gone);
                    lists::left(ui, words.errors, &root, &undone.errors);
                });
                self.view = View::Undone(undone);
            }
            View::Failed(error) => {
                theme::card(ui, |ui| theme::error(ui, &error));
                self.view = View::Failed(error);
            }
        }
    }

    /// In place of the page, which comes back after a no.
    fn question(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, way: Way) {
        let (title, explanation, yes) = match way {
            Way::Undo => (
                "Undo the last run?",
                "Everything goes back to its place, and the FLAC files made by that run are deleted. Those with tags \
                 or pictures added since stay.",
                "Undo",
            ),
            Way::Rebuild => (
                "Rebuild WAV and AIFF from the FLAC files?",
                "Each one is written next to its FLAC, in this folder and in those inside it. The FLAC files stay. \
                 This cannot be undone here: to go back, delete the new files yourself.",
                "Rebuild",
            ),
        };
        theme::card(ui, |ui| {
            ui.label(egui::RichText::new(title).size(TITLE_SIZE));
            ui.label(explanation);
            ui.horizontal(|ui| {
                if theme::primary(ui, true, yes) {
                    self.asking = None;
                    match way {
                        Way::Undo => self.undo(ctx),
                        Way::Rebuild => self.restore(ctx),
                    }
                }
                if ui.button("Cancel").clicked() {
                    self.asking = None;
                }
            });
        });
    }

    fn header(&self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            // on the first page the drawing is already there, larger
            if self.folder.is_some() {
                theme::show_picture(ui, &self.small_picture, HEADER_PICTURE);
            }
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.heading("Samples to FLAC");
                theme::weak(
                    ui,
                    "Smaller files, identical sound. Every original can come back, byte by byte.",
                );
            });
        });
        theme::separator(ui);
    }

    fn folder_card(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        theme::card(ui, |ui| {
            let Some(folder) = self.folder.clone() else {
                ui.vertical_centered(|ui| {
                    ui.add_space(24.0);
                    theme::show_picture(ui, &self.large_picture, EMPTY_PICTURE);
                    if theme::primary(ui, true, "Choose a folder") {
                        self.pick(ctx);
                    }
                    theme::weak(ui, "or drop it here");
                    ui.add_space(24.0);
                });
                return;
            };
            ui.add(egui::Label::new(folder.display().to_string()).truncate());
            ui.add_enabled_ui(self.job.is_none(), |ui| {
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Change folder").clicked() {
                        self.pick(ctx);
                    }
                    if ui.button("Look again").clicked() {
                        self.preview(ctx);
                    }
                    if self.can_undo && ui.button("Undo the last run…").clicked() {
                        self.asking = Some(Way::Undo);
                    }
                    ui.menu_button("More", |ui| {
                        if ui.button("Rebuild WAV and AIFF from the FLAC files…").clicked() {
                            self.asking = Some(Way::Rebuild);
                            ui.close();
                        }
                    });
                });
            });
        });
    }

    fn pick(&mut self, ctx: &egui::Context) {
        let start = self.folder.clone().unwrap_or_default();
        if let Some(folder) = rfd::FileDialog::new().set_directory(start).pick_folder() {
            self.open(ctx, folder);
        }
    }

    fn preview_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, plan: Plan) {
        let start = theme::card(ui, |ui| {
            let start = ui
                .horizontal(|ui| {
                    let size = human_size(plan.audio_size());
                    let title = match plan.conversions.len() {
                        0 if plan.is_empty() => "Nothing to do: this folder is already in order".into(),
                        0 => "No files to convert".into(),
                        count => format!("{} to convert, {size}", counted(count, "file", "files")),
                    };
                    ui.label(egui::RichText::new(title).size(TITLE_SIZE));
                    let right = egui::Layout::right_to_left(egui::Align::Center);
                    ui.with_layout(right, |ui| !plan.is_empty() && theme::primary(ui, true, "Start")).inner
                })
                .inner;
            if !plan.moves.is_empty() {
                ui.label(counted(
                    plan.moves.len(),
                    "other file to collect in its folder",
                    "other files to collect in their folders",
                ));
            }
            if plan.renames > 0 {
                ui.label(counted(plan.renames, "name to simplify", "names to simplify"));
            }
            if !plan.empty_folders.is_empty() {
                let empty = plan.empty_folders.len();
                ui.label(counted(empty, "empty folder to remove", "empty folders to remove"));
            }
            plan.warnings.iter().for_each(|warning| theme::error(ui, warning));
            lists::plan(ui, &plan);
            start
        });
        if !plan.lossy.is_empty() || self.options.lossy {
            theme::card(ui, |ui| {
                ui.checkbox(
                    &mut self.options.lossy,
                    "Convert also the files that FLAC can hold only by rounding",
                );
                theme::weak(ui, "They lose a little quality, so their originals stay in _old_wav_keep.");
                lists::left(ui, "Files", &plan.root, &plan.lossy);
            });
        }
        ui.checkbox(&mut self.options.delete_originals, "Delete the originals after checking each FLAC");
        if !self.options.delete_originals {
            theme::weak(ui, "They will be moved to the folder _old_wav_check: delete it when you are happy.");
        }
        self.advanced(ui);
        if start {
            self.convert(ctx, plan);
        } else if self.options == plan.options {
            self.view = View::Preview(plan);
        } else {
            // the preview must always tell what the button will do
            self.preview(ctx);
        }
    }

    fn advanced(&mut self, ui: &mut egui::Ui) {
        let options = &mut self.options;
        ui.collapsing("Options", |ui| {
            for (value, text) in [
                (&mut options.convert, "Convert WAV and AIFF"),
                (&mut options.move_midi, "Collect MIDI files"),
                (&mut options.move_presets, "Collect presets and banks"),
                (&mut options.move_documents, "Collect documents and pictures"),
                (&mut options.move_archives, "Collect archives"),
                (&mut options.move_junk, "Collect caches and hidden files of the system"),
                (&mut options.protect_instruments, "Leave the samples used by instruments and projects"),
                (&mut options.leave_loops, "Leave the files with loop points"),
                (&mut options.ascii_names, "Replace accented and special characters in names"),
                (&mut options.find_duplicates, "Look for identical files (slower, nothing is deleted)"),
            ] {
                ui.checkbox(value, text);
            }
        });
    }
}
