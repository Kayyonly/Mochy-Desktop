// the first run onboarding, a splash with the onboarding girl, the phone sync modal, the importer, the profile creator and the welcome swipe

use super::onboarding_girl::{GirlMotion, GirlTextures};
use super::settings_prefs::{animations_enabled, profile_avatar_path, profile_name, set_pref};
use super::Shell;
use crate::gfx::{Color, Gpu, ImageId, Rect, Renderer, Scene, TextSystem};
use crate::theme::{bold, font, TEXT, TEXT_SECONDARY};
use crate::ui::{col, damped_step, div, icon, id, id_at, image, paint, row, text, Curve, El, Painter, Ui};
use crate::widgets::{bounce, hover, text_field, toggle_switch, TextFieldOpts};
use resvg::{tiny_skia, usvg};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

const CARD_BG: Color = Color::hex(0x242426);
const CARD_HOVER: Color = Color::hex(0x2e2e32);
const MODAL_BG: Color = Color::hex(0x141416);
const BADGE_BG: Color = Color::hex(0x7c7c80);
const CLOSE_BG: Color = Color::hex(0x4e4e52);
const PILL_BG: Color = Color::hex(0x2a2a2e);
const FIELD_PILL_BG: Color = Color::hex(0x4a4a4e);

// how long the splash stays before auto-advancing to the first-time question
const SPLASH_SECS: f32 = 2.6;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Step {
    Splash,
    FirstTime,
    Importer,
    Profile,
    Welcome,
}

