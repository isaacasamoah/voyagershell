use std::sync::{
    Arc,
    atomic::{AtomicU8, Ordering},
};
use voyager_contract::settings::TalkOver;

#[derive(Clone, Debug, Default)]
pub struct LiveTalkOver(Arc<AtomicU8>);

impl LiveTalkOver {
    pub fn now(&self) -> TalkOver {
        match self.0.load(Ordering::Relaxed) {
            code if code == TalkOver::On as u8 => TalkOver::On,
            code if code == TalkOver::Off as u8 => TalkOver::Off,
            _ => TalkOver::Auto,
        }
    }

    pub(super) fn publish(&self, talk_over: TalkOver) {
        self.0.store(talk_over as u8, Ordering::Relaxed);
    }

    #[cfg(test)]
    pub(crate) fn fixed(talk_over: TalkOver) -> Self {
        let live = Self::default();
        live.publish(talk_over);
        live
    }
}
