// SPDX-License-Identifier: MPL-2.0

//! Tells TalkBack what is on the screen.
//!
//! GPUI describes the window for every screen reader in the same way, and `accesskit_android` turns that into what Android
//! asks for. It is only put in place while a screen reader explores the screen, so that nobody else depends on it.

use std::cell::{Cell, RefCell};

use accesskit_android::InjectingAdapter;
// Not the version that the rest of the app has.
use accesskit_android::jni::objects::JObject;
use accesskit_android::jni::{self, JNIEnv, JavaVM};
use android_activity::AndroidApp;
use gpui::A11yCallbacks;
use gpui::accesskit::{ActionHandler, ActionRequest, ActivationHandler, TreeUpdate};

use crate::java;

#[derive(Default)]
pub struct Reader {
    /// What GPUI wants to be told, until somebody needs it.
    waiting: Cell<Option<A11yCallbacks>>,
    adapter: RefCell<Option<InjectingAdapter>>,
}

struct Activation(Box<dyn Fn() -> Option<TreeUpdate> + Send>);

impl ActivationHandler for Activation {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        (self.0)()
    }
}

struct Action(Box<dyn Fn(ActionRequest) + Send>);

impl ActionHandler for Action {
    fn do_action(&mut self, request: ActionRequest) {
        (self.0)(request)
    }
}

impl Reader {
    pub fn set(&self, app: &AndroidApp, callbacks: A11yCallbacks) {
        self.waiting.set(Some(callbacks));
        self.look(app);
    }

    /// Whether a screen reader was switched on since the last time.
    pub fn look(&self, app: &AndroidApp) {
        let Some(callbacks) = self.waiting.take() else {
            return;
        };
        if !java::is_explored(app) {
            self.waiting.set(Some(callbacks));
            return;
        }
        match start(app, callbacks) {
            Ok(adapter) => *self.adapter.borrow_mut() = Some(adapter),
            Err(e) => log::warn!(target: "app", "The screen reader cannot be told anything: {e}"),
        }
    }

    pub fn update(&self, tree: TreeUpdate) {
        if let Some(adapter) = self.adapter.borrow_mut().as_mut() {
            adapter.update_if_active(|| tree);
        }
    }
}

fn start(app: &AndroidApp, callbacks: A11yCallbacks) -> jni::errors::Result<InjectingAdapter> {
    // SAFETY: both pointers come from the system. The reference to the activity is not deleted, `JObject` has no drop.
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) }?;
    let activity = unsafe { JObject::from_raw(app.activity_as_ptr().cast()) };
    // The adapter expects that this thread stays known to Java.
    let mut env = vm.attach_current_thread_permanently()?;
    let view = decor(&mut env, &activity).inspect_err(|_| {
        let _ = env.exception_clear();
    })?;
    Ok(InjectingAdapter::new(
        &mut env,
        &view,
        Activation(callbacks.activation),
        Action(callbacks.action),
    ))
}

/// The view that fills the window. What GPUI draws lies in it at the same place.
fn decor<'a>(env: &mut JNIEnv<'a>, activity: &JObject) -> jni::errors::Result<JObject<'a>> {
    let window = env
        .call_method(activity, "getWindow", "()Landroid/view/Window;", &[])?
        .l()?;
    env.call_method(&window, "getDecorView", "()Landroid/view/View;", &[])?
        .l()
}
