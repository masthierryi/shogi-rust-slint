use crate::{picker::Selection, AppWindow, Appearance, Theme};
use serde::{Deserialize, Serialize};
use slint::{Color, ComponentHandle, Image, SharedPixelBuffer};
use std::{
    fs,
    io::{self, Cursor, Read},
    path::{Path, PathBuf},
};

const MAX_IMAGE_BYTES: u64 = 20 * 1024 * 1024;
const LEGACY_BACKDROP: &str = "backdrop.image";
#[cfg(target_os = "android")]
const ANDROID_BACKDROP: &str = "custom_background.png";

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Settings {
    theme: i32,
    style: i32,
    piece_shape: String,
    style_version: u8,
    #[serde(deserialize_with = "deserialize_board_texture")]
    board_texture: i32,
    piece_texture: i32,
    board_color: u32,
    piece_color: u32,
    normal_ink: u32,
    promoted_ink: u32,
    board_opacity: f32,
    piece_opacity: f32,
    #[serde(skip_serializing)]
    board_dim: Option<f32>,
    piece_dim: f32,
    grid_color: u32,
    grid_opacity: f32,
    board_border_color: u32,
    piece_border_color: u32,
    #[serde(skip_serializing)]
    blur_intensity: Option<f32>,
    glass_blur: Option<f32>,
    backdrop: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    backdrop_path: Option<String>,
    move_sound: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: 0,
            style: 0,
            piece_shape: "Traditional".into(),
            style_version: 0,
            board_texture: 1,
            piece_texture: 1,
            board_color: 0xffd6ac70,
            piece_color: 0xfff3d29c,
            normal_ink: 0xff272018,
            promoted_ink: 0xffa02b25,
            board_opacity: 0.75,
            piece_opacity: 0.75,
            board_dim: None,
            piece_dim: 0.12,
            grid_color: 0,
            grid_opacity: 0.70,
            board_border_color: 0,
            piece_border_color: 0,
            blur_intensity: None,
            glass_blur: None,
            backdrop: false,
            backdrop_path: None,
            move_sound: true,
        }
    }
}

impl Settings {
    fn capture(ui: &AppWindow) -> Self {
        let appearance = ui.global::<Appearance>();
        Self {
            theme: ui.global::<Theme>().get_index(),
            style: appearance.get_style(),
            piece_shape: ["Traditional", "Squircle", "Circle", "Mahjong", "None"]
                .get(appearance.get_piece_shape() as usize).unwrap_or(&"Traditional").to_string(),
            style_version: 1,
            board_texture: appearance.get_board_texture(),
            piece_texture: appearance.get_piece_texture(),
            board_color: appearance.get_board_color().as_argb_encoded(),
            piece_color: appearance.get_piece_color().as_argb_encoded(),
            normal_ink: appearance.get_normal_ink().as_argb_encoded(),
            promoted_ink: appearance.get_promoted_ink().as_argb_encoded(),
            board_opacity: appearance.get_board_opacity(),
            piece_opacity: appearance.get_piece_opacity(),
            board_dim: None,
            piece_dim: appearance.get_piece_dim(),
            grid_color: appearance.get_grid_color().as_argb_encoded(),
            grid_opacity: appearance.get_grid_opacity(),
            board_border_color: appearance.get_board_border_color().as_argb_encoded(),
            piece_border_color: appearance.get_piece_border_color().as_argb_encoded(),
            blur_intensity: None,
            glass_blur: Some(appearance.get_glass_blur()),
            backdrop: appearance.get_backdrop().size().width != 0,
            backdrop_path: None,
            move_sound: appearance.get_move_sound(),
        }
    }

