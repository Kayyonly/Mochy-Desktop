// the settings modal, a rounded card over a dim scrim with a category sidebar and live search on the left and card groups on the right

use super::devices;
use super::settings_integrations::{self, IntegrationsUi};
use super::settings_prefs::{
    animated_covers_enabled, animations_enabled, autoplay_enabled, background_restriction_enabled, blur_enabled, blur_quality, build_eq_settings,
    canvas_background_enabled, canvas_high_quality, element_blur_enabled, eq_gains, high_bloom_enabled, pref_bool, pref_f32, pref_str,
    romanize_enabled, search_matches, set_eq_gains, set_pref, yt_video_enabled, Category, EQ_LABELS, EQ_PRESETS,
};
use super::transition_picture;
use super::Shell;
use crate::audio::eq::curve_db;
use crate::backend::format_bytes;
use crate::gfx::{BlurQuality, Color, Rect, Scene, TextSystem};
use crate::theme::{bold, font, TEXT, TEXT_SECONDARY};
use crate::ui::{col, div, icon, id, id_at, paint, row, text, El, Id, Painter, Ui};
use crate::widgets::{bounce, hover, slider, text_field, toggle_switch, TextFieldOpts};
use mochy_core::library::AppSettings;
use serde_json::json;

// the modal's colours
const MODAL_BG: Color = Color::hex(0x151515);
const CARD_BG: Color = Color::hex(0x1f1f1f);
const BADGE_BG: Color = Color::hex(0xe8e8ea);
const BADGE_INK: Color = Color::hex(0x111111);
const CLOSE_BG: Color = Color::hex(0x4e4e4e);
const DANGER: Color = Color::hex(0xff8a80);
const GREEN: Color = Color::hex(0x4ade80);

pub(crate) struct SettingsUi {
    pub open: bool,
    pub category: Category,
    pub search: String,
    pub audio_lab_sub: Option<&'static str>,
    pub devices: devices::DevicesUi,
    pub integrations: IntegrationsUi,
    // typing saves a moment after the last key, so each letter isn't a write to disk
    save_at: Option<f32>,
}

impl Default for SettingsUi {
    fn default() -> Self {
        Self {
            open: false,
            category: Category::AudioLab,
            search: String::new(),
            audio_lab_sub: None,
            devices: devices::DevicesUi::default(),
            integrations: IntegrationsUi::default(),
            save_at: None,
        }
    }
}

impl SettingsUi {
    pub(crate) fn open_at(&mut self, cat: Category, backend: &crate::backend::Backend) {
        self.open = true;
        self.category = cat;
        self.audio_lab_sub = None;
        self.devices.reset_sub();
        self.integrations.reset();
        backend.storage_stats();
        backend.link_state();
    }

    pub(crate) fn close(&mut self, backend: &crate::backend::Backend) {
        if self.devices.is_pairing() {
            backend.link_close_pairing();
        }
        self.open = false;
        self.devices.reset_sub();
        self.integrations.reset();
    }
}

pub(super) fn draw(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, w: f32, h: f32) {
    // handle scrim / close clicks from previous frame before computing open animation
    if shell.settings_ui.open && (ui.clicked(id("sp-close")) || ui.clicked(id("sp-scrim"))) {
        shell.settings_ui.close(&shell.backend);
        ui.blur();
    }

    // a change still waiting to be saved goes to disk once its moment has passed or the settings close, before anything can return early
    let now = ui.time();
    if shell.settings_ui.save_at.is_some_and(|at| now >= at || !shell.settings_ui.open) {
        shell.settings_ui.save_at = None;
        shell.backend.update_settings(shell.settings.clone());
    } else if shell.settings_ui.save_at.is_some() {
        ui.keep_moving();
    }

    let anim = animations_enabled(&shell.settings);
    let dur = if !anim {
        0.0
    } else if shell.settings_ui.open {
        0.48
    } else {
        0.32
    };
    let open = ui.flag(id("settings-modal"), shell.settings_ui.open, dur);
    if open <= 0.001 {
        return;
    }

    let full = Rect::new(0.0, 0.0, w, h);
    scene.fill(full, 0.0, Color::BLACK.with_alpha(0.60 * open));
    // scrim captures pointer clicks outside the card
    ui.render(scene, text_system, div().id(id("sp-scrim")).w_full().h_full(), full);

    let card_w = (w - 48.0).min(980.0).max(580.0);
    let card_h = (h - 56.0).min(720.0).max(460.0);
    let card_rect = Rect::new((w - card_w) * 0.5, (h - card_h) * 0.5, card_w, card_h);

    let mut dirty_settings = false;
    let mut reset_defaults = false;

    // sidebar interactions
    if shell.settings_ui.open {
        let prev_cat = shell.settings_ui.category;
        for (idx, cat) in Category::ALL.iter().enumerate() {
            if ui.clicked(id_at("sp-cat", idx)) {
                if prev_cat == Category::Devices && *cat != Category::Devices && shell.settings_ui.devices.is_pairing() {
                    shell.backend.link_close_pairing();
                }
                shell.settings_ui.category = *cat;
                shell.settings_ui.audio_lab_sub = None;
                shell.settings_ui.devices.reset_sub();
                shell.settings_ui.integrations.reset();
                if *cat == Category::Storage {
                    shell.backend.storage_stats();
                } else if *cat == Category::Devices {
                    shell.backend.link_state();
                }
            }
        }
        // search result clicks jump straight into the matching category/subpage
        let hits = search_matches(&shell.settings_ui.search);
        for (idx, hit) in hits.iter().enumerate() {
            if ui.clicked(id_at("sp-hit", idx)) {
                shell.settings_ui.category = hit.cat;
                shell.settings_ui.audio_lab_sub = hit.sub.filter(|_| hit.cat == Category::AudioLab);
                shell.settings_ui.integrations.reset();
                shell.settings_ui.integrations.sub = hit.sub.filter(|_| hit.cat == Category::Integrations);
                shell.settings_ui.search.clear();
                ui.blur();
            }
        }
    }

    let sidebar_w = (card_w * 0.30).clamp(240.0, 306.0);
    let sidebar = build_sidebar(shell, ui, sidebar_w);
    let right = build_right_pane(shell, ui, &mut dirty_settings, &mut reset_defaults);

    if reset_defaults {
        #[cfg(target_os = "linux")]
        let was_top_bar = crate::shell::settings_prefs::top_bar_controls_enabled(&shell.settings);
        shell.settings = AppSettings::default();
        #[cfg(target_os = "linux")]
        if was_top_bar {
            shell.set_top_bar_controls(false);
        }
        dirty_settings = true;
        shell.toast("All settings reset to default.".into());
    }
    // changes apply at once and reach the disk a moment after the last one
    if dirty_settings {
        shell.apply_settings();
        shell.settings_ui.save_at = Some(ui.time() + 0.6);
    }

    let close_id = id("sp-close");
    let ch = hover(ui, close_id);
    let cs = bounce(ui, close_id, 1.06, 0.90);
    let close_btn = row()
        .id(close_id)
        .size(42.0, 42.0)
        .radius(21.0)
        .center()
        .bg(Color::rgba(CLOSE_BG.r + 0.08 * ch, CLOSE_BG.g + 0.08 * ch, CLOSE_BG.b + 0.08 * ch, 0.95))
        .scale(cs)
        .child(icon("close", 15.0, Color::WHITE))
        .absolute(Some(22.0), Some(24.0), None, None);

    // the card takes its own clicks, so a press on its background never reaches the dim behind it and closes everything
    let card = row()
        .id(id("sp-card"))
        .w_full()
        .h_full()
        .radius(44.0)
        .bg(MODAL_BG)
        .stroke(1.0, Color::WHITE.with_alpha(0.08))
        .shadow(28.0, 90.0, Color::BLACK.with_alpha(0.55 * open))
        .clip()
        .opacity(open)
        .scale(0.96 + 0.04 * open)
        .offset(0.0, 18.0 * (1.0 - open))
        .child(sidebar)
        .child(div().w(1.0).h_full().no_shrink().bg(Color::WHITE.with_alpha(0.11)))
        .child(right)
        .child(close_btn);

    ui.render(scene, text_system, card, card_rect);
}

