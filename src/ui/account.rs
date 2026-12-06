//! The Google and Spotify sign-in windows, and uploading songs to the account.

use std::sync::atomic::Ordering;

use crate::backend::Req;

use super::App;

/// The system file picker for a picture; it runs on its own thread, which reads the file
/// into `slot`.
fn pick_picture(slot: std::sync::Arc<std::sync::Mutex<Option<super::PickedIcon>>>, ctx: &egui::Context) {
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let file = rfd::FileDialog::new().set_title(crate::tr!("dialog-change-picture")).add_filter("Images", &["jpg", "jpeg", "png", "webp"]).pick_file();
        if let Some(file) = file {
            *slot.lock().unwrap() = Some(std::fs::read(file).map_err(Into::into));
            ctx.request_repaint();
        }
    });
}

impl App {
    /// Open the system file picker for songs to upload; it runs on its own thread.
    pub(super) fn pick_uploads(&self, ctx: &egui::Context) {
        let (slot, ctx) = (self.picked_uploads.clone(), ctx.clone());
        std::thread::spawn(move || {
            let files = rfd::FileDialog::new().set_title(crate::tr!("nav-upload-music")).add_filter("Audio", UPLOAD_EXTS).pick_files();
            if let Some(files) = files {
                *slot.lock().unwrap() = Some(files);
                ctx.request_repaint();
            }
        });
    }

    /// Open the system file picker for a playlist's new picture; it runs on its own thread,
    /// which also makes the picture a cover, for Edit playlist to show and send. Marked
    /// with the playlist it's for, so it never lands in another one's dialog.
    pub(super) fn pick_cover(&self, ctx: &egui::Context, playlist: String) {
        let (slot, ctx) = (self.picked_cover.clone(), ctx.clone());
        std::thread::spawn(move || {
            let file = rfd::FileDialog::new().set_title(crate::tr!("dialog-change-picture")).add_filter("Images", &["jpg", "jpeg", "png", "webp"]).pick_file();
            if let Some(file) = file {
                *slot.lock().unwrap() = Some((playlist, std::fs::read(file).map_err(Into::into).and_then(|b| crate::art::playlist_cover(&b))));
                ctx.request_repaint();
            }
        });
    }

    /// Open the system file picker for the app icon's picture; it runs on its own
    /// thread, which reads the file.
    pub(super) fn pick_icon(&self, ctx: &egui::Context) {
        pick_picture(self.picked_icon.clone(), ctx);
    }

    /// The same for the top-left logo.
    pub(super) fn pick_logo(&self, ctx: &egui::Context) {
        pick_picture(self.picked_logo.clone(), ctx);
    }

    /// Use the logo the picker handed over, if one came.
    pub(super) fn use_picked_logo(&mut self, ctx: &egui::Context) {
        let Some(bytes) = self.picked_logo.lock().unwrap().take() else { return };
        match bytes.and_then(|b| crate::appicon::set_logo(self.backend.data_dir(), &b)) {
            Err(e) => self.toast(crate::tr!("status-picture-failed", error = e.to_string().as_str())),
            Ok(png) => self.show_logo(ctx, Some(png)),
        }
    }

    /// Show `png` in the sidebar's top left, or with `None` the red play button again.
    pub(super) fn show_logo(&mut self, ctx: &egui::Context, png: Option<Vec<u8>>) {
        if png.is_none() {
            crate::appicon::clear_logo(self.backend.data_dir());
        }
        if let Some((old, _)) = std::mem::replace(&mut self.brand_logo, png.map(super::new_brand_logo)) {
            ctx.forget_image(&old);
        }
    }

    /// Use the picture the picker handed over, if one came.
    pub(super) fn use_picked_icon(&mut self, ctx: &egui::Context) {
        let Some(bytes) = self.picked_icon.lock().unwrap().take() else { return };
        match bytes.and_then(|b| crate::appicon::set_custom(self.backend.data_dir(), &b)) {
            Err(e) => self.toast(crate::tr!("status-picture-failed", error = e.to_string().as_str())),
            // Another picture while the custom icon is on is still a change to make.
            Ok(()) => {
                self.app_icon = crate::appicon::CLASSIC;
                self.set_app_icon(ctx, crate::appicon::CUSTOM);
            }
        }
    }

    pub(super) fn upload_files(&mut self, files: Vec<std::path::PathBuf>) {
        let (ok, skipped): (Vec<_>, Vec<_>) = files.into_iter().partition(|f| {
            f.extension().and_then(|e| e.to_str()).is_some_and(|e| UPLOAD_EXTS.contains(&e.to_ascii_lowercase().as_str()))
        });
        if !self.logged_in {
            self.toast(crate::tr!("status-sign-in-upload"));
        } else if ok.is_empty() {
            if !skipped.is_empty() {
                self.toast(crate::tr!("status-upload-formats"));
            }
        } else {
            self.toast(crate::tr!("status-uploading", count = ok.len()));
            self.backend.request(Req::Upload(ok));
        }
    }

    pub(super) fn start_spotify_sign_in(&self, ctx: &egui::Context) {
        let xfer = self.transfer.clone();
        if xfer.signing_in.swap(true, Ordering::Relaxed) {
            return;
        }
        let (backend, ctx) = (self.backend.clone(), ctx.clone());
        crate::login::spawn(crate::login::Site::Spotify, xfer.spotify_profile(), move |outcome| {
            match outcome {
                crate::login::Outcome::Cookie(c) => xfer.set_cookie(Some(c), &backend),
                crate::login::Outcome::Cancelled => {}
                crate::login::Outcome::Failed(e) => backend.report_error(crate::tr!("login-spotify-failed", error = e.as_str())),
            }
            xfer.signing_in.store(false, Ordering::Relaxed);
            ctx.request_repaint();
        });
    }

    pub(super) fn start_sign_in(&self, ctx: &egui::Context) {
        if self.signing_in.swap(true, Ordering::Relaxed) {
            return;
        }
        let (backend, busy, ctx) = (self.backend.clone(), self.signing_in.clone(), ctx.clone());
        crate::login::spawn(crate::login::Site::Google, self.backend.login_profile(), move |outcome| {
            match outcome {
                crate::login::Outcome::Cookie(c) => backend.request(Req::SetCookie(c)),
                crate::login::Outcome::Cancelled => {}
                crate::login::Outcome::Failed(e) => backend.report_error(crate::tr!("login-failed", error = e.as_str())),
            }
            busy.store(false, Ordering::Relaxed);
            ctx.request_repaint();
        });
    }
}

/// File types YouTube Music accepts for upload.
const UPLOAD_EXTS: &[&str] = &["mp3", "m4a", "flac", "ogg", "wma"];
