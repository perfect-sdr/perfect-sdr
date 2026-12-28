// SPDX-License-Identifier: MPL-2.0

//! The voice of the device, `android.speech.tts.TextToSpeech`.

use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use android_activity::AndroidApp;
use jni::objects::{JObject, JValue};
use jni::refs::Global;
use jni::{jni_sig, jni_str};

use crate::java::with;

/// It is made once and stays, because the service behind it takes a moment to connect.
static VOICE: Mutex<Option<Global<JObject<'static>>>> = Mutex::new(None);

/// `TextToSpeech.QUEUE_ADD`.
const BEHIND: i32 = 1;

/// Says something in this language, such as `de`, with a volume of 0 to 1. Waits until the voice has taken the text, which
/// takes some seconds at the first time, so it needs a thread of its own. Returns whether there is a voice.
pub fn say(app: &AndroidApp, text: &str, language: &str, volume: f32) -> bool {
    let mut voice = VOICE.lock().unwrap_or_else(PoisonError::into_inner);
    if voice.is_none() {
        *voice = with(app, |env, activity| {
            let made = env.new_object(
                jni_str!("android/speech/tts/TextToSpeech"),
                jni_sig!(
                    "(Landroid/content/Context;Landroid/speech/tts/TextToSpeech$OnInitListener;)V"
                ),
                &[JValue::Object(activity), JValue::Object(&JObject::null())],
            )?;
            env.new_global_ref(made)
        });
    }
    let Some(voice) = voice.as_ref() else {
        return false;
    };
    for _ in 0..30 {
        let taken = with(app, |env, _| {
            let tag = env.new_string(language)?;
            let locale = env
                .call_static_method(
                    jni_str!("java/util/Locale"),
                    jni_str!("forLanguageTag"),
                    jni_sig!("(Ljava/lang/String;)Ljava/util/Locale;"),
                    &[JValue::Object(&tag)],
                )?
                .l()?;
            env.call_method(
                voice,
                jni_str!("setLanguage"),
                jni_sig!("(Ljava/util/Locale;)I"),
                &[JValue::Object(&locale)],
            )?;
            let how = env.new_object(jni_str!("android/os/Bundle"), jni_sig!("()V"), &[])?;
            // `TextToSpeech.Engine.KEY_PARAM_VOLUME`.
            let name = env.new_string("volume")?;
            env.call_method(
                &how,
                jni_str!("putFloat"),
                jni_sig!("(Ljava/lang/String;F)V"),
                &[JValue::Object(&name), JValue::Float(volume)],
            )?;
            let (text, id) = (env.new_string(text)?, env.new_string("satellite")?);
            env.call_method(
                voice,
                jni_str!("speak"),
                jni_sig!("(Ljava/lang/CharSequence;ILandroid/os/Bundle;Ljava/lang/String;)I"),
                &[
                    JValue::Object(&text),
                    JValue::Int(BEHIND),
                    JValue::Object(&how),
                    JValue::Object(&id),
                ],
            )?
            .i()
        });
        match taken {
            Some(0) => return true,
            None => return false,
            // Not connected yet.
            Some(_) => std::thread::sleep(Duration::from_millis(200)),
        }
    }
    false
}

/// Ends what is being said at once.
pub fn hush(app: &AndroidApp) {
    // It is taken while the voice is only just starting, and the window must not wait for that.
    let Ok(voice) = VOICE.try_lock() else {
        return;
    };
    if let Some(voice) = voice.as_ref() {
        with(app, |env, _| {
            env.call_method(voice, jni_str!("stop"), jni_sig!("()I"), &[])?;
            Ok(())
        });
    }
}
