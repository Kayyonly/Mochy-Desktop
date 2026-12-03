// an album or playlist with its cover down the left melting into the colour of the cover's foot (the phone's CoverThemeColor), and its songs in a table on the right

use super::{Covers, Opened};
use crate::backend::Collection;
use crate::gfx::{Backdrop, Color, Edge, Fill, Layer, Mask, Rect, Scene};
use crate::theme::{bold, font, ACCENT, SURFACE, TEXT};
use crate::transport::play_glyph;
use crate::ui::{col, div, icon, id, id_at, image, row, text, El, Reorder, Ui};
use crate::widgets::{bounce, hover};

// the cover takes this much of the width, its last stretch fading and blurring into the page's colour
const COVER_FRAC: f32 = 0.48;
const DISSOLVE: f32 = 300.0;

// the table starts this far across and down, clear of the pill, and rows scrolling up fade out over the band above it
const TABLE_FROM: f32 = 0.53;
const TABLE_TOP: f32 = 116.0;
const FADE_FROM: f32 = 60.0;
const FADE_TO: f32 = 112.0;

// a desktop list with small covers in tight rows, the artist and time columns sized once so the header lines up with every row
const THUMB: f32 = 40.0;
const ROW_PAD: f32 = 6.0;
const NAME_GAP: f32 = 14.0;
const ARTIST_SHARE: f32 = 0.3;
const TIME_W: f32 = 64.0;
const MORE_W: f32 = 32.0;
const GRIP_W: f32 = 28.0;

// a row is its cover plus padding, and rows sit 2 apart, which is what scrolling and a drag count in
const STRIDE: f32 = THUMB + ROW_PAD * 2.0 + 2.0;

// the dragged row's own background, solid so the rows it passes don't show through it
const LIFTED: Color = Color::hex(0x2a2a2a);
const LIST_RIGHT: f32 = 32.0;

// the phone's play pill with the round shuffle beside it (PlaylistDetail.kt), frosted white with dark ink, 33 tall
const PILL_H: f32 = 33.0;
const PILL_FILL: Color = Color::rgba(1.0, 1.0, 1.0, 0.64);
const PILL_INK: Color = Color::hex(0x2f2f2f);

// a small square copy of the cover is fetched just to read its theme colour from
const THEME_SAMPLE: f32 = 56.0;

pub struct CollectionPage {
    pub opened: Opened,
    pub loaded: Option<Result<Collection, String>>,
    // one of your own playlists, whose songs can be dragged into a new order
    pub editable: bool,
}

pub enum Action {
    None,
    Play(usize),
    Shuffle,
    Back,
    Retry,
    // a song's menu, from its ••• (anchored there) or a right click (at the pointer)
    Menu(usize, bool),
}

impl CollectionPage {
    pub fn new(opened: Opened) -> Self {
        Self { opened, loaded: None, editable: false }
    }

    // reads a drag on your own playlist's rows, and a drop moves the song on the page at once so this frame already draws the new order, handing back the song and the one whose spot it took
    pub fn reorder(&mut self, ui: &mut Ui) -> (Reorder, Option<(String, String)>) {
        let count = self.collection().map_or(0, |c| c.songs.len());
        if !self.editable || count == 0 {
            return (Reorder::default(), None);
        }
        let drag = ui.reorder(id("collection-rows"), count, STRIDE, |i| id_at("collection-grip", i));
        let Some((from, to, _)) = drag.dropped else { return (drag, None) };
        let Some(Ok(collection)) = self.loaded.as_mut() else { return (drag, None) };
        let moved = (collection.songs[from].id.clone(), collection.songs[to].id.clone());
        let song = collection.songs.remove(from);
        collection.songs.insert(to, song);
        (drag, Some(moved))
    }

    fn collection(&self) -> Option<&Collection> {
        self.loaded.as_ref().and_then(|r| r.as_ref().ok())
    }

    pub fn cover(&self) -> Option<&str> {
        self.collection().and_then(|c| c.cover.as_deref()).or(self.opened.cover.as_deref())
    }

