use std::{
    path::Path,
    sync::mpsc::{self, SyncSender},
    thread,
};

const MOVES: [&[u8]; 4] = [
    include_bytes!("../../../assets/sounds/move.mp3"),
    include_bytes!("../../../assets/sounds/wood.mp3"),
    include_bytes!("../../../assets/sounds/sharp.mp3"),
    include_bytes!("../../../assets/sounds/soft.mp3"),
];

pub fn player(
    directory: &Path,
    #[cfg(target_os = "android")] app: slint::android::AndroidApp,
) -> Option<SyncSender<(i32, f32)>> {
    std::fs::create_dir_all(directory).ok()?;
    let mut paths = Vec::new();
    for (index, bytes) in MOVES.into_iter().enumerate() {
        let path = directory.join(format!("move-sound-{index}.mp3"));
        std::fs::write(&path, bytes).ok()?;
        paths.push(path);
    }
    let (send, receive) = mpsc::sync_channel::<(i32, f32)>(2);
    thread::Builder::new()
        .name("shogi-move-audio".into())
        .spawn(move || {
            while let Ok((preset, volume)) = receive.recv() {
                let preset = preset.clamp(0, 3);
                let volume = volume.clamp(0.0, 1.0);
                #[cfg(target_os = "android")]
                let _ = crate::picker::play_sound(&app, preset, volume);
                #[cfg(not(target_os = "android"))]
                play(&paths[preset as usize], volume);
            }
        })
        .ok()?;
    Some(send)
}

#[cfg(target_os = "windows")]
fn play(path: &Path, volume: f32) {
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
        let level = (volume * 1000.0).round();
        command(&format!("setaudio shogimove volume to {level}\0").encode_utf16().collect::<Vec<_>>());
        command(&"play shogimove wait\0".encode_utf16().collect::<Vec<_>>());
        command(&"close shogimove\0".encode_utf16().collect::<Vec<_>>());
    }
}

#[cfg(all(not(target_os = "windows"), not(target_os = "android")))]
fn play(path: &Path, volume: f32) {
    use std::process::{Command, Stdio};
    let mut player = if cfg!(target_os = "macos") {
        let mut command = Command::new("afplay");
        command.args(["-v", &volume.to_string()]);
        command
    } else {
        let mut command = Command::new("ffplay");
        command.args(["-nodisp", "-autoexit", "-loglevel", "quiet", "-volume", &(volume * 100.0).round().to_string()]);
        command
    };
    let _ = player
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}
