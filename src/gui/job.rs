//! Runs long operations outside the window's thread, with progress and a stop button.
use eframe::egui;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::thread;
use wav2flac::plan::Control;

pub struct Job<T> {
    pub title: &'static str,
    cancelled: Arc<AtomicBool>,
    done: Arc<AtomicUsize>,
    total: Arc<AtomicUsize>,
    result: Receiver<T>,
}

impl<T: Send + 'static> Job<T> {
    pub fn start(
        ctx: &egui::Context,
        title: &'static str,
        work: impl FnOnce(&Control) -> T + Send + 'static,
    ) -> Self {
        let (sender, result) = channel();
        let (cancelled, done, total): (Arc<AtomicBool>, Arc<AtomicUsize>, Arc<AtomicUsize>) =
            Default::default();
        let (ctx, stop, at, of) = (ctx.clone(), cancelled.clone(), done.clone(), total.clone());
        thread::spawn(move || {
            let step = |now: usize, all: usize| {
                at.store(now, Ordering::Relaxed);
                of.store(all, Ordering::Relaxed);
                ctx.request_repaint();
            };
            let value = work(&Control { cancelled: &stop, step: &step });
            // when the window is closed nobody is waiting for the result
            let _ = sender.send(value);
            ctx.request_repaint();
        });
        Self { title, cancelled, done, total, result }
    }

    /// `Some(Err)` when the operation crashed.
    pub fn poll(&self) -> Option<Result<T, String>> {
        match self.result.try_recv() {
            Ok(value) => Some(Ok(value)),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err("The operation stopped unexpectedly".into())),
        }
    }

    pub fn show(&self, ui: &mut egui::Ui) {
        let (done, total) = (self.done.load(Ordering::Relaxed), self.total.load(Ordering::Relaxed));
        ui.horizontal(|ui| {
            ui.label(self.title);
            if total > 0 {
                ui.weak(format!("{done} of {total}"));
            }
        });
        if total > 0 {
            ui.add(egui::ProgressBar::new(done as f32 / total as f32).desired_height(8.0));
        } else {
            ui.spinner();
        }
        let stopping = self.cancelled.load(Ordering::Relaxed);
        if ui.add_enabled(!stopping, egui::Button::new(if stopping { "Stopping…" } else { "Stop" })).clicked()
        {
            self.stop();
        }
    }

    pub fn stop(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}
