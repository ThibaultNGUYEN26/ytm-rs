//! A playlist's own banner: a picture or GIF picked on this computer, kept as it is in the
//! data folder and shown across the top of that playlist's page.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use egui::{Rect, Ui, Vec2, pos2, vec2};

use super::App;
use crate::theme;

/// The most a banner file may be: a GIF is decoded into every one of its frames.
const MAX_BYTES: usize = 8 * 1024 * 1024;
/// A little taller than the cover, so its rounded bottom shows and the first song stays clear.
const HEIGHT: f32 = 262.0;

#[derive(Clone)]
pub struct Banner {
    /// Different for each picture, so the one shown is never one from before.
    uri: String,
    bytes: Arc<[u8]>,
    size: Vec2,
}

impl Banner {
    fn new(bytes: Vec<u8>) -> anyhow::Result<Self> {
        static COUNT: AtomicU64 = AtomicU64::new(0);
        let (w, h) = image::ImageReader::new(std::io::Cursor::new(&bytes)).with_guessed_format()?.into_dimensions()?;
        anyhow::ensure!(w > 0 && h > 0, "empty picture");
        Ok(Self { uri: format!("bytes://banner/{}", COUNT.fetch_add(1, Ordering::Relaxed)), bytes: bytes.into(), size: vec2(w as f32, h as f32) })
    }
}

/// Each playlist's banner, read from the disk the first time it's wanted (`None`: it has none).
pub type Banners = HashMap<String, Option<Banner>>;

/// A picture the picker handed over, with the playlist it's for.
pub type Picked = Arc<Mutex<Option<(String, anyhow::Result<Vec<u8>>)>>>;

fn path(dir: &std::path::Path, id: &str) -> PathBuf {
    let name: String = id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
    dir.join("banners").join(name)
}

/// The banner behind the top of the page (no room taken), cropped to fill it, moving if
/// it's a GIF.
pub fn show(ui: &mut Ui, b: &Banner) {
    let top = ui.cursor().min;
    let rect = Rect::from_min_max(pos2(ui.max_rect().left(), top.y), pos2(ui.max_rect().right(), top.y + HEIGHT));
    // Rounded like the cover, on all four corners.
    paint(ui, rect, b, theme::card_radius() + 2.0, 0.0);
}

/// `b` filling `rect` (cropped, moving if it's a GIF), rounded, and darkened by `dim`.
pub fn paint(ui: &Ui, rect: Rect, b: &Banner, radius: f32, dim: f32) {
    let (want, have) = (rect.width() / rect.height(), b.size.x / b.size.y);
    let uv = if have > want {
        let s = want / have;
        Rect::from_min_max(pos2((1.0 - s) / 2.0, 0.0), pos2((1.0 + s) / 2.0, 1.0))
    } else {
        let s = have / want;
        Rect::from_min_max(pos2(0.0, (1.0 - s) / 2.0), pos2(1.0, (1.0 + s) / 2.0))
    };
    let radius = egui::CornerRadius::same(radius as u8);
    egui::Image::from_bytes(b.uri.clone(), b.bytes.clone()).uv(uv).corner_radius(radius).show_loading_spinner(false).paint_at(ui, rect);
    ui.painter().rect_filled(rect, radius, theme::shade(dim));
}

/// What a library card's background picture is kept under: apart from the playlist's own
/// banner, which uses the bare id.
pub fn card_key(c: &crate::model::Card) -> Option<String> {
    use crate::model::Target;
    match &c.target {
        Target::Album(id) | Target::Playlist(id) | Target::Artist(id) => Some(format!("card:{id}")),
        Target::Song(_) => None,
    }
}

/// `id`'s banner from `banners`, read from the disk the first time it's wanted.
pub fn lookup(banners: &mut Banners, dir: &std::path::Path, id: &str) -> Option<Banner> {
    banners.entry(id.to_owned()).or_insert_with(|| Banner::new(std::fs::read(path(dir, id)).ok()?).ok()).clone()
}

impl App {
    /// `id`'s banner, if it has one.
    pub(super) fn banner(&mut self, id: &str) -> Option<Banner> {
        lookup(&mut self.banners, self.backend.data_dir(), id)
    }

    /// Open the system file picker for `id`'s banner; it runs on its own thread, which
    /// reads the file.
    pub(super) fn pick_banner(&self, id: String) {
        let (slot, backend) = (self.picked_banner.clone(), self.backend.clone());
        std::thread::spawn(move || {
            let file = rfd::FileDialog::new().set_title(crate::tr!("playlist-set-banner")).add_filter("Images", &["gif", "png", "jpg", "jpeg", "webp"]).pick_file();
            if let Some(file) = file {
                *slot.lock().unwrap() = Some((id, std::fs::read(file).map_err(Into::into)));
                backend.wake();
            }
        });
    }

    /// Keep the banner the picker handed over, if one came, and let go of pictures
    /// that were replaced.
    pub(super) fn use_picked_banner(&mut self, ctx: &egui::Context) {
        for uri in std::mem::take(&mut self.banner_stale) {
            ctx.forget_image(&uri);
        }
        let Some((id, bytes)) = self.picked_banner.lock().unwrap().take() else { return };
        let dir = self.backend.data_dir().to_owned();
        let kept = bytes.and_then(|b| {
            anyhow::ensure!(b.len() <= MAX_BYTES, crate::tr!("playlist-banner-too-big"));
            let banner = Banner::new(b.clone())?;
            let file = path(&dir, &id);
            std::fs::create_dir_all(file.parent().unwrap_or(&dir))?;
            std::fs::write(file, b)?;
            Ok(banner)
        });
        match kept {
            Err(e) => self.toast(crate::tr!("status-picture-failed", error = e.to_string().as_str())),
            Ok(banner) => self.set_banner(&id, Some(banner)),
        }
    }

    fn set_banner(&mut self, id: &str, banner: Option<Banner>) {
        if let Some(Some(old)) = self.banners.insert(id.to_owned(), banner) {
            self.banner_stale.push(old.uri);
        }
    }

    /// Take `id`'s banner away.
    pub(super) fn remove_banner(&mut self, id: &str) {
        let _ = std::fs::remove_file(path(self.backend.data_dir(), id));
        self.set_banner(id, None);
    }
}
