// the full player, a square cover (or a live animated one) melting into a flipped blurred reflection, a right edge dissolve into the warped wash, roomy lyrics with romanisation, shuffle and repeat, and controls that hide themselves

use super::settings_prefs::{animations_enabled, element_blur_enabled, high_bloom_enabled, romanize_enabled};
use super::{lyrics, queue, volume, Shell};
use crate::gfx::{Backdrop, Color, Edge, Fill, ImageId, Layer, Mask, Rect, Scene, TextSystem};
use crate::theme::{bold, font, TEXT};
use crate::transport::{play_glyph, skip_glyph};
use crate::ui::{col, div, icon, id, row, sub, text, Curve, El, Id, Ui};
use crate::video::VideoEdgeColors;
use crate::widgets::{bounce, hover};
use std::f32::consts::PI;

// edge colors drift calmly over this duration and ignore tiny frame to frame changes like the phone's video mode
const VIDEO_AMBIENT_FADE_SECS: f32 = 1.4;
const VIDEO_AMBIENT_MIN_CHANGE: f32 = 0.04;
const VIDEO_AMBIENT_DEFAULT: Color = Color::hex(0x141416);

// eased edge colors sampled from the playing youtube video so the player backdrop adapts calmly without moving
pub(super) struct VideoAmbient {
    last_raw: Option<VideoEdgeColors>,
    from_left: Color,
    from_right: Color,
    from_bottom: Color,
    to_left: Color,
    to_right: Color,
    to_bottom: Color,
    start: f32,
}

impl Default for VideoAmbient {
    fn default() -> Self {
        Self {
            last_raw: None,
            from_left: VIDEO_AMBIENT_DEFAULT,
            from_right: VIDEO_AMBIENT_DEFAULT,
            from_bottom: VIDEO_AMBIENT_DEFAULT,
            to_left: VIDEO_AMBIENT_DEFAULT,
            to_right: VIDEO_AMBIENT_DEFAULT,
            to_bottom: VIDEO_AMBIENT_DEFAULT,
            start: 0.0,
        }
    }
}

impl VideoAmbient {
    pub(super) fn reset(&mut self) {
        *self = Self::default();
    }

    pub(super) fn follow(&mut self, next: VideoEdgeColors, time: f32) {
        if let Some(prev) = self.last_raw {
            if rgb_dist(prev.left, next.left) < VIDEO_AMBIENT_MIN_CHANGE
                && rgb_dist(prev.right, next.right) < VIDEO_AMBIENT_MIN_CHANGE
                && rgb_dist(prev.bottom, next.bottom) < VIDEO_AMBIENT_MIN_CHANGE
            {
                return;
            }
        }
        let (cur_l, cur_r, cur_b) = self.colors(time);
        self.last_raw = Some(next);
        self.from_left = cur_l;
        self.from_right = cur_r;
        self.from_bottom = cur_b;
        self.to_left = tone_edge(next.left, 0.22, 0.86);
        self.to_right = tone_edge(next.right, 0.19, 0.80);
        self.to_bottom = tone_edge(next.bottom, 0.17, 0.82);
        self.start = time;
    }

    pub(super) fn is_fading(&self, time: f32) -> bool {
        self.last_raw.is_some() && VIDEO_AMBIENT_FADE_SECS > 0.0 && (time - self.start) < VIDEO_AMBIENT_FADE_SECS
    }

    pub(super) fn colors(&self, time: f32) -> (Color, Color, Color) {
        let t = if VIDEO_AMBIENT_FADE_SECS <= 0.0 {
            1.0
        } else {
            Curve::FastOutSlowIn.at(((time - self.start) / VIDEO_AMBIENT_FADE_SECS).clamp(0.0, 1.0))
        };
        (
            self.from_left.lerp(self.to_left, t),
            self.from_right.lerp(self.to_right, t),
            self.from_bottom.lerp(self.to_bottom, t),
        )
    }
}

fn rgb_dist(a: [f32; 3], b: [f32; 3]) -> f32 {
    (a[0] - b[0]).abs().max((a[1] - b[1]).abs()).max((a[2] - b[2]).abs())
}