impl Step {
    pub(crate) fn from_str(s: &str) -> Option<Self> {
        match s {
            "splash" | "0" => Some(Self::Splash),
            "first" | "question" | "1" => Some(Self::FirstTime),
            "importer" | "import" | "2" => Some(Self::Importer),
            "profile" | "3" => Some(Self::Profile),
            "welcome" | "swipe" | "4" => Some(Self::Welcome),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum PhoneModal {
    Closed,
    Connect,
    Syncing,
    AllSet,
}

impl PhoneModal {
    pub(crate) fn from_str(s: &str) -> Option<Self> {
        match s {
            "connect" => Some(Self::Connect),
            "syncing" => Some(Self::Syncing),
            "allset" | "done" => Some(Self::AllSet),
            _ => None,
        }
    }
}

pub(crate) struct OnboardingUi {
    pub open: bool,
    pub step: Step,
    pub phone_modal: PhoneModal,
    // prevents splash auto-advance when pinned for headless snapshots
    pub pinned: bool,
    step_at: Option<f32>,
    modal_at: Option<f32>,
    girl: Option<GirlTextures>,
    girl_motion: GirlMotion,
    // crisp vector textures for the welcome swipe panel's outlined chevrons and display type
    swipe_art: Option<(ImageId, ImageId)>,
    // profile creator state + async avatar file picker
    pub username: String,
    username_seeded: bool,
    avatar_path: Option<String>,
    avatar_tex: Option<ImageId>,
    avatar_rx: Option<mpsc::Receiver<Option<PathBuf>>>,
    // phone sync tracking
    sync_started_at: Option<f32>,
    sync_finished: bool,
    known_devices: usize,
    // welcome swipe gesture state
    swipe_drag_x: Option<f32>,
    swipe_progress: f32,
    swipe_vel: f32,
    completing: bool,
    exit_progress: f32,
    // whether we already checked first-run auto-launch after settings + library landed
    pub auto_checked: bool,
}

impl Default for OnboardingUi {
    fn default() -> Self {
        Self {
            open: false,
            step: Step::Splash,
            phone_modal: PhoneModal::Closed,
            pinned: false,
            step_at: None,
            modal_at: None,
            girl: None,
            girl_motion: GirlMotion::default(),
            swipe_art: None,
            username: String::new(),
            username_seeded: false,
            avatar_path: None,
            avatar_tex: None,
            avatar_rx: None,
            sync_started_at: None,
            sync_finished: false,
            known_devices: 0,
            swipe_drag_x: None,
            swipe_progress: 0.0,
            swipe_vel: 0.0,
            completing: false,
            exit_progress: 0.0,
            auto_checked: false,
        }
    }
}

impl OnboardingUi {
    pub(crate) fn launch(&mut self, settings: &mochy_core::library::AppSettings) {
        self.open = true;
        self.step = Step::Splash;
        self.phone_modal = PhoneModal::Closed;
        self.pinned = false;
        self.step_at = None;
        self.modal_at = None;
        self.completing = false;
        self.exit_progress = 0.0;
        self.swipe_progress = 0.0;
        self.swipe_drag_x = None;
        self.sync_started_at = None;
        self.sync_finished = false;
        self.username = profile_name(settings);
        self.username_seeded = true;
        self.avatar_path = profile_avatar_path(settings);
    }

    pub(crate) fn launch_at(&mut self, step: Step, modal: PhoneModal, settings: &mochy_core::library::AppSettings) {
        self.launch(settings);
        self.step = step;
        self.phone_modal = modal;
        self.pinned = true;
    }

    pub(crate) fn go(&mut self, step: Step, now: f32) {
        self.step = step;
        self.step_at = Some(now);
        self.swipe_progress = 0.0;
        self.swipe_drag_x = None;
    }

    pub(crate) fn open_modal(&mut self, modal: PhoneModal, now: f32) {
        self.phone_modal = modal;
        self.modal_at = Some(now);
        if modal == PhoneModal::Syncing {
            self.sync_started_at = Some(now);
            self.sync_finished = false;
        }
    }

    // uploads the mascot, welcome art and avatar textures lazily while open, and frees them as soon as onboarding closes
    pub(crate) fn sync_resources(&mut self, gpu: &Gpu, renderer: &mut Renderer) {
        if !self.open {
            if let Some(girl) = self.girl.take() {
                girl.dispose(renderer);
            }
            if let Some((a, b)) = self.swipe_art.take() {
                renderer.remove_image(a);
                renderer.remove_image(b);
            }
            if let Some(av) = self.avatar_tex.take() {
                renderer.remove_image(av);
            }
            return;
        }
        if self.girl.is_none() {
            self.girl = GirlTextures::load(gpu, renderer);
        }
        if self.swipe_art.is_none() {
            self.swipe_art = upload_welcome_art(gpu, renderer);
        }
        // poll async avatar picker result
        if let Some(rx) = &self.avatar_rx {
            if let Ok(picked) = rx.try_recv() {
                self.avatar_rx = None;
                if let Some(path) = picked {
                    let s = path.to_string_lossy().to_string();
                    if let Some(old) = self.avatar_tex.take() {
                        renderer.remove_image(old);
                    }
                    self.avatar_tex = load_avatar_file(gpu, renderer, &path);
                    self.avatar_path = Some(s);
                }
            }
        }
        if self.avatar_tex.is_none() {
            if let Some(path) = self.avatar_path.as_deref() {
                self.avatar_tex = load_avatar_file(gpu, renderer, Path::new(path));
            }
        }
    }

    pub(crate) fn on_paired(&mut self, dev_id: String, backend: &crate::backend::Backend) {
        if self.open && self.phone_modal == PhoneModal::Connect {
            self.phone_modal = PhoneModal::Syncing;
            self.modal_at = None;
            self.sync_started_at = None;
            self.sync_finished = false;
            backend.link_sync(dev_id);
        }
    }

    pub(crate) fn on_synced(&mut self) {
        if self.open && self.phone_modal == PhoneModal::Syncing {
            self.sync_finished = true;
        }
    }

    pub(crate) fn active(&self) -> bool {
        self.open
    }

    pub(crate) fn covers_app(&self) -> bool {
        self.open && !self.completing
    }
}

pub(super) fn draw(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, w: f32, h: f32, time: f32) {
    if !shell.onboarding.open {
        return;
    }
    if !shell.onboarding.username_seeded {
        shell.onboarding.username = profile_name(&shell.settings);
        shell.onboarding.username_seeded = true;
    }

    let anim = animations_enabled(&shell.settings);
    let step_at = *shell.onboarding.step_at.get_or_insert(time);
    let step_age = if shell.onboarding.pinned { 4.0 } else { (time - step_at).max(0.0) };

    // keep frames ticking smoothly while onboarding animations or timers are active
    if anim || shell.onboarding.step == Step::Splash || shell.onboarding.phone_modal != PhoneModal::Closed {
        ui.keep_moving();
    }

    // splash auto-advances after loading finishes, or immediately on click
    if shell.onboarding.step == Step::Splash && !shell.onboarding.pinned {
        if step_age >= SPLASH_SECS || ui.clicked(id("ob-splash-hit")) {
            shell.onboarding.go(Step::FirstTime, time);
        }
    }

    // advance phone syncing modal once sync completes and the bar has had a beat to fill
    if shell.onboarding.phone_modal == PhoneModal::Syncing && !shell.onboarding.pinned {
        let start = *shell.onboarding.sync_started_at.get_or_insert(time);
        let elapsed = (time - start).max(0.0);
        if (shell.onboarding.sync_finished && elapsed >= 1.1) || elapsed >= 4.5 {
            shell.onboarding.open_modal(PhoneModal::AllSet, time);
        }
    }
    if shell.onboarding.phone_modal == PhoneModal::AllSet && !shell.onboarding.pinned {
        let start = *shell.onboarding.modal_at.get_or_insert(time);
        if (time - start) >= 1.8 || ui.clicked(id("ob-allset-go")) {
            shell.onboarding.phone_modal = PhoneModal::Closed;
            shell.onboarding.go(Step::Welcome, time);
        }
    }

    // detect when a phone initiates pairing from its own side while the Connect modal is showing
    if shell.onboarding.phone_modal == PhoneModal::Connect {
        let count = shell.link_state.as_ref().map(|s| s.devices.len()).unwrap_or(0);
        if count > shell.onboarding.known_devices {
            shell.onboarding.known_devices = count;
            if let Some(dev) = shell.link_state.as_ref().and_then(|s| s.devices.last()) {
                let dev_id = dev.id.clone();
                shell.onboarding.on_paired(dev_id, &shell.backend);
            }
        }
    }

    // smooth exit dissolution into the main app when Welcome swipe completes
    if shell.onboarding.completing {
        let dt = ui.dt().min(0.05);
        shell.onboarding.exit_progress = if anim { (shell.onboarding.exit_progress + dt * 2.8).min(1.0) } else { 1.0 };
        if shell.onboarding.exit_progress >= 0.999 {
            finish_onboarding(shell);
            return;
        }
    }

    let exit_e = Curve::Ios.at(shell.onboarding.exit_progress);
    let overlay_alpha = 1.0 - exit_e;
    let full = Rect::new(0.0, 0.0, w, h);

    scene.push_opacity(overlay_alpha);
    if exit_e > 0.001 {
        scene.push_transform(1.0 + 0.03 * exit_e, (w * 0.5, h * 0.5), (0.0, 0.0));
    }
    // pure black obsidian backdrop
    scene.fill(full, 0.0, Color::BLACK);

    let top_inset = if shell.mac { 54.0 } else { 30.0 };
    match shell.onboarding.step {
        Step::Splash => draw_splash(shell, ui, scene, text_system, full, step_age, time, anim),
        Step::FirstTime => draw_first_time(shell, ui, scene, text_system, full, step_age, time, anim),
        Step::Importer => draw_importer(shell, ui, scene, text_system, full, top_inset, step_age, time, anim),
        Step::Profile => draw_profile(shell, ui, scene, text_system, full, top_inset, step_age, time, anim),
        Step::Welcome => draw_welcome(shell, ui, scene, text_system, full, top_inset, step_age, time, anim),
    }

    // phone sync overlay modal can appear over FirstTime or Importer
    if shell.onboarding.phone_modal != PhoneModal::Closed {
        draw_phone_modal(shell, ui, scene, text_system, full, time, anim);
    }

    if exit_e > 0.001 {
        scene.pop_transform();
    }
    scene.pop_opacity();
}

fn finish_onboarding(shell: &mut Shell) {
    let name = shell.onboarding.username.trim().to_string();
    set_pref(&mut shell.settings, &["onboarding", "completed"], json!(true));
    if !name.is_empty() {
        set_pref(&mut shell.settings, &["profile", "name"], json!(name.clone()));
        shell.home.set_greeting_name(&name);
    }
    if let Some(av) = shell.onboarding.avatar_path.clone() {
        set_pref(&mut shell.settings, &["profile", "avatarPath"], json!(av));
    }
    shell.backend.update_settings(shell.settings.clone());
    shell.onboarding.open = false;
    shell.onboarding.completing = false;
    shell.onboarding.exit_progress = 0.0;
}

// a smooth staggered entrance, giving back alpha and a y offset
fn stagger(age: f32, delay: f32, dur: f32, lift: f32, anim: bool) -> (f32, f32) {
    if !anim {
        return (1.0, 0.0);
    }
    let u = ((age - delay) / dur.max(0.01)).clamp(0.0, 1.0);
    let e = Curve::Ios.at(u);
    (e, lift * (1.0 - e))
}

// crisp dot-matrix grid matching Figma splash & welcome swipe panels
fn draw_dot_grid(scene: &mut Scene, r: Rect, spacing: f32, dot_size: f32, alpha: f32, time: f32, animated: bool) {
    let mut y = r.y + spacing * 0.5;
    while y < r.bottom() {
        let mut x = r.x + spacing * 0.5;
        while x < r.right() {
            let shimmer = if animated {
                let wave = (x * 0.007 + y * 0.005 - time * 1.1).sin() * 0.5 + 0.5;
                0.68 + 0.32 * wave
            } else {
                0.85
            };
            scene.fill(Rect::new(x - dot_size * 0.5, y - dot_size * 0.5, dot_size, dot_size), dot_size * 0.5, Color::WHITE.with_alpha(alpha * shimmer));
            x += spacing;
        }
        y += spacing;
    }
}

// screen 0, the hello splash with the animated girl

fn draw_splash(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, full: Rect, age: f32, time: f32, anim: bool) {
    draw_dot_grid(scene, full, 24.0, 2.2, 0.13, time, anim);

    // animated android onboarding girl on the right half
    let (girl_a, girl_y) = stagger(age, 0.04, 0.85, 44.0, anim);
    if let Some(tex) = shell.onboarding.girl.as_ref() {
        let girl_h = (full.h * 0.90).clamp(420.0, 760.0);
        let girl_w = girl_h * (super::onboarding_girl::FRAME_WIDTH / super::onboarding_girl::FRAME_HEIGHT);
        let girl_x = (full.w * 0.50).max(full.w - girl_w - 52.0);
        let girl_rect = Rect::new(girl_x, full.h - girl_h + girl_y + 24.0, girl_w, girl_h);
        shell.onboarding.girl_motion.draw(scene, tex, girl_rect, time, anim, girl_a);
    }

    let (logo_a, logo_y) = stagger(age, 0.04, 0.65, 18.0, anim);
    let (title_a, title_y) = stagger(age, 0.16, 0.65, 22.0, anim);
    let (sub_a, sub_y) = stagger(age, 0.28, 0.65, 16.0, anim);

    let load_frac = if shell.onboarding.pinned { 0.68 } else { Curve::Ios.at((age / SPLASH_SECS).clamp(0.0, 1.0)) };
    let dots_n = ((time * 2.4) as usize) % 4;
    let sub_label = format!("loading mochy-desktop{}", ".".repeat(if shell.onboarding.pinned { 0 } else { dots_n }));

    let left_x = (full.w * 0.11).clamp(64.0, 150.0);
    let left_block = col()
        .gap(10.0)
        .child(
            div()
                .opacity(logo_a)
                .offset(0.0, logo_y)
                .margin(0.0, 0.0, 14.0, 0.0)
                .child(icon("mochy", 72.0, Color::WHITE)),
        )
        .child(
            text("Hello, Stranger!", bold(42.0, TEXT).tracking(-0.03))
                .opacity(title_a)
                .offset(0.0, title_y),
        )
        .child(
            text(sub_label, font(15.0, TEXT_SECONDARY))
                .opacity(sub_a)
                .offset(0.0, sub_y),
        )
        .child(
            div()
                .w(188.0)
                .h(3.0)
                .radius(1.5)
                .margin(12.0, 0.0, 0.0, 0.0)
                .bg(Color::WHITE.with_alpha(0.14))
                .opacity(sub_a)
                .child(div().w(188.0 * load_frac).h(3.0).radius(1.5).bg(Color::WHITE.with_alpha(0.88))),
        );

    let root = row()
        .id(id("ob-splash-hit"))
        .w_full()
        .h_full()
        .align_center()
        .pad(0.0, 48.0, 0.0, left_x)
        .child(left_block);
    ui.render(scene, text_system, root, full);
}

// screen 1, asks if this is the first time, yes goes to sync and no starts from scratch

fn draw_first_time(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, full: Rect, age: f32, time: f32, anim: bool) {
    if shell.onboarding.phone_modal == PhoneModal::Closed {
        if ui.clicked(id("ob-yes")) {
            shell.onboarding.known_devices = shell.link_state.as_ref().map(|s| s.devices.len()).unwrap_or(0);
            shell.backend.link_open_pairing();
            shell.onboarding.open_modal(PhoneModal::Connect, time);
        }
        if ui.clicked(id("ob-no")) {
            shell.onboarding.go(Step::Importer, time);
        }
    }

    let (logo_a, logo_y) = stagger(age, 0.0, 0.55, 16.0, anim);
    let (h1_a, h1_y) = stagger(age, 0.10, 0.58, 20.0, anim);
    let (h2_a, h2_y) = stagger(age, 0.18, 0.58, 18.0, anim);
    let (c1_a, c1_y) = stagger(age, 0.28, 0.62, 26.0, anim);
    let (c2_a, c2_y) = stagger(age, 0.36, 0.62, 26.0, anim);

    let left_x = (full.w * 0.08).clamp(56.0, 112.0);
    let yes_card = choice_card(ui, id("ob-yes"), "phone", "Yes", "let's sync it").opacity(c1_a).offset(0.0, c1_y);
    let no_card = choice_card(ui, id("ob-no"), "sparkles", "No", "start from scratch").opacity(c2_a).offset(0.0, c2_y);

    let body = col()
        .w_full()
        .h_full()
        .justify_center()
        .pad(40.0, left_x, 48.0, left_x)
        .child(div().opacity(logo_a).offset(0.0, logo_y).margin(0.0, 0.0, 26.0, 0.0).child(icon("mochy", 76.0, Color::WHITE)))
        .child(text("Looks like it's the first time you are here!", bold(38.0, TEXT).tracking(-0.03)).opacity(h1_a).offset(0.0, h1_y))
        .child(
            text("have you ever used mochy on android phone?", font(21.0, Color::WHITE.with_alpha(0.76)))
                .margin(12.0, 0.0, 44.0, 0.0)
                .opacity(h2_a)
                .offset(0.0, h2_y),
        )
        .child(row().gap(26.0).wrap().child(yes_card).child(no_card));

    ui.render(scene, text_system, body, full);
}

fn choice_card<'a>(ui: &mut Ui, me: crate::ui::Id, ic: &'static str, title: &'static str, subtitle: &'static str) -> El<'a> {
    let h = hover(ui, me);
    let s = bounce(ui, me, 1.02, 0.97);
    row()
        .id(me)
        .w(292.0)
        .h(120.0)
        .px(22.0)
        .gap(18.0)
        .radius(28.0)
        .align_center()
        .bg(lerp_color(CARD_BG, CARD_HOVER, h))
        .scale(s)
        .child(
            row()
                .size(62.0, 62.0)
                .radius(31.0)
                .center()
                .no_shrink()
                .bg(BADGE_BG)
                .child(icon(ic, 26.0, Color::WHITE)),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(3.0)
                .child(text(title, bold(20.0, TEXT).lines(1)))
                .child(text(subtitle, font(13.0, Color::WHITE.with_alpha(0.74)).lines(1))),
        )
}

// the phone connect, syncing and all set modal

fn draw_phone_modal(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, full: Rect, time: f32, anim: bool) {
    if ui.clicked(id("ob-modal-close")) || ui.clicked(id("ob-modal-scrim")) {
        if shell.onboarding.phone_modal == PhoneModal::Connect {
            shell.backend.link_close_pairing();
        }
        shell.onboarding.phone_modal = PhoneModal::Closed;
        return;
    }

    let modal_at = *shell.onboarding.modal_at.get_or_insert(time);
    let age = if shell.onboarding.pinned { 2.0 } else { (time - modal_at).max(0.0) };
    let pop = if anim { Curve::Ios.at((age / 0.42).clamp(0.0, 1.0)) } else { 1.0 };

    scene.fill(full, 0.0, Color::BLACK.with_alpha(0.68 * pop));
    ui.render(scene, text_system, div().id(id("ob-modal-scrim")).w_full().h_full(), full);

    let card_w = (full.w - 140.0).clamp(640.0, 960.0);
    let card_h = (full.h - 140.0).clamp(440.0, 580.0);
    let card_rect = Rect::new((full.w - card_w) * 0.5, (full.h - card_h) * 0.5, card_w, card_h);

    let close_id = id("ob-modal-close");
    let ch = hover(ui, close_id);
    let cs = bounce(ui, close_id, 1.06, 0.92);
    let close_btn = row()
        .id(close_id)
        .size(44.0, 44.0)
        .radius(22.0)
        .center()
        .bg(Color::rgba(CLOSE_BG.r + 0.08 * ch, CLOSE_BG.g + 0.08 * ch, CLOSE_BG.b + 0.08 * ch, 0.96))
        .scale(cs)
        .child(icon("close", 16.0, Color::WHITE))
        .absolute(Some(28.0), Some(28.0), None, None);

    let content = match shell.onboarding.phone_modal {
        PhoneModal::Closed => div(),
        PhoneModal::Connect => build_phone_connect(shell, ui, time, anim),
        PhoneModal::Syncing => build_phone_syncing(shell, time, anim),
        PhoneModal::AllSet => build_phone_allset(shell, age, anim),
    };

    let card = div()
        .w_full()
        .h_full()
        .radius(38.0)
        .bg(MODAL_BG)
        .stroke(1.0, Color::WHITE.with_alpha(0.07))
        .shadow(24.0, 80.0, Color::BLACK.with_alpha(0.60 * pop))
        .opacity(pop)
        .scale(0.95 + 0.05 * pop)
        .offset(0.0, 18.0 * (1.0 - pop))
        .child(content)
        .child(close_btn);

    ui.render(scene, text_system, card, card_rect);
}

fn phone_silhouette<'a>() -> El<'a> {
    row()
        .size(58.0, 88.0)
        .radius(16.0)
        .center()
        .bg(Color::hex(0xd8d8dc))
        .child(icon("mochy", 22.0, Color::hex(0x1a1a1d)))
}

fn build_phone_connect<'a>(shell: &mut Shell, ui: &mut Ui, time: f32, anim: bool) -> El<'a> {
    let tog_id = id("ob-sync-local");
    if ui.clicked(tog_id) {
        shell.settings.share_local_files = !shell.settings.share_local_files;
        shell.backend.update_settings(shell.settings.clone());
    }
    let th = hover(ui, tog_id);

    let code_str = if let Some(p) = shell.link_state.as_ref().and_then(|s| s.pairing.as_ref()) {
        p.code.chars().map(|c| c.to_string()).collect::<Vec<_>>().join("  ")
    } else if shell.onboarding.pinned {
        "2  4  2  1  4  5".to_string()
    } else {
        let pulse = if anim { ((time * 3.0) as usize) % 3 } else { 0 };
        format!("•  •  •  •  •  {}", if pulse == 0 { "•" } else { "◦" })
    };

    let options_pill = row()
        .id(tog_id)
        .h(52.0)
        .px(18.0)
        .gap(16.0)
        .radius(18.0)
        .align_center()
        .bg(Color::rgba(PILL_BG.r + 0.03 * th, PILL_BG.g + 0.03 * th, PILL_BG.b + 0.03 * th, 1.0))
        .stroke(1.0, Color::WHITE.with_alpha(0.08))
        .child(text("Sync local & downloaded too", bold(14.5, Color::WHITE.with_alpha(0.84))))
        .child(toggle_switch(ui, tog_id, shell.settings.share_local_files));

    let left = col()
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .justify_between()
        .child(
            col()
                .gap(14.0)
                .child(phone_silhouette())
                .child(text("Lets connect to\nyour phone", bold(32.0, TEXT).tracking(-0.025).line_height(1.12)))
                .child(text("open Settings → Device integration → Add device", font(14.5, TEXT_SECONDARY))),
        )
        .child(
            col()
                .gap(10.0)
                .child(text("Options", bold(15.0, TEXT_SECONDARY)))
                .child(options_pill),
        );

    let right = col()
        .h_full()
        .justify_end()
        .align_start()
        .gap(14.0)
        .pad(0.0, 12.0, 6.0, 28.0)
        .child(text("Code", bold(34.0, Color::WHITE.with_alpha(0.76)).tracking(-0.02)))
        .child(text(code_str, font(46.0, TEXT).tracking(0.08)));

    row().w_full().h_full().pad(54.0, 56.0, 52.0, 56.0).gap(28.0).child(left).child(right)
}

fn build_phone_syncing<'a>(shell: &Shell, time: f32, anim: bool) -> El<'a> {
    let frac = if shell.onboarding.pinned {
        0.72
    } else {
        let start = shell.onboarding.sync_started_at.unwrap_or(time);
        let t = ((time - start) / 2.2).clamp(0.0, 1.0);
        if shell.onboarding.sync_finished {
            1.0
        } else {
            (0.18 + 0.72 * Curve::Ios.at(t)).min(0.92)
        }
    };
    let bar = paint(move |p: &mut Painter<'_>, r: Rect| {
        p.scene.fill(r, r.h * 0.5, Color::WHITE.with_alpha(0.16));
        let w = (r.w * frac).max(r.h);
        p.scene.fill(Rect::new(r.x, r.y, w, r.h), r.h * 0.5, Color::WHITE);
        if anim && frac < 0.99 {
            let glow_x = r.x + w - 28.0;
            p.scene.soft(Rect::new(glow_x.max(r.x), r.y - 2.0, 32.0, r.h + 4.0), 6.0, 8.0, Color::WHITE.with_alpha(0.35));
        }
    })
    .w_full()
    .h(6.0);