fn build_sidebar<'a>(shell: &mut Shell, ui: &mut Ui, width: f32) -> El<'a> {
    let (search_el, _, _) = text_field(
        ui,
        id("sp-search"),
        &mut shell.settings_ui.search,
        TextFieldOpts {
            placeholder: "Search settings",
            max_len: 48,
            icon: Some("search"),
            clearable: true,
            height: 38.0,
            radius: 19.0,
            font_size: 13.0,
            ..TextFieldOpts::default()
        },
    );

    let mut list = col().scroll_y(id("sp-list-scroll")).grow(1.0).min_h(0.0).gap(4.0).pad(12.0, 0.0, 22.0, 0.0);
    let query = shell.settings_ui.search.trim();
    if !query.is_empty() {
        let hits = search_matches(query);
        if hits.is_empty() {
            list = list.child(text("No settings match that.", font(13.0, TEXT_SECONDARY)).margin(10.0, 0.0, 0.0, 10.0));
        } else {
            for (idx, hit) in hits.into_iter().enumerate() {
                let me = id_at("sp-hit", idx);
                let h = hover(ui, me);
                list = list.child(
                    col()
                        .id(me)
                        .w_full()
                        .pad(10.0, 14.0, 10.0, 14.0)
                        .radius(16.0)
                        .gap(2.0)
                        .bg(Color::WHITE.with_alpha(0.06 + 0.08 * h))
                        .child(text(hit.title, bold(13.5, TEXT).lines(1)))
                        .child(text(hit.cat.label(), font(11.5, TEXT_SECONDARY).lines(1))),
                );
            }
        }
    } else {
        for (idx, cat) in Category::ALL.iter().enumerate() {
            let me = id_at("sp-cat", idx);
            let active = shell.settings_ui.category == *cat;
            let h = hover(ui, me);
            let bg = if active {
                Color::WHITE.with_alpha(0.16)
            } else {
                Color::WHITE.with_alpha(0.07 * h)
            };
            let badge = row()
                .size(34.0, 34.0)
                .radius(17.0)
                .center()
                .no_shrink()
                .bg(Color::WHITE.with_alpha(if active { 0.16 } else { 0.08 }))
                .child(icon(cat.icon(), 16.0, Color::WHITE.with_alpha(if active { 1.0 } else { 0.82 })));
            let mut item = row()
                .id(me)
                .w_full()
                .min_h(52.0)
                .px(12.0)
                .py(8.0)
                .gap(12.0)
                .radius(20.0)
                .bg(bg)
                .child(badge)
                .child(text(cat.label(), bold(14.5, Color::WHITE.with_alpha(if active { 1.0 } else { 0.88 })).lines(1)).grow(1.0).min_w(0.0));
            // the gap before storage
            if *cat == Category::Storage {
                item = item.margin(14.0, 0.0, 0.0, 0.0);
            }
            list = list.child(item);
        }
    }

    col()
        .w(width)
        .h_full()
        .no_shrink()
        .pad(44.0, 16.0, 0.0, 22.0)
        .child(text("Settings", bold(34.0, TEXT).tracking(-0.03)).margin(0.0, 0.0, 16.0, 6.0))
        .child(search_el)
        .child(list)
}

fn build_right_pane<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool, reset_defaults: &mut bool) -> El<'a> {
    let scroll_id = id_at("sp-pane", shell.settings_ui.category as usize);
    let body = match shell.settings_ui.category {
        Category::AudioLab => render_audio_lab(shell, ui, dirty),
        Category::Playback => render_playback(shell, ui, dirty),
        Category::NowPlaying => render_now_playing(shell, ui, dirty),
        Category::Behavior => render_behavior(shell, ui, dirty),
        Category::Appearance => render_appearance(shell, ui, dirty),
        Category::Storage => render_storage(shell, ui),
        Category::Devices => devices::render(shell, ui, dirty),
        Category::Integrations => settings_integrations::render(shell, ui, dirty),
        Category::Modules => super::settings_modules::render(shell, ui),
        Category::Profiles => super::profiles::settings_page(shell, ui),
        Category::Local => render_local(shell, ui, dirty),
        Category::Advanced => render_advanced(shell, ui, dirty, reset_defaults),
        Category::Experimental => render_experimental(shell, ui),
    };
    // a steered phone's settings come first and this computer's own sit greyed out under them
    let body = match shell.steering_remote_name().filter(|_| shell.steer.is_some()) {
        Some(phone) => col().w_full().child(super::settings_remote::render(shell, ui, &phone)).child(super::settings_remote::dead(body)),
        None => body,
    };
    col().scroll_y(scroll_id).grow(1.0).min_w(0.0).h_full().pad(64.0, 44.0, 48.0, 40.0).child(body)
}

// shared helpers for section titles, card groups and rows
pub(super) fn section_title<'a>(label: &'static str) -> El<'a> {
    text(label, bold(12.5, TEXT_SECONDARY).tracking(0.01)).margin(18.0, 0.0, 8.0, 8.0)
}

pub(super) fn page_title<'a>(label: &'static str) -> El<'a> {
    text(label, bold(26.0, TEXT).tracking(-0.025)).margin(0.0, 0.0, 14.0, 4.0)
}

pub(super) fn card_group<'a>() -> El<'a> {
    col().w_full().radius(26.0).bg(CARD_BG).pad(6.0, 6.0, 6.0, 6.0).gap(2.0)
}

