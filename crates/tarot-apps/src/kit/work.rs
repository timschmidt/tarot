//! Slow work on other threads, with the results back in the window's frame.
use eframe::egui;
use std::sync::mpsc::{Receiver, Sender, channel};

pub struct Tasks<T> {
    ctx: egui::Context,
    sender: Sender<(T, bool)>,
    results: Receiver<(T, bool)>,
    running: usize,
}

/// Lets a long task report more than once, and from anywhere.
pub struct Reporter<T> {
    ctx: egui::Context,
    sender: Sender<(T, bool)>,
}

impl<T> Clone for Reporter<T> {
    fn clone(&self) -> Self {
        Self {
            ctx: self.ctx.clone(),
            sender: self.sender.clone(),
        }
    }
}

impl<T> Reporter<T> {
    /// False once the window is gone and nobody listens any more.
    pub fn send(&self, result: T) -> bool {
        self.deliver(result, false)
    }

    fn deliver(&self, result: T, last: bool) -> bool {
        let heard = self.sender.send((result, last)).is_ok();
        self.ctx.request_repaint();
        heard
    }
}

impl<T: Send + 'static> Tasks<T> {
    pub fn new(ctx: &egui::Context) -> Self {
        let (sender, results) = channel();
        Self {
            ctx: ctx.clone(),
            sender,
            results,
            running: 0,
        }
    }

    pub fn reporter(&self) -> Reporter<T> {
        Reporter {
            ctx: self.ctx.clone(),
            sender: self.sender.clone(),
        }
    }

    /// Run `work` and deliver its one result to `poll`.
    pub fn spawn(&mut self, work: impl FnOnce() -> T + Send + 'static) {
        let reporter = self.reporter();
        self.running += 1;
        std::thread::spawn(move || reporter.deliver(work(), true));
    }

    /// Whether a spawned task has not been heard of yet.
    pub fn busy(&self) -> bool {
        self.running > 0
    }

    /// The next result or report.
    pub fn poll(&mut self) -> Option<T> {
        let (result, last) = self.results.try_recv().ok()?;
        self.running -= usize::from(last);
        Some(result)
    }
}
