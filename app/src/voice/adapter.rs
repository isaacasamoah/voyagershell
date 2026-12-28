use std::{
    sync::{Arc, Condvar, Mutex},
    thread,
    time::Duration,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Phase {
    Starting,
    Ready,
    Connecting,
    Listening,
    NoMicrophone,
    Hearing,
    Acknowledging,
    Speaking,
    SpeakingOpen,
    Unavailable(String),
    Stopped,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Snapshot {
    pub version: u64,
    pub phase: Phase,
    pub notice: Option<String>,
    pub on: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Wanted {
    On,
    Off,
    Shutdown,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Event {
    Phase(Phase),
    Status(Phase, Option<String>),
    Chat(String),
}

pub type Chat = Arc<dyn Fn(&str) + Send + Sync>;

pub trait Adapter: Send {
    fn run(self: Box<Self>, seam: Seam);
}

pub(crate) struct State {
    pub(crate) snapshot: Snapshot,
    pub(crate) shutdown: bool,
}

pub(crate) struct Shared {
    pub(crate) state: Mutex<State>,
    changed: Condvar,
    #[cfg(test)]
    pub(crate) reported: Mutex<Vec<Phase>>,
}

impl Shared {
    pub(crate) fn new(phase: Phase) -> Self {
        Self {
            state: Mutex::new(State {
                snapshot: Snapshot {
                    version: 0,
                    phase,
                    notice: None,
                    on: false,
                },
                shutdown: false,
            }),
            changed: Condvar::new(),
            #[cfg(test)]
            reported: Mutex::default(),
        }
    }

    pub(crate) fn update(&self, change: impl FnOnce(&mut State)) {
        if let Ok(mut state) = self.state.lock() {
            change(&mut state);
            state.snapshot.version += 1;
            self.changed.notify_all();
        }
    }
}

#[derive(Clone)]
pub struct Seam {
    pub(crate) shared: Arc<Shared>,
    pub(crate) chat: Chat,
}

impl Seam {
    pub fn report(&self, event: Event) {
        #[cfg(test)]
        if let Event::Phase(phase) | Event::Status(phase, _) = &event
            && let Ok(mut reported) = self.shared.reported.lock()
        {
            reported.push(phase.clone());
        }
        match event {
            Event::Phase(phase) => self.shared.update(|state| state.snapshot.phase = phase),
            Event::Status(phase, notice) => self.shared.update(|state| {
                state.snapshot.phase = phase;
                state.snapshot.notice = notice;
            }),
            Event::Chat(line) => (self.chat)(&line),
        }
    }

    pub(crate) fn wanted(&self) -> Wanted {
        match self.shared.state.lock() {
            Ok(state) if state.shutdown => Wanted::Shutdown,
            Ok(state) if state.snapshot.on => Wanted::On,
            Ok(_) => Wanted::Off,
            Err(_) => Wanted::Shutdown,
        }
    }

    pub(crate) fn is_on(&self) -> bool {
        self.wanted() == Wanted::On
    }

    pub(crate) fn shutting_down(&self) -> bool {
        self.shared
            .state
            .lock()
            .map_or(true, |state| state.shutdown)
    }

    pub(crate) fn has_stopped(&self) -> bool {
        self.shared
            .state
            .lock()
            .map(|state| state.snapshot.phase == Phase::Stopped)
            .unwrap_or(true)
    }

    pub(crate) fn wait_while_off(&self) -> Wanted {
        let Ok(state) = self.shared.state.lock() else {
            return Wanted::Shutdown;
        };
        match self
            .shared
            .changed
            .wait_while(state, |state| !state.shutdown && !state.snapshot.on)
        {
            Ok(state) if state.shutdown => Wanted::Shutdown,
            Ok(_) => Wanted::On,
            Err(_) => Wanted::Shutdown,
        }
    }

    pub(crate) fn wait_while_on(&self, within: Duration) -> Wanted {
        let Ok(state) = self.shared.state.lock() else {
            return Wanted::Shutdown;
        };
        match self
            .shared
            .changed
            .wait_timeout_while(state, within, |state| !state.shutdown && state.snapshot.on)
        {
            Ok((state, _)) if state.shutdown => Wanted::Shutdown,
            Ok((state, _)) if state.snapshot.on => Wanted::On,
            Ok(_) => Wanted::Off,
            Err(_) => Wanted::Shutdown,
        }
    }
}

#[derive(Clone)]
pub struct Layer {
    pub(crate) shared: Arc<Shared>,
}

impl Layer {
    pub fn snapshot(&self) -> Snapshot {
        self.shared
            .state
            .lock()
            .map(|state| state.snapshot.clone())
            .unwrap_or(Snapshot {
                version: 0,
                phase: Phase::Unavailable("Voice state is unavailable".into()),
                notice: None,
                on: false,
            })
    }

    pub fn wait_changed(&self, seen: u64, within: Duration) -> Snapshot {
        let Ok(state) = self.shared.state.lock() else {
            return self.snapshot();
        };
        self.shared
            .changed
            .wait_timeout_while(state, within, |state| state.snapshot.version == seen)
            .map(|(state, _)| state.snapshot.clone())
            .unwrap_or_else(|_| self.snapshot())
    }

    pub fn click(&self) {
        self.shared.update(|state| {
            let usable = !matches!(
                state.snapshot.phase,
                Phase::Starting | Phase::Unavailable(_) | Phase::Stopped
            );
            if usable {
                state.snapshot.on = !state.snapshot.on;
            }
        });
    }

    pub fn shutdown(&self, within: Duration) {
        self.shared.update(|state| state.shutdown = true);
        let _ = self.wait_stopped(within);
    }

    fn wait_stopped(&self, within: Duration) -> bool {
        let Ok(state) = self.shared.state.lock() else {
            return false;
        };
        self.shared
            .changed
            .wait_timeout_while(state, within, |state| {
                state.snapshot.phase != Phase::Stopped
            })
            .map(|(state, _)| state.snapshot.phase == Phase::Stopped)
            .unwrap_or(false)
    }
}

pub fn start(adapter: Box<dyn Adapter>, chat: Chat) -> Layer {
    let shared = Arc::new(Shared::new(Phase::Starting));
    let seam = Seam {
        shared: shared.clone(),
        chat,
    };
    thread::spawn(move || {
        adapter.run(seam.clone());
        seam.report(Event::Status(Phase::Stopped, None));
    });
    Layer { shared }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_click_turns_voice_on_and_a_second_click_turns_it_off() {
        let layer = Layer {
            shared: Arc::new(Shared::new(Phase::Ready)),
        };
        layer.click();
        assert!(layer.snapshot().on);
        layer.click();
        assert!(!layer.snapshot().on);
    }

    #[test]
    fn a_click_before_the_engine_is_ready_does_nothing() {
        let layer = Layer {
            shared: Arc::new(Shared::new(Phase::Starting)),
        };
        layer.click();
        assert!(!layer.snapshot().on);
    }

    struct Says(&'static str);

    impl Adapter for Says {
        fn run(self: Box<Self>, seam: Seam) {
            seam.report(Event::Status(Phase::Ready, Some("ready".into())));
            seam.report(Event::Chat(self.0.into()));
        }
    }

    #[test]
    fn a_chat_line_reaches_the_chat_and_voice_stops_when_its_adapter_returns() {
        let lines: Arc<Mutex<Vec<String>>> = Arc::default();
        let noting = lines.clone();
        let layer = start(
            Box::new(Says("I'm good, thanks.")),
            Arc::new(move |line: &str| noting.lock().unwrap().push(line.into())),
        );
        let until = std::time::Instant::now() + Duration::from_secs(3);
        let mut state = layer.snapshot();
        while state.phase != Phase::Stopped {
            assert!(std::time::Instant::now() < until, "voice never stopped");
            state = layer.wait_changed(state.version, Duration::from_millis(100));
        }
        assert_eq!(state.notice, None);
        assert_eq!(lines.lock().unwrap().clone(), vec!["I'm good, thanks."]);
    }
}
