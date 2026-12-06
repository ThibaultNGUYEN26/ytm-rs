//! The library's tall layout: each album, playlist or artist on a tall card with a picture
//! behind it, all side by side in one row that scrolls sideways (wheel or drag).

use std::sync::Arc;

use egui::{Rect, Sense, Ui, UiBuilder, vec2};

use super::Action;
use super::arrive;
use super::banner::{self, Banner};
use super::widgets::{self, card};
use crate::model::{Card, Target};
use crate::theme;

const PAD: f32 = 14.0;
/// Room above the album, which sits a little down from the card's top.
const TOP: f32 = 36.0;
/// The shortest a tall card is: the cover, then room below it for the picture to show.
const MIN_HEIGHT: f32 = 430.0;

/// Set while this layout draws, for the card menu to offer a background.
fn layout_id() -> egui::Id {
    egui::Id::unique("tall-layout")
}

/// The cards, by [`banner::card_key`], that have a picture of their own.
fn own_id() -> egui::Id {
    egui::Id::unique("card-backgrounds")
}

/// What the card menu needs to offer Set background (and Remove): whether this is the tall
/// layout, and whether the card `c` has a picture of its own.
pub fn menu_state(ui: &Ui, c: &Card) -> Option<(String, bool)> {
    let key = banner::card_key(c)?;
    ui.ctx().data(|d| {
        if !d.get_temp::<bool>(layout_id()).unwrap_or(false) {
            return None;
        }
        let own = d.get_temp::<Arc<Vec<String>>>(own_id())?;
        Some((key.clone(), own.contains(&key)))
    })
}

/// The layout button: four squares like a window while the cards are in a grid, a tall
/// rectangle once they're tall. True when it's clicked.
pub fn layout_button(ui: &mut Ui, tall: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(egui::Vec2::splat(38.0), Sense::click());
    let name = if tall { crate::tr!("library-layout-grid") } else { crate::tr!("library-layout-tall") };
    let resp = widgets::named(resp, name).on_hover_text(name).on_hover_cursor(egui::CursorIcon::PointingHand);
    let h = theme::anim_bool(ui.ctx(), resp.id.with("h"), resp.hovered(), 0.15);
    ui.painter().circle_filled(rect.center(), 19.0, theme::glass(0.10 + 0.08 * h));
    let c = rect.center();
    let ink = theme::text();
    let r = egui::CornerRadius::same(2);
    if tall {
        ui.painter().rect_filled(Rect::from_center_size(c, vec2(11.0, 17.0)), r, ink);
    } else {
        for (dx, dy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
            ui.painter().rect_filled(Rect::from_center_size(c + vec2(dx * 4.5, dy * 4.5), egui::Vec2::splat(7.0)), r, ink);
        }
    }
    resp.clicked()
}

/// What differs between playlists and the other tabs.
pub struct Opts<'a> {
    pub pinned: Option<&'a [String]>,
    pub hidden: &'a [String],
    pub hide_owner: bool,
}

/// Where the row is scrolled, kept between frames (the row scrolls by hand, so a drag
/// anywhere on it moves it, even one that starts on a card).
#[derive(Clone, Copy, Default)]
struct Scroll {
    offset: f32,
    max: f32,
    /// A press that began on the row, not let go yet.
    grab: bool,
}

/// The cards that have been in view since the library was shown, and when each first was,
/// so they come up one after another at load (not again as you scroll: that is driven by the
/// scroll itself, see `strip`).
#[derive(Clone, Default)]
struct Seen {
    group: Option<f64>,
    /// When a card first came into view, and its place among those that did together.
    cards: std::collections::HashMap<String, (f64, usize)>,
}

