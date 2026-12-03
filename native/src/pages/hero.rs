// the home hero carousel, full bleed covers, feathered wipe transitions, a scroll away zoom and the gacha reel

use super::shelves::Frame;
use super::Covers;
use crate::gfx::{Backdrop, Color, Fill, ImageId, Layer, Mask, Rect, Scene};
use crate::theme::{bold, SURFACE, TEXT};
use crate::ui::{col, div, icon, id, id_at, image, paint, row, text, Curve, El, Painter, Ui};
use crate::widgets::{bounce, hover};
use mochy_core::youtube::models::{HomePage, SongItem, YTItem};
use std::collections::HashSet;

// slide timing and feather width
const SLIDE_SECS: f32 = 1.15;
const FEATHER_FRAC: f32 = 0.55;

// every hero cover is fetched once at this 16 by 9 size and cropped as it's drawn, so a hero that changes width (the pane sliding in) never refetches or stretches
const ART_W: f32 = 1280.0;
const ART_H: f32 = 720.0;
const AUTO_TURN_SECS: f32 = 5.5;
const GACHA_AUTO_TURN_SECS: f32 = 11.0;

// horizontal swipe threshold, silence needed to end momentum and minimum gap between turns
const SWIPE_THRESHOLD: f32 = 46.0;
const SWIPE_QUIET_SECS: f32 = 0.28;
const SWIPE_COOLDOWN_SECS: f32 = 0.45;

// the gacha pointer's coral
const POINTER_CORAL: Color = Color::hex(0xf0908d);

// default gacha field colours before a cover's grid has loaded
const DEFAULT_LIGHT: [f32; 3] = [0.88, 0.45, 0.56];
const DEFAULT_DEEP: [f32; 3] = [0.16, 0.08, 0.14];

#[derive(Clone)]
pub enum HeroAction {
    None,
    Play(SongItem),
    TogglePlay,
    Open(super::Opened),
}

#[derive(Clone)]
struct HeroCard {
    id: String,
    kind: CardKind,
    title: String,
    reason: String,
    subject: Option<String>,
    label_cover: Option<String>,
    round_label_cover: bool,
    thumbnail: Option<String>,
    song: Option<SongItem>,
    // the album or playlist the card's view button opens
    open: Option<super::Opened>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CardKind {
    Greeting,
    Gacha,
    Regular,
}

struct Slide {
    from: usize,
    to: usize,
    forward: bool,
    started: f32,
}

#[derive(Clone, Copy)]
enum GachaPhase {
    Idle,
    Rolling { start: f32, landing: f32, winner: usize, started: f32, duration: f32 },
    Landed { started: f32 },
}

struct Gacha {
    candidates: Vec<SongItem>,
    reel: f32,
    phase: GachaPhase,
    result: Option<SongItem>,
    speed: f32,
    kick: f32,
    burst: f32,
    pop: f32,
    last_slot: i32,
    last_time: f32,
    rng: u64,
}

impl Default for Gacha {
    fn default() -> Self {
        Self {
            candidates: Vec::new(),
            reel: 0.0,
            phase: GachaPhase::Idle,
            result: None,
            speed: 0.0,
            kick: 0.0,
            burst: 0.0,
            pop: 1.0,
            last_slot: 0,
            last_time: 0.0,
            rng: 0x9e37_79b9_7f4a_7c15,
        }
    }
}

impl Gacha {
    fn next_f32(&mut self) -> f32 {
        self.rng = self.rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.rng >> 40) as f32) / ((1u32 << 24) as f32)
    }

    fn ensure_candidates(&mut self, pool: &[SongItem]) {
        if matches!(self.phase, GachaPhase::Rolling { .. }) {
            return;
        }
        if !self.candidates.is_empty() && (self.candidates.len() >= 10 || pool.len() <= self.candidates.len()) {
            return;
        }
        let mut copy = pool.to_vec();
        for i in (1..copy.len()).rev() {
            let j = (self.next_f32() * (i + 1) as f32) as usize % (i + 1);
            copy.swap(i, j);
        }
        copy.truncate(10);
        self.candidates = copy;
    }

    fn start_roll(&mut self, pool: &[SongItem], now: f32) -> Option<SongItem> {
        if matches!(self.phase, GachaPhase::Rolling { .. }) {
            return None;
        }
        self.rng ^= (now.to_bits() as u64).wrapping_mul(0x517c_c1b7_2722_0a95);
        self.ensure_candidates(pool);
        if self.candidates.len() < 2 {
            return pool.first().cloned();
        }
        let count = self.candidates.len();
        let winner = (self.next_f32() * count as f32) as usize % count;
        let duration = 3.2 + self.next_f32() * 2.2;
        let start = self.reel.round();
        let spins = (count * (2 + (duration / 2.5) as usize)) as f32;
        let rem = ((winner as i32 - (start as i32 + spins as i32)).rem_euclid(count as i32)) as f32;
        let landing = start + spins + rem;
        self.phase = GachaPhase::Rolling { start, landing, winner, started: now, duration };
        self.last_slot = start as i32;
        self.last_time = now;
        self.burst = 0.0;
        self.pop = 1.0;
        None
    }

    // advances the spin or win pop, giving back the winning song once on the frame it lands
    fn tick(&mut self, now: f32) -> Option<SongItem> {
        let dt = (now - self.last_time).clamp(0.001, 0.05);
        self.last_time = now;
        match self.phase {
            GachaPhase::Idle => {
                self.speed = 0.0;
                self.kick = 0.0;
                self.burst = 0.0;
                self.pop = 1.0;
                None
            }
            GachaPhase::Rolling { start, landing, winner, started, duration } => {
                let t = ((now - started) / duration).clamp(0.0, 1.0);
                let prev = self.reel;
                self.reel = start + (landing - start) * gacha_ease(t);
                let inst_speed = (self.reel - prev).abs() / dt;
                self.speed += (inst_speed - self.speed) * (1.0 - (-dt / 0.12).exp());
                let slot = self.reel.round() as i32;
                if slot != self.last_slot {
                    self.last_slot = slot;
                    self.kick = 1.0;
                } else {
                    self.kick *= (-dt / 0.08).exp();
                }
                if t >= 1.0 {
                    self.reel = landing;
                    self.speed = 0.0;
                    self.kick = 0.0;
                    let won = self.candidates.get(winner).cloned();
                    self.result = won.clone();
                    self.phase = GachaPhase::Landed { started: now };
                    return won;
                }
                None
            }
            GachaPhase::Landed { started } => {
                let bt = ((now - started) / 1.1).clamp(0.0, 1.0);
                if bt < 1.0 {
                    self.burst = bt;
                    self.pop = if bt < 0.14 {
                        1.0 + (bt / 0.14) * 0.1
                    } else {
                        let d = bt - 0.14;
                        1.0 + 0.1 * (-d * 6.0).exp() * (d * 18.0).cos()
                    };
                } else {
                    self.burst = 0.0;
                    self.pop = 1.0;
                }
                None
            }
        }
    }

    fn rolling(&self) -> bool {
        matches!(self.phase, GachaPhase::Rolling { .. })
    }
}