pub(super) fn row_divider<'a>() -> El<'a> {
    div().w_full().h(1.0).px(16.0).child(div().w_full().h(1.0).bg(Color::WHITE.with_alpha(0.05)))
}

pub(super) fn light_badge<'a>(icon_name: &'static str) -> El<'a> {
    row()
        .size(34.0, 34.0)
        .radius(17.0)
        .center()
        .no_shrink()
        .bg(BADGE_BG)
        .child(icon(icon_name, 16.0, BADGE_INK))
}

pub(super) fn back_button<'a>(ui: &mut Ui, me: Id, label: &'static str) -> El<'a> {
    let h = hover(ui, me);
    row()
        .id(me)
        .self_start()
        .gap(6.0)
        .px(12.0)
        .py(7.0)
        .radius(999.0)
        .bg(Color::WHITE.with_alpha(0.07 + 0.08 * h))
        .margin(0.0, 0.0, 14.0, 0.0)
        .child(icon("arrowLeft", 14.0, TEXT))
        .child(text(label, bold(13.0, TEXT)))
}

pub(super) fn toggle_row<'a>(
    ui: &mut Ui,
    me: Id,
    icon_name: Option<&'static str>,
    title: &'static str,
    on: bool,
) -> (El<'a>, bool) {
    toggle_row_inner(ui, me, icon_name, title, None, on)
}

#[cfg(target_os = "linux")]
pub(super) fn toggle_row_note<'a>(
    ui: &mut Ui,
    me: Id,
    icon_name: Option<&'static str>,
    title: &'static str,
    note: (&'static str, Color),
    on: bool,
) -> (El<'a>, bool) {
    toggle_row_inner(ui, me, icon_name, title, Some(note), on)
}

fn toggle_row_inner<'a>(
    ui: &mut Ui,
    me: Id,
    icon_name: Option<&'static str>,
    title: &'static str,
    note: Option<(&'static str, Color)>,
    on: bool,
) -> (El<'a>, bool) {
    let flipped = ui.clicked(me);
    let h = hover(ui, me);
    let copy = match note {
        Some((msg, color)) => col()
            .grow(1.0)
            .min_w(0.0)
            .gap(2.0)
            .child(text(title, bold(14.0, TEXT)))
            .child(text(msg, font(11.5, color).lines(2))),
        None => col().grow(1.0).min_w(0.0).child(text(title, bold(14.0, TEXT))),
    };
    let mut r = row()
        .id(me)
        .w_full()
        .min_h(52.0)
        .px(14.0)
        .py(10.0)
        .gap(13.0)
        .radius(20.0)
        .bg(Color::WHITE.with_alpha(0.05 * h));
    if let Some(ic) = icon_name {
        r = r.child(light_badge(ic));
    }
    r = r.child(copy).child(toggle_switch(ui, me, on));
    (r, flipped)
}

pub(super) fn action_pill<'a>(ui: &mut Ui, me: Id, label: impl Into<std::borrow::Cow<'a, str>>, danger: bool, solid: bool) -> El<'a> {
    let h = hover(ui, me);
    let s = bounce(ui, me, 1.02, 0.96);
    let (bg, fg) = if solid {
        (Color::WHITE.with_alpha(0.92 + 0.08 * h), Color::BLACK)
    } else if danger {
        (Color::rgba(1.0, 0.35, 0.35, 0.14 + 0.08 * h), DANGER)
    } else {
        (Color::WHITE.with_alpha(0.09 + 0.08 * h), TEXT)
    };
    row()
        .id(me)
        .px(16.0)
        .py(10.0)
        .radius(14.0)
        .center()
        .bg(bg)
        .scale(s)
        .child(text(label, bold(13.0, fg)))
}

pub(super) fn slider_row<'a>(
    ui: &mut Ui,
    me: Id,
    title: impl Into<std::borrow::Cow<'a, str>>,
    val_label: String,
    value: f32,
    min: f32,
    max: f32,
    step: f32,
) -> (El<'a>, Option<f32>) {
    let (sl, changed) = slider(ui, me, value, min, max, step);
    let head = row()
        .w_full()
        .justify_between()
        .align_center()
        .child(text(title, bold(14.0, TEXT)))
        .child(
            row()
                .px(10.0)
                .py(3.0)
                .radius(999.0)
                .bg(Color::WHITE.with_alpha(0.09))
                .child(text(val_label, bold(12.0, TEXT))),
        );
    let block = col().w_full().px(14.0).py(10.0).gap(6.0).child(head).child(sl);
    (block, changed)
}

// audio lab, with the hub, the equalizer and audio quality

fn render_audio_lab<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    if ui.clicked(id("alab-back")) {
        shell.settings_ui.audio_lab_sub = None;
    }
    if ui.clicked(id("alab-open-eq")) {
        shell.settings_ui.audio_lab_sub = Some("eq");
    }
    if ui.clicked(id("alab-open-quality")) {
        shell.settings_ui.audio_lab_sub = Some("quality");
    }

    match shell.settings_ui.audio_lab_sub {
        Some("eq") => render_equalizer(shell, ui, dirty),
        Some("quality") => render_audio_quality(shell, ui, dirty),
        _ => {
            let eq = build_eq_settings(&shell.settings);
            let eq_on = eq.enabled;
            let eq_h = hover(ui, id("alab-open-eq"));
            let q_h = hover(ui, id("alab-open-quality"));
            let quality_label = match shell.settings.audio_quality.as_str() {
                "high" => "High",
                "low" => "Low",
                _ => "Auto",
            };

            let mini_graph = paint(move |p: &mut Painter<'_>, r: Rect| draw_eq_curve(p, r, &eq, false))
                .w(78.0)
                .h(34.0)
                .no_shrink();

            let eq_card = row()
                .id(id("alab-open-eq"))
                .w_full()
                .pad(16.0, 18.0, 16.0, 18.0)
                .gap(14.0)
                .radius(26.0)
                .bg(Color::rgba(31.0 / 255.0 + 0.04 * eq_h, 31.0 / 255.0 + 0.04 * eq_h, 31.0 / 255.0 + 0.04 * eq_h, 1.0))
                .child(light_badge("volume"))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(3.0)
                        .child(
                            row()
                                .gap(7.0)
                                .align_center()
                                .child(text("Equalizer", bold(15.5, TEXT)))
                                .child_if(eq_on, || div().size(7.0, 7.0).radius(3.5).bg(GREEN)),
                        )
                        .child(text(if eq_on { "Active" } else { "Off" }, font(12.5, TEXT_SECONDARY))),
                )
                .child(mini_graph)
                .child(icon("chevron", 15.0, TEXT_SECONDARY));

            let q_card = row()
                .id(id("alab-open-quality"))
                .w_full()
                .pad(16.0, 18.0, 16.0, 18.0)
                .gap(14.0)
                .radius(26.0)
                .bg(Color::rgba(31.0 / 255.0 + 0.04 * q_h, 31.0 / 255.0 + 0.04 * q_h, 31.0 / 255.0 + 0.04 * q_h, 1.0))
                .child(light_badge("sparkles"))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(3.0)
                        .child(text("Audio Quality", bold(15.5, TEXT)))
                        .child(text(quality_label, font(12.5, TEXT_SECONDARY))),
                )
                .child(icon("chevron", 15.0, TEXT_SECONDARY));

            col().w_full().gap(12.0).child(page_title("Audio Lab")).child(eq_card).child(q_card)
        }
    }
}

