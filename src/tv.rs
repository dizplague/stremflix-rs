//! TV mode: the app on a television, driven by a remote. Always on for Android; `STREMFLIX_RS_TV=1` turns it on
//! elsewhere, so the remote's navigation can be tried with a keyboard's arrows, Enter and Escape.
//!
//! On Android this is also the bridge to `TvActivity` (android/app/src/main/java): the screen keyboard, other apps,
//! keeping the screen on, and what the system tells the app.

use std::sync::{Mutex, OnceLock};

pub fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| cfg!(target_os = "android") || std::env::var_os("STREMFLIX_RS_TV").is_some_and(|v| v != "0"))
}

/// What the system sends, from its own threads.
#[derive(Debug, PartialEq)]
pub enum Event {
    /// Text confirmed in the keyboard dialog, for the focused field.
    Text(String),
    /// A `stremio://` or magnet link opened with the app.
    Link(String),
}

type Wake = Box<dyn Fn() + Send>;
static INBOX: Mutex<Vec<Event>> = Mutex::new(Vec::new());
static WAKE: Mutex<Option<Wake>> = Mutex::new(None);

/// `wake` runs whenever an [`Event`] arrives; also once now, for what came before the window.
pub fn on_event(wake: Wake) {
    wake();
    *WAKE.lock().unwrap() = Some(wake);
}

pub fn push(e: Event) {
    INBOX.lock().unwrap().push(e);
    if let Some(w) = &*WAKE.lock().unwrap() {
        w();
    }
}

pub fn take_events() -> Vec<Event> {
    std::mem::take(&mut INBOX.lock().unwrap())
}

#[cfg(not(target_os = "android"))]
mod sys {
    pub fn keep_screen_on(_on: bool) {}
    /// Whether another app was asked to open it.
    pub fn open_url(_url: &str) -> bool {
        false
    }
    /// Whether a keyboard dialog opens; its text comes back as [`Event::Text`](super::Event::Text).
    pub fn edit_text(_text: &str, _password: bool) -> bool {
        false
    }
    /// The Android video surface for mpv's `wid`; `None` off Android, where mpv renders through OpenGL.
    pub fn video_surface() -> Option<i64> {
        None
    }
    pub fn video_rect(_rect: [i32; 4]) {}
    pub fn hide_video() {}
}

#[cfg(target_os = "android")]
mod sys {
    use super::{Event, push};
    use jni::errors::LogErrorAndDefault;
    use jni::objects::{JObject, JString, JValue};
    use jni::refs::Global;
    use jni::{Env, EnvUnowned, JavaVM, jni_sig, jni_str};
    use std::ffi::c_void;
    use std::path::Path;
    use std::sync::OnceLock;