    fn apply(&self, ui: &AppWindow) {
        let appearance = ui.global::<Appearance>();
        ui.global::<Theme>().set_index(self.theme.clamp(0, 15));
        let style = if self.style_version == 0 {
            // Preserve existing styles and migrate the removed two-character style to Formal.
            match self.style {
                1 | 3 => 1,
                2 => 2,
                4 => 3,
                5 => 4,
                _ => 0,
            }
        } else {
            self.style.clamp(0, 4)
        };
        appearance.set_style(style);
        appearance.set_move_sound(self.move_sound);
        appearance.set_piece_shape(match self.piece_shape.as_str() {
            "Squircle" => 1, "Circle" => 2, "Mahjong" => 3, "None" => 4, _ => 0,
        });
        appearance.set_grid_color(Color::from_argb_encoded(self.grid_color));
        appearance.set_grid_opacity(self.grid_opacity.clamp(0.0, 1.0));
        appearance.set_board_border_color(Color::from_argb_encoded(self.board_border_color));
        appearance.set_piece_border_color(Color::from_argb_encoded(self.piece_border_color));
        let was_transparent = self.board_texture == 4;
        let blur = self.glass_blur.unwrap_or_else(|| {
            if was_transparent { 0.0 } else { self.blur_intensity.unwrap_or(55.0) / 5.0 }
        });
        appearance.set_glass_blur(blur.clamp(0.0, 24.0));
        appearance.set_board_texture(self.board_texture.clamp(0, 3));
        appearance.set_piece_texture(self.piece_texture.clamp(0, 4));
        appearance.set_board_color(Color::from_argb_encoded(
            if was_transparent { 0xff000000 } else { self.board_color },
        ));
        appearance.set_piece_color(Color::from_argb_encoded(self.piece_color));
        appearance.set_normal_ink(Color::from_argb_encoded(self.normal_ink));
        appearance.set_promoted_ink(Color::from_argb_encoded(self.promoted_ink));
        let opacity = if was_transparent { self.board_dim.unwrap_or(0.0) } else { self.board_opacity };
        appearance.set_board_opacity(opacity.clamp(0.0, 1.0));
        appearance.set_piece_opacity(self.piece_opacity.clamp(0.1, 1.0));
        appearance.set_piece_dim(self.piece_dim.clamp(0.0, 1.0));
    }
}

fn deserialize_board_texture<'de, D>(deserializer: D) -> Result<i32, D::Error>
where
    D: serde::Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum SavedMaterial {
        Index(i32),
        Name(String),
    }
    Ok(match SavedMaterial::deserialize(deserializer)? {
        SavedMaterial::Index(index) => index,
        SavedMaterial::Name(name) => match name.as_str() {
            "Solid" => 0,
            "Wood" => 1,
            "Brushed Steel" => 2,
            "Glass" | "Frosted Glass" => 3,
            "Transparent" => 4,
            _ => 1,
        },
    })
}

pub struct Preferences {
    directory: Option<PathBuf>,
    saved: Settings,
}

impl Preferences {
    pub fn backup_settings(&self, ui: &AppWindow) -> io::Result<(Settings, Option<Vec<u8>>)> {
        let mut settings = Settings::capture(ui);
        let backdrop = if settings.backdrop {
            let directory = self.directory.as_ref().ok_or_else(|| io::Error::other("No app data folder"))?;
            Some(read_image_bytes(&directory.join(saved_backdrop_path(self.saved.backdrop_path.as_deref())))
                .map_err(|error| io::Error::other(error.to_string()))?)
        } else {
            None
        };
        settings.backdrop_path = None;
        Ok((settings, backdrop))
    }

    pub fn validate_backup(settings: &Settings, backdrop: Option<&[u8]>) -> bool {
        settings.backdrop == backdrop.is_some() && (0..=15).contains(&settings.theme)
            && (0..=4).contains(&settings.style)
            && matches!(settings.piece_shape.as_str(), "Traditional" | "Squircle" | "Circle" | "Mahjong" | "None")
            && (0..=3).contains(&settings.board_texture) && (0..=4).contains(&settings.piece_texture)
            && [settings.board_opacity, settings.piece_opacity, settings.piece_dim, settings.grid_opacity]
                .into_iter().all(|value| (0.0..=1.0).contains(&value))
            && settings.glass_blur.is_none_or(|value| (0.0..=24.0).contains(&value))
            && backdrop.is_none_or(|bytes| bytes.len() as u64 <= MAX_IMAGE_BYTES && decode_image(bytes).is_ok())
    }