fn render_equalizer<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let enabled = pref_bool(&shell.settings, &["audioLab", "eq", "enabled"], false);
    let auto_preamp = pref_bool(&shell.settings, &["audioLab", "eq", "autoPreamp"], true);
    let preamp = pref_f32(&shell.settings, &["audioLab", "eq", "preamp"], 0.0);
    let preset_id = pref_str(&shell.settings, &["audioLab", "eq", "presetId"], "flat").to_string();
    let mut gains = eq_gains(&shell.settings);

    let (master_row, flip_master) = toggle_row(ui, id("eq-master"), Some("volume"), "Enable Equalizer (alpha, atp everything here is alpha)", enabled);
    if flip_master {
        set_pref(&mut shell.settings, &["audioLab", "eq", "enabled"], json!(!enabled));
        *dirty = true;
    }

    // preset chips
    let mut presets_row = row().w_full().wrap().gap(7.0).margin(10.0, 0.0, 12.0, 0.0);
    for (idx, preset) in EQ_PRESETS.iter().enumerate() {
        let me = id_at("eq-preset", idx);
        if ui.clicked(me) {
            gains = preset.gains;
            set_eq_gains(&mut shell.settings, gains, preset.id);
            set_pref(&mut shell.settings, &["audioLab", "eq", "enabled"], json!(true));
            *dirty = true;
        }
        let active = preset_id == preset.id;
        let h = hover(ui, me);
        presets_row = presets_row.child(
            row()
                .id(me)
                .px(13.0)
                .py(7.0)
                .radius(999.0)
                .bg(if active { Color::WHITE } else { Color::WHITE.with_alpha(0.09 + 0.07 * h) })
                .child(text(preset.name, bold(12.5, if active { Color::BLACK } else { TEXT }))),
        );
    }

    let eq_preview = build_eq_settings(&shell.settings);
    let graph = div()
        .w_full()
        .h(132.0)
        .radius(22.0)
        .bg(Color::hex(0x111113))
        .stroke(1.0, Color::WHITE.with_alpha(0.06))
        .p(12.0)
        .child(paint(move |p: &mut Painter<'_>, r: Rect| draw_eq_curve(p, r, &eq_preview, true)).w_full().h_full());

    // 6 band sliders
    let mut bands_card = card_group();
    for i in 0..6 {
        let me = id_at("eq-band", i);
        let (sl, changed) = slider(ui, me, gains[i], -12.0, 12.0, 0.5);
        if let Some(v) = changed {
            gains[i] = v;
            set_eq_gains(&mut shell.settings, gains, "custom");
            *dirty = true;
        }
        let db_str = format!("{:+.1} dB", gains[i]);
        bands_card = bands_card.child(
            row()
                .w_full()
                .px(14.0)
                .py(5.0)
                .gap(12.0)
                .align_center()
                .child(text(format!("{} Hz", EQ_LABELS[i]), bold(12.5, TEXT_SECONDARY)).w(54.0).no_shrink())
                .child(div().grow(1.0).min_w(0.0).child(sl))
                .child(text(db_str, bold(12.0, TEXT)).w(56.0).no_shrink()),
        );
    }

    let (auto_row, flip_auto) = toggle_row(ui, id("eq-auto-pre"), None, "Auto-preamp", auto_preamp);
    if flip_auto {
        set_pref(&mut shell.settings, &["audioLab", "eq", "autoPreamp"], json!(!auto_preamp));
        *dirty = true;
    }
    let (pre_row, pre_changed) = slider_row(
        ui,
        id("eq-preamp"),
        "Preamp",
        format!("{:+.1} dB", preamp),
        preamp,
        -12.0,
        12.0,
        0.5,
    );
    if let Some(v) = pre_changed {
        set_pref(&mut shell.settings, &["audioLab", "eq", "preamp"], json!(v));
        *dirty = true;
    }
    if ui.clicked(id("eq-reset")) {
        set_eq_gains(&mut shell.settings, [0.0; 6], "flat");
        set_pref(&mut shell.settings, &["audioLab", "eq", "preamp"], json!(0.0));
        *dirty = true;
    }

    col()
        .w_full()
        .child(back_button(ui, id("alab-back"), "Audio Lab"))
        .child(page_title("Equalizer"))
        .child(card_group().child(master_row))
        .child(presets_row)
        .child(graph.margin(0.0, 0.0, 12.0, 0.0))
        .child(bands_card)
        .child(section_title("Headroom"))
        .child(card_group().child(auto_row).child(row_divider()).child(pre_row))
        .child(row().margin(12.0, 0.0, 0.0, 0.0).child(action_pill(ui, id("eq-reset"), "Reset to Flat", false, false)))
}

fn draw_eq_curve(p: &mut Painter<'_>, r: Rect, eq: &crate::audio::eq::EqSettings, detailed: bool) {
    // subtle 0 dB center line
    let mid_y = r.y + r.h * 0.5;
    p.scene.fill(Rect::new(r.x, mid_y, r.w, 1.0), 0.0, Color::WHITE.with_alpha(if detailed { 0.12 } else { 0.10 }));
    if detailed {
        for frac in [0.25, 0.75] {
            p.scene.fill(Rect::new(r.x, r.y + r.h * frac, r.w, 1.0), 0.0, Color::WHITE.with_alpha(0.05));
        }
    }
    let samples = if detailed { 140 } else { 44 };
    let color = if eq.enabled { Color::WHITE } else { Color::WHITE.with_alpha(0.38) };
    let dot_r = if detailed { 1.6 } else { 1.15 };
    let step_w = (r.w / (samples - 1) as f32) + 0.8;
    for i in 0..samples {
        let u = i as f32 / (samples - 1) as f32;
        let freq = 20.0 * (1000.0f32).powf(u);
        let db = if eq.enabled {
            curve_db(&crate::audio::eq::EqSettings { preamp_db: 0.0, ..eq.clone() }, freq, 48_000.0).clamp(-13.0, 13.0)
        } else {
            0.0
        };
        let x = r.x + u * r.w;
        let y = mid_y - (db / 14.0) * (r.h * 0.45);
        if detailed && db.abs() > 0.2 {
            let (top, h) = if y < mid_y { (y, mid_y - y) } else { (mid_y, y - mid_y) };
            p.scene.fill(Rect::new(x - step_w * 0.5, top, step_w, h), 0.0, color.with_alpha(0.09));
        }
        p.scene.fill(Rect::new(x - dot_r, y - dot_r, step_w.max(dot_r * 2.0), dot_r * 2.0), dot_r, color);
    }
}

fn render_audio_quality<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let opts = [("auto", "Auto"), ("high", "High"), ("low", "Low")];
    let mut group = card_group();
    for (idx, (val, title)) in opts.iter().enumerate() {
        let me = id_at("aq-opt", idx);
        if ui.clicked(me) {
            shell.settings.audio_quality = (*val).to_string();
            shell.settings.high_quality_audio = *val != "low";
            *dirty = true;
        }
        let active = shell.settings.audio_quality == *val;
        let h = hover(ui, me);
        if idx > 0 {
            group = group.child(row_divider());
        }
        group = group.child(
            row()
                .id(me)
                .w_full()
                .min_h(52.0)
                .px(16.0)
                .py(12.0)
                .gap(12.0)
                .radius(20.0)
                .bg(Color::WHITE.with_alpha(if active { 0.08 } else { 0.04 * h }))
                .child(text(*title, bold(14.0, TEXT)).grow(1.0).min_w(0.0))
                .child(
                    div()
                        .size(18.0, 18.0)
                        .radius(9.0)
                        .stroke(2.0, if active { Color::WHITE } else { Color::WHITE.with_alpha(0.3) })
                        .center()
                        .child_if(active, || div().size(8.0, 8.0).radius(4.0).bg(Color::WHITE)),
                ),
        );
    }
    col().w_full().child(back_button(ui, id("alab-back"), "Audio Lab")).child(page_title("Audio Quality")).child(group)
}

