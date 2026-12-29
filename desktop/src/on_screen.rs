use std::rc::{Rc, Weak};

use gpui::{ElementId, Window};

#[derive(Default)]
pub(crate) struct OnScreen(Rc<()>);

#[derive(Clone)]
pub(crate) struct OnScreenWatch(Weak<()>);

impl OnScreen {
    pub(crate) fn mark(&self, id: String, window: &mut Window) {
        window.with_global_id(ElementId::Name(id.into()), |element, window| {
            window.with_element_state(element, |_: Option<Rc<()>>, _| ((), self.0.clone()));
        });
    }

    pub(crate) fn watch(&self) -> OnScreenWatch {
        OnScreenWatch(Rc::downgrade(&self.0))
    }
}

impl OnScreenWatch {
    pub(crate) fn now(&self) -> bool {
        self.0.strong_count() > 1
    }
}
