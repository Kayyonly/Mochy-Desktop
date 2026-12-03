// the remote control, a glass pill in the bottom left saying which device we control and a popover with its controls

use super::settings_prefs::{animations_enabled, blur_enabled};
use super::Shell;
use crate::gfx::{Color, Rect, Scene, TextSystem};
use crate::theme::{bold, font, GLASS_BLUR, GLASS_SATURATION, GLASS_TINT, SURFACE, TEXT, TEXT_SECONDARY};
use crate::ui::{col, div, icon, id, id_at, image, row, text, El, Ui};
use crate::widgets::{bounce, hover, icon_button};
use mochy_core::link::{PlayerMirror, RemoteView};
use mochy_core::youtube::models::SongItem;

const LIVE_DOT: Color = Color::hex(0x4ade80);
const AWAY_DOT: Color = Color::hex(0xff6b81);
const LIKE_PINK: Color = Color::hex(0xff6b81);
const STOP_RED: Color = Color::hex(0xff8a80);

// builds a PlayerMirror snapshot of local playback to broadcast to paired controllers
pub(super) fn build_mirror(shell: &Shell) -> PlayerMirror {
    let up_next: Vec<SongItem> = shell.queue.iter().skip(shell.index + 1).take(15).cloned().collect();
    PlayerMirror {
        song: shell.current.clone(),
        playing: shell.playing(),
        position: shell.player.position(),
        duration: shell.player.duration(),
        index: shell.index,
        up_next,
        liked: shell.current_liked(),
    }
}

// runs a link command a paired phone sent to steer this computer
pub(super) fn handle_command(shell: &mut Shell, cmd: serde_json::Value) {
    let kind = cmd.get("type").and_then(|v| v.as_str()).unwrap_or_default();
    let from = cmd.get("from").and_then(|v| v.as_str()).unwrap_or("Paired device");
    match kind {
        "play" => {
            let songs: Vec<SongItem> = cmd
                .get("songs")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default();
            if songs.is_empty() {
                return;
            }
            let index = cmd.get("index").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            let pos = cmd.get("position").and_then(|v| v.as_f64()).unwrap_or(0.0);
            shell.play_list_local(songs, index);
            if pos > 0.5 {
                shell.seek_here(pos);
            }
            shell.toast(format!("Playing from {from}."));
        }
        "next" => {
            let songs: Vec<SongItem> = cmd
                .get("songs")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default();
            for s in songs.into_iter().rev() {
                shell.play_next(s);
            }
        }
        "queue" => {
            let songs: Vec<SongItem> = cmd
                .get("songs")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default();
            for s in songs {
                shell.add_to_queue(s);
            }
        }
        "jump" => {
            if let Some(i) = cmd.get("index").and_then(|v| v.as_i64()) {
                if i >= 0 && (i as usize) < shell.queue.len() {
                    shell.play_index(i as usize);
                }
            }
        }
        "remove" => {
            if let Some(i) = cmd.get("index").and_then(|v| v.as_i64()) {
                let idx = i as usize;
                if i >= 0 && idx < shell.queue.len() && idx != shell.index {
                    shell.queue.remove(idx);
                    if idx < shell.index {
                        shell.index -= 1;
                    }
                }
            }
        }
        "control" => {
            let action = cmd.get("action").and_then(|v| v.as_str()).unwrap_or_default();
            match action {
                "toggle" => shell.toggle_play(),
                "play" => {
                    if shell.current.is_some() {
                        shell.player.set_paused(false);
                    }
                }
                "pause" => shell.player.set_paused(true),
                "next" => shell.next(),
                "previous" => shell.previous(),
                "seek" => {
                    if let Some(pos) = cmd.get("position").and_then(|v| v.as_f64()) {
                        shell.seek_here(pos);
                    }
                }
                "like" => {
                    if let Some(song) = shell.current.clone() {
                        shell.backend.toggle_like(song);
                    }
                }
                _ => {}
            }
        }
        _ => {}
    }
    shell.push_player_mirror(true);
}