    static ACTIVITY: OnceLock<(JavaVM, Global<JObject<'static>>)> = OnceLock::new();
    /// The `android.view.Surface` handed to mpv as `wid`, held for as long as mpv may use it.
    static SURFACE: std::sync::Mutex<Option<Global<JObject<'static>>>> = std::sync::Mutex::new(None);
    /// Where the video surface is, so the activity is only told when it moves; `None` while hidden.
    static RECT: std::sync::Mutex<Option<[i32; 4]>> = std::sync::Mutex::new(None);

    /// Call first thing in `android_main`, before any network use.
    ///
    /// # Safety
    /// `vm` and `activity` are the pointers android-activity hands out.
    pub unsafe fn init(vm: *mut c_void, activity: *mut c_void, data: &Path) {
        // SAFETY: as above.
        let vm = unsafe { JavaVM::from_raw(vm.cast()) };
        let r = vm.attach_current_thread(|env| -> jni::errors::Result<()> {
            let raw = activity as jni::sys::jobject;
            // SAFETY: the reference outlives this call and stays owned by android-activity.
            let global = {
                let act = unsafe { env.as_cast_raw::<Global<JObject>>(&raw)? };
                env.new_global_ref(&*act)?
            };
            // reqwest checks certificates with Android's own trust store, through a class in the APK.
            let local = env.new_local_ref(&global)?;
            rustls_platform_verifier::android::init_with_env(env, local)?;
            let _ = ACTIVITY.set((vm.clone(), global));
            Ok(())
        });
        if let Err(e) = r {
            crate::elog!("android: {e}");
        }
        // libass finds subtitle fonts (Arabic, Hindi, CJK...) through fontconfig, which has no config on Android.
        let conf = data.join("fonts.conf");
        let xml = format!("<?xml version=\"1.0\"?><!DOCTYPE fontconfig SYSTEM \"fonts.dtd\"><fontconfig><dir>/system/fonts</dir><dir>/product/fonts</dir><cachedir>{}</cachedir></fontconfig>", data.join("fontcache").display());
        if std::fs::write(&conf, xml).is_ok() {
            // SAFETY: no other thread of ours runs yet.
            unsafe { std::env::set_var("FONTCONFIG_FILE", &conf) };
        }
    }

    /// The Java VM, for FFmpeg's MediaCodec decoders and mpv's audio output.
    pub fn java_vm() -> *mut c_void {
        ACTIVITY.get().map_or(std::ptr::null_mut(), |(vm, _)| vm.get_raw().cast())
    }

    fn call<T: Default>(f: impl FnOnce(&mut Env, &JObject) -> jni::errors::Result<T>) -> T {
        let Some((vm, activity)) = ACTIVITY.get() else { return T::default() };
        vm.attach_current_thread(|env| f(env, activity)).unwrap_or_else(|e: jni::errors::Error| {
            crate::elog!("android: {e}");
            T::default()
        })
    }

    pub fn keep_screen_on(on: bool) {
        call(|env, a| env.call_method(a, jni_str!("keepScreenOn"), jni_sig!("(Z)V"), &[JValue::Bool(on)]).map(drop));
    }

    /// Closes the activity; the process may end right after.
    pub fn finish() {
        call(|env, a| env.call_method(a, jni_str!("finishAndRemoveTask"), jni_sig!("()V"), &[]).map(drop));
        std::thread::sleep(std::time::Duration::from_millis(300));
    }

    pub fn open_url(url: &str) -> bool {
        call(|env, a| {
            let url = env.new_string(url)?;
            env.call_method(a, jni_str!("openUrl"), jni_sig!("(Ljava/lang/String;)Z"), &[JValue::Object(&url)])?.z()
        })
    }

    pub fn edit_text(text: &str, password: bool) -> bool {
        call(|env, a| {
            let text = env.new_string(text)?;
            env.call_method(a, jni_str!("editText"), jni_sig!("(Ljava/lang/String;Z)V"), &[JValue::Object(&text), JValue::Bool(password)])?;
            Ok(true)
        })
    }

    /// Keeps `surface` (a local reference to an `android.view.Surface`) for mpv; its handle as mpv's `wid`.
    fn keep_surface(env: &mut Env, surface: JObject) -> jni::errors::Result<Option<i64>> {
        if surface.as_raw().is_null() {
            return Ok(None);
        }
        let global = env.new_global_ref(&surface)?;
        let wid = global.as_raw() as usize as i64;
        // The previous surface's mpv is gone by now: `App` stops the old player before it asks for a surface.
        *SURFACE.lock().unwrap() = Some(global);
        Ok(Some(wid))
    }

    /// Shows the video surface under the UI and returns it as mpv's `wid`; waits for it (up to 3 s), so call it
    /// right before launching mpv. `None` if the surface didn't come: play through OpenGL then.
    pub fn video_surface() -> Option<i64> {
        let wid = call(|env, a| {
            let s = env.call_method(a, jni_str!("showVideo"), jni_sig!("()Landroid/view/Surface;"), &[])?.l()?;
            keep_surface(env, s)
        });
        if wid.is_some() {
            *RECT.lock().unwrap() = Some([0, 0, 1, 1]);
        }
        wid
    }

    /// Moves the video surface to `[x, y, width, height]` window pixels; cheap when it hasn't moved.
    pub fn video_rect(rect: [i32; 4]) {
        let mut at = RECT.lock().unwrap();
        if at.is_none_or(|r| r == rect) {
            return;
        }
        *at = Some(rect);
        drop(at);
        let [x, y, w, h] = rect;
        call(|env, a| env.call_method(a, jni_str!("videoRect"), jni_sig!("(IIII)V"), &[JValue::Int(x), JValue::Int(y), JValue::Int(w), JValue::Int(h)]).map(drop));
    }

    /// Takes the video surface away once nothing plays into it; cheap when it is already hidden.
    pub fn hide_video() {
        if RECT.lock().unwrap().take().is_none() {
            return;
        }
        call(|env, a| env.call_method(a, jni_str!("hideVideo"), jni_sig!("()V"), &[]).map(drop));
        *SURFACE.lock().unwrap() = None;
    }

    /// The app left the screen and its video surface goes: mpv lets go of it first (on Java's UI thread, which waits).
    #[unsafe(no_mangle)]
    pub extern "system" fn Java_io_github_stremflix_tv_TvActivity_onVideoGone<'l>(_env: EnvUnowned<'l>, _this: JObject<'l>) {
        crate::player::surface_gone();
    }

    /// The app is back on screen with a new video surface: hand it to the playing mpv.
    #[unsafe(no_mangle)]
    pub extern "system" fn Java_io_github_stremflix_tv_TvActivity_onVideoBack<'l>(mut env: EnvUnowned<'l>, this: JObject<'l>) {
        let wid = env
            .with_env(|env| -> jni::errors::Result<Option<i64>> {
                let s = env.call_method(&this, jni_str!("currentVideo"), jni_sig!("()Landroid/view/Surface;"), &[])?.l()?;
                keep_surface(env, s)
            })
            .resolve::<LogErrorAndDefault>();
        if let Some(wid) = wid {
            crate::player::surface_back(wid);
        }
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_io_github_stremflix_tv_TvActivity_onText<'l>(mut env: EnvUnowned<'l>, _this: JObject<'l>, text: JString<'l>) {
        env.with_env(|env| -> jni::errors::Result<()> {
            push(Event::Text(text.try_to_string(env)?));
            Ok(())
        })
        .resolve::<LogErrorAndDefault>();
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_io_github_stremflix_tv_TvActivity_onLink<'l>(mut env: EnvUnowned<'l>, _this: JObject<'l>, link: JString<'l>) {
        env.with_env(|env| -> jni::errors::Result<()> {
            push(Event::Link(link.try_to_string(env)?));
            Ok(())
        })
        .resolve::<LogErrorAndDefault>();
    }

    /// The app left the screen: its window is gone, so the UI can't pause playback itself.
    #[unsafe(no_mangle)]
    pub extern "system" fn Java_io_github_stremflix_tv_TvActivity_onAway<'l>(_env: EnvUnowned<'l>, _this: JObject<'l>) {
        crate::player::pause_active();
    }
}

pub use sys::*;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_wake_and_arrive_in_order() {
        let woken = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let w = woken.clone();
        on_event(Box::new(move || drop(w.fetch_add(1, std::sync::atomic::Ordering::Relaxed))));
        push(Event::Text("a".into()));
        push(Event::Link("stremio://x".into()));
        assert_eq!(take_events(), [Event::Text("a".into()), Event::Link("stremio://x".into())]);
        assert!(take_events().is_empty());
        assert_eq!(woken.load(std::sync::atomic::Ordering::Relaxed), 3);
    }
}