    col()
        .w_full()
        .h_full()
        .pad(112.0, 64.0, 68.0, 64.0)
        .justify_between()
        .child(
            col()
                .gap(22.0)
                .child(phone_silhouette())
                .child(text("syncing...", bold(32.0, TEXT).tracking(-0.02))),
        )
        .child(bar)
}

fn build_phone_allset<'a>(shell: &Shell, age: f32, anim: bool) -> El<'a> {
    let pop = if anim { Curve::Ios.at((age / 0.55).clamp(0.0, 1.0)) } else { 1.0 };
    let display_name = if shell.onboarding.username.trim().is_empty() {
        "friend".to_string()
    } else {
        shell.onboarding.username.trim().to_string()
    };
    let avatar = if let Some(tex) = shell.onboarding.avatar_tex {
        div().size(144.0, 144.0).radius(72.0).clip().child(image(tex).w_full().h_full().radius(72.0))
    } else {
        row()
            .size(144.0, 144.0)
            .radius(72.0)
            .center()
            .bg(Color::hex(0xd8d8dc))
            .child(icon("profile", 54.0, Color::hex(0x18181b)))
    };

    col()
        .id(id("ob-allset-go"))
        .w_full()
        .h_full()
        .center()
        .gap(30.0)
        .child(avatar.scale(0.84 + 0.16 * pop).opacity(pop))
        .child(text(format!("all set, {display_name}!"), bold(28.0, TEXT).tracking(-0.02)).opacity(pop))
}