// keeps the video edge hue while holding lightness calm so white lyrics and controls always read cleanly
fn tone_edge(rgb: [f32; 3], max_lightness: f32, sat_scale: f32) -> Color {
    let (r, g, b) = (rgb[0].clamp(0.0, 1.0), rgb[1].clamp(0.0, 1.0), rgb[2].clamp(0.0, 1.0));
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) * 0.5;
    let d = max - min;
    let s = if d < 1e-5 { 0.0 } else { d / (1.0 - (2.0 * l - 1.0).abs()) };
    let h = if d < 1e-5 {
        0.0
    } else if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    } * 60.0;
    let s = (s * sat_scale).clamp(0.0, 0.72);
    let l = l.clamp(0.06, max_lightness);
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0).rem_euclid(2.0) - 1.0).abs());
    let (r1, g1, b1) = match h as u32 / 60 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c * 0.5;
    Color::rgba(r1 + m, g1 + m, b1 + m, 1.0)
}

pub(super) const OPEN_SECS: f32 = 0.62;
pub(super) const CLOSE_SECS: f32 = 0.48;

// the cover takes this much of the width, its last stretch fading and blurring into the wash
const COVER_FRAC: f32 = 0.475;
const DISSOLVE: f32 = 280.0;

// the phone's backdrop, the soft cover warped over the screen at 1.6x so its edges never show, under a 22% shade
const WARP_ZOOM: f32 = 1.6;
const WARP_SHADE: f32 = 0.22;

// an animated cover's blurred copy, flipped across the cover's right edge and gone by 85% of the way across (HorizontalCoverReflection)
const MIRROR_STRENGTH: f32 = 0.9;
const MIRROR_FADE_END: f32 = 0.85;

// the lyrics column starts here, with generous right padding inside so 1.06x active scale and blur never clip a glyph
const LYRICS_FROM: f32 = 0.545;

// the phone's landscape shades (FlagshipLandscape.kt), 22% more black from the dissolve on and up to 26% more again when the cover is white
const PANEL_SHADE: f32 = 0.22;
const GLARE_SHADE: f32 = 0.26;
const TITLE_GLARE: f32 = 0.30;

// seconds after leaving the player controls area while playing before the buttons tuck away and the seek bar settles down
const CONTROLS_IDLE_SECS: f32 = 1.6;

// the bottom right stack's room, tall enough for the sleep badge, the open volume pill and the three buttons under it
const CORNER_HEIGHT: f32 = 360.0;

// tells the event loop when the player controls should wake up to auto-hide
pub(super) fn controls_hide_in(shell: &Shell, time: f32) -> Option<f32> {
    if !shell.playing()
        || shell.queue_open
        || shell.sheet.is_open()
        || shell.settings_ui.open
        || shell.full_progress.is_some()
        || shell.fp_controls_at <= 0.0
    {
        return None;
    }
    let left = CONTROLS_IDLE_SECS - (time - shell.fp_controls_at);
    (left > 0.0).then_some(left)
}

// grows from the pill's own rectangle to the whole window, the panel rounds out mid flight and lands square with the content scaling along
pub(super) fn draw(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, w: f32, h: f32, open: f32, from: Rect, time: f32) {
    let full = Rect::new(0.0, 0.0, w, h);
    let moving = open < 0.999;
    if moving {
        scene.fill(full, 0.0, Color::BLACK.with_alpha(0.6 * open));
        let lerp = |a: f32, b: f32| a + (b - a) * open;
        let rect = Rect::new(lerp(from.x, 0.0), lerp(from.y, 0.0), lerp(from.w, w), lerp(from.h, h));
        let radius = from.h * 0.5 * (1.0 - open) + 34.0 * (PI * open).sin();
        let scale = (rect.w / w).max(rect.h / h);
        let offset = (rect.x + (rect.w - w * scale) * 0.5, rect.y + (rect.h - h * scale) * 0.5);
        scene.push_clip(rect, radius);
        scene.push_transform(scale, (0.0, 0.0), offset);
        scene.push_opacity((open * 3.0).min(1.0));
    }
    content(shell, ui, scene, text_system, w, h, time);
    if moving {
        scene.pop_opacity();
        scene.pop_transform();
        scene.pop_clip();
    }
}

