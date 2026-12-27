//! Tells VoiceOver what is in the window. Added for Perfect SDR.

use std::cell::OnceCell;
use std::ffi::c_void;
use std::sync::{Arc, Mutex, PoisonError};

use accesskit_ios::SubclassingAdapter;
use gpui::A11yCallbacks;
use gpui::accesskit::{
    ActionHandler, ActionRequest, ActivationHandler, DeactivationHandler, TreeUpdate,
};

use super::outline::{Moved, shape};

#[derive(Default)]
pub(super) struct Reader {
    adapter: OnceCell<SubclassingAdapter>,
    moved: Arc<Mutex<Moved>>,
}

impl Reader {
    /// # Safety
    ///
    /// `view` must point to a living `UIView`, and this must be the main thread.
    pub(super) unsafe fn start(&self, view: *mut c_void, callbacks: A11yCallbacks) {
        self.adapter.get_or_init(|| unsafe {
            SubclassingAdapter::new(
                view,
                Activation(callbacks.activation),
                Action(callbacks.action, self.moved.clone()),
                Deactivation(callbacks.deactivation),
            )
        });
    }

    pub(super) fn update(&self, tree: TreeUpdate) {
        let (tree, moved) = shape(tree);
        *self.moved.lock().unwrap_or_else(PoisonError::into_inner) = moved;
        let events = self
            .adapter
            .get()
            .and_then(|adapter| adapter.update_if_active(|| tree));
        if let Some(events) = events {
            events.raise();
        }
    }
}

struct Activation(Box<dyn Fn() -> Option<TreeUpdate> + Send>);

impl ActivationHandler for Activation {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        (self.0)()
    }
}

struct Action(Box<dyn Fn(ActionRequest) + Send>, Arc<Mutex<Moved>>);

impl ActionHandler for Action {
    fn do_action(&mut self, mut request: ActionRequest) {
        let moved = self.1.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(id) = moved.get(&request.target_node) {
            request.target_node = *id;
        }
        drop(moved);
        (self.0)(request)
    }
}

struct Deactivation(Box<dyn Fn() + Send>);

impl DeactivationHandler for Deactivation {
    fn deactivate_accessibility(&mut self) {
        (self.0)()
    }
}