// screen 2, import from your favourite music app

fn draw_importer(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, full: Rect, top_inset: f32, age: f32, time: f32, anim: bool) {
    if ui.clicked(id("ob-crumb-root")) {
        shell.onboarding.go(Step::FirstTime, time);
        return;
    }
    if ui.clicked(id("ob-imp-skip")) {
        shell.onboarding.go(Step::Profile, time);
        return;
    }
    if ui.clicked(id("ob-imp-local")) {
        shell.backend.pick_music_folder();
        shell.toast("Choose a local music folder to index.".into());
    }
    if ui.clicked(id("ob-imp-backup")) {
        shell.backend.import_user_data();
    }
    if ui.clicked(id("ob-imp-phone")) {
        shell.onboarding.known_devices = shell.link_state.as_ref().map(|s| s.devices.len()).unwrap_or(0);
        shell.backend.link_open_pairing();
        shell.onboarding.open_modal(PhoneModal::Connect, time);
    }
    for (idx, label) in [(0, "Spotify"), (1, "Apple Music"), (2, "YouTube Music")] {
        if ui.clicked(id_at("ob-imp-svc", idx)) {
            if idx == 2 {
                shell.toast("YouTube Music is already built into Mochy.".into());
            } else {
                shell.toast(format!("{label} importer coming soon — you can also import a backup JSON."));
            }
        }
    }

    let (h_a, h_y) = stagger(age, 0.04, 0.55, 18.0, anim);
    let left_x = (full.w * 0.065).clamp(48.0, 92.0);

    let crumb = breadcrumb(ui, &[("mochy onboarding", Some(id("ob-crumb-root"))), ("Importer", None)]);

    let top_cards = [
        (id_at("ob-imp-svc", 0), "music", "Spotify", "Import playlists", 0.12),
        (id_at("ob-imp-svc", 1), "album", "Apple Music", "Import library", 0.18),
        (id_at("ob-imp-svc", 2), "radio", "YouTube Music", "Built into Mochy", 0.24),
        (id("ob-imp-local"), "download", "Local music", "Add a folder", 0.30),
    ];
    let row1 = row()
        .gap(20.0)
        .child(importer_card(ui, top_cards[0], age, anim))
        .child(importer_card(ui, top_cards[1], age, anim));
    let row2 = row()
        .gap(20.0)
        .child(importer_card(ui, top_cards[2], age, anim))
        .child(importer_card(ui, top_cards[3], age, anim));
    let row3 = row()
        .gap(20.0)
        .child(importer_card(ui, (id("ob-imp-backup"), "library", "Mochy Backup", "Import .json file", 0.38), age, anim))
        .child(importer_card(ui, (id("ob-imp-phone"), "phone", "Android Phone", "Sync over Wi-Fi", 0.44), age, anim));

    let skip_id = id("ob-imp-skip");
    let sh = hover(ui, skip_id);
    let ss = bounce(ui, skip_id, 1.03, 0.96);
    let skip_btn = row()
        .id(skip_id)
        .h(54.0)
        .px(26.0)
        .gap(10.0)
        .radius(27.0)
        .center()
        .bg(Color::rgba(PILL_BG.r + 0.06 * sh, PILL_BG.g + 0.06 * sh, PILL_BG.b + 0.06 * sh, 1.0))
        .scale(ss)
        .child(text("SKIP", bold(16.0, TEXT).tracking(0.03)))
        .child(icon("chevron", 16.0, TEXT))
        .absolute(None, Some(52.0), Some(48.0), None);

    let (or_a, or_y) = stagger(age, 0.34, 0.45, 10.0, anim);
    let root = col()
        .w_full()
        .h_full()
        .pad(top_inset, left_x, 44.0, left_x)
        .child(crumb)
        .child(
            text("Lets Import from your fav music app", bold(38.0, TEXT).tracking(-0.03))
                .margin(42.0, 0.0, 28.0, 0.0)
                .opacity(h_a)
                .offset(0.0, h_y),
        )
        .child(col().gap(18.0).child(row1).child(row2))
        .child(text("or", bold(18.0, TEXT)).margin(22.0, 0.0, 18.0, 4.0).opacity(or_a).offset(0.0, or_y))
        .child(row3)
        .child(skip_btn);

    ui.render(scene, text_system, root, full);
}

