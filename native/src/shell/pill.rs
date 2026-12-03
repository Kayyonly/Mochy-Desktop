// the floating player pill with the song, the transport, the modes and the panes, and the progress along its bottom edge

use super::{Metrics, PaneTab, Shell};
use crate::gfx::{Color, Rect, Scene, TextSystem};
use crate::theme::{font, GLASS_BLUR, GLASS_SATURATION, GLASS_TINT, SURFACE, SWITCH_ON, TEXT, TEXT_SECONDARY};
use crate::ui::{col, div, icon, id, image, row, text, El, Id, Ui};
use crate::transport::{play_glyph, skip_glyph};
use crate::widgets::{bounce, hover};

pub(super) fn draw(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, main: Rect, m: &Metrics) {
    let (height, button, play) = if m.compact { (42.0, 26.0, 28.0) } else { (46.0, 30.0, 32.0) };
    let song = shell.current.clone();
    let cover = song.as_ref().and_then(|s| shell.covers(scene.scale()).get(&s.thumbnail, 30.0, 30.0));
    // what an empty pill says
    let (title, artist, title_color) = match &song {
        Some(s) => (s.title.clone(), s.artist_names(), TEXT),
        None => ("Nothing playing".to_string(), "Pick a song".to_string(), TEXT_SECONDARY),
    };
    let art = match cover {
        Some(c) => image(c).size(30.0, 30.0).radius(9.0),
        None => row().size(30.0, 30.0).radius(9.0).center().no_shrink().bg(SURFACE).child(icon("music", 15.0, TEXT_SECONDARY)),
    };
    // while the song is still arriving the cover dims and breathes instead of showing a spinner
    let buffering = song.is_some() && (shell.player.buffering() || !shell.player.has_song()) && shell.player.error().is_none();
    let breath = ui.flag(id("pill-buffering"), buffering, 0.3);
    let pulse = 0.5 + 0.5 * (ui.time() * 4.0).sin();
    let art = div()
        .size(30.0, 30.0)
        .no_shrink()
        .radius(9.0)
        .clip()
        .child(art)
        .child(div().absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).bg(Color::BLACK.with_alpha(breath * (0.3 + 0.25 * pulse))));
    let duration = shell.duration();
    let progress = if duration > 0.0 { (shell.position() / duration) as f32 } else { 0.0 };

    let chip_id = id("pill-chip");
    let chip_glow = hover(ui, chip_id);
    let chip_press = bounce(ui, chip_id, 1.0, 0.97);
    let chip = row()
        .id(chip_id)
        .gap(9.0)
        .pad(3.0, 8.0, 3.0, 3.0)
        .radius(999.0)
        .min_w(0.0)
        .bg(Color::WHITE.with_alpha(0.08 * chip_glow))
        .scale(chip_press)
        .child(art)
        .child(
            col()
                .gap(1.0)
                .min_w(0.0)
                .max_w(m.np_text)
                .child(text(title, font(12.0, title_color).lines(1)))
                .child(text(artist, font(10.5, TEXT_SECONDARY).lines(1))),
        );

    let play_id = id("pill-play");
    let play_glow = hover(ui, play_id);
    let play_scale = bounce(ui, play_id, 1.08, 0.88);
    let play_button = row()
        .id(play_id)
        .size(play, play)
        .radius(play * 0.5)
        .center()
        .no_shrink()
        .margin(0.0, 1.0, 0.0, 1.0)
        .bg(Color::WHITE.with_alpha(0.11 * play_glow))
        .scale(play_scale)
        .child(play_glyph(ui, play_id, shell.playing(), (14.0, 16.0), Color::WHITE.with_alpha(0.94 + 0.06 * play_glow)));

    let transport = row()
        .gap(3.0)
        .no_shrink()
        .child(skip_button(ui, id("pill-prev"), true, button))
        .child(play_button)
        .child(skip_button(ui, id("pill-next"), false, button));

    let pane_on = |tab: PaneTab| shell.pane == Some(tab);
    let modes = row()
        .gap(3.0)
        .no_shrink()
        .child(mode_button(ui, id("pill-shuffle"), "shuffle", button, shell.shuffle, false))
        .child(mode_button(ui, id("pill-repeat"), "repeat", button, shell.repeat, false))
        .child(mode_button(ui, id("pill-queue"), "queue", button, false, pane_on(PaneTab::Queue)))
        .child(mode_button(ui, id("pill-lyrics"), "lyrics", button, false, pane_on(PaneTab::Lyrics)));

    // the line is two pixels, the box around it is taller so it's easy to hit, and it thickens under the pointer
    let seek = id("pill-seek");
    let thick = 2.0 + 1.5 * hover(ui, seek);
    let rail = div().absolute(None, Some(0.0), Some(0.0), Some(0.0)).h(thick).radius(thick * 0.5).bg(Color::WHITE.with_alpha(0.12)).clip().child(
        div().absolute(Some(0.0), None, Some(0.0), Some(0.0)).w_pct(progress.clamp(0.0, 1.0)).bg(Color::WHITE.with_alpha(0.92)),
    );
    let progress = div().id(seek).absolute(None, Some(20.0), Some(0.0), Some(20.0)).h(8.0).child(rail);

    let (gap, pad) = if m.compact { (4.0, (4.0, 7.0, 4.0, 5.0)) } else { (8.0, (5.0, 10.0, 5.0, 7.0)) };
    let pill = row()
        .id(id("pill-body"))
        .h(height)
        .min_w(0.0)
        .gap(gap)
        .pad(pad.0, pad.1, pad.2, pad.3)
        .radius(height * 0.5)
        .glass(GLASS_BLUR, GLASS_SATURATION)
        .bg(GLASS_TINT)
        .stroke(0.75, Color::WHITE.with_alpha(0.055))
        .shadow(12.0, 32.0, Color::BLACK.with_alpha(0.48))
        .clip()
        .child(chip)
        .child(transport)
        .child(div().size(1.0, 18.0).no_shrink().margin(0.0, 3.0, 0.0, 3.0).bg(Color::WHITE.with_alpha(0.16)))
        .child(modes)
        .child(progress);

    // narrow windows keep the pill clear of the traffic lights, corner nav and custom window buttons
    let (left, right) = match (m.compact, shell.mac || cfg!(target_os = "android")) {
        (true, true) => (96.0, 16.0),
        (true, false) => (58.0, 124.0),
        _ => (24.0, 24.0),
    };
    let bar = row().w_full().justify_center().pad(0.0, right, 0.0, left).child(pill);
    ui.render(scene, text_system, bar, Rect::new(main.x, 24.0, main.w, height));
}

