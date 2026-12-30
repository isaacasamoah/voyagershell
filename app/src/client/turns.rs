use crate::core::{Core, Error, SCRIPT_CALLS};

pub(super) type CoreCall = Box<dyn FnOnce(Result<&mut Core, Error>) + Send>;

#[derive(Clone)]
pub(super) struct Turns {
    taken: async_channel::Sender<()>,
    returned: async_channel::Receiver<()>,
}

pub(super) struct Turn<'a>(&'a Turns);

impl Default for Turns {
    fn default() -> Self {
        let (taken, returned) = async_channel::bounded(SCRIPT_CALLS);
        Self { taken, returned }
    }
}

impl Turns {
    pub(super) async fn take(&self) -> Turn<'_> {
        let _ = self.taken.send(()).await;
        Turn(self)
    }
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        let _ = self.0.returned.try_recv();
    }
}