fn importer_card<'a>(ui: &mut Ui, spec: (crate::ui::Id, &'static str, &'static str, &'static str, f32), age: f32, anim: bool) -> El<'a> {
    let (me, ic, title, sub_txt, delay) = spec;
    let (a, y) = stagger(age, delay, 0.55, 20.0, anim);
    let h = hover(ui, me);
    let s = bounce(ui, me, 1.02, 0.97);
    row()
        .id(me)
        .w(292.0)
        .h(108.0)
        .px(22.0)
        .gap(18.0)
        .radius(26.0)
        .align_center()
        .bg(lerp_color(CARD_BG, CARD_HOVER, h))
        .opacity(a)
        .offset(0.0, y)
        .scale(s)
        .child(row().size(56.0, 56.0).radius(28.0).center().no_shrink().bg(BADGE_BG).child(icon(ic, 24.0, Color::WHITE)))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(3.0)
                .child(text(title, bold(18.0, TEXT).lines(1)))
                .child(text(sub_txt, font(12.5, Color::WHITE.with_alpha(0.68)).lines(1))),
        )
}

// screen 3, make your profile

fn draw_profile(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, full: Rect, top_inset: f32, age: f32, time: f32, anim: bool) {
    if ui.clicked(id("ob-crumb-root")) {
        shell.onboarding.go(Step::FirstTime, time);
        return;
    }
    if ui.clicked(id("ob-crumb-imp")) {
        shell.onboarding.go(Step::Importer, time);
        return;
    }
    if ui.clicked(id("ob-prof-avatar")) && shell.onboarding.avatar_rx.is_none() {
        let (tx, rx) = mpsc::channel();
        let wake = shell.wake.clone();
        shell.onboarding.avatar_rx = Some(rx);
        std::thread::spawn(move || {
            let picked = crate::system::pick_file_now("Choose profile picture", "Images", &["png", "jpg", "jpeg", "webp"]);
            let _ = tx.send(picked);
            wake();
        });
    }

    let (name_field, _, submitted) = text_field(
        ui,
        id("ob-prof-name"),
        &mut shell.onboarding.username,
        TextFieldOpts {
            placeholder: "Your name",
            max_len: 32,
            height: 50.0,
            radius: 25.0,
            font_size: 16.0,
            bg: Some(FIELD_PILL_BG),
            ..TextFieldOpts::default()
        },
    );

    if submitted || ui.clicked(id("ob-prof-next")) {
        ui.blur();
        shell.onboarding.go(Step::Welcome, time);
        return;
    }

    let (h1_a, h1_y) = stagger(age, 0.04, 0.55, 18.0, anim);
    let (h2_a, h2_y) = stagger(age, 0.12, 0.55, 14.0, anim);
    let (card_a, card_y) = stagger(age, 0.22, 0.62, 26.0, anim);
    let left_x = (full.w * 0.065).clamp(48.0, 92.0);

    let crumb = breadcrumb(
        ui,
        &[
            ("mochy onboarding", Some(id("ob-crumb-root"))),
            ("Importer", Some(id("ob-crumb-imp"))),
            ("Profile Creator", None),
        ],
    );

    let av_id = id("ob-prof-avatar");
    let ah = hover(ui, av_id);
    let av_s = bounce(ui, av_id, 1.04, 0.95);
    let avatar_btn = if let Some(tex) = shell.onboarding.avatar_tex {
        div()
            .id(av_id)
            .size(144.0, 144.0)
            .radius(72.0)
            .clip()
            .scale(av_s)
            .stroke(2.0, Color::WHITE.with_alpha(0.18 + 0.35 * ah))
            .child(image(tex).w_full().h_full().radius(72.0))
    } else {
        row()
            .id(av_id)
            .size(144.0, 144.0)
            .radius(72.0)
            .center()
            .bg(Color::rgba(0.42 + 0.07 * ah, 0.42 + 0.07 * ah, 0.44 + 0.07 * ah, 1.0))
            .scale(av_s)
            .child(icon("plus", 44.0, Color::WHITE))
    };

    let card = col()
        .w(490.0)
        .pad(44.0, 42.0, 44.0, 42.0)
        .gap(32.0)
        .radius(34.0)
        .bg(MODAL_BG)
        .stroke(1.0, Color::WHITE.with_alpha(0.06))
        .opacity(card_a)
        .offset(0.0, card_y)
        .child(avatar_btn)
        .child(
            col()
                .w_full()
                .gap(12.0)
                .child(text("Username", bold(20.0, Color::WHITE.with_alpha(0.70))))
                .child(name_field),
        );

    let next_id = id("ob-prof-next");
    let nh = hover(ui, next_id);
    let ns = bounce(ui, next_id, 1.06, 0.92);
    let next_btn = row()
        .id(next_id)
        .size(56.0, 56.0)
        .radius(28.0)
        .center()
        .bg(Color::rgba(PILL_BG.r + 0.08 * nh, PILL_BG.g + 0.08 * nh, PILL_BG.b + 0.08 * nh, 1.0))
        .scale(ns)
        .child(icon("chevron", 20.0, Color::WHITE))
        .absolute(None, Some(52.0), Some(48.0), None);

    let root = col()
        .w_full()
        .h_full()
        .pad(top_inset, left_x, 44.0, left_x)
        .child(crumb)
        .child(text("Lets create your profile", bold(40.0, TEXT).tracking(-0.03)).margin(42.0, 0.0, 4.0, 0.0).opacity(h1_a).offset(0.0, h1_y))
        .child(text("make it cool", bold(22.0, TEXT)).margin(0.0, 0.0, 36.0, 0.0).opacity(h2_a).offset(0.0, h2_y))
        .child(card)
        .child(next_btn);

    ui.render(scene, text_system, root, full);
}