fn content(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, w: f32, h: f32, time: f32) {
    let s = scene.scale();
    let full = Rect::new(0.0, 0.0, w, h);
    let url = shell.current.as_ref().map(|song| song.thumbnail.clone()).unwrap_or_default();
    let anim = animations_enabled(&shell.settings);

    // auto-hide transport buttons until hovered over the bottom-left player area (or paused/menu open), gliding the title & seek bar down cleanly when hidden
    let cw = w * COVER_FRAC;
    let pointer = ui.input.pointer;
    shell.fp_last_pointer = pointer;
    let hovering_player = pointer.is_some_and(|(x, y)| x < cw && y > h * 0.62);
    let hovering_corners = pointer.is_some_and(|(x, y)| {
        (x > w - 220.0 && y > h - 240.0)
            || (x > w - 160.0 && y < 100.0)
            || (x < 148.0 && y < 100.0)
    });
    let keep_shown = hovering_player
        || ui.input.down
        || !shell.playing()
        || shell.queue_open
        || shell.sheet.is_open()
        || shell.settings_ui.open
        || shell.full_progress.is_some();
    if keep_shown || shell.fp_controls_at <= 0.0 {
        shell.fp_controls_at = time;
    }
    let controls_wanted = keep_shown || (time - shell.fp_controls_at) < CONTROLS_IDLE_SECS;
    let controls_vis = ui.anim(
        id("fp-controls-vis"),
        if controls_wanted { 1.0 } else { 0.0 },
        if !anim { 0.0 } else if controls_wanted { 0.30 } else { 0.48 },
        if controls_wanted { Curve::Ios } else { Curve::FastOutSlowIn },
    );
    let corner_wanted = controls_wanted || hovering_corners || volume::is_open(shell);
    let corner_vis = ui.anim(
        id("fp-corners-vis"),
        if corner_wanted { 1.0 } else { 0.0 },
        if !anim { 0.0 } else if corner_wanted { 0.24 } else { 0.45 },
        if corner_wanted { Curve::Ios } else { Curve::FastOutSlowIn },
    );

    let song_key = shell.current.as_ref().map(|s| s.id.as_str()).unwrap_or("");
    let yt_active = shell.yt_video_image.is_some();
    let yt_fade = ui.flag(sub(id("fp-yt-bg-fade"), id(song_key)), yt_active, if anim { 0.55 } else { 0.0 });
    let (edge_left, edge_right, edge_bottom) = shell.yt_ambient.colors(time);

    // album and animated cover wash runs when youtube video isn't fully covering the backdrop
    if yt_fade < 0.999 {
        let wash = shell.images.soft(&shell.backend, &url);
        match (shell.warp.as_ref(), wash) {
            (Some(warp_shader), Some(soft)) => {
                let warp_t = if shell.settings.animated_backgrounds { time } else { 0.0 };
                let warp = warp_shader.effect().float2("resolution", w * s, h * s).float("time", warp_t).float("zoom", WARP_ZOOM).image_stretched("image", soft);
                scene.shader_scaled(full, warp, 0.25);
            }
            _ => scene.fill(full, 0.0, Color::hex(0x141414)),
        }
        scene.fill(full, 0.0, Color::BLACK.with_alpha(WARP_SHADE));
    }
    // youtube video uses calm edge colors sampled from the live video instead of a moving cover warp
    if yt_fade > 0.001 {
        scene.fill(
            full,
            0.0,
            Fill::Linear {
                from: (0.0, 0.0),
                to: (w, 0.0),
                start: edge_left.with_alpha(yt_fade),
                end: edge_right.with_alpha(yt_fade),
            },
        );
        scene.fill(
            Rect::new(0.0, h * 0.42, w, h * 0.58),
            0.0,
            Fill::Linear {
                from: (0.0, h * 0.42),
                to: (0.0, h),
                start: Color::TRANSPARENT,
                end: edge_bottom.with_alpha(0.65 * yt_fade),
            },
        );
    }

    // the artwork column, a sharp square cover (or live video) dissolving smoothly into the backdrop
    let glare = shell.images.glare(&url);
    let static_cover = shell.images.get(&shell.backend, &url, cw, cw, s);
    let live_canvas = shell.yt_video_image.or(shell.canvas_image);
    let canvas_fade = ui.flag(sub(id("fp-canvas-fade"), id(song_key)), live_canvas.is_some(), if anim { 0.45 } else { 0.0 });
    let active_cover = live_canvas.or(static_cover);
    let sq = cw.min(h * 0.74);
    if yt_fade < 0.999 {
        if let Some(soft) = shell.canvas_bg {
            draw_mirror(scene, soft, cw, sq, w, h, MIRROR_STRENGTH * canvas_fade * (1.0 - yt_fade));
        }
    }

    if let Some(cover) = active_cover {
        let col_rect = Rect::new(0.0, 0.0, cw, h);
        let overlap = (sq * 0.14).clamp(48.0, 88.0);
        let top_rect = Rect::new(0.0, 0.0, cw, sq);
        let bot_y = (sq - overlap).max(0.0);
        let bot_rect = Rect::new(0.0, bot_y, cw, h - bot_y);

        scene.push_layer(Layer::new(col_rect).mask(Mask::linear((cw - DISSOLVE, 0.0), (cw, 0.0), 1.0, 0.0).eased()));

        // below youtube video, melt into its calm bottom edge color instead of a moving blurred reflection
        if yt_active {
            scene.fill(
                bot_rect,
                0.0,
                Fill::Linear {
                    from: (0.0, bot_rect.y),
                    to: (0.0, h),
                    start: edge_bottom,
                    end: edge_left.lerp(edge_bottom, 0.55),
                },
            );
        } else {
            scene.push_layer(Layer::new(bot_rect).blur(32.0));
            scene.image_uv(cover, bot_rect, [0.0, 1.0, 1.0, 0.22], 0.0, 1.0);
            scene.pop_layer();
        }

        // the sharp square cover or video on top, its bottom edge eased gently into what's below
        scene.push_layer(Layer::new(top_rect).mask(Mask::linear((0.0, sq - overlap), (0.0, sq), 1.0, 0.0).eased()));
        if let Some(st) = static_cover {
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

        // progressive blur across the lower transition so artwork dissolves silkily behind the controls
        let seam_h = (sq * 0.30).clamp(96.0, 175.0);
        if !yt_active {
            let prog_y = (sq - seam_h).max(0.0);
            let prog_rect = Rect::new(0.0, prog_y, cw, h - prog_y);
            scene.backdrop(Backdrop::progressive(prog_rect, 38.0, Edge::Bottom).ramp(0.62));
        }

        // subtle readability shade over the lower controls region
        let foot = Rect::new(0.0, (sq - seam_h * 0.5).max(0.0), cw, h - (sq - seam_h * 0.5).max(0.0));
        scene.fill(
            foot,
            0.0,
            Fill::Linear { from: (0.0, foot.y), to: (0.0, h), start: Color::TRANSPARENT, end: Color::BLACK.with_alpha(if yt_active { 0.44 } else { 0.56 }) },
        );
        if !yt_active && glare > 0.004 {
            let dark = Color::BLACK.with_alpha(TITLE_GLARE * glare);
            scene.fill(foot, 0.0, Fill::Linear { from: (0.0, foot.y), to: (0.0, h * 0.72), start: Color::TRANSPARENT, end: dark });
        }
        scene.pop_layer();

        // soft right edge progressive blur melting the cover into the lyrics backdrop
        if !yt_active {
            let band = Backdrop::progressive(Rect::new(cw - DISSOLVE - 50.0, 0.0, DISSOLVE + 110.0, h), 54.0, Edge::Right);
            scene.backdrop(band.mask(Mask::linear((cw, 0.0), (cw + 60.0, 0.0), 1.0, 0.0)));
        }
    }

    // the panel shade and the glare guard as one gradient, clear where the dissolve starts and held from the cover's edge to the window's
    let cover_panel = 1.0 - (1.0 - PANEL_SHADE) * (1.0 - GLARE_SHADE * glare);
    let panel = cover_panel * (1.0 - yt_fade) + 0.12 * yt_fade;
    let from = cw - DISSOLVE;
    scene.fill(Rect::new(from, 0.0, w - from, h), 0.0, Fill::Linear { from: (from, 0.0), to: (cw, 0.0), start: Color::TRANSPARENT, end: Color::BLACK.with_alpha(panel) });

    let info = info_block(shell, ui, cw, h, controls_vis);
    ui.render(scene, text_system, info, Rect::new(0.0, 0.0, cw, h));

    // the right side, big airy lyrics with romanisation, or the queue when it's toggled
    let swap = ui.flag(id("fp-queue-open"), shell.queue_open, if anim { 0.3 } else { 0.0 });
    let lyric_x = w * LYRICS_FROM;
    let column = Rect::new(lyric_x, 0.0, (w - lyric_x - 20.0).max(200.0), h);
    if swap < 0.999 {
        let scale_pref = (shell.settings.lyrics_size as f32).clamp(0.8, 1.35);
        // bigger editorial default size and generous line spacing toward the bottom, with wide right pad so 1.06x active scale + blur never clips
        let size = ((w * 0.032).clamp(32.0, 56.0) * scale_pref).clamp(24.0, 68.0);
        let pad_right = (size * 1.45).max(58.0);
        let look = lyrics::LyricsLook {
            view: id("fp-lyrics"),
            size,
            gap: size * 0.78,
            pad: (h * 0.20, pad_right, h * 0.54, 12.0),
            follow_at: 0.34,
            blur_step: size * 0.095,
            blur_enabled: shell.settings.lyrics_blur && element_blur_enabled(&shell.settings),
            high_bloom: high_bloom_enabled(&shell.settings),
            romanize: romanize_enabled(&shell.settings),
            animations: anim,
            bloom_shader: shell.lyrics_bloom.clone(),
            };
        if let Some(t) = lyrics::clicked_time(ui, &look, &shell.lyrics) {
            shell.seek(t);
        }
        let sung = lyrics::sung_line(&shell.lyrics, shell.clock);
        lyrics::follow(ui, &look, &shell.lyrics, sung);
        let words = col().w_full().h_full().opacity(1.0 - swap).offset(0.0, -16.0 * swap).child(lyrics::view(ui, &shell.lyrics, sung, &look, shell.clock));
        ui.render(scene, text_system, words, column);
    }
    if swap > 0.001 {
        let list = queue::view(shell, ui, s, h * 0.14, 150.0);
        ui.render(scene, text_system, col().w_full().h_full().opacity(swap).offset(0.0, 16.0 * (1.0 - swap)).child(list), column);
    }

    // close and real os fullscreen buttons softly dim until hovered, sitting top-left over the cover on windows and linux so top-right stays clear for window controls
    let corner_alpha = 0.28 + 0.72 * corner_vis;
    let close = top_disc(ui, id("fp-close"), "close", false);
    let can_fullscreen = !cfg!(target_os = "android");
    if shell.mac {
        let top_bar = row()
            .gap(10.0)
            .opacity(corner_alpha)
            .child(top_disc(ui, id("fp-fullscreen"), "expand", shell.fullscreen))
            .child(close);
        ui.render(scene, text_system, top_bar, Rect::new(w - 82.0 - 24.0, 24.0, 82.0, 36.0));
    } else if can_fullscreen {
        let top_bar = row()
            .gap(10.0)
            .opacity(corner_alpha)
            .child(close)
            .child(top_disc(ui, id("fp-fullscreen"), "expand", shell.fullscreen));
        ui.render(scene, text_system, top_bar, Rect::new(24.0, 24.0, 82.0, 36.0));
    } else {
        ui.render(scene, text_system, close.opacity(corner_alpha), Rect::new(24.0, 24.0, 36.0, 36.0));
    }
    // the speaker hides while a phone is steered, since its volume is this computer's and not the phone's
    let speaker = shell.steered().is_none().then(|| volume::control(shell, ui, anim));
    let corner = corner_buttons(shell, ui, speaker).opacity(corner_alpha);
    ui.render(scene, text_system, corner, Rect::new(w - 220.0, h - 24.0 - CORNER_HEIGHT, 196.0, CORNER_HEIGHT));
}

// round button that stays readable over both bright covers and dark washes
fn top_disc<'a>(ui: &mut Ui, me: Id, glyph: &'static str, active: bool) -> El<'a> {
    let lit = hover(ui, me);
    let press = bounce(ui, me, 1.06, 0.92);
    let bg = if active { Color::WHITE.with_alpha(0.92) } else { Color::BLACK.with_alpha(0.32).lerp(Color::WHITE.with_alpha(0.24), lit) };
    let fg = if active { Color::BLACK } else { Color::WHITE.with_alpha(0.88 + 0.12 * lit) };
    row()
        .id(me)
        .size(36.0, 36.0)
        .radius(18.0)
        .center()
        .no_shrink()
        .bg(bg)
        .stroke(0.75, Color::WHITE.with_alpha(if active { 0.0 } else { 0.12 + 0.1 * lit }))
        .scale(press)
        .child(icon(glyph, 15.0, fg))
}