// draws the bottom-left pill and (when expanded) the floating remote control popover
pub(super) fn draw(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, w: f32, h: f32) {
    let remote = shell.link_state.as_ref().and_then(|s| s.remote.clone());
    let controller = shell.link_state.as_ref().and_then(|s| s.controller.clone());
    let anim = animations_enabled(&shell.settings);
    let glass_on = blur_enabled(&shell.settings);

    if remote.is_none() {
        if shell.remote_open {
            shell.remote_open = false;
            shell.backend.link_remote_watch(false);
        }
        // if a phone is controlling this computer, show a subtle passive pill
        if let Some(name) = controller {
            draw_controller_pill(ui, scene, text_system, &name, h, glass_on);
        }
        return;
    }

    let r = remote.unwrap();
    if ui.clicked(id("rem-pill")) {
        shell.remote_open = !shell.remote_open;
        shell.backend.link_remote_watch(shell.remote_open);
    }
    if ui.clicked(id("rem-close")) {
        shell.remote_open = false;
        shell.backend.link_remote_watch(false);
    }

    // handle remote controls when popover is open
    if shell.remote_open {
        if ui.clicked(id("rem-prev")) {
            shell.backend.link_remote_command("previous", None);
        }
        if ui.clicked(id("rem-play")) {
            shell.backend.link_remote_command("toggle", None);
        }
        if ui.clicked(id("rem-next")) {
            shell.backend.link_remote_command("next", None);
        }
        if ui.clicked(id("rem-like")) {
            shell.backend.link_remote_command("like", None);
        }
        if ui.clicked(id("rem-seek")) {
            if let (Some(rect), Some((px, _))) = (ui.rect(id("rem-seek")), ui.input.pointer) {
                let frac = ((px - rect.x) / rect.w.max(1.0)).clamp(0.0, 1.0) as f64;
                if r.duration > 0.0 {
                    shell.backend.link_remote_command("seek", Some(frac * r.duration));
                }
            }
        }
        for (i, (q_idx, _)) in r.up_next.iter().take(10).enumerate() {
            if ui.clicked(id_at("rem-q-rm", i)) {
                shell.backend.link_remote_queue("remove", *q_idx);
            } else if ui.clicked(id_at("rem-q-row", i)) {
                shell.backend.link_remote_queue("jump", *q_idx);
            }
        }
        if ui.clicked(id("rem-handover")) {
            if !shell.queue.is_empty() {
                let pos = shell.player.position();
                shell.backend.link_remote_play(shell.queue.clone(), shell.index, pos, "replace", None);
                shell.player.set_paused(true);
                shell.toast(format!("Handed playback to {}.", r.name));
            }
        }
        if ui.clicked(id("rem-stop")) {
            shell.backend.link_remote_stop();
            shell.remote_open = false;
            shell.backend.link_remote_watch(false);
        }
    }

    // the glass pill in the bottom left saying which device we control
    let pill_id = id("rem-pill");
    let ph = hover(ui, pill_id);
    let ps = bounce(ui, pill_id, 1.03, 0.96);
    let mut pill = row()
        .id(pill_id)
        .h(36.0)
        .max_w(280.0)
        .pad(0.0, 15.0, 0.0, 13.0)
        .gap(8.0)
        .radius(18.0)
        .bg(if glass_on { GLASS_TINT } else { Color::hex(0x1c1c1e) })
        .stroke(0.75, Color::WHITE.with_alpha(0.08 + 0.08 * ph))
        .shadow(10.0, 28.0, Color::BLACK.with_alpha(0.45))
        .scale(ps)
        .child(div().size(8.0, 8.0).radius(4.0).no_shrink().bg(if r.reachable { LIVE_DOT } else { AWAY_DOT }))
        .child(text(format!("Controlling {}", r.name), bold(13.0, TEXT).lines(1)).min_w(0.0));
    if glass_on {
        pill = pill.glass(GLASS_BLUR, GLASS_SATURATION);
    }
    ui.render(scene, text_system, row().child(pill), Rect::new(18.0, h - 54.0, 290.0, 36.0));

    // the popover panel that opens from the pill
    let pop = ui.flag(id("rem-panel"), shell.remote_open, if anim { 0.30 } else { 0.0 });
    if pop <= 0.001 {
        return;
    }

    let panel_el = build_popover(shell, ui, &r, scene.scale(), pop, glass_on);
    let max_h = (h - 120.0).max(260.0).min(560.0);
    let panel_w = 320.0f32.min(w - 36.0);
    // align panel flush above the pill
    ui.render(
        scene,
        text_system,
        col().w_full().h_full().justify_end().child(panel_el),
        Rect::new(18.0, h - 64.0 - max_h, panel_w, max_h),
    );
}

