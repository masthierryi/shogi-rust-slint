use std::{path::PathBuf, sync::mpsc::Sender};

pub enum Selection {
    File(PathBuf),
    Cancelled,
    Failed,
}

#[cfg(not(target_os = "android"))]
pub fn backup(export: bool, sender: Sender<Selection>) {
    let fallback = sender.clone();
    if slint::spawn_local(async move {
        let dialog = rfd::AsyncFileDialog::new().add_filter("Shogi save", &["json"]);
        let result = if export {
            dialog.set_title("Export Save").set_file_name("shogi-save.json").save_file().await
        } else {
            dialog.set_title("Import Save").pick_file().await
        };
        let _ = sender.send(result.map_or(Selection::Cancelled, |file| Selection::File(file.path().into())));
    }).is_err() {
        let _ = fallback.send(Selection::Failed);
    }
}

#[cfg(not(target_os = "android"))]
pub fn open(sender: Sender<Selection>) {
    let fallback = sender.clone();
    if slint::spawn_local(async move {
        let result = rfd::AsyncFileDialog::new()
            .set_title("Choose a backdrop")
            .add_filter("PNG or JPEG", &["png", "jpg", "jpeg"])
            .pick_file()
            .await;
        let selection = result.map_or(Selection::Cancelled, |file| {
            Selection::File(file.path().to_owned())
        });
        let _ = sender.send(selection);
    })
    .is_err()
    {
        let _ = fallback.send(Selection::Failed);
    }
}

#[cfg(target_os = "android")]
mod android {
    use super::*;
    use jni::{
        objects::{JClass, JObject, JString, JValue},
        sys::jint,
        JNIEnv, JavaVM,
    };
    use slint::android::AndroidApp;
    use std::sync::Mutex;

    static RESULT: Mutex<Option<Sender<Selection>>> = Mutex::new(None);

    pub fn open(app: &AndroidApp, sender: Sender<Selection>) {
        request(app, sender, "chooseBackdrop");
    }

    pub fn backup(app: &AndroidApp, export: bool, sender: Sender<Selection>) {
        request(app, sender, if export { "exportBackup" } else { "importBackup" });
    }

    fn request(app: &AndroidApp, sender: Sender<Selection>, method: &str) {
        let Ok(mut result) = RESULT.lock() else {
            let _ = sender.send(Selection::Failed);
            return;
        };
        *result = Some(sender);
        // Release the lock before calling Java, which can return a failure synchronously.
        drop(result);
        if call_activity(app, method).is_err() {
            send(Selection::Failed);
        }
    }

    pub fn call_activity(app: &AndroidApp, method: &str) -> jni::errors::Result<()> {
        call_java(app, method, "()V", &[])
    }

    pub fn play_sound(app: &AndroidApp, preset: i32, volume: f32) -> jni::errors::Result<()> {
        call_java(app, "playMoveSound", "(IF)V", &[JValue::Int(preset), JValue::Float(volume)])
    }

    fn call_java(app: &AndroidApp, method: &str, signature: &str, args: &[JValue<'_, '_>]) -> jni::errors::Result<()> {
        // The VM and the borrowed global Activity reference are valid while AndroidApp is live.
        let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) }?;
        let mut env = vm.attach_current_thread()?;
        let activity = unsafe { JObject::from_raw(app.activity_as_ptr().cast()) };
        let result = env.with_local_frame(8, |env| {
            env.call_method(&activity, method, signature, args).map(|_| ())
        });
        if env.exception_check()? {
            env.exception_clear()?;
        }
        result
    }

    fn send(selection: Selection) {
        let sender = RESULT.lock().ok().and_then(|mut result| result.take());
        if let Some(sender) = sender {
            let _ = sender.send(selection);
        }
    }

    #[no_mangle]
    pub extern "system" fn Java_org_shogirust_app_ShogiActivity_backdropSelected(
        mut env: JNIEnv<'_>,
        _class: JClass<'_>,
        path: JString<'_>,
        status: jint,
    ) {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let selection = match status {
                0 => Selection::Cancelled,
                1 if !path.is_null() => env.get_string(&path).map_or(Selection::Failed, |value| {
                    Selection::File(String::from(value).into())
                }),
                _ => Selection::Failed,
            };
            if env.exception_check().unwrap_or(true) {
                let _ = env.exception_clear();
                send(Selection::Failed);
            } else {
                send(selection);
            }
        }));
    }
}

#[cfg(target_os = "android")]
pub use android::{backup, call_activity, open, play_sound};