// playback

fn render_playback<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let pause_mute = pref_bool(&shell.settings, &["playback", "pauseOnMute"], false);
    let remember = pref_bool(&shell.settings, &["playback", "rememberState"], true);
    let keep_shuffle = pref_bool(&shell.settings, &["playback", "persistentShuffle"], false);
    let skip_silence = pref_bool(&shell.settings, &["playback", "skipSilence"], false);
    let no_auto_skip = pref_bool(&shell.settings, &["playback", "disableAutoSkip"], false);
    let timeout = pref_f32(&shell.settings, &["playback", "skipTimeoutSecs"], 12.0);

    let (r_norm, f_norm) = toggle_row(ui, id("pb-norm"), Some("volume"), "Even out songs", shell.settings.normalize_volume);
    let (r_mute, f_mute) = toggle_row(ui, id("pb-mute"), Some("mute"), "Pause when muted", pause_mute);
    let (r_rem, f_rem) = toggle_row(ui, id("pb-rem"), Some("clock"), "Save last state", remember);
    let (r_shuf, f_shuf) = toggle_row(ui, id("pb-shuf"), Some("shuffle"), "Keep shuffle on", keep_shuffle);
    let (r_sil, f_sil) = toggle_row(ui, id("pb-sil"), Some("next"), "Skip silence", skip_silence);
    let (r_fail, f_fail) = toggle_row(ui, id("pb-fail"), Some("pause"), "Don't skip on failure", no_auto_skip);
    let (r_to, to_changed) = slider_row(ui, id("pb-timeout"), "Skip timeout", format!("{}s", timeout as i32), timeout, 5.0, 30.0, 1.0);
    let autoplay = autoplay_enabled(&shell.settings);
    let (r_auto, f_auto) = toggle_row(ui, id("pb-autoplay"), Some("radio"), "Autoplay", autoplay);
    if f_auto {
        set_pref(&mut shell.settings, &["playback", "autoplay"], json!(!autoplay));
        *dirty = true;
    }
    let transition = transition_section(shell, ui, dirty);

    if f_norm {
        shell.settings.normalize_volume = !shell.settings.normalize_volume;
        *dirty = true;
    }
    if f_mute {
        set_pref(&mut shell.settings, &["playback", "pauseOnMute"], json!(!pause_mute));
        *dirty = true;
    }
    if f_rem {
        set_pref(&mut shell.settings, &["playback", "rememberState"], json!(!remember));
        *dirty = true;
    }
    if f_shuf {
        set_pref(&mut shell.settings, &["playback", "persistentShuffle"], json!(!keep_shuffle));
        *dirty = true;
    }
    if f_sil {
        set_pref(&mut shell.settings, &["playback", "skipSilence"], json!(!skip_silence));
        *dirty = true;
    }
    if f_fail {
        set_pref(&mut shell.settings, &["playback", "disableAutoSkip"], json!(!no_auto_skip));
        *dirty = true;
    }
    if let Some(v) = to_changed {
        set_pref(&mut shell.settings, &["playback", "skipTimeoutSecs"], json!(v));
        *dirty = true;
    }

    col()
        .w_full()
        .child(page_title("Playback"))
        .child(card_group().child(r_auto).child(row_divider()).child(r_norm).child(row_divider()).child(r_mute).child(row_divider()).child(r_rem).child(row_divider()).child(r_shuf))
        .child(section_title("Transition"))
        .child(transition)
        .child(section_title("Skipping & Recovery"))
        .child(card_group().child(r_sil).child(row_divider()).child(r_fail).child(row_divider()).child(r_to))
}

// gapless or crossfade, each a card with the phone's picture of how the songs meet, and the fade's length under it
fn transition_section<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let mode = pref_str(&shell.settings, &["playback", "transition"], "gapless").to_string();
    let secs = pref_f32(&shell.settings, &["playback", "crossfadeSecs"], 6.0).clamp(1.0, 12.0);
    let modes = [("gapless", "Gapless", 0.04), ("crossfade", "Crossfade", 0.18 + 0.62 * (secs - 1.0) / 11.0)];
    let mut cards = row().w_full().gap(10.0);
    for (i, (key, label, overlap)) in modes.iter().enumerate() {
        let me = id_at("pb-transition", i);
        if ui.clicked(me) && mode != *key {
            set_pref(&mut shell.settings, &["playback", "transition"], json!(key));
            *dirty = true;
        }
        let picked = mode == *key;
        let h = hover(ui, me);
        let lit = ui.flag(crate::ui::sub(me, 3), picked, 0.3);
        let picture = transition_picture::picture(ui, me, *overlap, picked && *key == "crossfade").w_full().h(64.0);
        cards = cards.child(
            col()
                .id(me)
                .grow(1.0)
                .min_w(0.0)
                .p(14.0)
                .gap(10.0)
                .radius(24.0)
                .bg(CARD_BG.lerp(Color::hex(0x2a2a2a), h.max(lit * 0.6)))
                .stroke(1.5, Color::WHITE.with_alpha(0.5 * lit))
                .child(picture)
                .child(row().justify_between().align_center().child(text(*label, bold(14.0, TEXT))).child_if(picked, || icon("check", 15.0, TEXT))),
        );
    }
    let mut block = col().w_full().gap(10.0).child(cards);
    if mode == "crossfade" {
        let (r_len, len_changed) = slider_row(ui, id("pb-xfade"), "Length", format!("{}s", secs.round() as i32), secs, 1.0, 12.0, 1.0);
        if let Some(v) = len_changed {
            set_pref(&mut shell.settings, &["playback", "crossfadeSecs"], json!(v));
            *dirty = true;
        }
        block = block.child(card_group().child(r_len));
    }
    block
}