// screen 4, the welcome swipe to continue

fn draw_welcome(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, full: Rect, top_inset: f32, age: f32, time: f32, anim: bool) {
    let panel_w = (full.w * 0.40).clamp(320.0, 540.0);
    let panel_base_x = full.w - panel_w;

    // interactive swipe / drag / trackpad / click on the right panel
    if !shell.onboarding.completing && !shell.onboarding.pinned {
        let over_panel = ui.input.pointer.is_some_and(|(px, _)| px >= panel_base_x - 24.0);
        if ui.input.pressed && over_panel {
            shell.onboarding.swipe_drag_x = ui.input.pointer.map(|(px, _)| px);
        }
        if ui.input.down {
            if let (Some(start_x), Some((px, _))) = (shell.onboarding.swipe_drag_x, ui.input.pointer) {
                let dx = (start_x - px).max(0.0);
                shell.onboarding.swipe_progress = (dx / 240.0).clamp(0.0, 1.0);
            }
        }
        if ui.input.released && shell.onboarding.swipe_drag_x.is_some() {
            let dragged = shell.onboarding.swipe_progress;
            shell.onboarding.swipe_drag_x = None;
            if dragged >= 0.30 || (dragged < 0.03 && over_panel) {
                shell.onboarding.completing = true;
            }
        }
        // horizontal two-finger trackpad swipe left also drives the panel
        let sx = ui.input.raw_scroll_x();
        if sx.abs() > 0.5 {
            shell.onboarding.swipe_progress = (shell.onboarding.swipe_progress + sx.abs() / 320.0).clamp(0.0, 1.0);
            if shell.onboarding.swipe_progress >= 0.36 {
                shell.onboarding.completing = true;
            }
        }
        // spring back gently when released short of the threshold
        if !ui.input.down && !shell.onboarding.completing && shell.onboarding.swipe_progress > 0.001 {
            let (p, v) = damped_step(shell.onboarding.swipe_progress, shell.onboarding.swipe_vel, 0.0, 0.14, ui.dt());
            shell.onboarding.swipe_progress = p.max(0.0);
            shell.onboarding.swipe_vel = v;
        }
    }

    let (w_a, w_y) = stagger(age, 0.04, 0.58, 18.0, anim);
    let (card_a, card_y) = stagger(age, 0.16, 0.62, 24.0, anim);
    let (hint_a, hint_y) = stagger(age, 0.28, 0.58, 14.0, anim);
    let (panel_a, panel_slide) = stagger(age, 0.12, 0.72, 60.0, anim);

    let swipe = shell.onboarding.swipe_progress;
    let panel_x = panel_base_x + panel_slide - swipe * (panel_w * 0.55);
    let panel_rect = Rect::new(panel_x, 0.0, full.w - panel_x + 40.0, full.h);

    // draw the rounded-left dot-matrix swipe panel on the right
    scene.push_opacity(panel_a);
    scene.push_clip(panel_rect, 72.0);
    scene.fill_corners(panel_rect, [72.0, 0.0, 0.0, 72.0], Color::hex(0x0f0f11));
    draw_dot_grid(scene, panel_rect, 22.0, 2.2, 0.15, time, anim);
    if let Some((chev_tex, word_tex)) = shell.onboarding.swipe_art {
        let wave = if anim { (time * 2.2).sin() * 7.0 } else { 0.0 };
        let chev_w = (panel_w * 1.05).min(480.0);
        let chev_h = chev_w * (220.0 / 480.0);
        let chev_y = full.h * 0.24;
        scene.image(chev_tex, Rect::new(panel_x + 48.0 + wave, chev_y, chev_w, chev_h), 0.0, 0.85 + 0.15 * swipe);

        let word_w = (panel_w * 1.05).min(480.0);
        let word_h = word_w * (180.0 / 480.0);
        let word_y = chev_y + chev_h + 44.0;
        scene.image(word_tex, Rect::new(panel_x + 56.0, word_y, word_w, word_h), 0.0, 0.78 + 0.22 * swipe);
    }
    scene.pop_clip();
    scene.pop_opacity();

    // the left side with the welcome header, the profile ticket card and the swipe prompt
    let display_name = if shell.onboarding.username.trim().is_empty() {
        "Stranger".to_string()
    } else {
        shell.onboarding.username.trim().to_string()
    };
    let left_x = (full.w * 0.075).clamp(52.0, 108.0);
    let pulse_hint = if anim { 0.65 + 0.35 * (time * 2.4).sin().abs() } else { 0.88 };

    let avatar = if let Some(tex) = shell.onboarding.avatar_tex {
        div().size(116.0, 116.0).radius(58.0).clip().no_shrink().child(image(tex).w_full().h_full().radius(58.0))
    } else {
        row()
            .size(116.0, 116.0)
            .radius(58.0)
            .center()
            .no_shrink()
            .bg(Color::hex(0xd8d8dc))
            .child(icon("profile", 46.0, Color::hex(0x1b1b1e)))
    };

    let profile_card = row()
        .w(448.0)
        .h(184.0)
        .radius(34.0)
        .clip()
        .bg(CARD_BG)
        .opacity(card_a)
        .offset(-swipe * 26.0, card_y)
        .child(
            row()
                .grow(1.0)
                .h_full()
                .px(32.0)
                .gap(26.0)
                .align_center()
                .child(avatar)
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(8.0)
                        .child(text(display_name.clone(), bold(24.0, TEXT).lines(1)))
                        .child(text("Mochy Desktop", font(14.5, TEXT_SECONDARY).lines(1))),
                ),
        )
        // darker ticket stub edge matching the Figma welcome card
        .child(div().w(62.0).h_full().no_shrink().bg(Color::hex(0x161618)));

    let top_bar = row()
        .gap(12.0)
        .align_center()
        .child(icon("mochy", 22.0, Color::WHITE.with_alpha(0.55)))
        .child(text("welcome to mochy", font(13.0, Color::WHITE.with_alpha(0.55))));

    let left_col = col()
        .w(panel_base_x)
        .h_full()
        .pad(top_inset, 32.0, 48.0, left_x)
        .child(top_bar)
        .child(
            col()
                .grow(1.0)
                .justify_center()
                .gap(28.0)
                .child(text(format!("Welcome {display_name}"), bold(38.0, TEXT).tracking(-0.03)).opacity(w_a).offset(-swipe * 18.0, w_y))
                .child(profile_card)
                .child(
                    text("swipe to continue", bold(16.0, Color::WHITE.with_alpha(pulse_hint)))
                        .opacity(hint_a)
                        .offset(-swipe * 12.0, hint_y),
                ),
        );

    ui.render(scene, text_system, left_col, full);
}