/// The cards in `order`, each over its background (`backgrounds`, in the same order), in a
/// row as tall as the page lets it be, scrolled sideways by the wheel or by dragging.
pub fn strip(ui: &mut Ui, cards: &[Card], order: &[usize], backgrounds: &[Option<Banner>], opts: &Opts, acts: &mut Vec<Action>) {
    let own: Vec<String> = order.iter().zip(backgrounds).filter(|(_, b)| b.is_some()).filter_map(|(&i, _)| banner::card_key(&cards[i])).collect();
    ui.ctx().data_mut(|d| {
        d.insert_temp(layout_id(), true);
        d.insert_temp(own_id(), Arc::new(own));
    });
    // All the height the page has left (its visible bottom, not the scrolling content's).
    // Measured from where the row sits when the page isn't scrolled: scrolling the page moves
    // the row up, and measuring from there would make the cards taller as it scrolls.
    let clip = ui.clip_rect();
    let (size_key, top_id) = ((clip.width() as i32, clip.height() as i32), egui::Id::unique("library-tall-top"));
    let top = match ui.ctx().data(|d| d.get_temp::<((i32, i32), f32)>(top_id)) {
        Some((k, t)) if k == size_key => t.max(ui.cursor().min.y),
        _ => ui.cursor().min.y,
    };
    ui.ctx().data_mut(|d| d.insert_temp(top_id, (size_key, top)));
    // Leaving the page its own bottom padding, so it has nothing to scroll.
    let height = (clip.bottom() - top - 56.0).clamp(MIN_HEIGHT, 1100.0);
    let width = (height * 0.36).clamp(160.0, 330.0);
    let area = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), height));

    let id = egui::Id::unique("library-tall-scroll");
    let mut st = ui.ctx().data(|d| d.get_temp::<Scroll>(id)).unwrap_or_default();
    if ui.rect_contains_pointer(area) {
        let wheel = ui.input(|i| i.smooth_scroll_delta);
        if wheel != vec2(0.0, 0.0) {
            // The wheel moves it sideways whichever way it turns.
            st.offset -= wheel.x + wheel.y;
            ui.input_mut(|i| i.smooth_scroll_delta = vec2(0.0, 0.0));
        }
    }
    // This page has nothing to scroll down to: the wheel only moves the row.
    ui.input_mut(|i| i.smooth_scroll_delta = vec2(0.0, 0.0));
    let (pressed, down, drag, delta) = ui.input(|i| (i.pointer.primary_pressed() && i.pointer.press_origin().is_some_and(|p| area.contains(p)), i.pointer.primary_down(), i.pointer.is_decidedly_dragging(), i.pointer.delta()));
    st.grab = (st.grab || pressed) && down;
    if st.grab && drag {
        st.offset -= delta.x;
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    }
    st.offset = st.offset.clamp(0.0, st.max);

    // The cards come up from below, fading in one after another, as the library first shows
    // and as scrolling brings new ones into view.
    let group = arrive::group(ui, "library-tall");
    let seen_id = egui::Id::unique("library-tall-seen");
    let mut seen = ui.ctx().data(|d| d.get_temp::<Seen>(seen_id)).unwrap_or_default();
    if seen.group != group {
        seen = Seen { group, cards: Default::default() };
    }
    let mut fresh = 0;
    let out = egui::ScrollArea::horizontal()
        .id_salt("library-tall")
        .auto_shrink([false, true])
        .scroll_source(egui::scroll_area::ScrollSource::NONE)
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .horizontal_scroll_offset(st.offset)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 40.0;
                for (&i, bg) in order.iter().zip(backgrounds) {
                    let pin = opts.pinned.map(|p| matches!(&cards[i].target, Target::Playlist(id) if p.contains(id)));
                    let bare = if opts.hide_owner && matches!(cards[i].target, Target::Playlist(_)) { super::collections::without_owner(&cards[i]) } else { None };
                    let c = bare.as_ref().unwrap_or(&cards[i]);
                    let faded = matches!(&cards[i].target, Target::Playlist(id) if opts.hidden.contains(id));
                    let opacity = ui.opacity();
                    if faded {
                        ui.multiply_opacity(0.45);
                    }
                    let key = banner::card_key(&cards[i]).unwrap_or_else(|| cards[i].title.clone());
                    let at = Rect::from_min_size(ui.cursor().min, vec2(width, height));
                    let shown = at.intersect(ui.clip_rect());
                    let frac = if shown.is_positive() { shown.width() / at.width() } else { 0.0 };
                    // A card first in view as the library shows comes up one after another.
                    let mut first = seen.cards.get(&key).copied();
                    if group.is_some() && first.is_none() && frac > 0.0 {
                        first = Some((ui.input(|i| i.time), fresh));
                        fresh += 1;
                        seen.cards.insert(key, first.unwrap_or_default());
                    }
                    // Over the scroll, a card fades and sinks as it nears an edge and rises as it
                    // comes in: the part in view sets how far (so the edges are never empty).
                    let alpha = arrive::ease(0.0, 0.9, frac);
                    arrive::shift(ui, 60.0 * (1.0 - alpha), alpha, |ui| {
                        arrive::item_paced(ui, first.map(|f| f.0), first.map_or(0, |f| f.1), 60.0, 2.0, |ui| one(ui, c, bg.as_ref(), vec2(width, height), pin, acts))
                    });                    ui.set_opacity(opacity);
                }
            });
        });
    st.max = (out.content_size.x - out.inner_rect.width()).max(0.0);
    ui.ctx().data_mut(|d| {
        d.insert_temp(id, st);
        d.insert_temp(seen_id, seen);
        d.insert_temp(layout_id(), false);
    });
}

/// Room under a tall card's background for its title and track count.
const TEXT_H: f32 = 76.0;

/// One tall card of `size`: its background with the album at the top, and the title and
/// track count under the background, outside it.
fn one(ui: &mut Ui, c: &Card, bg: Option<&Banner>, size: egui::Vec2, pin: Option<bool>, acts: &mut Vec<Action>) {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    let back = Rect::from_min_size(rect.min, vec2(size.x, size.y - TEXT_H));
    let radius = theme::card_radius() + 4.0;
    match bg {
        Some(b) => banner::paint(ui, back, b, radius, 0.0),
        None => {
            // Its own cover, stretched over the card and darkened.
            widgets::paint_cover_fill_rounded(ui, back, &c.thumbs, egui::Color32::WHITE, radius);
            ui.painter().rect_filled(back, radius, theme::shade(0.8));
        }
    }
    // The album well inside the card's width, in the middle at the top; the text under the
    // background, across the card's whole width.
    let cover = (size.x - 2.0 * PAD) * 0.78;
    let tall = widgets::TallCard { cover, top: TOP, text_top: back.height() + 10.0, height: size.y };
    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique("card-tall"), tall));
    // A child of its own, so the row's next card starts after this one (a scope would move
    // the row's cursor to the end of the card).
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect));
    card(&mut child, c, size.x, false, pin, acts);
    ui.ctx().data_mut(|d| d.remove::<widgets::TallCard>(egui::Id::unique("card-tall")));
}