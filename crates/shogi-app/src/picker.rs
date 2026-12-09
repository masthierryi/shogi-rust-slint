use std::{path::PathBuf, sync::mpsc::Sender};

pub enum Selection {
    File { path: PathBuf, temporary: bool },
    Cancelled,
    Failed,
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
        let selection = result.map_or(Selection::Cancelled, |file| Selection::File {
            path: file.path().to_owned(),
            temporary: false,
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
        objects::{JClass, JObject, JString},
        sys::jint,
        JNIEnv, JavaVM,
    };
    use slint::android::AndroidApp;
    use std::sync::Mutex;

    static RESULT: Mutex<Option<Sender<Selection>>> = Mutex::new(None);

    pub fn open(app: &AndroidApp, sender: Sender<Selection>) {
        let Ok(mut result) = RESULT.lock() else {
            let _ = sender.send(Selection::Failed);
            return;
        };
        *result = Some(sender);
        // Release the lock before calling Java, which can return a failure synchronously.
        drop(result);
        if open_activity(app).is_err() {
            send(Selection::Failed);
        }
    }

    fn open_activity(app: &AndroidApp) -> jni::errors::Result<()> {
        // The VM and the borrowed global Activity reference are valid while AndroidApp is live.
        let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) }?;
        let mut env = vm.attach_current_thread()?;
        let activity = unsafe { JObject::from_raw(app.activity_as_ptr().cast()) };
        let result = env.call_method(&activity, "chooseBackdrop", "()V", &[]);
        if env.exception_check()? {
            env.exception_clear()?;
        }
        result.map(|_| ())
    }

    fn send(selection: Selection) {
        let sender = RESULT.lock().ok().and_then(|mut result| result.take());
        if let Some(sender) = sender {
            if let Err(error) = sender.send(selection) {
                discard(error.0);
            }
        } else {
            discard(selection);
        }
    }

    fn discard(selection: Selection) {
        if let Selection::File {
            path,
            temporary: true,
        } = selection
        {
            let _ = std::fs::remove_file(path);
        }
    }

    #[no_mangle]
    pub extern "system" fn Java_org_shogirust_app_ShogiActivity_backdropSelected(
        mut env: JNIEnv<'_>,
        _class: JClass<'_>,
        path: JString<'_>,
        status: jint,
    ) {
        let selection = match status {
            0 => Selection::Cancelled,
            1 => env
                .get_string(&path)
                .map_or(Selection::Failed, |value| Selection::File {
                    path: String::from(value).into(),
                    temporary: true,
                }),
            _ => Selection::Failed,
        };
        send(selection);
    }
}

#[cfg(target_os = "android")]
pub use android::open;
