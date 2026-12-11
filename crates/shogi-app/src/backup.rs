use crate::{
    picker::{self, Selection},
    preferences::{Preferences, Settings},
    session::Session,
    store::ProgressBackup,
    AppWindow, BackupControls,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
use slint::ComponentHandle;
use std::{
    cell::{Cell, RefCell},
    fs,
    io::{self, Read},
    rc::Rc,
    sync::mpsc,
};
#[cfg(target_os = "android")]
use std::path::PathBuf;

const MAX_BYTES: u64 = 100 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
struct Backup {
    schema_version: u32,
    exported_at: String,
    progress: ProgressBackup,
    #[serde(deserialize_with = "read_preferences")]
    preferences: Settings,
    backdrop: Option<String>,
}

fn read_preferences<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Settings, D::Error> {
    let preferences = serde_json::Value::deserialize(input)?;
    if ![
        "theme",
        "style",
        "piece_shape",
        "board_texture",
        "piece_texture",
        "board_color",
        "piece_color",
        "normal_ink",
        "promoted_ink",
        "grid_opacity",
        "move_sound",
        "backdrop",
    ]
    .iter()
    .all(|field| preferences.get(*field).is_some())
    {
        return Err(serde::de::Error::custom(
            "Backup preferences are incomplete",
        ));
    }
    serde_json::from_value(preferences).map_err(serde::de::Error::custom)
}

impl Backup {
    fn read(path: &std::path::Path) -> Result<(Self, Option<Vec<u8>>), Box<dyn std::error::Error>> {
        let mut bytes = Vec::new();
        fs::File::open(path)?
            .take(MAX_BYTES + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(io::Error::other("Backup exceeds the size limit").into());
        }
        let mut backup: Self = serde_json::from_slice(&bytes)?;
        if backup.schema_version != 1 {
            return Err(io::Error::other("Unsupported backup version").into());
        }
        let backdrop = backup
            .backdrop
            .take()
            .map(|encoded| STANDARD.decode(encoded))
            .transpose()?;
        if backup.exported_at.len() != 20
            || !backup.exported_at.ends_with('Z')
            || !backup.progress.validate()
            || !Preferences::validate_backup(&backup.preferences, backdrop.as_deref())
        {
            return Err(io::Error::other("Invalid backup data").into());
        }
        Ok((backup, backdrop))
    }
}

pub struct BackupFlow {
    results: mpsc::Receiver<Selection>,
    export: Rc<RefCell<Option<Vec<u8>>>>,
    #[cfg(target_os = "android")]
    directory: Option<PathBuf>,
    pending: Rc<RefCell<Option<(Backup, Option<Vec<u8>>)>>>,
}

impl BackupFlow {
    pub fn connect(
        ui: &AppWindow,
        session: Rc<RefCell<Session>>,
        preferences: Rc<RefCell<Preferences>>,
        picker_busy: Rc<Cell<bool>>,
        #[cfg(target_os = "android")] directory: Option<PathBuf>,
        #[cfg(target_os = "android")] app: slint::android::AndroidApp,
    ) -> Self {
        let (send, results) = mpsc::channel();
        let export = Rc::new(RefCell::new(None::<Vec<u8>>));
        let pending = Rc::new(RefCell::new(None::<(Backup, Option<Vec<u8>>)>));
        let outbound = export.clone();
        let inbound = pending.clone();
        #[cfg(target_os = "android")]
        let data_dir = directory.clone();
        let weak = ui.as_weak();
        ui.global::<BackupControls>().on_requested(move |action| {
            let Some(ui) = weak.upgrade() else { return };
            let controls = ui.global::<BackupControls>();
            match action {
                0 => {
                    controls.set_dialog(0);
                    inbound.borrow_mut().take();
                }
                1 | 2 if !picker_busy.get() && !controls.get_busy() => {
                    if action == 1 {
                        let encoded = (|| -> Result<Vec<u8>, Box<dyn std::error::Error>> {
                            let state = session.borrow();
                            let db = state.store.as_ref().ok_or_else(|| {
                                io::Error::other("Progress storage is unavailable")
                            })?;
                            let (exported_at, progress) = db.export_progress()?;
                            let (preferences, backdrop) =
                                preferences.borrow().backup_settings(&ui)?;
                            let backdrop = backdrop.map(|bytes| STANDARD.encode(bytes));
                            let bytes = serde_json::to_vec(&Backup {
                                schema_version: 1,
                                exported_at,
                                progress,
                                preferences,
                                backdrop,
                            })?;
                            if bytes.len() as u64 > MAX_BYTES {
                                return Err(
                                    io::Error::other("Backup exceeds the size limit").into()
                                );
                            }
                            #[cfg(target_os = "android")]
                            fs::write(
                                data_dir
                                    .as_ref()
                                    .ok_or_else(|| io::Error::other("No app data folder"))?
                                    .join("backup-export.tmp"),
                                &bytes,
                            )?;
                            Ok(bytes)
                        })();
                        match encoded {
                            Ok(bytes) => *outbound.borrow_mut() = Some(bytes),
                            Err(error) => {
                                alert(&controls, &format!("Could not export the save. {error}"));
                                return;
                            }
                        }
                    }
                    controls.set_status("".into());
                    controls.set_busy(true);
                    #[cfg(target_os = "android")]
                    picker::backup(&app, action == 1, send.clone());
                    #[cfg(not(target_os = "android"))]
                    picker::backup(action == 1, send.clone());
                }
                3 if !controls.get_busy() => controls.set_dialog(2),
                4 if matches!(controls.get_dialog(), 1 | 2) => {
                    let mut state = session.borrow_mut();
                    let backup = inbound.borrow_mut().take();
                    let importing = controls.get_dialog() == 1;
                    let result = (|| -> Result<(), Box<dyn std::error::Error>> {
                        let db = state
                            .store
                            .as_ref()
                            .ok_or_else(|| io::Error::other("Progress storage is unavailable"))?;
                        if importing {
                            let (backup, backdrop) = backup
                                .ok_or_else(|| io::Error::other("No backup is ready to import"))?;
                            let (_, previous) = db.export_progress()?;
                            db.replace_progress(Some(&backup.progress))?;
                            if let Err(error) = preferences.borrow_mut().restore_backup(
                                &ui,
                                backup.preferences,
                                backdrop.as_deref(),
                            ) {
                                db.replace_progress(Some(&previous))?;
                                return Err(error.into());
                            }
                        } else {
                            db.replace_progress(None)?;
                            db.save_active(None)?;
                        }
                        Ok(())
                    })();
                    match result {
                        Ok(()) => {
                            state.home(&ui);
                            ui.set_screen(5);
                            controls.set_dialog(0);
                            controls.set_status(
                                if importing {
                                    "Save imported."
                                } else {
                                    "Progress reset."
                                }
                                .into(),
                            );
                        }
                        Err(error) => {
                            alert(&controls, &format!("Could not update progress. {error}"))
                        }
                    }
                }
                _ => {}
            }
        });
        Self {
            results,
            export,
            #[cfg(target_os = "android")]
            directory,
            pending,
        }
    }

    pub fn poll(&self, ui: &AppWindow) {
        let Ok(result) = self.results.try_recv() else {
            return;
        };
        let outbound = self.export.borrow_mut().take();
        let controls = ui.global::<BackupControls>();
        controls.set_busy(false);
        match (result, outbound) {
            (Selection::Cancelled, _) => {}
            (Selection::Failed, _) => alert(
                &controls,
                "The backup document could not be opened or saved.",
            ),
            (Selection::File(path), Some(bytes)) => {
                #[cfg(target_os = "android")]
                let written = {
                    drop((path, bytes));
                    Ok::<_, io::Error>(())
                };
                #[cfg(not(target_os = "android"))]
                let written = fs::write(path, bytes);
                match written {
                    Ok(()) => controls.set_status("Save exported.".into()),
                    Err(error) => alert(&controls, &format!("Could not write the backup. {error}")),
                }
            }
            (Selection::File(path), None) => {
                match Backup::read(&path) {
                    Ok(backup) => {
                        *self.pending.borrow_mut() = Some(backup);
                        controls.set_dialog(1);
                    }
                    Err(error) => alert(&controls, &format!("Invalid save file. {error}")),
                }
                #[cfg(target_os = "android")]
                let _ = fs::remove_file(path);
            }
        }
        #[cfg(target_os = "android")]
        if let Some(directory) = &self.directory {
            let _ = fs::remove_file(directory.join("backup-export.tmp"));
        }
    }
}

fn alert(controls: &BackupControls<'_>, message: &str) {
    controls.set_status(message.into());
    controls.set_dialog(3);
}