fn breadcrumb<'a>(ui: &mut Ui, items: &[(&'static str, Option<crate::ui::Id>)]) -> El<'a> {
    let mut r = row().gap(10.0).align_center().child(icon("mochy", 22.0, Color::WHITE.with_alpha(0.55)));
    for (idx, (label, click_id)) in items.iter().enumerate() {
        if idx > 0 {
            r = r.child(text(">", font(13.0, Color::WHITE.with_alpha(0.36))));
        }
        if let Some(cid) = click_id {
            let h = hover(ui, *cid);
            r = r.child(div().id(*cid).child(text(*label, font(13.0, Color::WHITE.with_alpha(0.56 + 0.34 * h)))));
        } else {
            r = r.child(text(*label, font(13.0, Color::WHITE.with_alpha(0.76))));
        }
    }
    r
}

fn lerp_color(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    Color::rgba(a.r + (b.r - a.r) * t, a.g + (b.g - a.g) * t, a.b + (b.b - a.b) * t, a.a + (b.a - a.a) * t)
}

// draws the outlined chevrons and the big outlined LET for the welcome swipe panel
fn upload_welcome_art(gpu: &Gpu, renderer: &mut Renderer) -> Option<(ImageId, ImageId)> {
    let chev_svg = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 480 220" width="960" height="440">
  <g fill="none" stroke="#FFFFFF" stroke-opacity="0.30" stroke-width="3.2" stroke-linejoin="round" stroke-linecap="round">
    <path d="M138 22 L42 96 C26 108 26 112 42 124 L138 198 C154 210 174 198 164 180 L88 110 L164 40 C174 22 154 10 138 22 Z"/>
    <path d="M292 22 L196 96 C180 108 180 112 196 124 L292 198 C308 210 328 198 318 180 L242 110 L318 40 C328 22 308 10 292 22 Z"/>
    <path d="M446 22 L350 96 C334 108 334 112 350 124 L446 198 C462 210 482 198 472 180 L396 110 L472 40 C482 22 462 10 446 22 Z"/>
  </g>
</svg>"##;
    let word_svg = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 480 180" width="960" height="360">
  <g fill="none" stroke="#FFFFFF" stroke-opacity="0.28" stroke-width="3.2" stroke-linejoin="miter">
    <path d="M22 18 H64 V126 H134 V162 H22 Z"/>
    <path d="M162 18 H280 V52 H204 V72 H270 V106 H204 V128 H284 V162 H162 Z"/>
    <path d="M306 18 H446 V54 H397 V162 H355 V54 H306 Z"/>
  </g>
</svg>"##;
    Some((upload_svg(gpu, renderer, chev_svg, 960, 440)?, upload_svg(gpu, renderer, word_svg, 960, 360)?))
}

