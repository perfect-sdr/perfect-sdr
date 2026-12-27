// SPDX-License-Identifier: MPL-2.0

//! The voice of Android, `android.speech.tts.TextToSpeech`.
//!
//! Since Android 11 an app only sees it with this in its manifest:
//! `<queries><intent><action android:name="android.intent.action.TTS_SERVICE" /></intent></queries>`

use std::ffi::c_void;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use jni::objects::{JObject, JValue};
use jni::refs::Global;
use jni::{Env, JavaVM, jni_sig, jni_str};

use super::{Speech, Voice};

type Object = Global<JObject<'static>>;

/// The voice needs a moment before it takes the first text.
const READY: Duration = Duration::from_secs(8);
/// Longer than any alarm.
const PATIENCE: Duration = Duration::from_secs(90);
/// The time until it counts as speaking.
const START: Duration = Duration::from_millis(500);
const LOOK: Duration = Duration::from_millis(50);

/// The context of the app.
static CONTEXT: Mutex<Option<(JavaVM, Object)>> = Mutex::new(None);

/// Call once before the first text.
///
/// # Safety
/// The pointers are the `JavaVM` and the activity, a `jobject`, as `AndroidApp` has them.
pub unsafe fn prepare(vm: *mut c_void, activity: *mut c_void) -> Result<(), String> {
    // SAFETY: the caller promises it. The reference to the activity is not deleted, `JObject` has no drop.
    let vm = unsafe { JavaVM::from_raw(vm.cast()) };
    let context = attached(&vm, |env| {
        let activity = unsafe { JObject::from_raw(env, activity.cast()) };
        // The activity may end before the program does.
        let context = env
            .call_method(
                &activity,
                jni_str!("getApplicationContext"),
                jni_sig!("()Landroid/content/Context;"),
                &[],
            )?
            .l()?;
        env.new_global_ref(context)
    })?;
    *CONTEXT.lock().unwrap_or_else(PoisonError::into_inner) = Some((vm, context));
    Ok(())
}

/// Runs something in Java. An exception becomes an error.
fn attached<T>(
    vm: &JavaVM,
    work: impl FnOnce(&mut Env) -> jni::errors::Result<T>,
) -> Result<T, String> {
    vm.attach_current_thread(|env| {
        let result = work(env);
        if result.is_err() {
            env.exception_clear();
        }
        result
    })
    .map_err(|e: jni::errors::Error| format!("Android cannot read aloud: {e}"))
}

pub struct System {
    voice: Option<Object>,
}

fn unprepared() -> String {
    "Reading aloud is not prepared".into()
}

fn with<T>(work: impl FnOnce(&mut Env, &Object) -> jni::errors::Result<T>) -> Result<T, String> {
    let context = CONTEXT.lock().unwrap_or_else(PoisonError::into_inner);
    let (vm, context) = context.as_ref().ok_or_else(unprepared)?;
    attached(vm, |env| work(env, context))
}

/// From half to twice the usual.
fn factor(value: u8) -> f32 {
    2f32.powf(f32::from(value) / 50.0 - 1.0)
}

fn start(env: &mut Env, voice: &Object, speech: &Speech) -> jni::errors::Result<bool> {
    for (name, value) in [
        (jni_str!("setSpeechRate"), speech.rate),
        (jni_str!("setPitch"), speech.pitch),
    ] {
        let value = [JValue::Float(factor(value))];
        env.call_method(voice, name, jni_sig!("(F)I"), &value)?;
    }
    let options = env.new_object(jni_str!("android/os/Bundle"), jni_sig!("()V"), &[])?;
    let name = env.new_string("volume")?;
    env.call_method(
        &options,
        jni_str!("putFloat"),
        jni_sig!("(Ljava/lang/String;F)V"),
        &[
            JValue::Object(&name),
            JValue::Float(f32::from(speech.volume) / 100.0),
        ],
    )?;
    let text = env.new_string(&speech.text)?;
    let id = env.new_string("alarm")?;
    let result = env.call_method(
        voice,
        jni_str!("speak"),
        jni_sig!("(Ljava/lang/CharSequence;ILandroid/os/Bundle;Ljava/lang/String;)I"),
        // 0 is QUEUE_FLUSH, and the answer is 0 if all is well.
        &[
            JValue::Object(&text),
            JValue::Int(0),
            JValue::Object(&options),
            JValue::Object(&id),
        ],
    )?;
    Ok(result.i()? == 0)
}

impl System {
    pub fn new() -> Self {
        Self { voice: None }
    }

    pub fn is_available() -> Result<(), String> {
        with(|_, _| Ok(()))
    }

    fn voice(&mut self) -> Result<&Object, String> {
        if self.voice.is_none() {
            let voice = with(|env, context| {
                let nobody = JObject::null();
                // Nobody has to be told when it is ready, because the first text is tried again until then.
                let voice = env.new_object(
                    jni_str!("android/speech/tts/TextToSpeech"),
                    jni_sig!(
                        "(Landroid/content/Context;Landroid/speech/tts/TextToSpeech$OnInitListener;)V"
                    ),
                    &[JValue::Object(context), JValue::Object(&nobody)],
                )?;
                env.new_global_ref(voice)
            })?;
            self.voice = Some(voice);
        }
        self.voice.as_ref().ok_or_else(unprepared)
    }
}

impl Voice for System {
    fn speak(&mut self, speech: &Speech, stop: &dyn Fn() -> bool) -> Result<(), String> {
        let voice = self.voice()?;
        let begin = Instant::now();
        while !with(|env, _| start(env, voice, speech))? {
            if stop() {
                return Ok(());
            }
            if begin.elapsed() > READY {
                return Err("No voice is installed on this device".into());
            }
            std::thread::sleep(LOOK);
        }
        let begin = Instant::now();
        loop {
            std::thread::sleep(LOOK);
            if stop() || begin.elapsed() > PATIENCE {
                with(|env, _| {
                    env.call_method(voice, jni_str!("stop"), jni_sig!("()I"), &[])
                        .map(|_| ())
                })?;
                return Ok(());
            }
            let speaking = with(|env, _| {
                env.call_method(voice, jni_str!("isSpeaking"), jni_sig!("()Z"), &[])?
                    .z()
            })?;
            if !speaking && begin.elapsed() > START {
                return Ok(());
            }
        }
    }
}

impl Drop for System {
    fn drop(&mut self) {
        let Some(voice) = self.voice.take() else {
            return;
        };
        let _ = with(|env, _| {
            env.call_method(&voice, jni_str!("shutdown"), jni_sig!("()V"), &[])
                .map(|_| ())
        });
    }
}