// the moving cover's soft copy flipped across the cover's right edge, laid out like the column (square over a flipped stretch), one ramped quad each and no layer
fn draw_mirror(scene: &mut Scene, soft: ImageId, cw: f32, sq: f32, w: f32, h: f32, alpha: f32) {
    if alpha <= 0.002 {
        return;
    }
    // the fold sits where the cover starts to dissolve, so the cover fades out over its own reflection
    let x0 = cw - DISSOLVE;
    let reach = cw.min((w - x0) * MIRROR_FADE_END);
    let fade = Some(((x0 + reach, 0.0), (x0, 0.0)));
    scene.image_uv_ramped(soft, Rect::new(x0, 0.0, cw, sq), [1.0, 0.0, 0.0, 1.0], alpha, [fade, None]);
    scene.image_uv_ramped(soft, Rect::new(x0, sq, cw, h - sq), [1.0, 1.0, 0.0, 0.22], alpha, [fade, None]);
}

// song title, progress bar with times, and auto-hiding modern transport ([Shuffle] [Prev] [Play] [Next] [Repeat])
fn info_block<'a>(shell: &mut Shell, ui: &mut Ui, cw: f32, h: f32, controls_vis: f32) -> El<'a> {
    let song = shell.current.clone();
    let (title, from) = match &song {
        Some(s) => {
            let album = s.album.as_ref().map(|a| a.name.clone()).unwrap_or_default();
            let artists = s.artist_names();
            (s.title.clone(), if album.is_empty() { artists } else { format!("{album} - {artists}") })
        }
        None => ("Nothing playing".to_string(), "Pick a song".to_string()),
    };
    let pad_x = (cw * 0.11).clamp(36.0, 96.0);
    let title_size = (cw * 0.042).clamp(22.0, 34.0);
    let (position, duration) = (shell.position(), shell.duration());
    let progress = if duration > 0.0 { (position / duration) as f32 } else { 0.0 };

    let seek = id("fp-seek");
    let thick = 4.0 + 2.0 * hover(ui, seek);
    let line = div().id(seek).h(16.0).w_full().child(
        div()
            .absolute(None, Some(0.0), Some(6.0), Some(0.0))
            .h(thick)
            .radius(thick * 0.5)
            .bg(Color::WHITE.with_alpha(0.28))
            .clip()
            .child(div().absolute(Some(0.0), None, Some(0.0), Some(0.0)).w_pct(progress.clamp(0.0, 1.0)).bg(Color::WHITE)),
    );
    let times = row()
        .justify_between()
        .child(text(clock(position), font(12.5, Color::WHITE.with_alpha(0.72))))
        .child(text(clock(duration), font(12.5, Color::WHITE.with_alpha(0.72))));

    let shuf_btn = mode_pill_button(ui, id("fp-shuffle"), "shuffle", shell.shuffle);
    let rep_btn = mode_pill_button(ui, id("fp-repeat"), "repeat", shell.repeat);

    let prev_id = id("fp-prev");
    let next_id = id("fp-next");
    let play_id = id("fp-play");
    let (went_back, went_on) = (ui.clicked(prev_id), ui.clicked(next_id));
    let prev_glyph = skip_glyph(ui, prev_id, true, went_back, (24.0, 17.0), Color::WHITE);
    let prev = round_button(ui, prev_id, prev_glyph, 44.0);
    let next_glyph = skip_glyph(ui, next_id, false, went_on, (24.0, 17.0), Color::WHITE);
    let next = round_button(ui, next_id, next_glyph, 44.0);
    let play_glyph = play_glyph(ui, play_id, shell.playing(), (20.0, 24.0), Color::WHITE);
    let play = round_button(ui, play_id, play_glyph, 54.0);

    // move both title/seek and transport down in lockstep so the seek bar can never overlap the buttons mid-transition
    let idle_settle = 58.0 * (1.0 - controls_vis);
    let transport_alpha = (controls_vis * controls_vis).clamp(0.0, 1.0);
    let transport = row()
        .justify_center()
        .align_center()
        .gap(18.0)
        .margin(8.0, 0.0, 0.0, 0.0)
        .opacity(transport_alpha)
        .offset(0.0, idle_settle + 10.0 * (1.0 - controls_vis))
        .child(shuf_btn)
        .child(prev)
        .child(play)
        .child(next)
        .child(rep_btn);

    let info_id = id("fp-song-info");
    let info_lit = if song.is_some() { hover(ui, info_id) } else { 0.0 };
    let info_press = if song.is_some() { bounce(ui, info_id, 1.0, 0.985) } else { 1.0 };

    col()
        .w_full()
        .h_full()
        .justify_end()
        .pad(0.0, pad_x, h * 0.055, pad_x)
        .child(
            col()
                .w_full()
                .offset(0.0, idle_settle)
                .child(
                    row()
                        .id(info_id)
                        .align_end()
                        .gap(10.0)
                        .min_w(0.0)
                        .pad(4.0, 8.0, 4.0, 8.0)
                        .margin(-4.0, -8.0, -4.0, -8.0)
                        .radius(12.0)
                        .bg(Color::WHITE.with_alpha(0.09 * info_lit))
                        .scale(info_press)
                        .child(text(title, bold(title_size, TEXT).tracking(-0.045).lines(1)).min_w(0.0))
                        .child(text(from, font(14.0, Color::WHITE.with_alpha(0.65)).lines(1)).min_w(0.0).margin(0.0, 0.0, title_size * 0.14, 0.0)),
                )
                .child(line.margin(14.0, 0.0, 0.0, 0.0))
                .child(times.margin(4.0, 0.0, 0.0, 0.0)),
        )
        .child(transport)
}