    pub fn songs(&self) -> &[mochy_core::youtube::models::SongItem] {
        self.collection().map_or(&[], |c| c.songs.as_slice())
    }

    // the page's colour behind everything, and the figma-style square cover (or live animated canvas) melting into a flipped stretched blurred bottom via progressive blur
    pub fn backdrop(&self, scene: &mut Scene, covers: &mut Covers<'_>, area: Rect, theme: Color, live_canvas: Option<crate::gfx::ImageId>, canvas_fade: f32) {
        scene.fill(area, 0.0, theme);
        let url = self.cover().map(str::to_string);
        if let Some(u) = &url {
            let _ = covers.get(u, THEME_SAMPLE, THEME_SAMPLE);
        }
        let cw = area.w * COVER_FRAC;
        let static_pic = url.as_deref().and_then(|u| covers.get(u, cw, cw));
        let Some(active) = live_canvas.or(static_pic) else { return };

        let rect = Rect::new(area.x, area.y, cw, area.h);
        // a true square cover on top, capped at 74% of the height so the blurred panel below always has room for the title and buttons
        let sq = cw.min(area.h * 0.74);
        let overlap = (sq * 0.14).clamp(48.0, 88.0);
        let top_rect = Rect::new(area.x, area.y, cw, sq);
        let bot_y = (area.y + sq - overlap).max(area.y);
        let bot_rect = Rect::new(area.x, bot_y, cw, area.bottom() - bot_y);
        let glare = url.as_deref().map_or(0.0, |u| covers.glare(u));

        scene.push_layer(Layer::new(rect).mask(Mask::linear((rect.right() - DISSOLVE, 0.0), (rect.right(), 0.0), 1.0, 0.0).eased()));

        // 1. blurred flipped bottom extension underneath so the square cover melts into it with zero seam line
        scene.push_layer(Layer::new(bot_rect).blur(32.0));
        scene.image_uv(active, bot_rect, [0.0, 1.0, 1.0, 0.22], 0.0, 1.0);
        scene.pop_layer();

        // 2. crisp square artwork on top, its bottom edge eased smoothly into the blurred reflection below
        scene.push_layer(Layer::new(top_rect).mask(Mask::linear((0.0, area.y + sq - overlap), (0.0, area.y + sq), 1.0, 0.0).eased()));
        if let Some(st) = static_pic {
            if canvas_fade < 0.999 {
                scene.image(st, top_rect, 0.0, 1.0);
            }
        }
        if let Some(cv) = live_canvas {
            if canvas_fade > 0.001 {
                scene.image(cv, top_rect, 0.0, canvas_fade);
            }
        }
        scene.pop_layer();

        // 3. progressive blur on top across the lower transition so the square cover dissolves silkily into the blurred bottom
        let seam_h = (sq * 0.30).clamp(96.0, 175.0);
        let prog_y = (area.y + sq - seam_h).max(area.y);
        let prog_rect = Rect::new(area.x, prog_y, cw, area.bottom() - prog_y);
        scene.backdrop(Backdrop::progressive(prog_rect, 38.0, Edge::Bottom).ramp(0.62));

        // 4. readability shade under title & play/shuffle controls, inside the horizontal dissolve layer
        let foot_y = (area.y + sq - seam_h * 0.5).max(area.y);
        let foot = Rect::new(area.x, foot_y, cw, area.bottom() - foot_y);
        scene.fill(
            foot,
            0.0,
            Fill::Linear {
                from: (0.0, foot.y),
                to: (0.0, foot.bottom()),
                start: Color::TRANSPARENT,
                end: Color::BLACK.with_alpha(0.52 + 0.28 * glare),
            },
        );
        scene.pop_layer();

        // right-edge progressive blur melting the cover stack smoothly into the theme colour behind the song table
        let band = Backdrop::progressive(Rect::new(rect.right() - DISSOLVE - 50.0, area.y, DISSOLVE + 110.0, area.h), 54.0, Edge::Right);
        scene.backdrop(band.mask(Mask::linear((rect.right(), 0.0), (rect.right() + 60.0, 0.0), 1.0, 0.0)));
    }

