use crate::Appearance;
use image::{imageops, RgbaImage};
use slint::{Image, SharedPixelBuffer};
use std::{
    sync::{mpsc, Arc},
    thread,
};

type BlurKey = (i32, i32);

struct GlassImages {
    board: RgbaImage,
    piece: RgbaImage,
    reversed_piece: RgbaImage,
}

struct Request {
    key: BlurKey,
    source: Arc<RgbaImage>,
}

pub struct BlurCache {
    requests: mpsc::Sender<Request>,
    results: mpsc::Receiver<(BlurKey, GlassImages)>,
    source: Option<(i32, Arc<RgbaImage>)>,
    displayed: Option<BlurKey>,
    busy: bool,
}

impl BlurCache {
    pub fn new() -> Self {
        let (send, requests) = mpsc::channel::<Request>();
        let (results, receive) = mpsc::channel();
        thread::spawn(move || {
            while let Ok(Request { key, source }) = requests.recv() {
                let longest = source.width().max(source.height());
                let image = if longest > 640 {
                    imageops::resize(
                        &*source,
                        (source.width() * 640 / longest).max(1),
                        (source.height() * 640 / longest).max(1),
                        imageops::FilterType::Triangle,
                    )
                } else {
                    (*source).clone()
                };
                let board = blur(image, key.1 as f32 / 4.0);
                let piece = piece_texture(&board);
                let reversed_piece = imageops::rotate180(&piece);
                if results
                    .send((
                        key,
                        GlassImages {
                            board,
                            piece,
                            reversed_piece,
                        },
                    ))
                    .is_err()
                {
                    break;
                }
            }
        });
        Self {
            requests: send,
            results: receive,
            source: None,
            displayed: None,
            busy: false,
        }
    }

    pub fn update(&mut self, appearance: &Appearance<'_>, width: f32, height: f32) {
        let backdrop = appearance.get_backdrop();
        let size = backdrop.size();
        let longest = size.width.max(size.height);
        let reduction = (640.0 / longest.max(1) as f32).min(1.0);
        let cover_scale = (width / (size.width.max(1) as f32 * reduction))
            .max(height / (size.height.max(1) as f32 * reduction))
            .max(1.0 / 8.0);
        let glass_blur = appearance.get_glass_blur().clamp(0.0, 24.0);
        let radius = if appearance.get_board_texture() == 3 {
            glass_blur / cover_scale
        } else {
            glass_blur
        };
        let key = (
            appearance.get_backdrop_version(),
            (radius * 4.0).round() as i32,
        );
        let active = appearance.get_board_texture() == 3 || appearance.get_piece_texture() == 3;
        if self.displayed.is_some_and(|displayed| displayed.0 != key.0) {
            appearance.set_blurred_backdrop(Image::default());
            appearance.set_piece_glass(Image::default());
            appearance.set_piece_glass_reversed(Image::default());
            self.displayed = None;
        }
        if let Ok((finished, images)) = self.results.try_recv() {
            self.busy = false;
            if active && finished.0 == key.0 {
                appearance.set_blurred_backdrop(slint_image(&images.board));
                appearance.set_piece_glass(slint_image(&images.piece));
                appearance.set_piece_glass_reversed(slint_image(&images.reversed_piece));
                self.displayed = Some(finished);
            }
        }
        if !active
            || (key.1 == 0 && appearance.get_piece_texture() != 3)
            || self.displayed == Some(key)
            || self.busy
        {
            return;
        }
        if self.source.as_ref().map(|(version, _)| *version) != Some(key.0) {
            self.source = backdrop
                .to_rgba8()
                .and_then(|pixels| {
                    RgbaImage::from_raw(pixels.width(), pixels.height(), pixels.as_bytes().to_vec())
                })
                .map(|image| (key.0, Arc::new(image)));
        }
        if let Some((_, source)) = &self.source {
            self.busy = self
                .requests
                .send(Request {
                    key,
                    source: source.clone(),
                })
                .is_ok();
        }
    }
}

fn blur(image: RgbaImage, radius: f32) -> RgbaImage {
    if radius == 0.0 {
        return image;
    }
    let (width, height) = image.dimensions();
    let mut pixels = image.into_raw();
    let mut scratch = vec![0; pixels.len()];

    // Three sliding box passes approximate a Gaussian at a fixed cost per pixel.
    for _ in 0..3 {
        box_pass(
            &pixels,
            &mut scratch,
            height as usize,
            width as usize,
            width as usize * 4,
            4,
            radius,
        );
        box_pass(
            &scratch,
            &mut pixels,
            width as usize,
            height as usize,
            4,
            width as usize * 4,
            radius,
        );
    }
    RgbaImage::from_raw(width, height, pixels).expect("Blur preserves the RGBA dimensions")
}

fn box_pass(
    source: &[u8],
    target: &mut [u8],
    lines: usize,
    length: usize,
    line_step: usize,
    pixel_step: usize,
    radius: f32,
) {
    let whole = radius.floor() as usize;
    let edge_weight = radius.fract();
    let window = (whole * 2 + 1) as f32 + 2.0 * edge_weight;
    for line in 0..lines {
        let start = line * line_step;
        let mut total = [0u32; 4];
        for tap in 0..=whole * 2 {
            let sample = start + tap.saturating_sub(whole).min(length - 1) * pixel_step;
            for channel in 0..4 {
                total[channel] += u32::from(source[sample + channel]);
            }
        }
        for pixel in 0..length {
            let output = start + pixel * pixel_step;
            let outgoing = start + pixel.saturating_sub(whole) * pixel_step;
            let incoming = start + (pixel + whole + 1).min(length - 1) * pixel_step;
            let left_edge = start + pixel.saturating_sub(whole + 1) * pixel_step;
            for channel in 0..4 {
                let edges = f32::from(source[left_edge + channel]) + f32::from(source[incoming + channel]);
                target[output + channel] =
                    ((total[channel] as f32 + edge_weight * edges) / window).round() as u8;
                total[channel] += u32::from(source[incoming + channel]);
                total[channel] -= u32::from(source[outgoing + channel]);
            }
        }
    }
}

fn slint_image(image: &RgbaImage) -> Image {
    Image::from_rgba8(SharedPixelBuffer::clone_from_slice(
        image.as_raw(),
        image.width(),
        image.height(),
    ))
}

fn piece_texture(image: &RgbaImage) -> RgbaImage {
    // Match the pentagonal piece outline. The outline painted by Slint covers the mask edge.
    let mut texture = imageops::resize(image, 100, 112, imageops::FilterType::Triangle);
    for (x, y, pixel) in texture.enumerate_pixels_mut() {
        let x = x as f32 + 0.5;
        let y = y as f32 + 0.5;
        let margin = if y < 17.0 {
            50.0 - (y - 3.0) * 35.0 / 14.0
        } else {
            15.0 - (y - 17.0) * 11.0 / 90.0
        };
        if !(3.0..107.0).contains(&y) || x < margin || x > 100.0 - margin {
            pixel[3] = 0;
        }
    }
    texture
}