    pub fn restore_backup(&mut self, ui: &AppWindow, mut settings: Settings, backdrop: Option<&[u8]>) -> io::Result<()> {
        let directory = self.directory.as_ref().ok_or_else(|| io::Error::other("No app data folder"))?;
        let image = if let Some(bytes) = backdrop {
            let image = decode_image(bytes).map_err(|error| io::Error::other(error.to_string()))?;
            #[cfg(target_os = "android")]
            let filename = ANDROID_BACKDROP;
            #[cfg(not(target_os = "android"))]
            let filename = LEGACY_BACKDROP;
            replace_file(directory, filename, bytes)?;
            settings.backdrop_path = Some(filename.into());
            image
        } else {
            settings.backdrop_path = None;
            Image::default()
        };
        self.write_settings(&settings)?;
        settings.apply(ui);
        let appearance = ui.global::<Appearance>();
        appearance.set_backdrop(image);
        appearance.set_backdrop_version(appearance.get_backdrop_version().wrapping_add(1));
        self.saved = settings;
        Ok(())
    }

    pub fn open(ui: &AppWindow, directory: Option<PathBuf>) -> Self {
        let mut saved = directory
            .as_ref()
            .and_then(|dir| fs::read(dir.join("settings.json")).ok())
            .and_then(|bytes| serde_json::from_slice::<Settings>(&bytes).ok())
            .unwrap_or_default();
        saved.apply(ui);
        if saved.backdrop {
            let appearance = ui.global::<Appearance>();
            let filename = saved_backdrop_path(saved.backdrop_path.as_deref());
            let image = directory.as_ref().and_then(|dir| {
                read_image(&dir.join(filename)).ok().map(|(_, image)| image)
            });
            if let Some(image) = image {
                appearance.set_backdrop(image);
                appearance.set_backdrop_version(appearance.get_backdrop_version().wrapping_add(1));
            } else {
                appearance.set_image_status("The saved backdrop could not be opened.".into());
            }
        }
        let mut current = Settings::capture(ui);
        current.backdrop_path = saved.backdrop_path.take();
        Self {
            directory,
            saved: current,
        }
    }

    pub fn save(&mut self, ui: &AppWindow) -> io::Result<()> {
        let mut current = Settings::capture(ui);
        if current.backdrop {
            current.backdrop_path = self.saved.backdrop_path.clone();
        }
        if current == self.saved {
            return Ok(());
        }
        self.write_settings(&current)?;
        if self.saved.backdrop && !current.backdrop {
            if let Some(directory) = &self.directory {
                let _ = fs::remove_file(directory.join(saved_backdrop_path(self.saved.backdrop_path.as_deref())));
                #[cfg(target_os = "android")]
                let _ = fs::remove_file(directory.join(LEGACY_BACKDROP));
            }
        }
        self.saved = current;
        Ok(())
    }