pub struct Hero {
    greeting: String,
    cards: Vec<HeroCard>,
    pool: Vec<SongItem>,
    index: usize,
    shown_id: Option<String>,
    slide: Option<Slide>,
    last_turn: f32,
    swipe_travel: f32,
    last_swipe: f32,
    last_swipe_fire: f32,
    swipe_spent: bool,
    swipe_dir: f32,
    gacha: Gacha,
    // tracks what the cards were last built from so we only rebuild when the feed or current song changes
    built_signature: u64,
}

impl Hero {
    pub fn new(greeting: String) -> Self {
        Self {
            greeting,
            cards: Vec::new(),
            pool: Vec::new(),
            index: 0,
            shown_id: None,
            slide: None,
            last_turn: 0.0,
            swipe_travel: 0.0,
            last_swipe: -10.0,
            last_swipe_fire: -10.0,
            swipe_spent: false,
            swipe_dir: 0.0,
            gacha: Gacha::default(),
            built_signature: 0,
        }
    }

    pub fn set_greeting(&mut self, greeting: String) {
        if self.greeting != greeting {
            self.greeting = greeting;
            self.built_signature = 0;
        }
    }

    pub fn height(viewport_h: f32) -> f32 {
        (viewport_h * 0.76).clamp(490.0, 760.0)
    }

    // rebuilds the carousel cards whenever the home feed or currently playing song changes
    pub fn sync(&mut self, page: Option<&HomePage>, current: Option<&SongItem>, now: f32) {
        let sig = signature(page, current);
        if sig == self.built_signature && !self.cards.is_empty() {
            return;
        }
        self.built_signature = sig;
        self.pool = extract_pool(page);
        self.gacha.ensure_candidates(&self.pool);
        self.cards = build_cards(&self.greeting, page, current, &self.pool);
        if let Some(id) = &self.shown_id {
            if let Some(pos) = self.cards.iter().position(|c| &c.id == id) {
                self.index = pos;
            } else {
                self.index = self.index.min(self.cards.len().saturating_sub(1));
            }
        } else {
            self.index = 0;
        }
        self.shown_id = self.cards.get(self.index).map(|c| c.id.clone());
        self.slide = None;
        self.last_turn = now;
    }

    // advances animations, handles dot clicks, cta clicks, trackpad swipes, and auto-turn
    pub fn update(&mut self, ui: &Ui, current: Option<&SongItem>, playing: bool, scroll_p: f32, now: f32) -> HeroAction {
        let mut action = HeroAction::None;
        if let Some(won) = self.gacha.tick(now) {
            action = HeroAction::Play(won);
        }

        if let Some(s) = &self.slide {
            if now - s.started >= SLIDE_SECS {
                self.slide = None;
                self.last_turn = now;
            }
        }

        // pager dot clicks
        for i in 0..self.cards.len() {
            if ui.clicked(id_at("hero-dot", i)) {
                self.go_to(i, now);
            }
        }

        // cta pill or gacha reel click
        let current_card = self.cards.get(self.index).cloned();
        if ui.clicked(id("hero-cta")) || (current_card.as_ref().is_some_and(|c| c.kind == CardKind::Gacha) && ui.clicked(id("hero-gacha-reel"))) {
            if let Some(card) = current_card {
                match card.kind {
                    CardKind::Gacha => {
                        if let Some(fallback) = self.gacha.start_roll(&self.pool, now) {
                            action = HeroAction::Play(fallback);
                        }
                        self.last_turn = now;
                    }
                    CardKind::Greeting | CardKind::Regular => {
                        if let Some(opened) = card.open.clone().filter(|_| card.song.is_none()) {
                            action = HeroAction::Open(opened);
                        } else if let Some(song) = card.song {
                            if current.is_some_and(|c| c.id == song.id) {
                                let _ = playing;
                                action = HeroAction::TogglePlay;
                            } else {
                                action = HeroAction::Play(song);
                            }
                        }
                    }
                }
            }
        }

        // one card per swipe gesture so trackpad momentum never double turns the hero
        let over_hero = ui.pointer_in(id("home-hero"));
        self.handle_swipe(over_hero, ui.input.raw_scroll_x(), ui.input.raw_scroll_y(), now);

        // auto-advance when idle, unhovered, and near the top of the page
        let gacha_busy = self.cards.get(self.index).is_some_and(|c| c.kind == CardKind::Gacha && !matches!(self.gacha.phase, GachaPhase::Idle));
        if self.cards.len() > 1 && self.slide.is_none() && !over_hero && scroll_p <= 0.08 && !gacha_busy {
            let delay = if self.cards.get(self.index).is_some_and(|c| c.kind == CardKind::Gacha) { GACHA_AUTO_TURN_SECS } else { AUTO_TURN_SECS };
            if now - self.last_turn >= delay {
                self.step(1, now);
            }
        } else if over_hero {
            self.last_turn = now;
        }

        action
    }

    // latches after firing so trackpad momentum tails never fire a second card turn
    fn handle_swipe(&mut self, over_hero: bool, dx: f32, dy: f32, now: f32) {
        let horiz = dx.abs() > 0.1 && dx.abs() >= dy.abs();
        if !over_hero || !horiz {
            if now - self.last_swipe > SWIPE_QUIET_SECS {
                self.swipe_travel = 0.0;
                self.swipe_spent = false;
            }
            return;
        }
        if self.swipe_spent {
            let reversed = dx.signum() != self.swipe_dir && dx.abs() >= 14.0 && now - self.last_swipe_fire >= SWIPE_COOLDOWN_SECS;
            if reversed {
                self.swipe_spent = false;
                self.swipe_travel = 0.0;
            } else {
                self.last_swipe = now;
                self.swipe_travel = 0.0;
                return;
            }
        }
        if now - self.last_swipe > SWIPE_QUIET_SECS || (self.swipe_travel != 0.0 && dx.signum() != self.swipe_travel.signum()) {
            self.swipe_travel = 0.0;
        }
        self.last_swipe = now;
        if now - self.last_swipe_fire < SWIPE_COOLDOWN_SECS || dx.abs() < 1.5 {
            return;
        }
        self.swipe_travel += dx;
        if self.swipe_travel.abs() >= SWIPE_THRESHOLD {
            let step = if self.swipe_travel > 0.0 { 1 } else { -1 };
            self.swipe_dir = step as f32;
            self.swipe_spent = true;
            self.swipe_travel = 0.0;
            self.last_swipe_fire = now;
            self.step(step, now);
        }
    }

