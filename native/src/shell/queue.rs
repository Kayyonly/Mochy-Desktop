// the queue in the full player in the lyrics' place, what already played, the song playing now, then what plays next with shuffle and repeat beside it

use super::Shell;
use crate::gfx::Color;
use crate::theme::{bold, font, SURFACE, TEXT};
use crate::ui::{col, div, icon, id, id_at, image, row, sub, text, El, Id, Ui};
use crate::widgets::{bounce, hover};

// how many songs either side of the current one the list shows
const SHOWN: usize = 60;
const HISTORY: usize = 30;
const THUMB: f32 = 40.0;

// whether the list has been put on the playing song since the queue opened
#[derive(Default)]
struct Placed(bool);

// top is how far down the list starts, and bottom keeps the last rows clear of the corner buttons
pub(super) fn view<'a>(shell: &mut Shell, ui: &mut Ui, scale: f32, top: f32, bottom: f32) -> El<'a> {
    let pick = |from: usize, to: usize| -> Vec<(usize, String, String, String)> {
        shell.queue.iter().enumerate().take(to).skip(from).map(|(i, s)| (i, s.title.clone(), s.artist_names(), s.thumbnail.clone())).collect()
    };
    let history = pick(shell.index.saturating_sub(HISTORY), shell.index);
    let now = pick(shell.index, shell.index + 1);
    let upcoming = pick(shell.index + 1, shell.index + 1 + SHOWN);

    let list_id = id("fpq-list");
    let mut list = col().scroll_y(list_id).grow(1.0).min_h(0.0).gap(2.0).pad(0.0, 24.0, bottom, 0.0);
    if !history.is_empty() {
        list = list.child(heading("History", None));
        for item in history {
            list = list.child(song_row(shell, ui, scale, item, 0.55, false));
        }
    }
    let now_id = sub(list_id, 1);
    list = list.child(div().id(now_id).child(heading("Now playing", None)));
    for item in now {
        list = list.child(song_row(shell, ui, scale, item, 1.0, true));
    }
    let toggles = row().gap(8.0).child(toggle(ui, id("fpq-shuffle"), "shuffle", shell.shuffle)).child(toggle(ui, id("fpq-repeat"), "repeat", shell.repeat));
    list = list.child(heading("Playing next", Some(toggles)));
    if upcoming.is_empty() {
        list = list.child(text("Nothing's queued after this song yet.", font(14.0, Color::WHITE.with_alpha(0.6))).margin(6.0, 0.0, 0.0, 6.0));
    }
    for item in upcoming {
        list = list.child(song_row(shell, ui, scale, item, 1.0, false));
    }
    place_on_now(ui, shell.queue_open, list_id, now_id);
    col().w_full().h_full().pad(top, 0.0, 0.0, 0.0).child(list)
}

// the first time the queue shows after opening, it lands with the playing song at the top and history a scroll up
fn place_on_now(ui: &mut Ui, open: bool, list: Id, now: Id) {
    let memory = sub(list, 2);
    if !open {
        ui.memory::<Placed>(memory).0 = false;
        return;
    }
    if ui.memory::<Placed>(memory).0 {
        return;
    }
    let (Some(view), Some(at)) = (ui.rect(list), ui.rect(now)) else { return };
    let offset = ui.scroll_offset(list);
    ui.scroll_to(list, (at.y - view.y + offset).max(0.0));
    ui.memory::<Placed>(memory).0 = true;
}

fn heading<'a>(words: &'static str, side: Option<El<'a>>) -> El<'a> {
    row().justify_between().align_center().h(44.0).margin(14.0, 0.0, 4.0, 0.0).child(text(words, bold(20.0, TEXT).tracking(-0.04))).child_opt(side)
}

// one song with its cover, name and artist, the playing one sits lit and what already played sits back a little
fn song_row<'a>(shell: &mut Shell, ui: &mut Ui, scale: f32, (i, title, artist, thumbnail): (usize, String, String, String), alpha: f32, playing: bool) -> El<'a> {
    let me = id_at("fpq-row", i);
    if ui.context_clicked(me) {
        if let Some(song) = shell.queue.get(i).cloned() {
            super::sheet::open_queued(shell, song, i, me, ui.input.pointer);
        }
    }
    let lit = hover(ui, me);
    let picture = shell.images.get(&shell.backend, &thumbnail, THUMB, THUMB, scale);
    let art = div()
        .size(THUMB, THUMB)
        .no_shrink()
        .radius(8.0)
        .bg(SURFACE)
        .clip()
        .child_opt(picture.map(|p| image(p).size(THUMB, THUMB)))
        .child_if(playing, || div().absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).center().bg(Color::BLACK.with_alpha(0.45)).child(icon("volume", 15.0, TEXT)));
    let words = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(text(title, bold(14.0, TEXT).lines(1)).min_w(0.0))
        .child(text(artist, font(12.5, Color::WHITE.with_alpha(0.6)).lines(1)).min_w(0.0));
    row()
        .id(me)
        .gap(12.0)
        .p(6.0)
        .radius(12.0)
        .align_center()
        .opacity(alpha + (1.0 - alpha) * lit)
        .bg(Color::WHITE.with_alpha(0.08 * lit + if playing { 0.08 } else { 0.0 }))
        .child(art)
        .child(words)
}

// a small round toggle, filled white while it's on
fn toggle<'a>(ui: &mut Ui, me: Id, glyph: &'static str, on: bool) -> El<'a> {
    let lit = hover(ui, me);
    let press = bounce(ui, me, 1.06, 0.92);
    row()
        .id(me)
        .size(32.0, 32.0)
        .radius(16.0)
        .center()
        .bg(if on { Color::WHITE.with_alpha(0.9) } else { Color::WHITE.with_alpha(0.14 + 0.1 * lit) })
        .scale(press)
        .child(icon(glyph, 14.0, if on { Color::BLACK } else { TEXT }))
}