// shuffle and repeat beside prev and next, no disc at rest, a soft disc on hover and a bright icon with a dot when on
fn mode_pill_button<'a>(ui: &mut Ui, me: Id, name: &'static str, on: bool) -> El<'a> {
    let h = hover(ui, me);
    let press = bounce(ui, me, 1.08, 0.88);
    let fg = Color::WHITE.with_alpha(if on { 1.0 } else { 0.56 + 0.42 * h });
    row()
        .id(me)
        .size(38.0, 38.0)
        .radius(19.0)
        .center()
        .no_shrink()
        .bg(Color::WHITE.with_alpha(0.11 * h))
        .scale(press)
        .child(icon(name, 17.0, fg))
        .child_if(on, || div().absolute(None, None, Some(3.0), Some(17.0)).size(4.0, 4.0).radius(2.0).bg(Color::WHITE))
}

// a transport glyph on a disc that lights under the pointer and gives under a press
fn round_button<'a>(ui: &mut Ui, me: Id, glyph: El<'a>, size: f32) -> El<'a> {
    let lit = hover(ui, me);
    let press = bounce(ui, me, 1.05, 0.90);
    row().id(me).size(size, size).radius(size * 0.5).center().no_shrink().bg(Color::WHITE.with_alpha(0.13 * lit)).scale(press).child(glyph)
}