    pub fn step(&mut self, delta: isize, now: f32) {
        let count = self.cards.len();
        if count <= 1 || (self.cards.get(self.index).is_some_and(|c| c.kind == CardKind::Gacha) && self.gacha.rolling()) {
            return;
        }
        let to = ((self.index as isize + delta).rem_euclid(count as isize)) as usize;
        self.transition(self.index, to, delta > 0, now);
    }

    pub fn go_to(&mut self, to: usize, now: f32) {
        let count = self.cards.len();
        if count <= 1 || to >= count || to == self.index {
            return;
        }
        if self.cards.get(self.index).is_some_and(|c| c.kind == CardKind::Gacha) && self.gacha.rolling() {
            return;
        }
        self.transition(self.index, to, to > self.index, now);
    }

    fn transition(&mut self, from: usize, to: usize, forward: bool, now: f32) {
        self.index = to;
        self.shown_id = self.cards.get(to).map(|c| c.id.clone());
        self.slide = Some(Slide { from, to, forward, started: now });
        self.last_turn = now;
    }

    // the cover url currently featured by the hero, useful for tinting the ambient wash
    pub fn active_cover(&self) -> Option<&str> {
        self.cards.get(self.index).and_then(|c| c.thumbnail.as_deref())
    }

    // true while the hero itself is continuously animating (a slide or the live gacha field on screen)
    pub fn is_animating(&self, scroll_y: f32, viewport_h: f32) -> bool {
        let p = (scroll_y / Self::height(viewport_h).max(1.0)).clamp(0.0, 1.0);
        if p >= 0.99 {
            return false;
        }
        if self.slide.is_some() {
            return true;
        }
        self.cards.get(self.index).is_some_and(|c| c.kind == CardKind::Gacha)
    }

    // seconds until the hero wants to auto-advance to the next card, when idle near the top
    pub fn next_auto_turn(&self, scroll_y: f32, viewport_h: f32, now: f32) -> Option<f32> {
        let p = (scroll_y / Self::height(viewport_h).max(1.0)).clamp(0.0, 1.0);
        if self.cards.len() <= 1 || self.slide.is_some() || p > 0.08 {
            return None;
        }
        let is_gacha = self.cards.get(self.index).is_some_and(|c| c.kind == CardKind::Gacha);
        if is_gacha && !matches!(self.gacha.phase, GachaPhase::Idle) {
            return None;
        }
        let delay = if is_gacha { GACHA_AUTO_TURN_SECS } else { AUTO_TURN_SECS };
        Some((self.last_turn + delay - now).max(0.0))
    }

