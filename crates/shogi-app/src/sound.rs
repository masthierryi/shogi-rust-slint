use std::{
    path::Path,
    sync::mpsc::{self, SyncSender},
    thread,
};

const MOVE: &[u8] = include_bytes!("../../../assets/sounds/move.mp3");

pub fn player(
    directory: &Path,
    #[cfg(target_os = "android")] app: slint::android::AndroidApp,
) -> Option<SyncSender<()>> {
    let path = directory.join("move-sound.mp3");
    std::fs::create_dir_all(directory).ok()?;
    std::fs::write(&path, MOVE).ok()?;
    let (send, receive) = mpsc::sync_channel(2);
    thread::Builder::new()
        .name("shogi-move-audio".into())
        .spawn(move || {
            while receive.recv().is_ok() {
                #[cfg(target_os = "android")]
                let _ = crate::picker::call_activity(&app, "playMoveSound");
                #[cfg(not(target_os = "android"))]
                play(&path);
            }
        })
        .ok()?;
    Some(send)
}

#[cfg(target_os = "windows")]
fn play(path: &Path) {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "winmm")]
    extern "system" {
        fn mciSendStringW(command: *const u16, result: *mut u16, length: u32, window: isize)
            -> u32;
    }
    fn command(wide: &[u16]) -> u32 {
        // The command is null terminated and MCI does not retain its pointer.
        unsafe { mciSendStringW(wide.as_ptr(), std::ptr::null_mut(), 0, 0) }
    }
    let open: Vec<_> = "open \""
        .encode_utf16()
        .chain(path.as_os_str().encode_wide())
        .chain("\" type mpegvideo alias shogimove\0".encode_utf16())
        .collect();
    if command(&open) == 0 {
        command(&"play shogimove wait\0".encode_utf16().collect::<Vec<_>>());
        command(&"close shogimove\0".encode_utf16().collect::<Vec<_>>());
    }
}

#[cfg(all(not(target_os = "windows"), not(target_os = "android")))]
fn play(path: &Path) {
    use std::process::{Command, Stdio};
    let mut player = if cfg!(target_os = "macos") {
        Command::new("afplay")
    } else {
        let mut command = Command::new("ffplay");
        command.args(["-nodisp", "-autoexit", "-loglevel", "quiet"]);
        command
    };
    let _ = player
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}