// shuffle, repeat and the pane buttons, a dot under the ones that are on and a filled disc for the open pane
fn mode_button<'a>(ui: &mut Ui, me: Id, name: &'static str, size: f32, on: bool, pane: bool) -> El<'a> {
    let h = hover(ui, me);
    let press = bounce(ui, me, 1.0, 0.88);
    let lit = if on || pane { 1.0 } else { h };
    let bg = if pane { SWITCH_ON } else { Color::WHITE.with_alpha(0.11 * h) };
    row()
        .id(me)
        .size(size, size)
        .radius(size * 0.5)
        .center()
        .no_shrink()
        .bg(bg)
        .scale(press)
        .child(icon(name, 14.0, Color::WHITE.with_alpha(0.72 + 0.28 * lit)))
        .child_if(on, || div().absolute(None, None, Some(2.0), Some((size - 3.5) * 0.5)).size(3.5, 3.5).radius(1.75).bg(Color::WHITE))
}

// the phone's skip, its triangles run one step per press on a disc that lights under the pointer
fn skip_button<'a>(ui: &mut Ui, me: Id, backwards: bool, size: f32) -> El<'a> {
    let lit = hover(ui, me);
    let press = bounce(ui, me, 1.0, 0.88);
    let pressed = ui.clicked(me);
    let glyph = skip_glyph(ui, me, backwards, pressed, (17.0, 12.0), Color::WHITE.with_alpha(0.72 + 0.28 * lit));
    row().id(me).size(size, size).radius(size * 0.5).center().no_shrink().bg(Color::WHITE.with_alpha(0.11 * lit)).scale(press).child(glyph)
}