    // builds the full-bleed hero banner element, with scroll-away zoom, feathered transitions, and pager dots
    pub fn view<'a>(
        &self,
        ui: &mut Ui,
        covers: &mut Covers<'_>,
        frame: &Frame,
        viewport_h: f32,
        scroll_y: f32,
        current: Option<&SongItem>,
        playing: bool,
        time: f32,
    ) -> El<'a> {
        let hero_h = Self::height(viewport_h);
        let p = (scroll_y / hero_h.max(1.0)).clamp(0.0, 1.0);
        // once scrolled completely offscreen, keep layout height without burning any gpu passes
        if p >= 0.99 {
            return div().w_full().h(hero_h).no_shrink().bg(Color::BLACK);
        }

        let (cover_req_w, cover_req_h) = (ART_W, ART_H);
        // pre-warm adjacent hero covers so slides never flash blank
        if self.cards.len() > 1 {
            for step in [1isize, -1isize] {
                let idx = ((self.index as isize + step).rem_euclid(self.cards.len() as isize)) as usize;
                if let Some(url) = self.cards.get(idx).and_then(|c| c.thumbnail.as_deref()) {
                    covers.get(url, cover_req_w, cover_req_h);
                    covers.haze(url);
                }
            }
        }

        let zoom = 1.0 + p * 0.22;
        let ty = p * hero_h * 0.18;
        let soft = smoothstep(0.08, 0.55, p);
        let shell_op = 1.0 - smoothstep(0.22, 0.88, p);
        let dim_op = 0.28 * p;

        // resolve textures for active (and outgoing, if sliding) cards before handing them to the paint closure
        let slide_info = self.slide.as_ref().map(|s| {
            let t = ((time - s.started) / SLIDE_SECS).clamp(0.0, 1.0);
            (s.from, s.to, s.forward, hero_ease(t))
        });

        let active_idx = self.index;
        let active_page = self.prepare_page(active_idx, covers, cover_req_w, cover_req_h);
        let outgoing_page = slide_info.and_then(|(from, _, _, _)| self.prepare_page(from, covers, cover_req_w, cover_req_h));

        // paints the stage behind the text, covers, soft edge blur, gacha reel, feathered wipe, scrim and scroll dim
        let stage = paint(move |painter, rect| {
            painter.scene.push_clip(rect, 0.0);
            if shell_op > 0.001 {
                if shell_op < 1.0 {
                    painter.scene.push_opacity(shell_op);
                }
                if p > 0.001 {
                    // zoom grows from the words' corner so the title stays anchored on screen
                    painter.scene.push_transform(zoom, (rect.x + rect.w * 0.18, rect.y + rect.h * 0.82), (0.0, ty));
                }

                // softens when scrolled away by fading the blurred copy over the cover, instead of blurring the hero live
                let veil = if soft > 0.02 { soft * 0.85 } else { 0.0 };
                let covers_only = matches!((&outgoing_page, active_page.as_ref()), (Some(PreparedMedia::Cover(..)), Some(PreparedMedia::Cover(..))));
                if let (true, Some((_, _, forward, u)), Some(PreparedMedia::Cover(out_sharp, out_haze)), Some(PreparedMedia::Cover(in_sharp, in_haze))) = (covers_only, slide_info, outgoing_page.as_ref(), active_page.as_ref()) {
                    // two covers, the incoming one fades in through a ramp on its own quads and the scrim goes on once over both, so a slide costs no blur and no layer
                    let dir = if forward { 1.0 } else { -1.0 };
                    let feather = rect.w * FEATHER_FRAC;
                    let travel = rect.w + feather;
                    let edge = if forward { rect.right() - travel * u } else { rect.x + travel * u };
                    let wipe = ((edge, rect.y), (edge + dir * feather, rect.y));
                    paint_cover(painter, rect, (*out_sharp, *out_haze), -dir * rect.w * 0.16 * u, 1.0 + 0.22 * u, None, veil);
                    paint_cover(painter, rect, (*in_sharp, *in_haze), dir * rect.w * 0.16 * (1.0 - u), 1.0 + 0.22 * (1.0 - u), Some(wipe), veil);
                    paint_hero_scrim(painter.scene, rect);
                } else if let (Some((_, _, forward, u)), Some(out_p), Some(in_p)) = (slide_info, outgoing_page, active_page.as_ref()) {
                    let dir = if forward { 1.0 } else { -1.0 };
                    // outgoing cover drifts away and zooms gently
                    paint_hero_media(painter, rect, &out_p, -dir * rect.w * 0.16 * u, 1.0 + 0.22 * u, time, veil);
                    // incoming page wipes in through a wide feathered horizontal mask
                    let feather = rect.w * FEATHER_FRAC;
                    let travel = rect.w + feather;
                    let edge = if forward { rect.right() - travel * u } else { rect.x + travel * u };
                    let mask = if forward {
                        Mask::linear((edge, rect.y), (edge + feather, rect.y), 0.0, 1.0)
                    } else {
                        Mask::linear((edge, rect.y), (edge - feather, rect.y), 0.0, 1.0)
                    };
                    painter.scene.push_layer(Layer::new(rect).mask(mask));
                    paint_hero_media(painter, rect, in_p, dir * rect.w * 0.16 * (1.0 - u), 1.0 + 0.22 * (1.0 - u), time, veil);
                    painter.scene.pop_layer();
                } else if let Some(in_p) = active_page.as_ref() {
                    paint_hero_media(painter, rect, in_p, 0.0, 1.0, time, veil);
                } else {
                    // quiet fallback while the feed is loading
                    painter.scene.fill(rect, 0.0, Fill::Linear { from: (rect.x, rect.y), to: (rect.x, rect.bottom()), start: Color::WHITE.with_alpha(0.06), end: Color::TRANSPARENT });
                }

                // the gacha field has no blurred copy, so it still softens with one full-strength blur faded in
                if veil > 0.0 && matches!(active_page.as_ref(), Some(PreparedMedia::Gacha { .. })) {
                    painter.scene.backdrop(Backdrop::blur(rect, 28.0).opacity(veil));
                }
                if dim_op > 0.001 {
                    painter.scene.fill(rect, 0.0, Color::BLACK.with_alpha(dim_op));
                }

                if p > 0.001 {
                    painter.scene.pop_transform();
                }
                if shell_op < 1.0 {
                    painter.scene.pop_opacity();
                }
            }

            // anchored black fade along the foot so scrolling never exposes a seam above the shelves
            let fade = Rect::new(rect.x, rect.bottom() - 96.0, rect.w, 96.0);
            painter.scene.fill(fade, 0.0, Fill::Linear { from: (fade.x, fade.y), to: (fade.x, fade.bottom()), start: Color::TRANSPARENT, end: Color::BLACK });
            painter.scene.pop_clip();
        })
        .absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0));

        // the text layers, during a slide the outgoing and incoming words push across the full width at full brightness
        let mut container = div().id(id("home-hero")).w_full().h(hero_h).no_shrink().bg(Color::BLACK).clip().child(stage);

        // clickable gacha reel hitbox on the right half when gacha is settled
        if self.cards.get(active_idx).is_some_and(|c| c.kind == CardKind::Gacha) && slide_info.is_none() {
            container = container.child(div().id(id("hero-gacha-reel")).absolute(Some(hero_h * 0.14), Some(20.0), Some(hero_h * 0.22), Some(frame.width * 0.56)));
        }

        if shell_op > 0.01 {
            if let Some((from, _, forward, u)) = slide_info {
                let dir = if forward { 1.0 } else { -1.0 };
                if let Some(out_card) = self.cards.get(from) {
                    container = container.child(
                        self.text_overlay(ui, covers, out_card, frame, current, playing, false)
                            .opacity(shell_op)
                            .offset(-dir * frame.width * u, ty),
                    );
                }
                if let Some(in_card) = self.cards.get(active_idx) {
                    container = container.child(
                        self.text_overlay(ui, covers, in_card, frame, current, playing, true)
                            .opacity(shell_op)
                            .offset(dir * frame.width * (1.0 - u), ty),
                    );
                }
            } else if let Some(card) = self.cards.get(active_idx) {
                container = container.child(
                    self.text_overlay(ui, covers, card, frame, current, playing, true)
                        .opacity(shell_op)
                        .offset(0.0, ty),
                );
            }
        }

        // pager dots at bottom-right
        if self.cards.len() > 1 && shell_op > 0.01 {
            let mut dots = row().absolute(None, Some(frame.gutter), Some(86.0), None).gap(5.0).opacity(0.9 * shell_op);
            for i in 0..self.cards.len() {
                let dot_id = id_at("hero-dot", i);
                let active = i == self.index;
                let w = ui.anim(id_at("hero-dot-w", i), if active { 18.0 } else { 6.0 }, 0.36, Curve::Ios);
                let h = hover(ui, dot_id);
                let alpha = if active { 0.94 } else { 0.36 + 0.3 * h };
                dots = dots.child(div().id(dot_id).size(w, 6.0).radius(3.0).bg(Color::WHITE.with_alpha(alpha)));
            }
            container = container.child(dots);
        }

        container
    }

    fn prepare_page(&self, idx: usize, covers: &mut Covers<'_>, w: f32, h: f32) -> Option<PreparedMedia> {
        let card = self.cards.get(idx)?;
        match card.kind {
            CardKind::Gacha => {
                let reel_items: Vec<Option<ImageId>> = self
                    .gacha
                    .candidates
                    .iter()
                    .map(|s| covers.get(&s.thumbnail, 220.0, 220.0))
                    .collect();
                let (light, deep) = gacha_tint(&self.gacha, covers);
                Some(PreparedMedia::Gacha {
                    covers: reel_items,
                    reel: self.gacha.reel,
                    speed: self.gacha.speed,
                    kick: self.gacha.kick,
                    burst: self.gacha.burst,
                    pop: self.gacha.pop,
                    light,
                    deep,
                })
            }
            CardKind::Greeting | CardKind::Regular => {
                let img = card.thumbnail.as_deref().and_then(|url| covers.get(url, w, h));
                let haze = card.thumbnail.as_deref().and_then(|url| covers.haze(url));
                Some(PreparedMedia::Cover(img, haze))
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn text_overlay<'a>(
        &self,
        ui: &mut Ui,
        covers: &mut Covers<'_>,
        card: &HeroCard,
        frame: &Frame,
        current: Option<&SongItem>,
        playing: bool,
        interactive: bool,
    ) -> El<'a> {
        let title_size = (frame.width * 0.032).clamp(26.0, 38.0);
        let sub_size = (frame.width * 0.019).clamp(17.0, 23.0);
        let max_w = (frame.width * 0.8).min(720.0);

        let is_gacha = card.kind == CardKind::Gacha;
        let is_greeting = card.kind == CardKind::Greeting;

        let (reason, subject, title, card_playing) = if is_gacha {
            let rolling = self.gacha.rolling();
            match &self.gacha.result {
                Some(res) if !rolling => {
                    let res_playing = playing && current.is_some_and(|c| c.id == res.id);
                    let lbl = if res_playing { "Now playing" } else { "You got" };
                    let t = format_song_title(res);
                    (lbl.to_string(), None, t, res_playing)
                }
                _ => ("Gacha here!".to_string(), None, "Random plays".to_string(), false),
            }
        } else {
            let is_playing = playing && card.song.as_ref().is_some_and(|s| current.is_some_and(|c| c.id == s.id));
            let reason = if is_playing { "Now playing".to_string() } else { card.reason.clone() };
            let subject = if is_greeting || !is_playing { card.subject.clone() } else { None };
            (reason, subject, card.title.clone(), is_playing)
        };

        let label_cover_img = if !card_playing {
            card.label_cover.as_deref().and_then(|url| covers.get(url, 24.0, 24.0))
        } else {
            None
        };

        let label_line = if is_greeting {
            let mut r = row().gap(7.0).margin(4.0, 0.0, 0.0, 0.0);
            r = r.child(text(reason, bold(sub_size, Color::WHITE.with_alpha(0.6)).tracking(-0.05).lines(1)));
            if let Some(sub) = subject {
                r = r.child(text(sub, bold(sub_size, Color::WHITE.with_alpha(0.6)).tracking(-0.05).lines(1)));
            }
            r
        } else {
            let mut r = row().gap(7.0).margin(0.0, 0.0, 5.0, 0.0);
            r = r.child(text(reason, bold(15.0, Color::WHITE.with_alpha(0.72)).tracking(-0.04).lines(1)));
            if let Some(img) = label_cover_img {
                let rad = if card.round_label_cover { 9.5 } else { 5.0 };
                r = r.child(image(img).size(19.0, 19.0).radius(rad));
            }
            if let Some(sub) = subject {
                r = r.child(text(sub, bold(15.0, Color::WHITE.with_alpha(0.9)).tracking(-0.04).lines(1)));
            }
            r
        };

        let title_el = text(title, bold(title_size, TEXT).tracking(-0.05).line_height(1.06).lines(2));

        // frosted white pill button matching .hero-pill-btn
        let opens_page = !is_gacha && card.song.is_none();
        let rolling = is_gacha && self.gacha.rolling();
        let (lead_icon, btn_word, trail_icon) = if is_gacha {
            (Some("sparkles"), if rolling { "rolling!!" } else { "roll!!" }, None)
        } else if opens_page {
            (None, "View", Some("arrowRight"))
        } else if card_playing {
            (Some("pause"), "Pause", None)
        } else {
            (Some("play"), "Play", None)
        };
        let ink = Color::hex(0x2f2f2f);
        let mut pill = row()
            .self_start()
            .h(35.0)
            .pad(0.0, 18.0, 0.0, 17.0)
            .gap(8.0)
            .radius(17.5)
            .margin(14.0, 0.0, 0.0, 0.0)
            .shadow(6.0, 20.0, Color::BLACK.with_alpha(0.3));
        if interactive {
            let cta_id = id("hero-cta");
            let h = hover(ui, cta_id);
            let press = bounce(ui, cta_id, 1.03, 0.93);
            pill = pill
                .id(cta_id)
                .glass(14.0, 1.3)
                .bg(Color::WHITE.with_alpha(if rolling { 0.56 } else { 0.68 + 0.16 * h }))
                .scale(if rolling { 1.0 } else { press });
        } else {
            pill = pill.bg(Color::WHITE.with_alpha(0.68));
        }
        if let Some(name) = lead_icon {
            pill = pill.child(icon(name, if is_gacha { 16.0 } else { 12.0 }, ink));
        }
        pill = pill.child(text(btn_word, bold(14.5, ink).tracking(-0.04).lines(1)));
        if let Some(name) = trail_icon {
            pill = pill.child(icon(name, 14.0, ink));
        }

        let mut stack = col().max_w(max_w);
        if is_greeting {
            stack = stack.child(title_el).child(label_line);
        } else {
            stack = stack.child(label_line).child(title_el);
        }
        if is_gacha || card.song.is_some() || card.thumbnail.is_some() {
            stack = stack.child(pill);
        }

        div()
            .absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .flex_col()
            .pad(0.0, frame.gutter, 78.0, frame.content_x)
            .child(div().grow(1.0))
            .child(stack)
    }
}