// now playing

fn render_now_playing<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let size = (shell.settings.lyrics_size as f32).clamp(0.8, 1.35);
    let high_bloom = high_bloom_enabled(&shell.settings);
    let romanize = romanize_enabled(&shell.settings);
    // the switch shows what was picked, and data saver can still keep covers still without flipping it
    let anim_covers = pref_bool(&shell.settings, &["nowPlaying", "animatedCovers"], true);

    let (r_size, size_changed) = slider_row(
        ui,
        id("np-ly-size"),
        "Lyrics text size",
        format!("{}%", (size * 100.0).round() as i32),
        size,
        0.8,
        1.35,
        0.05,
    );
    let (r_rom, f_rom) = toggle_row(ui, id("np-ly-rom"), Some("lyrics"), "Romanise lyrics", romanize);
    let (r_blur, f_blur) = toggle_row(ui, id("np-ly-blur"), Some("expand"), "Distance blur", shell.settings.lyrics_blur);
    let (r_bloom, f_bloom) = toggle_row(ui, id("np-ly-bloom"), Some("sparkles"), "High quality bloom", high_bloom);
    let (r_cov, f_cov) = toggle_row(ui, id("np-anim-cov"), Some("album"), "Apple Music animated covers", anim_covers);
    let hq_cov = pref_bool(&shell.settings, &["nowPlaying", "canvasBestQuality"], true);
    let (r_hq, f_hq) = toggle_row(ui, id("np-anim-hq"), Some("expand"), "High quality animated covers", hq_cov);
    let yt_vid = pref_bool(&shell.settings, &["nowPlaying", "ytVideoBackground"], false);
    let (r_yt, f_yt) = toggle_row(ui, id("np-yt-vid"), Some("play"), "YouTube video background", yt_vid);
    let canvas_bg = canvas_background_enabled(&shell.settings);
    let (r_cbg, f_cbg) = toggle_row(ui, id("np-canvas-bg"), Some("sparkles"), "Show it behind the player too", canvas_bg);
    if f_cbg {
        set_pref(&mut shell.settings, &["nowPlaying", "canvasBackground"], json!(!canvas_bg));
        *dirty = true;
    }
    if let Some(v) = size_changed {
        shell.settings.lyrics_size = v as f64;
        *dirty = true;
    }
    if f_rom {
        set_pref(&mut shell.settings, &["nowPlaying", "romanizeLyrics"], json!(!romanize));
        *dirty = true;
    }
    if f_blur {
        shell.settings.lyrics_blur = !shell.settings.lyrics_blur;
        *dirty = true;
    }
    if f_bloom {
        set_pref(&mut shell.settings, &["nowPlaying", "lyricsHighBloom"], json!(!high_bloom));
        shell.settings.lyrics_glow = !high_bloom;
        *dirty = true;
    }
    if f_cov {
        set_pref(&mut shell.settings, &["nowPlaying", "animatedCovers"], json!(!anim_covers));
        *dirty = true;
    }
    if f_hq {
        set_pref(&mut shell.settings, &["nowPlaying", "canvasBestQuality"], json!(!hq_cov));
        *dirty = true;
    }
    if f_yt {
        set_pref(&mut shell.settings, &["nowPlaying", "ytVideoBackground"], json!(!yt_vid));
        *dirty = true;
    }
    if (f_cov || f_hq) && animated_covers_enabled(&shell.settings) {
        let hq = canvas_high_quality(&shell.settings);
        if let Some(song) = shell.current.clone() {
            shell.backend.canvas(song, hq);
        }
        if let Some((aid, url)) = shell.artist.as_ref().and_then(|a| Some((a.id.clone(), a.video()?.to_string()))) {
            shell.backend.artist_clip(&aid, &url, hq);
        }
        if let Some(page) = shell.route.as_ref() {
            if let Some(Ok(col_data)) = &page.loaded {
                let key = format!("{:?}", page.opened.id);
                let is_album = matches!(page.opened.id, crate::backend::CollectionId::Album(_));
                shell.backend.collection_canvas(key, col_data.title.clone(), col_data.subtitle.clone(), is_album, col_data.songs.first().cloned(), hq);
            }
        }
    }
    if (f_yt || f_hq) && yt_video_enabled(&shell.settings) {
        if let Some(song) = shell.current.clone() {
            shell.backend.video_stream(song, canvas_high_quality(&shell.settings));
        }
    }

    col()
        .w_full()
        .child(page_title("Now playing"))
        .child(section_title("Lyrics"))
        .child(card_group().child(r_size).child(row_divider()).child(r_rom).child(row_divider()).child(r_blur).child(row_divider()).child(r_bloom))
        .child(section_title("Artwork"))
        .child(
            card_group()
                .child(r_cov)
                .child_if(anim_covers, row_divider)
                .child_if(anim_covers, || r_hq)
                .child(row_divider())
                .child(r_yt)
                .child_if(anim_covers || yt_vid, row_divider)
                .child_if(anim_covers || yt_vid, || r_cbg),
        )
}

// app behaviour

fn render_behavior<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let data_saver = pref_bool(&shell.settings, &["behavior", "dataSaver"], false);
    let bg_restrict = background_restriction_enabled(&shell.settings);

    let (r_data, f_data) = toggle_row(ui, id("bh-saver"), Some("download"), "Data saver", data_saver);
    let (r_bg, f_bg) = toggle_row(ui, id("bh-bg-restrict"), Some("clock"), "Background restriction", bg_restrict);
    let (r_exp, f_exp) = toggle_row(ui, id("bh-exp"), Some("close"), "Hide explicit songs on Home", shell.settings.hide_explicit);

    if f_data {
        set_pref(&mut shell.settings, &["behavior", "dataSaver"], json!(!data_saver));
        *dirty = true;
    }
    if f_bg {
        set_pref(&mut shell.settings, &["behavior", "backgroundRestriction"], json!(!bg_restrict));
        *dirty = true;
    }
    if f_exp {
        shell.settings.hide_explicit = !shell.settings.hide_explicit;
        *dirty = true;
    }

    let group = card_group().child(r_data).child(row_divider()).child(r_bg).child(row_divider()).child(r_exp);
    #[cfg(any(target_os = "linux", windows))]
    let group = tray_rows(shell, ui, dirty, group);

    col()
        .w_full()
        .child(page_title("App behaviour"))
        .child(group)
}

