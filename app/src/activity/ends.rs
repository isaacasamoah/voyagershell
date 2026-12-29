#[derive(Default)]
pub(crate) struct Ends(Vec<async_channel::Sender<()>>);

impl Ends {
    pub(crate) fn watch(&mut self) -> async_channel::Receiver<()> {
        let (wake, ends) = async_channel::bounded(1);
        self.0.retain(|watcher| !watcher.is_closed());
        self.0.push(wake);
        ends
    }

    pub(super) fn wake(&self) {
        for watcher in &self.0 {
            let _ = watcher.try_send(());
        }
    }
}
