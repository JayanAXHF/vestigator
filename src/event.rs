use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use crossterm::event::{self, Event as CtEvent, KeyEventKind};

/// A raw input/timer event, translated from crossterm and the tick interval. `App` turns these
/// into `Action`s.
#[derive(Debug, Clone, Copy)]
pub enum Event {
    Key(crossterm::event::KeyEvent),
    Resize,
    Tick,
}

/// How long one crossterm poll may block. Short, so a pause request is honoured quickly.
const POLL_SLICE: Duration = Duration::from_millis(50);

/// Polls crossterm on a background thread, interleaving a fixed-rate tick, as in portside and
/// etudier. Unlike theirs, it can be paused: while portside runs in the foreground the thread
/// must not read stdin, or it would steal portside's keystrokes.
pub struct EventHandler {
    rx: mpsc::Receiver<Event>,
    paused: Arc<AtomicBool>,
    idle: Arc<AtomicBool>,
}

impl EventHandler {
    pub fn new(tick_rate: Duration) -> Self {
        let (tx, rx) = mpsc::channel();
        let paused = Arc::new(AtomicBool::new(false));
        let idle = Arc::new(AtomicBool::new(false));
        let (p, i) = (paused.clone(), idle.clone());
        std::thread::spawn(move || Self::run(tx, tick_rate, p, i));
        Self { rx, paused, idle }
    }

    fn run(
        tx: mpsc::Sender<Event>,
        tick_rate: Duration,
        paused: Arc<AtomicBool>,
        idle: Arc<AtomicBool>,
    ) {
        let mut last_tick = Instant::now();
        loop {
            if paused.load(Ordering::SeqCst) {
                idle.store(true, Ordering::SeqCst);
                std::thread::sleep(POLL_SLICE);
                continue;
            }
            idle.store(false, Ordering::SeqCst);
            let event = if event::poll(POLL_SLICE).unwrap_or(false) {
                match event::read() {
                    Ok(CtEvent::Key(key)) if key.kind != KeyEventKind::Release => {
                        Some(Event::Key(key))
                    }
                    Ok(CtEvent::Resize(..)) => Some(Event::Resize),
                    _ => None,
                }
            } else if last_tick.elapsed() >= tick_rate {
                last_tick = Instant::now();
                Some(Event::Tick)
            } else {
                None
            };
            let Some(event) = event else { continue };
            if tx.send(event).is_err() {
                return;
            }
        }
    }

    pub fn next(&self) -> Option<Event> {
        self.rx.recv().ok()
    }

    /// Stops reading the terminal and waits until the reader thread has parked.
    pub fn pause(&self) {
        self.paused.store(true, Ordering::SeqCst);
        let deadline = Instant::now() + Duration::from_secs(1);
        while !self.idle.load(Ordering::SeqCst) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Resumes reading and drops anything queued while paused.
    pub fn resume(&self) {
        while self.rx.try_recv().is_ok() {}
        self.paused.store(false, Ordering::SeqCst);
    }
}