fn upload_svg(gpu: &Gpu, renderer: &mut Renderer, svg: &str, w: u32, h: u32) -> Option<ImageId> {
    let tree = usvg::Tree::from_str(svg, &usvg::Options::default()).ok()?;
    let mut pixmap = tiny_skia::Pixmap::new(w, h)?;
    let sx = w as f32 / tree.size().width();
    let sy = h as f32 / tree.size().height();
    resvg::render(&tree, tiny_skia::Transform::from_scale(sx, sy), &mut pixmap.as_mut());
    Some(renderer.upload_image_premul(gpu, w, h, pixmap.data()))
}

fn load_avatar_file(gpu: &Gpu, renderer: &mut Renderer, path: &Path) -> Option<ImageId> {
    let img = image::open(path).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    let side = w.min(h);
    let cropped = image::imageops::crop_imm(&img, (w - side) / 2, (h - side) / 2, side, side).to_image();
    let resized = image::imageops::resize(&cropped, 256, 256, image::imageops::FilterType::CatmullRom);
    let mut rgba = resized.into_raw();
    for px in rgba.chunks_exact_mut(4) {
        let a = px[3] as u32;
        if a < 255 {
            px[0] = ((px[0] as u32 * a + 127) / 255) as u8;
            px[1] = ((px[1] as u32 * a + 127) / 255) as u8;
            px[2] = ((px[2] as u32 * a + 127) / 255) as u8;
        }
    }
    Some(renderer.upload_image_premul(gpu, 256, 256, &rgba))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn step_and_modal_parsing_round_trips() {
        assert_eq!(Step::from_str("splash"), Some(Step::Splash));
        assert_eq!(Step::from_str("first"), Some(Step::FirstTime));
        assert_eq!(Step::from_str("importer"), Some(Step::Importer));
        assert_eq!(Step::from_str("profile"), Some(Step::Profile));
        assert_eq!(Step::from_str("welcome"), Some(Step::Welcome));
        assert_eq!(PhoneModal::from_str("connect"), Some(PhoneModal::Connect));
        assert_eq!(PhoneModal::from_str("syncing"), Some(PhoneModal::Syncing));
        assert_eq!(PhoneModal::from_str("allset"), Some(PhoneModal::AllSet));
    }

    #[test]
    fn welcome_svgs_parse_cleanly() {
        let opts = usvg::Options::default();
        let chev = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 480 220"><path d="M138 22 L42 96 L138 198 Z"/></svg>"##;
        assert!(usvg::Tree::from_str(chev, &opts).is_ok());
    }
}