enum PreparedMedia {
    // the sharp cover and its small blurred copy
    Cover(Option<ImageId>, Option<ImageId>),
    Gacha {
        covers: Vec<Option<ImageId>>,
        reel: f32,
        speed: f32,
        kick: f32,
        burst: f32,
        pop: f32,
        light: [f32; 3],
        deep: [f32; 3],
    },
}

// a cover cropped to fit with its blurred copy faded over its lower stretch and over all of it by veil, moved by drift and zoom, and wipe fades the lot in from one side
fn paint_cover(p: &mut Painter<'_>, rect: Rect, (sharp, haze): (Option<ImageId>, Option<ImageId>), drift_x: f32, zoom: f32, wipe: Option<((f32, f32), (f32, f32))>, veil: f32) {
    let Some(sharp) = sharp else {
        if wipe.is_none() {
            p.scene.fill(rect, 0.0, Fill::Linear { from: (rect.x, rect.y), to: (rect.x, rect.bottom()), start: Color::rgba(0.14, 0.08, 0.16, 1.0), end: Color::BLACK });
        }
        return;
    };
    let (cx, cy) = (rect.x + rect.w * 0.5, rect.y + rect.h * 0.5);
    let moved = drift_x.abs() > 0.05 || (zoom - 1.0).abs() > 0.001;
    if moved {
        p.scene.push_transform(zoom, (cx, cy), (drift_x, 0.0));
    }
    // ramps are meant on the hero itself, so they're carried back through the move to stay put on screen
    let local = |(x, y): (f32, f32)| (cx + (x - drift_x - cx) / zoom, cy + (y - cy) / zoom);
    let wipe = wipe.map(|(a, b)| (local(a), local(b)));
    let fit = cover_fit(rect, ART_W / ART_H);
    p.scene.image_ramped(sharp, fit, 1.0, [wipe, None]);
    if let Some(haze) = haze {
        let edge = (local((rect.x, rect.bottom() - rect.h * 0.44)), local((rect.x, rect.bottom())));
        p.scene.image_ramped(haze, fit, 1.0, [wipe, Some(edge)]);
        if veil > 0.0 {
            p.scene.image_ramped(haze, fit, veil, [wipe, None]);
        }
    }
    if moved {
        p.scene.pop_transform();
    }
}

// the smallest rect of the picture's shape that covers the hero, centred on it like css object-fit cover, and the stage clips the rest
fn cover_fit(rect: Rect, aspect: f32) -> Rect {
    if rect.w / rect.h.max(1.0) > aspect {
        let h = rect.w / aspect;
        Rect::new(rect.x, rect.y + (rect.h - h) * 0.5, rect.w, h)
    } else {
        let w = rect.h * aspect;
        Rect::new(rect.x + (rect.w - w) * 0.5, rect.y, w, rect.h)
    }
}