    // playing is the song playing now, if any, so its row and the play pill can show it
    #[allow(clippy::too_many_arguments)]
    pub fn view<'a>(&'a self, ui: &mut Ui, covers: &mut Covers<'_>, area: Rect, top: f32, playing: Option<&str>, sounding: bool, drag: &Reorder) -> (El<'a>, Action) {
        let mut action = Action::None;
        if ui.clicked(id("collection-back")) {
            action = Action::Back;
        }
        if ui.clicked(id("collection-play")) {
            action = Action::Play(0);
        }
        if ui.clicked(id("collection-shuffle")) {
            action = Action::Shuffle;
        }
        if ui.clicked(id("collection-retry")) {
            action = Action::Retry;
        }
        let cw = area.w * COVER_FRAC;
        let pad_x = (cw * 0.12).clamp(36.0, 96.0);
        let title_size = (area.w * 0.022).clamp(24.0, 36.0);
        let (title, subtitle) = match self.collection() {
            Some(c) => (c.title.as_str(), c.subtitle.as_str()),
            None => (self.opened.title.as_str(), ""),
        };
        let mine = self.songs().iter().any(|s| Some(s.id.as_str()) == playing);

        let sounding_here = mine && sounding;
        let play_id = id("collection-play");
        let play_lit = hover(ui, play_id);
        let play_press = bounce(ui, play_id, 1.04, 0.93);
        let glyph = play_glyph(ui, play_id, sounding_here, (12.0, 14.0), PILL_INK);
        let play = row()
            .id(play_id)
            .h(PILL_H)
            .pad(0.0, 17.0, 0.0, 19.0)
            .gap(8.0)
            .align_center()
            .radius(PILL_H * 0.5)
            .bg(PILL_FILL.lerp(Color::WHITE.with_alpha(0.8), play_lit))
            .scale(play_press)
            .child(glyph)
            .child(text(if sounding_here { "Pause" } else { "Play" }, bold(14.0, PILL_INK)));
        let shuffle_id = id("collection-shuffle");
        let shuffle_lit = hover(ui, shuffle_id);
        let shuffle_press = bounce(ui, shuffle_id, 1.06, 0.92);
        let shuffle = row()
            .id(shuffle_id)
            .size(PILL_H, PILL_H)
            .radius(PILL_H * 0.5)
            .center()
            .bg(PILL_FILL.lerp(Color::WHITE.with_alpha(0.8), shuffle_lit))
            .scale(shuffle_press)
            .child(icon("shuffle", 15.0, PILL_INK));
        let words = col()
            .absolute(None, None, Some(area.h * 0.08), Some(pad_x))
            .w(cw - pad_x * 1.5)
            .child(text(title, bold(title_size, TEXT).tracking(-0.04).line_height(1.05).lines(2)))
            .child_if(!subtitle.is_empty(), || text(subtitle, font(14.0, Color::WHITE.with_alpha(0.75)).lines(1)).margin(4.0, 0.0, 0.0, 0.0))
            .child(row().gap(9.0).align_center().margin(14.0, 0.0, 0.0, 0.0).child(play).child(shuffle));

        // the column titles scroll with the songs, so the list reads as one table
        let table_x = area.w * TABLE_FROM;
        let artist_w = ((area.w - table_x - LIST_RIGHT) * ARTIST_SHARE).round();
        let table = col().absolute(Some(0.0), Some(0.0), Some(0.0), Some(table_x)).child(self.rows(ui, covers, playing, artist_w, top.max(TABLE_TOP), area.h, drag, &mut action));
        (div().w_full().h_full().child(words).child(table), action)
    }

    // the back button, drawn after the frosted bar under the pill so the bar never blurs it away
    pub fn back_button<'a>(&self, ui: &mut Ui, back_x: f32, top: f32) -> El<'a> {
        let back_id = id("collection-back");
        let back_lit = hover(ui, back_id);
        let press = bounce(ui, back_id, 1.06, 0.92);
        row()
            .id(back_id)
            .absolute(Some(top - 6.0), None, None, Some(back_x))
            .size(36.0, 36.0)
            .radius(18.0)
            .center()
            .glass(crate::theme::GLASS_BLUR, crate::theme::GLASS_SATURATION)
            .bg(Color::BLACK.with_alpha(0.35 + 0.15 * back_lit))
            .stroke(0.75, Color::WHITE.with_alpha(0.08))
            .scale(press)
            .child(icon("arrowLeft", 16.0, TEXT))
    }

    // the page's own colour over the band above the table so rows scrolling up fade out instead of being cut off, a gradient costs nothing where a mask layer would redraw the whole table
    pub fn top_fade(&self, scene: &mut Scene, area: Rect, theme: Color) {
        let x = area.x + area.w * TABLE_FROM;
        let band = Rect::new(x, area.y, area.right() - x, FADE_TO);
        let solid = Rect::new(x, area.y, band.w, FADE_FROM);
        scene.fill(solid, 0.0, theme);
        scene.fill(Rect::new(x, area.y + FADE_FROM, band.w, FADE_TO - FADE_FROM), 0.0, Fill::Linear { from: (0.0, area.y + FADE_FROM), to: (0.0, area.y + FADE_TO), start: theme, end: theme.with_alpha(0.0) });
    }

    #[allow(clippy::too_many_arguments)]
    fn rows<'a>(&'a self, ui: &mut Ui, covers: &mut Covers<'_>, playing: Option<&str>, artist_w: f32, top: f32, viewport_h: f32, drag: &Reorder, action: &mut Action) -> El<'a> {
        let list_id = id("collection-rows");
        let list = col().scroll_y(list_id).grow(1.0).min_h(0.0).gap(2.0).pad(top, LIST_RIGHT, 60.0, 0.0).child(header(artist_w, self.editable));
        match &self.loaded {
            None => {
                let block = |w: f32| div().h(12.0).w(w).radius(6.0).bg(Color::WHITE.with_alpha(0.12));
                let skeleton = move |_| row().gap(NAME_GAP).p(ROW_PAD).child(div().size(THUMB, THUMB).radius(8.0).bg(Color::WHITE.with_alpha(0.12))).child(block(180.0));
                list.children((0..10).map(skeleton))
            }
            Some(Err(message)) => list
                .child(text(message.as_str(), font(15.0, Color::WHITE.with_alpha(0.75))))
                .child(row().id(id("collection-retry")).self_start().h(34.0).px(18.0).radius(17.0).margin(10.0, 0.0, 0.0, 0.0).bg(ACCENT).child(text("Try again", bold(13.0, TEXT)))),
            Some(Ok(collection)) => {
                let count = collection.songs.len();
                let stride = STRIDE;
                let scroll_y = ui.scroll_offset(list_id);
                let head_h = top + 30.0 + 2.0;
                let start = (((scroll_y - head_h) / stride).floor() as isize - 3).clamp(0, count as isize) as usize;
                let end = (((scroll_y - head_h + viewport_h) / stride).ceil() as isize + 3).clamp(start as isize, count as isize) as usize;
                let mut list = list;
                if start > 0 {
                    list = list.child(div().h((start as f32 * stride - 2.0).max(0.0)).no_shrink());
                }
                for (i, song) in collection.songs[start..end].iter().enumerate().map(|(k, s)| (start + k, s)) {
                    let me = id_at("collection-row", i);
                    let more = id_at("collection-more", i);
                    if ui.clicked(me) {
                        *action = Action::Play(i);
                    }
                    if ui.clicked(more) {
                        *action = Action::Menu(i, false);
                    }
                    if ui.context_clicked(me) || ui.context_clicked(more) {
                        *action = Action::Menu(i, true);
                    }
                    let lit = hover(ui, me);
                    let more_lit = hover(ui, more);
                    // the playing song keeps white words, with a speaker over its cover and a faint highlight, instead of turning the accent colour
                    let current = Some(song.id.as_str()) == playing;
                    let thumb = covers.get(&song.thumbnail, THUMB, THUMB);
                    let art = div()
                        .size(THUMB, THUMB)
                        .no_shrink()
                        .radius(8.0)
                        .bg(SURFACE)
                        .clip()
                        .child_opt(thumb.map(|t| image(t).size(THUMB, THUMB)))
                        .child_if(current, || div().absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).center().bg(Color::BLACK.with_alpha(0.45)).child(icon("volume", 16.0, TEXT)));
                    let name = text(song.title.as_str(), bold(14.0, TEXT).lines(1)).min_w(0.0);
                    let more_button = row().id(more).w(MORE_W).h(28.0).no_shrink().radius(14.0).center().bg(Color::WHITE.with_alpha(0.1 * more_lit)).child(icon("more", 15.0, Color::WHITE.with_alpha(0.7 + 0.3 * lit)));
                    let mut line = row()
                        .id(me)
                        .gap(NAME_GAP)
                        .p(ROW_PAD)
                        .radius(12.0)
                        .align_center()
                        .bg(Color::WHITE.with_alpha(0.07 * lit + if current { 0.06 } else { 0.0 }))
                        .child(art)
                        .child(row().grow(1.0).min_w(0.0).child(name))
                        .child(cell(song.artist_names(), artist_w))
                        .child(cell(song.duration.map(clock).unwrap_or_default(), TIME_W))
                        .child(more_button);
                    if self.editable {
                        // the grip sits past the menu button, where the phone puts its drag handle
                        let grip = id_at("collection-grip", i);
                        let grip_lit = hover(ui, grip);
                        line = line.child(row().id(grip).w(GRIP_W).h(28.0).no_shrink().radius(14.0).center().bg(Color::WHITE.with_alpha(0.1 * grip_lit)).child(icon("list", 14.0, Color::WHITE.with_alpha(0.45 + 0.4 * lit.max(grip_lit)))));
                        let shift = ui.reorder_shift(drag, i, id(&song.id), STRIDE);
                        if drag.lifts(i) {
                            line = line.bg(LIFTED).shadow(10.0, 24.0, Color::BLACK.with_alpha(0.4)).scale(1.01);
                        }
                        line = line.offset(0.0, shift);
                    }
                    list = list.child(line);
                }
                if end < count {
                    list = list.child(div().h(((count - end) as f32 * stride - 2.0).max(0.0)).no_shrink());
                }
                list
            }
        }
    }
}

