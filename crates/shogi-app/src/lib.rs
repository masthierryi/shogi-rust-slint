mod backdrop;
mod backup;
mod board_view;
mod picker;
mod preferences;
mod session;
mod sound;
mod store;

use session::Session;
use slint::{Color, ComponentHandle, Image, Timer, TimerMode};
use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    rc::Rc,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use store::Store;

slint::include_modules!();

#[cfg(not(target_os = "android"))]
pub fn run_app() {
    let root = if cfg!(target_os = "windows") {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|p| PathBuf::from(p).join("Library/Application Support"))
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".local/share")))
    };
    if let Err(error) = launch(root.map(|p| p.join("Shogi"))) {
        eprintln!("Could not run Shogi: {error}");
    }
}

#[cfg(target_os = "android")]
#[no_mangle]
pub fn android_main(app: slint::android::AndroidApp) {
    // android-activity calls this symbol with the Rust ABI.
    let data = app.internal_data_path();
    if let Err(error) = slint::android::init(app.clone()) {
        eprintln!("Could not initialize Shogi: {error}");
        return;
    }
    if let Err(error) = launch(data, app) {
        eprintln!("Could not run Shogi: {error}");
    }
}

fn launch(
    data: Option<PathBuf>,
    #[cfg(target_os = "android")] app: slint::android::AndroidApp,
) -> Result<(), slint::PlatformError> {
    let ui = AppWindow::new()?;
    let sound = data.as_deref().and_then(|dir| sound::player(
        dir,
        #[cfg(target_os = "android")]
        app.clone(),
    ));
    let preferences = Rc::new(RefCell::new(preferences::Preferences::open(
        &ui,
        data.clone(),
    )));
    let store = data.as_ref().and_then(|path| match Store::open(path) {
        Ok(store) => Some(store),
        Err(error) => {
            eprintln!("Could not open offline storage: {error}");
            None
        }
    });
    let state = Rc::new(RefCell::new(Session::new(store)));
    if let Some(sound) = sound {
        let weak = ui.as_weak();
        state.borrow_mut().set_move_sound(move || {
            if weak.upgrade().is_some_and(|ui| ui.global::<Appearance>().get_move_sound()) {
                let _ = sound.try_send(());
            }
        });
    }
    state.borrow_mut().home(&ui);
    if state.borrow().store.is_none() {
        ui.set_status("Offline puzzle storage is unavailable.".into());
    }
    macro_rules! event {
        ($event:ident, |$session:ident, $view:ident $(, $arg:ident)*| $body:expr) => {{
            let weak=ui.as_weak();
            let state=state.clone();
            ui.$event(move |$($arg),*| {
                if let Some($view)=weak.upgrade(){
                    let mut session=state.borrow_mut();
                    let $session=&mut *session;
                    $body;
                }
            });
        }};
    }
    event!(on_go_home, |state, ui| {
        if ui.get_screen() == 3 {
            state.save_active();
        }
        state.home(&ui);
    });
    event!(on_resume_session, |state, ui| {
        if let Err(error) = state.resume(&ui) {
            eprintln!("Could not resume the session: {error}");
            ui.set_continue_error("The saved activity could not be resumed.".into());
        }
    });
    event!(on_challenge_mode_changed, |state, ui, mode| state
        .challenge_best(&ui, mode));
    #[cfg(not(target_os = "android"))]
    ui.on_exit_requested(|| {
        let _ = slint::quit_event_loop();
    });
    #[cfg(target_os = "android")]
    {
        let app = app.clone();
        ui.window().on_close_requested(|| {
            queue_android_back();
            slint::CloseRequestResponse::KeepWindowShown
        });
        ui.on_exit_requested(move || {
            if let Err(error) = minimize_android(&app) {
                eprintln!("Could not minimize the Android activity: {error}");
            }
        });
    }

    event!(on_browse, |state, ui, tab, index| state.browse(
        &ui,
        tab.max(0) as usize,
        index.max(0) as usize
    ));
    event!(on_start_puzzle, |state, ui, tab, index| {
        state.start_puzzles(&ui, tab.max(0) as usize, index.max(0) as usize);
        state.save_active();
    });
    event!(on_start_game, |state,
                           ui,
                           kind,
                           side,
                           level,
                           clock,
                           minutes| {
        state.start_game(&ui, kind, side, level, clock, minutes);
        state.save_active();
    });
    event!(on_play_square, |state, ui, square| {
        state.square(&ui, square);
        state.save_active();
    });
    event!(on_select_hand, |state, ui, top, kind| state
        .hand(&ui, top, kind));
    event!(on_choose_promotion, |state, ui, choice| {
        state.promotion(&ui, choice);
        state.save_active();
    });
    event!(on_game_action, |state, ui, action| {
        state.action(&ui, action);
        state.save_active();
    });

    let weak = ui.as_weak();
    ui.on_preview(move |kind, promote, square| {
        if let Some(ui) = weak.upgrade() {
            let (p, name) = board_view::demo(kind.max(0) as usize, promote);
            let revealed = square == 40;
            let moves = if revealed {
                p.legal_moves()
                    .into_iter()
                    .filter(|m| m.from == Some(40))
                    .collect()
            } else {
                vec![]
            };
            ui.set_tutorial_cells(board_view::cells(&p, false, revealed.then_some(40), &moves));
            ui.set_tutorial_name(name.into());
        }
    });

    let (selected, selections) = mpsc::channel();
    let picking = Rc::new(Cell::new(false));
    let backups = backup::BackupFlow::connect(
        &ui, state.clone(), preferences.clone(), picking.clone(),
        #[cfg(target_os = "android")]
        data,
        #[cfg(target_os = "android")]
        app.clone(),
    );
    let busy = picking.clone();
    let weak = ui.as_weak();
    ui.global::<Appearance>().on_choose_image(move || {
        if weak.upgrade().is_some_and(|ui| ui.global::<BackupControls>().get_busy()) {
            return;
        }
        if !busy.replace(true) {
            #[cfg(not(target_os = "android"))]
            picker::open(selected.clone());
            #[cfg(target_os = "android")]
            picker::open(&app, selected.clone());
        }
    });
    let weak = ui.as_weak();
    let clear_preferences = preferences.clone();
    ui.global::<Appearance>().on_clear_image(move || {
        if let Some(ui) = weak.upgrade() {
            let appearance = ui.global::<Appearance>();
            appearance.set_backdrop(Image::default());
            appearance.set_backdrop_version(appearance.get_backdrop_version().wrapping_add(1));
            appearance.set_image_status("".into());
            clear_preferences.borrow_mut().save_with_feedback(&ui);
        }
    });
    ui.global::<Appearance>().on_parse_hex(|value| {
        let value = value.trim().trim_start_matches('#');
        u32::from_str_radix(value, 16)
            .ok()
            .filter(|_| value.len() == 6)
            .map_or(Color::default(), |rgb| {
                Color::from_argb_encoded(0xff000000 | rgb)
            })
    });

    // The worker publishes monotonic samples. The UI timer drains a one-slot
    // queue so the event loop cannot accumulate ticks while suspended.
    let (ticker, ticks) = mpsc::sync_channel(1);
    thread::spawn(move || loop {
        thread::sleep(Duration::from_millis(80));
        if let Err(mpsc::TrySendError::Disconnected(_)) = ticker.try_send(Instant::now()) {
            break;
        }
    });
    let timer = Timer::default();
    let weak = ui.as_weak();
    let runtime_preferences = preferences.clone();
    let runtime_state = state.clone();
    let blur = RefCell::new(backdrop::BlurCache::new());
    timer.start(TimerMode::Repeated, Duration::from_millis(90), move || {
        if ticks.try_recv().is_ok() {
            if let Some(ui) = weak.upgrade() {
                #[cfg(target_os = "android")]
                if ANDROID_BACK.swap(false, std::sync::atomic::Ordering::AcqRel) {
                    use slint::platform::{Key, WindowEvent};
                    let back = ui.global::<BackNavigation>();
                    back.set_handled(false);
                    ui.window().dispatch_event(WindowEvent::KeyPressed {
                        text: Key::Escape.into(),
                    });
                    ui.window().dispatch_event(WindowEvent::KeyReleased {
                        text: Key::Escape.into(),
                    });
                    if !back.get_handled() {
                        ui.invoke_navigate_back();
                    }
                }
                blur.borrow_mut().update(
                    &ui.global::<Appearance>(),
                    ui.get_backdrop_width(),
                    ui.get_backdrop_height(),
                );
                runtime_state.borrow_mut().tick(&ui, Instant::now());
                backups.poll(&ui);
                if let Ok(selection) = selections.try_recv() {
                    picking.set(false);
                    runtime_preferences.borrow_mut().selection(&ui, selection);
                }
                runtime_preferences.borrow_mut().save_with_feedback(&ui);
            }
        }
    });
    let result = ui.run();
    if ui.get_screen() == 3 {
        state.borrow().save_active();
    }
    preferences.borrow_mut().save_with_feedback(&ui);
    result
}

#[cfg(target_os = "android")]
static ANDROID_BACK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(target_os = "android")]
#[no_mangle]
pub extern "system" fn Java_org_shogirust_app_ShogiActivity_backRequested(
    _env: jni::JNIEnv<'_>,
    _class: jni::objects::JClass<'_>,
) {
    queue_android_back();
}

#[cfg(target_os = "android")]
fn queue_android_back() {
    ANDROID_BACK.store(true, std::sync::atomic::Ordering::Release);
}

#[cfg(target_os = "android")]
fn minimize_android(app: &slint::android::AndroidApp) -> jni::errors::Result<()> {
    // NativeActivity owns the VM and global activity reference while the app runs.
    let vm = unsafe { jni::JavaVM::from_raw(app.vm_as_ptr().cast()) }?;
    let mut env = vm.attach_current_thread()?;
    let activity = unsafe { jni::objects::JObject::from_raw(app.activity_as_ptr().cast()) };
    let result = env.call_method(&activity, "minimizeFromRust", "()V", &[]);
    if env.exception_check()? {
        env.exception_clear()?;
    }
    result.map(|_| ())
}