// draws one hero card's stage, either a full bleed cover with edge blur and scrim, or the gacha colour field and drum reel
fn paint_hero_media(p: &mut Painter<'_>, rect: Rect, media: &PreparedMedia, drift_x: f32, zoom: f32, time: f32, veil: f32) {
    match media {
        PreparedMedia::Cover(sharp, haze) => {
            paint_cover(p, rect, (*sharp, *haze), drift_x, zoom, None, veil);
            paint_hero_scrim(p.scene, rect);
        }
        PreparedMedia::Gacha { covers, reel, speed, kick, burst, pop, light, deep } => {
            paint_gacha_field(p, rect, *light, *deep, *speed, *burst, time);
            paint_gacha_reel(p, rect, covers, *reel, *speed, *kick, *burst, *pop);
        }
    }
}

// overlapping transparent-edge gradients so the dark scrim fades into pure black with zero horizontal seam
fn paint_hero_scrim(scene: &mut Scene, rect: Rect) {
    scene.fill(rect, 0.0, Color::BLACK.with_alpha(0.16));
    let top_h = rect.h * 0.30;
    scene.fill(
        Rect::new(rect.x, rect.y, rect.w, top_h),
        0.0,
        Fill::Linear { from: (rect.x, rect.y), to: (rect.x, rect.y + top_h), start: Color::BLACK.with_alpha(0.46), end: Color::TRANSPARENT },
    );
    let mid_y = rect.y + rect.h * 0.34;
    scene.fill(
        Rect::new(rect.x, mid_y, rect.w, rect.bottom() - mid_y),
        0.0,
        Fill::Linear { from: (rect.x, mid_y), to: (rect.x, rect.bottom()), start: Color::TRANSPARENT, end: Color::BLACK.with_alpha(0.76) },
    );
    let low_y = rect.y + rect.h * 0.64;
    scene.fill(
        Rect::new(rect.x, low_y, rect.w, rect.bottom() - low_y),
        0.0,
        Fill::Linear { from: (rect.x, low_y), to: (rect.x, rect.bottom()), start: Color::TRANSPARENT, end: Color::BLACK },
    );
}