// keep playing in the tray, and the gnome top bar buttons when gnome is the desktop
#[cfg(any(target_os = "linux", windows))]
fn tray_rows<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool, group: El<'a>) -> El<'a> {
    let close_to_tray = crate::shell::settings_prefs::close_to_tray_enabled(&shell.settings);
    let (r_tray, f_tray) = toggle_row(ui, id("bh-tray"), Some("winMin"), "Keep playing in tray when closed", close_to_tray);
    if f_tray {
        set_pref(&mut shell.settings, &["behavior", "closeToTray"], json!(!close_to_tray));
        *dirty = true;
    }
    let group = group.child(row_divider()).child(r_tray);
    #[cfg(windows)]
    {
        return group;
    }
    #[cfg(target_os = "linux")]
    {
    if !crate::gnome_panel::is_gnome_session() {
        return group;
    }
    let top_bar = crate::shell::settings_prefs::top_bar_controls_enabled(&shell.settings);
    let note = if top_bar && shell.top_bar_extension_active() {
        ("Active in your GNOME top bar", GREEN)
    } else if top_bar {
        ("Installed. Log out and back in once so GNOME can load it.", Color::hex(0xfbbf24))
    } else {
        ("Shows Mochy, Previous, Play/Pause and Next in the top bar", TEXT_SECONDARY)
    };
    let (r_bar, f_bar) = toggle_row_note(ui, id("bh-topbar"), Some("play"), "Show playback buttons in top bar (GNOME)", note, top_bar);
    if f_bar {
        let next = !top_bar;
        set_pref(&mut shell.settings, &["behavior", "topBarControls"], json!(next));
        shell.set_top_bar_controls(next);
        *dirty = true;
    }
    group.child(row_divider()).child(r_bar)
    }
}

// customisation

fn render_appearance<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let cover_r = pref_f32(&shell.settings, &["appearance", "coverRadius"], 14.0).clamp(0.0, 24.0);
    let blur = blur_enabled(&shell.settings);
    let el_blur = element_blur_enabled(&shell.settings);
    let anim = animations_enabled(&shell.settings);

    let (r_rad, rad_changed) = slider_row(ui, id("ap-rad"), "Cover rounding", format!("{} px", cover_r.round() as i32), cover_r, 0.0, 24.0, 2.0);
    let (r_hero, f_hero) = toggle_row(ui, id("ap-hero"), Some("home"), "Auto-advance Home hero", shell.settings.hero_auto_turn);
    let (r_amb, f_amb) = toggle_row(ui, id("ap-amb"), Some("sparkles"), "Animated ambient backdrop", shell.settings.animated_backgrounds);
    let (r_blur, f_blur) = toggle_row(ui, id("ap-blur"), Some("expand"), "Blur", blur);
    let r_bq = blur_quality_row(shell, ui, dirty);
    let (r_eb, f_eb) = toggle_row(ui, id("ap-eb"), Some("lyrics"), "Soft blur on lyrics & sections", el_blur);
    let (r_anim, f_anim) = toggle_row(ui, id("ap-anim"), Some("play"), "Animations", anim);

    if let Some(v) = rad_changed {
        set_pref(&mut shell.settings, &["appearance", "coverRadius"], json!(v));
        *dirty = true;
    }
    if f_hero {
        shell.settings.hero_auto_turn = !shell.settings.hero_auto_turn;
        *dirty = true;
    }
    if f_amb {
        shell.settings.animated_backgrounds = !shell.settings.animated_backgrounds;
        *dirty = true;
    }
    if f_blur {
        set_pref(&mut shell.settings, &["appearance", "blur"], json!(!blur));
        *dirty = true;
    }
    if f_eb {
        set_pref(&mut shell.settings, &["appearance", "elementBlur"], json!(!el_blur));
        *dirty = true;
    }
    if f_anim {
        set_pref(&mut shell.settings, &["appearance", "animations"], json!(!anim));
        *dirty = true;
    }

    col()
        .w_full()
        .child(page_title("Customisation"))
        .child(card_group().child(r_rad).child(row_divider()).child(r_hero).child(row_divider()).child(r_amb))
        .child(section_title("Effects & Motion"))
        .child(card_group().child(r_blur).child(row_divider()).child(r_bq).child(row_divider()).child(r_eb).child(row_divider()).child(r_anim))
}

// three pills for how sharp blurs are, with a line under saying what the picked one costs
fn blur_quality_row<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let opts = [(BlurQuality::UltraLow, "ultraLow", "Ultra low"), (BlurQuality::Low, "low", "Low"), (BlurQuality::High, "high", "High")];
    let current = blur_quality(&shell.settings);
    let mut pills = row().gap(6.0);
    for (idx, (quality, value, label)) in opts.into_iter().enumerate() {
        let me = id_at("ap-bq", idx);
        if ui.clicked(me) && quality != current {
            set_pref(&mut shell.settings, &["appearance", "blurQuality"], json!(value));
            *dirty = true;
        }
        pills = pills.child(action_pill(ui, me, label, false, quality == current));
    }
    let note = match current {
        BlurQuality::UltraLow => "low end stuff",
        BlurQuality::Low => "cool blurs",
        BlurQuality::High => "more cooler than low",
    };
    let copy = col().grow(1.0).min_w(0.0).gap(3.0).child(text("Blur quality", bold(14.0, TEXT))).child(text(note, font(12.5, TEXT_SECONDARY)));
    row().w_full().min_h(52.0).px(14.0).py(10.0).gap(13.0).child(light_badge("sparkles")).child(copy).child(pills)
}

// storage

fn render_storage<'a>(shell: &mut Shell, ui: &mut Ui) -> El<'a> {
    if ui.clicked(id("st-clear")) {
        shell.backend.clear_cache();
    }
    if ui.clicked(id("st-export")) {
        shell.backend.export_user_data();
    }
    if ui.clicked(id("st-import")) {
        shell.backend.import_user_data();
    }
    let st = shell.storage;
    let stat_box = |label: &'static str, value: String| {
        col()
            .grow(1.0)
            .min_w(0.0)
            .p(16.0)
            .radius(22.0)
            .bg(CARD_BG)
            .gap(4.0)
            .child(text(label, font(12.0, TEXT_SECONDARY)))
            .child(text(value, bold(20.0, TEXT)))
    };

    let stats_row = row()
        .w_full()
        .gap(10.0)
        .child(stat_box("Library DB", format_bytes(st.library_bytes)))
        .child(stat_box("Local Audio", format_bytes(st.local_bytes)))
        .child(stat_box("Playlist Covers", format_bytes(st.covers_bytes)));

    col()
        .w_full()
        .child(page_title("Storage"))
        .child(stats_row)
        .child(section_title("Maintenance & Backups"))
        .child(
            card_group().pad(14.0, 14.0, 14.0, 14.0).gap(10.0).child(
                row()
                    .w_full()
                    .wrap()
                    .gap(10.0)
                    .child(action_pill(ui, id("st-clear"), "Clear Cache", false, false))
                    .child(action_pill(ui, id("st-export"), "Export Backup (.json)", false, false))
                    .child(action_pill(ui, id("st-import"), "Import Backup (.json)", false, false)),
            ),
        )
}