fn draw_controller_pill(ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, name: &str, h: f32, glass_on: bool) {
    let mut pill = row()
        .h(34.0)
        .max_w(280.0)
        .pad(0.0, 14.0, 0.0, 12.0)
        .gap(8.0)
        .radius(17.0)
        .bg(if glass_on { GLASS_TINT } else { Color::hex(0x1c1c1e) })
        .stroke(0.75, Color::WHITE.with_alpha(0.08))
        .child(div().size(7.0, 7.0).radius(3.5).no_shrink().bg(LIVE_DOT))
        .child(text(format!("Controlled by {name}"), bold(12.5, TEXT).lines(1)).min_w(0.0));
    if glass_on {
        pill = pill.glass(GLASS_BLUR, GLASS_SATURATION);
    }
    ui.render(scene, text_system, row().child(pill), Rect::new(18.0, h - 52.0, 290.0, 34.0));
}

fn build_popover<'a>(shell: &mut Shell, ui: &mut Ui, r: &RemoteView, scale: f32, pop: f32, glass_on: bool) -> El<'a> {
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(r.read_at);
    let elapsed = if r.playing && r.reachable { ((now_ms - r.read_at).max(0) as f64) / 1000.0 } else { 0.0 };
    let pos = (r.position + elapsed).clamp(0.0, r.duration.max(0.0));
    let frac = if r.duration > 0.0 { (pos / r.duration) as f32 } else { 0.0 };

    let header = row()
        .w_full()
        .gap(10.0)
        .margin(0.0, 0.0, 12.0, 0.0)
        .child(div().size(8.0, 8.0).radius(4.0).no_shrink().bg(if r.reachable { LIVE_DOT } else { AWAY_DOT }))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(text(r.name.clone(), bold(14.0, TEXT).lines(1)))
                .child(text(if r.reachable { "Connected on Wi-Fi" } else { "Device unreachable" }, font(11.5, TEXT_SECONDARY))),
        )
        .child(icon_button(ui, id("rem-close"), "close", (12.0, 12.0), 28.0, 0.7));

    // now playing song row
    let (title, artist, art) = match &r.song {
        Some(song) => {
            let cover = shell.covers(scale).get(&song.thumbnail, 56.0, 56.0);
            let art = match cover {
                Some(img) => image(img).size(56.0, 56.0).radius(12.0),
                None => row().size(56.0, 56.0).radius(12.0).center().no_shrink().bg(SURFACE).child(icon("music", 20.0, TEXT_SECONDARY)),
            };
            (song.title.clone(), song.artist_names(), art)
        }
        None => (
            "Nothing playing".into(),
            "Pick a song to play on this device".into(),
            row().size(56.0, 56.0).radius(12.0).center().no_shrink().bg(SURFACE).child(icon("music", 20.0, TEXT_SECONDARY)),
        ),
    };
    let like_id = id("rem-like");
    let lh = hover(ui, like_id);
    let like_btn = row()
        .id(like_id)
        .size(30.0, 30.0)
        .radius(15.0)
        .center()
        .no_shrink()
        .bg(Color::WHITE.with_alpha(0.10 + 0.08 * lh))
        .child(icon(if r.liked { "heartFilled" } else { "heart" }, 14.0, if r.liked { LIKE_PINK } else { Color::WHITE }));

    let now_row = row()
        .w_full()
        .gap(12.0)
        .child(art)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text(title, bold(14.0, TEXT).lines(1)))
                .child(text(artist, font(12.0, TEXT_SECONDARY).lines(1))),
        )
        .child(like_btn);

    // seek bar
    let seek_id = id("rem-seek");
    let sh = hover(ui, seek_id);
    let track_h = 4.0 + 1.5 * sh;
    let seek_bar = div()
        .id(seek_id)
        .w_full()
        .h(18.0)
        .margin(8.0, 0.0, 0.0, 0.0)
        .child(
            div()
                .absolute(Some(7.0), Some(0.0), None, Some(0.0))
                .h(track_h)
                .radius(track_h * 0.5)
                .bg(Color::WHITE.with_alpha(0.18))
                .clip()
                .child(div().absolute(Some(0.0), None, Some(0.0), Some(0.0)).w_pct(frac.clamp(0.0, 1.0)).bg(Color::WHITE)),
        );
    let times = row()
        .w_full()
        .justify_between()
        .child(text(clock(pos), font(11.0, TEXT_SECONDARY)))
        .child(text(clock(r.duration), font(11.0, TEXT_SECONDARY)));

    // prev, a big white play and pause, then next
    let play_id = id("rem-play");
    let play_btn = row()
        .id(play_id)
        .size(46.0, 46.0)
        .radius(23.0)
        .center()
        .bg(Color::WHITE)
        .scale(bounce(ui, play_id, 1.06, 0.90))
        .child(icon(if r.playing { "pause" } else { "play" }, 18.0, Color::BLACK));
    let transport = row()
        .w_full()
        .justify_center()
        .align_center()
        .gap(22.0)
        .margin(8.0, 0.0, 12.0, 0.0)
        .child(icon_button(ui, id("rem-prev"), "prev", (18.0, 18.0), 34.0, 0.85))
        .child(play_btn)
        .child(icon_button(ui, id("rem-next"), "next", (18.0, 18.0), 34.0, 0.85));

    // up next list (compact, scrollable if long)
    let mut queue_col = col().w_full().gap(2.0);
    if !r.up_next.is_empty() {
        queue_col = queue_col.child(text("Up next", bold(12.0, TEXT_SECONDARY)).margin(2.0, 0.0, 6.0, 4.0));
        let mut items = col().scroll_y(id("rem-queue-scroll")).w_full().max_h(170.0).gap(2.0);
        for (i, (_, song)) in r.up_next.iter().take(10).enumerate() {
            let row_id = id_at("rem-q-row", i);
            let rm_id = id_at("rem-q-rm", i);
            let rh = hover(ui, row_id);
            let cover = shell.covers(scale).get(&song.thumbnail, 32.0, 32.0);
            let thumb = match cover {
                Some(img) => image(img).size(32.0, 32.0).radius(7.0),
                None => row().size(32.0, 32.0).radius(7.0).center().no_shrink().bg(SURFACE).child(icon("music", 13.0, TEXT_SECONDARY)),
            };
            items = items.child(
                row()
                    .id(row_id)
                    .w_full()
                    .pad(6.0, 6.0, 6.0, 6.0)
                    .gap(9.0)
                    .radius(12.0)
                    .bg(Color::WHITE.with_alpha(0.07 * rh))
                    .child(thumb)
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .child(text(song.title.clone(), bold(12.5, TEXT).lines(1)))
                            .child(text(song.artist_names(), font(11.0, TEXT_SECONDARY).lines(1))),
                    )
                    .child(icon_button(ui, rm_id, "close", (11.0, 11.0), 22.0, 0.55)),
            );
        }
        queue_col = queue_col.child(items).margin(0.0, 0.0, 8.0, 0.0);
    }

    // wide buttons to hand playback over or stop controlling
    let wide_btn = |ui: &mut Ui, me, label: String, color: Color| {
        let h = hover(ui, me);
        row()
            .id(me)
            .w_full()
            .pad(10.0, 14.0, 10.0, 14.0)
            .radius(14.0)
            .bg(Color::WHITE.with_alpha(0.08 + 0.06 * h))
            .child(text(label, bold(12.5, color).lines(1)))
    };

    let mut panel = col()
        .w_full()
        .p(14.0)
        .radius(26.0)
        .bg(if glass_on { GLASS_TINT } else { Color::hex(0x18181b) })
        .stroke(0.75, Color::WHITE.with_alpha(0.09))
        .shadow(16.0, 44.0, Color::BLACK.with_alpha(0.55 * pop))
        .clip()
        .opacity(pop)
        .scale(0.96 + 0.04 * pop)
        .pivot(0.0, 1.0)
        .offset(0.0, 10.0 * (1.0 - pop))
        .child(header)
        .child(now_row)
        .child(seek_bar)
        .child(times)
        .child(transport)
        .child(queue_col);
    if !shell.queue.is_empty() {
        panel = panel.child(wide_btn(ui, id("rem-handover"), format!("Play this computer's queue on {}", r.name), TEXT).margin(0.0, 0.0, 6.0, 0.0));
    }
    panel = panel.child(wide_btn(ui, id("rem-stop"), "Stop controlling".into(), STOP_RED));
    if glass_on {
        panel = panel.glass(GLASS_BLUR, GLASS_SATURATION);
    }
    panel
}

fn clock(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}