// the moving colour field behind the gacha reel, a swaying wash, a wandering warm glow on the left, a breathing focus glow and a ring when you win
fn paint_gacha_field(p: &mut Painter<'_>, rect: Rect, lit: [f32; 3], deep: [f32; 3], speed: f32, burst: f32, t: f32) {
    let mix = |a: [f32; 3], b: [f32; 3], k: f32, alpha: f32| {
        Color::rgba(a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k, a[2] + (b[2] - a[2]) * k, alpha)
    };
    let sway = (t * 0.35).sin() * rect.w * 0.12;
    p.scene.fill(
        rect,
        0.0,
        Fill::Linear {
            from: (rect.x + rect.w * 0.85 + sway, rect.y),
            to: (rect.x + rect.w * 0.15 - sway, rect.bottom()),
            start: mix(deep, lit, 0.55, 1.0),
            end: Color::rgba(deep[0], deep[1], deep[2], 1.0),
        },
    );
    // wandering warm glow under the left title
    let wx = rect.x + rect.w * (0.18 + 0.08 * (t * 0.23).sin());
    let wy = rect.y + rect.h * (0.55 + 0.1 * (t * 0.31 + 1.3).sin());
    let wr = rect.w * 0.68;
    p.scene.fill(
        rect,
        0.0,
        Fill::Radial { center: (wx, wy), radius: (wr, wr), inner: Color::rgba(lit[0], lit[1], lit[2], 0.32), outer: Color::TRANSPARENT, eased: true },
    );
    // breathing and flaring glow behind the focused cover
    let unit = rect.h / 527.0;
    let focus = 221.0 * unit;
    let focus_right = (rect.w + 28.0 * unit).min(rect.w * 0.8 + focus * 0.5);
    let gx = rect.x + focus_right - focus * 0.5;
    let gy = rect.y + 230.5 * unit + (t * 0.8).sin() * focus * 0.04;
    let rush = (speed / 30.0).min(1.0);
    let flare = if burst > 0.0 { (burst * std::f32::consts::PI).sin() * 0.55 } else { 0.0 };
    let gr = focus * (1.1 + 0.05 * (t * 1.4).sin() + rush * 0.35 + flare);
    p.scene.fill(
        rect,
        0.0,
        Fill::Radial { center: (gx, gy), radius: (gr, gr), inner: Color::rgba(lit[0], lit[1], lit[2], (0.75 + rush * 0.2).min(1.0)), outer: Color::TRANSPARENT, eased: true },
    );
    if burst > 0.0 && burst < 1.0 {
        let ring_r = focus * (0.55 + burst * 1.1);
        let ring = Rect::new(gx - ring_r, rect.y + 230.5 * unit - ring_r, ring_r * 2.0, ring_r * 2.0);
        let ring_color = mix(lit, [1.0, 1.0, 1.0], 0.5, (1.0 - burst) * 0.85);
        p.scene.stroke(ring, ring_r, ((1.0 - burst) * 8.0 + 1.5).max(1.5), ring_color);
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_gacha_reel(p: &mut Painter<'_>, rect: Rect, covers: &[Option<ImageId>], reel: f32, speed: f32, kick: f32, burst: f32, pop: f32) {
    let unit = rect.h / 527.0;
    let focus = 221.0 * unit;
    let focus_right = (rect.w + 28.0 * unit).min(rect.w * 0.8 + focus * 0.5);
    let center_x = rect.x + focus_right - focus * 0.5;
    let center_y = rect.y + 230.5 * unit;
    let count = covers.len();

    if count > 0 {
        let stretch = 1.0 + (speed / 120.0).min(0.1);
        // draw farthest slots first so the focused card sits cleanly on top
        let mut order: Vec<(usize, f32)> = (0..count)
            .map(|i| (i, reel_distance(i, reel, count)))
            .filter(|(_, d)| d.abs() < 2.8)
            .collect();
        order.sort_by(|a, b| b.1.abs().total_cmp(&a.1.abs()));

        for (i, d) in order {
            let near = (1.0 - d.abs()).clamp(0.0, 1.0);
            let landed = if near > 0.5 { pop } else { 1.0 };
            let scale = ((187.0 + (221.0 - 187.0) * near) / 221.0) * landed;
            let slots = d * 207.0 + 17.0 * d.clamp(-1.0, 1.0);
            let op = (2.7 - d.abs()).clamp(0.0, 1.0);
            let card_w = focus * scale;
            let card_h = focus * scale * stretch * (1.0 - d.abs().min(1.5) * 0.08);
            let x = center_x - card_w * 0.5;
            let y = center_y + slots * unit - card_h * 0.5;
            let card_rect = Rect::new(x, y, card_w, card_h);
            let radius = 25.0 * unit * scale;
            p.scene.soft(card_rect.translate(0.0, 14.0 * unit), radius, 22.0 * unit, Color::BLACK.with_alpha(0.42 * op));
            if let Some(img) = covers[i] {
                p.scene.image(img, card_rect, radius, op);
            } else {
                p.scene.fill(card_rect, radius, SURFACE.with_alpha(op));
            }
        }
    }

    // lower frosted blur band over the reel + top and bottom shading
    let band_h = rect.h * 0.48;
    let band = Rect::new(rect.x, rect.bottom() - band_h, rect.w, band_h);
    let mask = Mask::linear((band.x, band.y), (band.x, band.bottom()), 0.0, 1.0).eased();
    p.scene.backdrop(Backdrop::blur(band, 32.0).mask(mask));

    let top_h = rect.h * 0.44;
    p.scene.fill(
        Rect::new(rect.x, rect.y, rect.w, top_h),
        0.0,
        Fill::Linear { from: (rect.x, rect.y), to: (rect.x, rect.y + top_h), start: Color::BLACK.with_alpha(0.84), end: Color::TRANSPARENT },
    );
    let bot_y = rect.y + rect.h * 0.56;
    p.scene.fill(
        Rect::new(rect.x, bot_y, rect.w, rect.bottom() - bot_y),
        0.0,
        Fill::Linear { from: (rect.x, bot_y), to: (rect.x, rect.bottom()), start: Color::TRANSPARENT, end: Color::BLACK },
    );

    // coral pointer beside the focused card, kicking on every slot tick
    let win_pop = if burst > 0.0 { 1.0 + 0.18 * (burst * std::f32::consts::PI).sin() } else { 1.0 };
    let ptr_size = 42.0 * unit * win_pop;
    let px = center_x - focus * 0.5 - 76.0 * unit - kick * 7.0;
    let py = center_y + 5.0 * unit - ptr_size * 0.5;
    p.icons.draw(p.scene, p.text, "pointer", Rect::new(px, py, ptr_size, ptr_size), POINTER_CORAL);
}

// extracts a light and deep tint pair from the focused gacha song's cover colour grid
fn gacha_tint(gacha: &Gacha, covers: &Covers<'_>) -> ([f32; 3], [f32; 3]) {
    let n = gacha.candidates.len();
    if n == 0 {
        return (DEFAULT_LIGHT, DEFAULT_DEEP);
    }
    let base = gacha.reel.floor() as i32;
    let frac = gacha.reel - base as f32;
    let ia = base.rem_euclid(n as i32) as usize;
    let ib = (base + 1).rem_euclid(n as i32) as usize;
    let tint_of = |song: &SongItem| -> ([f32; 3], [f32; 3]) {
        let Some(grid) = covers.images.grid(&song.thumbnail) else {
            return (DEFAULT_LIGHT, DEFAULT_DEEP);
        };
        let mut best = DEFAULT_LIGHT;
        let mut best_sat = -1.0f32;
        for c in grid.chunks_exact(4) {
            let max = c[0].max(c[1]).max(c[2]);
            let min = c[0].min(c[1]).min(c[2]);
            let score = (max - min) + max * 0.35;
            if score > best_sat {
                best_sat = score;
                best = [c[0], c[1], c[2]];
            }
        }
        let light = [(best[0] * 1.35 + 0.12).min(0.96), (best[1] * 1.35 + 0.12).min(0.96), (best[2] * 1.35 + 0.12).min(0.96)];
        let deep = [(best[0] * 0.32).max(0.04), (best[1] * 0.32).max(0.04), (best[2] * 0.32).max(0.04)];
        (light, deep)
    };
    let (la, da) = tint_of(&gacha.candidates[ia]);
    let (lb, db) = tint_of(&gacha.candidates[ib]);
    let mix = |a: [f32; 3], b: [f32; 3]| [a[0] + (b[0] - a[0]) * frac, a[1] + (b[1] - a[1]) * frac, a[2] + (b[2] - a[2]) * frac];
    (mix(la, lb), mix(da, db))
}

fn reel_distance(index: usize, reel: f32, count: usize) -> f32 {
    let c = count as f32;
    let mut d = (reel - index as f32).rem_euclid(c);
    if d >= c * 0.5 {
        d -= c;
    }
    d
}

fn gacha_ease(t: f32) -> f32 {
    let u = 1.0 - t.clamp(0.0, 1.0);
    1.0 - u * u * u * u
}

// cubic-bezier(0.32, 0.0, 0.15, 1.0), the hero's slide curve
fn hero_ease(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    let bez = |a: f32, b: f32, t: f32| {
        let u = 1.0 - t;
        3.0 * u * u * t * a + 3.0 * u * t * t * b + t * t * t
    };
    let slope = |a: f32, b: f32, t: f32| {
        let u = 1.0 - t;
        3.0 * u * u * a + 6.0 * u * t * (b - a) + 3.0 * t * t * (1.0 - b)
    };
    let mut t = x;
    for _ in 0..8 {
        let err = bez(0.32, 0.15, t) - x;
        let d = slope(0.32, 0.15, t);
        if err.abs() < 1e-5 || d.abs() < 1e-6 {
            break;
        }
        t = (t - err / d).clamp(0.0, 1.0);
    }
    bez(0.0, 1.0, t)
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn format_song_title(song: &SongItem) -> String {
    let artists = song.artist_names();
    if artists.is_empty() { song.title.clone() } else { format!("{} - {}", song.title, artists) }
}

fn sentence_case(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str().to_lowercase()),
        None => String::new(),
    }
}

fn extract_pool(page: Option<&HomePage>) -> Vec<SongItem> {
    let Some(page) = page else { return Vec::new() };
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for sec in &page.sections {
        for item in &sec.items {
            if let YTItem::Song(song) = item {
                if !song.thumbnail.is_empty() && seen.insert(song.id.clone()) {
                    out.push(song.clone());
                }
            }
        }
    }
    out
}

fn item_card_title(item: &YTItem) -> String {
    match item {
        YTItem::Song(s) => format_song_title(s),
        _ => item.title().to_string(),
    }
}

fn build_cards(greeting: &str, page: Option<&HomePage>, current: Option<&SongItem>, pool: &[SongItem]) -> Vec<HeroCard> {
    let mut cards = Vec::new();
    let mut shown = HashSet::new();

    // card 0, a greeting with continue or now playing, falling back to the first cover item in the feed
    let first_song = current.cloned().or_else(|| pool.first().cloned());
    if let Some(song) = first_song {
        shown.insert(format!("song-{}", song.id));
        cards.push(HeroCard {
            id: format!("greeting-{}", song.id),
            kind: CardKind::Greeting,
            title: greeting.to_string(),
            reason: "Continue".to_string(),
            subject: Some(song.title.clone()),
            label_cover: None,
            round_label_cover: false,
            thumbnail: Some(song.thumbnail.clone()),
            song: Some(song),
            open: None,
        });
    } else if let Some(item) = page.and_then(|p| p.sections.iter().flat_map(|s| s.items.iter()).find(|i| i.thumbnail().is_some_and(|t| !t.is_empty()))) {
        shown.insert(item.id());
        cards.push(HeroCard {
            id: format!("greeting-{}", item.id()),
            kind: CardKind::Greeting,
            title: greeting.to_string(),
            reason: "Featured".to_string(),
            subject: Some(item.title().to_string()),
            label_cover: None,
            round_label_cover: false,
            thumbnail: item.thumbnail().map(str::to_string),
            song: item.song().cloned(),
            open: super::opens(item),
        });
    } else {
        cards.push(HeroCard {
            id: "greeting-empty".to_string(),
            kind: CardKind::Greeting,
            title: greeting.to_string(),
            reason: "Welcome".to_string(),
            subject: None,
            label_cover: None,
            round_label_cover: false,
            thumbnail: None,
            song: None,
            open: None,
        });
    }

    // card 1, the gacha reel of random plays when there are enough songs to spin
    if pool.len() >= 4 {
        cards.push(HeroCard {
            id: "gacha".to_string(),
            kind: CardKind::Gacha,
            title: "Random plays".to_string(),
            reason: "Gacha here!".to_string(),
            subject: None,
            label_cover: None,
            round_label_cover: false,
            thumbnail: None,
            song: None,
            open: None,
        });
    }

    // spotlight cards from feed sections with labels and thumbnails, songs first and any cover item as a fallback
    if let Some(page) = page {
        for sec in page.sections.iter().filter(|s| s.label.as_deref().is_some_and(|l| !l.is_empty()) && s.thumbnail.is_some()).take(4) {
            let pick = sec
                .items
                .iter()
                .find(|i| matches!(i, YTItem::Song(s) if !s.thumbnail.is_empty()) && !shown.contains(&i.id()))
                .or_else(|| sec.items.iter().find(|i| i.thumbnail().is_some_and(|t| !t.is_empty()) && !shown.contains(&i.id())));
            if let Some(item) = pick {
                shown.insert(item.id());
                cards.push(HeroCard {
                    id: item.id(),
                    kind: CardKind::Regular,
                    title: item_card_title(item),
                    reason: sentence_case(sec.label.as_deref().unwrap_or("")),
                    subject: Some(sec.title.clone()),
                    label_cover: sec.thumbnail.clone(),
                    round_label_cover: true,
                    thumbnail: item.thumbnail().map(str::to_string),
                    song: item.song().cloned(),
                    open: super::opens(item),
                });
            }
        }

        // fill up to 6 cards from remaining feed sections (songs first, then albums, playlists, artists)
        for sec in &page.sections {
            if cards.len() >= 6 {
                break;
            }
            let pick = sec
                .items
                .iter()
                .find(|i| matches!(i, YTItem::Song(s) if !s.thumbnail.is_empty()) && !shown.contains(&i.id()))
                .or_else(|| sec.items.iter().find(|i| i.thumbnail().is_some_and(|t| !t.is_empty()) && !shown.contains(&i.id())));
            if let Some(item) = pick {
                shown.insert(item.id());
                cards.push(HeroCard {
                    id: item.id(),
                    kind: CardKind::Regular,
                    title: item_card_title(item),
                    reason: sec.title.clone(),
                    subject: None,
                    label_cover: None,
                    round_label_cover: false,
                    thumbnail: item.thumbnail().map(str::to_string),
                    song: item.song().cloned(),
                    open: super::opens(item),
                });
            }
        }
    }

    cards
}

fn signature(page: Option<&HomePage>, current: Option<&SongItem>) -> u64 {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let mut h = DefaultHasher::new();
    if let Some(p) = page {
        p.sections.len().hash(&mut h);
        for s in p.sections.iter().take(6) {
            s.title.hash(&mut h);
            s.items.len().hash(&mut h);
            if let Some(first) = s.items.first() {
                first.title().hash(&mut h);
            }
        }
    }
    if let Some(c) = current {
        c.id.hash(&mut h);
    }
    h.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use mochy_core::youtube::models::{ArtistRef, FeedSection};

    fn sample_song(id: &str, title: &str) -> SongItem {
        SongItem {
            id: id.into(),
            title: title.into(),
            artists: vec![ArtistRef { name: "Artist".into(), id: None }],
            album: None,
            duration: Some(180),
            thumbnail: format!("https://example.com/{id}.jpg"),
            explicit: false,
            music_video_type: None,
            source: None,
        }
    }

    #[test]
    fn builds_greeting_gacha_and_spotlights() {
        let page = HomePage {
            chips: vec![],
            sections: vec![FeedSection {
                title: "Quick picks".into(),
                label: Some("LISTEN AGAIN".into()),
                thumbnail: Some("https://example.com/sec.jpg".into()),
                more_browse_id: None,
                more_params: None,
                items: (0..6).map(|i| YTItem::Song(sample_song(&format!("s{i}"), &format!("Song {i}")))).collect(),
            }],
            continuation: None,
        };
        let pool = extract_pool(Some(&page));
        let cards = build_cards("Hello, Roo", Some(&page), None, &pool);
        assert!(cards.len() >= 3);
        assert_eq!(cards[0].kind, CardKind::Greeting);
        assert_eq!(cards[1].kind, CardKind::Gacha);
        assert_eq!(cards[2].reason, "Listen again");
    }

    #[test]
    fn hero_ease_starts_at_zero_and_lands_at_one() {
        assert!(hero_ease(0.0).abs() < 1e-4);
        assert!((hero_ease(1.0) - 1.0).abs() < 1e-4);
        assert!(hero_ease(0.5) > 0.7);
    }

    #[test]
    fn single_swipe_with_long_momentum_only_turns_once() {
        let mut hero = Hero::new("Hello".into());
        let page = HomePage {
            chips: vec![],
            sections: vec![FeedSection {
                title: "Quick picks".into(),
                label: None,
                thumbnail: None,
                more_browse_id: None,
                more_params: None,
                items: (0..6).map(|i| YTItem::Song(sample_song(&format!("s{i}"), &format!("Song {i}")))).collect(),
            }],
            continuation: None,
        };
        hero.sync(Some(&page), None, 0.0);
        assert_eq!(hero.index, 0);

        // simulate one flick followed by 1.2s of decaying trackpad momentum
        for step in 0..75 {
            let t = 1.0 + step as f32 * 0.016;
            let dx = (28.0 * (-step as f32 * 0.045).exp()).max(0.5);
            hero.handle_swipe(true, dx, 0.0, t);
        }
        assert_eq!(hero.index, 1, "momentum tail must not trigger a second card turn");

        // after the gesture stops cleanly, a second swipe turns to card 2
        hero.handle_swipe(true, 0.0, 0.0, 2.7);
        hero.handle_swipe(true, 30.0, 0.0, 2.72);
        hero.handle_swipe(true, 30.0, 0.0, 2.74);
        assert_eq!(hero.index, 2);
    }
}