// local music

fn render_local<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    if ui.clicked(id("loc-add")) {
        shell.backend.pick_music_folder();
    }
    if ui.clicked(id("loc-rescan")) {
        shell.backend.rescan_local();
    }
    let mut remove_idx = None;
    for idx in 0..shell.settings.shared_folders.len() {
        if ui.clicked(id_at("loc-rm", idx)) {
            remove_idx = Some(idx);
        }
    }
    if let Some(i) = remove_idx {
        shell.settings.shared_folders.remove(i);
        *dirty = true;
    }

    let mut list = card_group();
    if shell.settings.shared_folders.is_empty() {
        list = list.child(text("No folders added", font(13.0, TEXT_SECONDARY)).p(14.0));
    } else {
        for (idx, folder) in shell.settings.shared_folders.iter().enumerate() {
            if idx > 0 {
                list = list.child(row_divider());
            }
            list = list.child(
                row()
                    .w_full()
                    .px(14.0)
                    .py(10.0)
                    .gap(10.0)
                    .child(light_badge("music"))
                    .child(text(folder.clone(), font(13.0, TEXT).lines(1)).grow(1.0).min_w(0.0))
                    .child(action_pill(ui, id_at("loc-rm", idx), "Remove", true, false)),
            );
        }
    }

    col()
        .w_full()
        .child(page_title("Local music"))
        .child(row().gap(10.0).margin(0.0, 0.0, 14.0, 0.0).child(action_pill(ui, id("loc-add"), "Add folder", false, true)).child(action_pill(ui, id("loc-rescan"), "Rescan now", false, false)))
        .child(list)
}

// advanced

fn render_advanced<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool, reset_defaults: &mut bool) -> El<'a> {
    let providers = shell.settings.provider_metas();

    // handle provider reorder / enable clicks
    for (idx, p) in providers.iter().enumerate() {
        if ui.clicked(id_at("prov-up", idx)) && idx > 0 {
            let mut order: Vec<String> = providers.iter().map(|m| m.id.clone()).collect();
            order.swap(idx, idx - 1);
            shell.settings.lyrics_provider_order = order;
            *dirty = true;
        }
        if ui.clicked(id_at("prov-dn", idx)) && idx + 1 < providers.len() {
            let mut order: Vec<String> = providers.iter().map(|m| m.id.clone()).collect();
            order.swap(idx, idx + 1);
            shell.settings.lyrics_provider_order = order;
            *dirty = true;
        }
        if ui.clicked(id_at("prov-tog", idx)) {
            if p.enabled {
                if !shell.settings.lyrics_providers_disabled.contains(&p.id) {
                    shell.settings.lyrics_providers_disabled.push(p.id.clone());
                }
            } else {
                shell.settings.lyrics_providers_disabled.retain(|x| x != &p.id);
            }
            *dirty = true;
        }
    }

    let providers = shell.settings.provider_metas();
    let mut prov_group = card_group();
    for (idx, p) in providers.iter().enumerate() {
        if idx > 0 {
            prov_group = prov_group.child(row_divider());
        }
        let btn = |ui: &mut Ui, me: Id, sym: &'static str, disabled: bool| {
            let h = if disabled { 0.0 } else { hover(ui, me) };
            row()
                .id(me)
                .size(28.0, 28.0)
                .radius(8.0)
                .center()
                .bg(Color::WHITE.with_alpha(if disabled { 0.03 } else { 0.08 + 0.08 * h }))
                .child(text(sym, bold(13.0, Color::WHITE.with_alpha(if disabled { 0.25 } else { 0.9 }))))
        };
        let info = col().grow(1.0).min_w(0.0).child(text(format!("{}. {}", idx + 1, p.display_name), bold(13.5, TEXT)));
        let tog_id = id_at("prov-tog", idx);
        prov_group = prov_group.child(
            row()
                .w_full()
                .px(14.0)
                .py(9.0)
                .gap(8.0)
                .child(info)
                .child(btn(ui, id_at("prov-up", idx), "↑", idx == 0))
                .child(btn(ui, id_at("prov-dn", idx), "↓", idx + 1 >= providers.len()))
                .child(div().id(tog_id).child(toggle_switch(ui, tog_id, p.enabled))),
        );
    }

    // the phone's override lyrics sorting, off lets the source with the most features win and on lets this order decide
    let order_first = pref_bool(&shell.settings, &["nowPlaying", "lyricsOrderOverride"], false);
    let (r_order, f_order) = toggle_row(ui, id("adv-lyrics-order"), Some("list"), "Use my source order", order_first);
    if f_order {
        set_pref(&mut shell.settings, &["nowPlaying", "lyricsOrderOverride"], json!(!order_first));
        *dirty = true;
    }
    let show_toast = pref_bool(&shell.settings, &["advanced", "showStreamSourceToast"], false);
    let (r_toast, f_toast) = toggle_row(ui, id("adv-toast"), None, "Show where songs play from", show_toast);
    if f_toast {
        set_pref(&mut shell.settings, &["advanced", "showStreamSourceToast"], json!(!show_toast));
        *dirty = true;
    }
    if ui.clicked(id("adv-reset")) {
        *reset_defaults = true;
    }
    let updates = super::update::section(shell, ui, dirty);

    col()
        .w_full()
        .child(page_title("Advanced"))
        .child(section_title("Lyrics sources"))
        .child(card_group().child(r_order))
        .child_if(order_first, || prov_group.margin(10.0, 0.0, 0.0, 0.0))
        .child(section_title("Diagnostics"))
        .child(
            card_group()
                .child(r_toast)
                .child(row_divider())
                .child(row().p(12.0).child(action_pill(ui, id("adv-reset"), "Reset all Settings to Default", true, false))),
        )
        .child(updates)
}

// experimental

fn render_experimental<'a>(shell: &mut Shell, ui: &mut Ui) -> El<'a> {
    if ui.clicked(id("exp-onboarding")) {
        shell.settings_ui.close(&shell.backend);
        shell.launch_onboarding();
    }

    let row_el = row()
        .w_full()
        .min_h(56.0)
        .px(14.0)
        .py(10.0)
        .gap(13.0)
        .radius(20.0)
        .align_center()
        .child(light_badge("mochy"))
        .child(text("First-user onboarding", bold(14.0, TEXT)).grow(1.0).min_w(0.0))
        .child(action_pill(ui, id("exp-onboarding"), "Launch", false, true));

    col()
        .w_full()
        .child(page_title("Experimental"))
        .child(section_title("Onboarding"))
        .child(card_group().child(row_el))
}
