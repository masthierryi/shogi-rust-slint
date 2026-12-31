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
        let play = move || {
            if let Some(ui) = weak.upgrade() {
                let audio = ui.global::<Appearance>();
                if audio.get_move_sound() && audio.get_sound_volume() > 0.0 {
                    let _ = sound.try_send((audio.get_sound_preset(), audio.get_sound_volume()));
                }
            }
        };
        ui.global::<Appearance>().on_preview_sound(play.clone());
        state.borrow_mut().set_move_sound(play);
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
        state.save_active();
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
        ANDROID_WINDOW.with(|slot| slot.replace(Some(ui.as_weak())));
        ui.window().on_close_requested(|| {
            queue_android_back();
            slint::CloseRequestResponse::KeepWindowShown
        });
        ui.on_exit_requested(move || {
            if let Err(error) = picker::call_activity(&app, "minimizeFromRust") {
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

    use shogi_core_engine::{Color as Side, PieceKind::*};
    ui.set_tutorial_faces(board_view::model(
        [Pawn, Lance, Knight, Silver, Gold, Bishop, Rook, King, PromPawn, PromLance,
            PromKnight, PromSilver, Horse, Dragon]
            .into_iter().map(|kind| board_view::face(kind, Side::Sente, false)).collect()
    ));

    let (selected, selections) = mpsc::channel();
    let picking = Rc::new(Cell::new(false));
    #[cfg(target_os = "android")]
    {
        let weak = ui.as_weak();
        let picking = picking.clone();
        let preferences = preferences.clone();
        ui.global::<Appearance>().on_backdrop_decoded(move |image| {
            picking.set(false);
            if let Some(ui) = weak.upgrade() {
                preferences.borrow_mut().finish_android_import(&ui, image);
            }
        });
    }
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
            appearance.set_has_backdrop(false);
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
    #[cfg(target_os = "android")]
    let mut screen_awake = false;
    timer.start(TimerMode::Repeated, Duration::from_millis(90), move || {
        if ticks.try_recv().is_ok() {
            if let Some(ui) = weak.upgrade() {
                #[cfg(target_os = "android")]
                {
                    let desired = ui.get_screen() == 3 && ui.global::<Appearance>().get_keep_screen_on();
                    if desired != screen_awake && set_android_screen_awake(desired) { screen_awake = desired; }
                }
                blur.borrow_mut().update(
                    &ui.global::<Appearance>(),
                    ui.get_backdrop_width(),
                    ui.get_backdrop_height(),
                );
                runtime_state.borrow_mut().tick(&ui, Instant::now());
                backups.poll(&ui);
                if let Ok(selection) = selections.try_recv() {
                    #[cfg(not(target_os = "android"))]
                    picking.set(false);
                    #[cfg(target_os = "android")]
                    picking.set(matches!(&selection, picker::Selection::File(_)));
                    runtime_preferences.borrow_mut().selection(&ui, selection);
                }
                runtime_preferences.borrow_mut().save_with_feedback(&ui);
            }
        }
    });
    let result = ui.run();
    #[cfg(target_os = "android")]
    ANDROID_WINDOW.with(|slot| slot.replace(None));
    if ui.get_screen() == 3 {
        state.borrow().save_active();
    }
    preferences.borrow_mut().save_with_feedback(&ui);
    result
}

#[cfg(target_os = "android")]
thread_local! {
    static ANDROID_WINDOW: RefCell<Option<slint::Weak<AppWindow>>> = const { RefCell::new(None) };
}

#[cfg(target_os = "android")]
#[no_mangle]
pub extern "system" fn Java_org_shogirust_app_ShogiActivity_backRequested(
    _env: jni::JNIEnv<'_>,
    _class: jni::objects::JClass<'_>,
) {
    let _ = std::panic::catch_unwind(queue_android_back);
}

#[cfg(target_os = "android")]
fn queue_android_back() {
    let _ = slint::invoke_from_event_loop(|| {
        use slint::platform::{Key, WindowEvent};
        let Some(ui) = ANDROID_WINDOW.with(|slot| slot.borrow().as_ref()?.upgrade()) else { return };
        let back = ui.global::<BackNavigation>();
        back.set_handled(false);
        ui.window().dispatch_event(WindowEvent::KeyPressed { text: Key::Escape.into() });
        ui.window().dispatch_event(WindowEvent::KeyReleased { text: Key::Escape.into() });
        if !back.get_handled() {
            ui.invoke_navigate_back();
        }
    });
}

#[cfg(target_os = "android")]
fn set_android_screen_awake(enabled: bool) -> bool {
    let context = ndk_context::android_context();
    unsafe {
        let Ok(vm) = jni::JavaVM::from_raw(context.vm().cast()) else { return false };
        let Ok(mut env) = vm.attach_current_thread() else { return false };
        let activity = jni::objects::JObject::from_raw(context.context().cast());
        let result = env.call_method(&activity, "setKeepScreenOn", "(Z)V", &[jni::objects::JValue::Bool(enabled as u8)]);
        if result.is_err() { let _ = env.exception_clear(); }
        result.is_ok()
    }
}