// the column titles with thin rules between them, padded exactly like a row so every column lines up with the cells below
fn header<'a>(artist_w: f32, editable: bool) -> El<'a> {
    let label = |words: &'static str| text(words, font(12.5, Color::WHITE.with_alpha(0.55)));
    let rule = || div().size(1.0, 16.0).no_shrink().bg(Color::WHITE.with_alpha(0.2));
    row()
        .h(30.0)
        .align_center()
        .pad(0.0, LIST_RIGHT + ROW_PAD, 0.0, ROW_PAD + THUMB + NAME_GAP)
        .child(row().grow(1.0).child(label("Name")))
        .child(rule())
        .child(row().w(artist_w - 1.0).no_shrink().px(12.0).child(label("Artist")))
        .child(rule())
        .child(row().w(TIME_W - 1.0).no_shrink().px(12.0).child(label("Time")))
        .child(div().w(MORE_W).no_shrink())
        .child_if(editable, || div().w(NAME_GAP + GRIP_W).no_shrink())
}

fn cell<'a>(words: String, width: f32) -> El<'a> {
    row().w(width).no_shrink().px(12.0).min_w(0.0).child(text(words, font(13.0, Color::WHITE.with_alpha(0.62)).lines(1)).min_w(0.0))
}

fn clock(seconds: i64) -> String {
    let s = seconds.max(0);
    format!("{}:{:02}", s / 60, s % 60)
}