    pub fn selection(&mut self, ui: &AppWindow, selection: Selection) {
        let appearance = ui.global::<Appearance>();
        match selection {
            Selection::Cancelled => appearance.set_image_status("".into()),
            Selection::Failed => appearance.set_image_status(
                "The image could not be selected. Choose a readable PNG or JPEG.".into(),
            ),
            Selection::File(path) => {
                #[cfg(target_os = "android")]
                if !self.directory.as_ref().is_some_and(|dir| {
                    path.canonicalize().ok().is_some_and(|selected| {
                        dir.join(ANDROID_BACKDROP).canonicalize().is_ok_and(|expected| expected == selected)
                    })
                }) {
                    appearance.set_image_status("The backdrop is outside the app data folder.".into());
                    return;
                }
                let (_bytes, image) = match read_image(&path) {
                    Ok(value) => value,
                    Err(error) => {
                        eprintln!("Could not load backdrop: {error}");
                        appearance.set_image_status(
                            "The selected PNG or JPEG could not be loaded.".into(),
                        );
                        return;
                    }
                };
                #[cfg(not(target_os = "android"))]
                let stored = self
                    .directory
                    .as_ref()
                    .is_some_and(|dir| replace_file(dir, LEGACY_BACKDROP, &_bytes).is_ok());
                #[cfg(not(target_os = "android"))]
                if !stored {
                    appearance.set_image_status("The backdrop could not be saved.".into());
                    return;
                }
                appearance.set_backdrop(image);
                appearance.set_backdrop_version(appearance.get_backdrop_version().wrapping_add(1));
                if appearance.get_board_texture() < 3 {
                    appearance.set_board_texture(3);
                }
                appearance.set_image_status("Backdrop loaded.".into());
                #[cfg(target_os = "android")]
                if self.saved.backdrop_path.as_deref() != Some(ANDROID_BACKDROP) {
                    let mut current = Settings::capture(ui);
                    current.backdrop_path = Some(ANDROID_BACKDROP.into());
                    if let Err(error) = self.write_settings(&current) {
                        eprintln!("Could not save backdrop path: {error}");
                        appearance.set_image_status("The backdrop path could not be saved.".into());
                        return;
                    }
                    self.saved = current;
                }
                self.save_with_feedback(ui);
            }
        }
    }

    pub fn save_with_feedback(&mut self, ui: &AppWindow) {
        if let Err(error) = self.save(ui) {
            eprintln!("Could not save settings: {error}");
            ui.global::<Appearance>()
                .set_image_status("Settings could not be saved.".into());
        }
    }

    fn write_settings(&self, settings: &Settings) -> io::Result<()> {
        let directory = self.directory.as_ref().ok_or_else(|| io::Error::other("No app data folder"))?;
        let bytes = serde_json::to_vec_pretty(settings).map_err(io::Error::other)?;
        replace_file(directory, "settings.json", &bytes)
    }
}

fn saved_backdrop_path(_path: Option<&str>) -> &'static str {
    #[cfg(target_os = "android")]
    if _path == Some(ANDROID_BACKDROP) {
        return ANDROID_BACKDROP;
    }
    LEGACY_BACKDROP
}

fn replace_file(directory: &Path, filename: &str, data: &[u8]) -> io::Result<()> {
    fs::create_dir_all(directory)?;
    let temporary = directory.join(format!("{filename}.tmp"));
    fs::write(&temporary, data)?;
    fs::rename(&temporary, directory.join(filename))
}

fn read_image_bytes(path: &Path) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(MAX_IMAGE_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_IMAGE_BYTES {
        return Err(io::Error::other("Image exceeds import limit").into());
    }
    Ok(bytes)
}

fn read_image(path: &Path) -> Result<(Vec<u8>, Image), Box<dyn std::error::Error>> {
    let bytes = read_image_bytes(path)?;
    let image = decode_image(&bytes)?;
    Ok((bytes, image))
}

fn decode_image(bytes: &[u8]) -> Result<Image, Box<dyn std::error::Error>> {
    let mut reader = image::io::Reader::new(Cursor::new(bytes)).with_guessed_format()?;
    if !matches!(
        reader.format(),
        Some(image::ImageFormat::Png | image::ImageFormat::Jpeg)
    ) {
        return Err(io::Error::other("Unsupported image format").into());
    }
    let mut limits = image::io::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    reader.limits(limits);
    let decoded = reader.decode()?;
    if decoded.width() > 4096 || decoded.height() > 4096 {
        return Err(io::Error::other("Image exceeds dimension limit").into());
    }
    #[cfg(target_os = "android")]
    let decoded = if decoded.width().max(decoded.height()) > 1280 {
        decoded.resize(1280, 1280, image::imageops::FilterType::Triangle)
    } else {
        decoded
    };
    let rgba = decoded.into_rgba8();
    let buffer = SharedPixelBuffer::clone_from_slice(rgba.as_raw(), rgba.width(), rgba.height());
    Ok(Image::from_rgba8(buffer))
}