// the volume on top, then the lyrics source and more buttons, and the queue button below, in the bottom right corner
fn corner_buttons<'a>(shell: &Shell, ui: &mut Ui, speaker: Option<El<'a>>) -> El<'a> {
    let more = id("fp-more");
    let queue = id("fp-queue");
    let source = id("fp-lyrics-src");
    let disc = |ui: &mut Ui, me, name: &'static str, on: bool| {
        let lit = hover(ui, me);
        let press = bounce(ui, me, 1.06, 0.92);
        row()
            .id(me)
            .size(36.0, 36.0)
            .radius(18.0)
            .center()
            .no_shrink()
            .bg(Color::WHITE.with_alpha(if on { 0.9 } else { 0.18 + 0.1 * lit }))
            .scale(press)
            .child(icon(name, 15.0, if on { Color::BLACK } else { Color::WHITE }))
    };
    let sleep_badge = shell.sleep_timer.badge();
    let sleep_id = id("fp-sleep-badge");
    let sleep_lit = hover(ui, sleep_id);
    let mut buttons = col()
        .w_full()
        .h_full()
        .justify_end()
        .align_end()
        .gap(10.0);
    if let Some(badge) = sleep_badge {
        buttons = buttons.child(
            row()
                .id(sleep_id)
                .h(30.0)
                .px(11.0)
                .gap(6.0)
                .radius(15.0)
                .align_center()
                .bg(Color::WHITE.with_alpha(0.20 + 0.12 * sleep_lit))
                .child(icon("clock", 13.0, Color::WHITE))
                .child(text(badge, bold(12.0, Color::WHITE))),
        );
    }
    if let Some(speaker) = speaker {
        buttons = buttons.child(speaker);
    }
    buttons
        .child(disc(ui, source, "lyrics", shell.lyrics_menu.is_some()))
        .child(disc(ui, more, "more", shell.sheet.is_open()))
        .child(row().gap(10.0).align_center().child(text("Queue", bold(15.0, Color::WHITE.with_alpha(0.7)))).child(disc(ui, queue, "queue", shell.queue_open)))
}

// seconds the way the player shows them, like 3 07
fn clock(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}
