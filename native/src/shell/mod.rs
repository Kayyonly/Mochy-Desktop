// the app's frame, the corner nav, sidebar rail, the page, the floating pill and the right pane

mod alert;
mod devices;
mod integrations;
mod lyrics;
mod lyrics_anim;
mod lyrics_menu;
mod onboarding;
mod onboarding_girl;
mod pane;
mod pill;
mod playback;
mod profiles;
mod player;
mod queue;
mod remote;
pub(crate) mod romanize;
mod settings;
mod settings_integrations;
mod settings_modules;
mod settings_prefs;
mod settings_remote;
mod playlist_form;
mod sheet;
mod sleep_timer;
mod song_details;
mod steer;
mod rail;
mod toast;
mod transition_picture;
mod update;
mod window_controls;
pub use window_controls::WindowRequest;

use crate::audio::Player;
use crate::backend::{Backend, CollectionId, LibraryReply, LinkReply, Pixels, PlaylistEdit, Reply, StorageStats, Wake};
use alert::Alert;
use integrations::Integrations;
use mochy_core::lyrics::models::LyricsProvider;
use playback::PlayQueue;
use crate::gfx::{Color, Gpu, Rect, Renderer, RuntimeShader, Scene, TextSystem};
use crate::images::Images;
use crate::pages::collection::{Action, CollectionPage};
use crate::pages::hero::HeroAction;
use crate::pages::home::{Feed, Home};
use crate::pages::library::{LibraryAction, LibraryPage};
use crate::pages::shelves::Frame;
use crate::pages::artist::{ArtistAction, ArtistView};
use crate::pages::search::{SearchAction, SearchPage};
use crate::pages::{Covers, Opened, Picks};
use crate::theme::{BG, CONTENT_X, CONTENT_X_RAIL_HIDDEN, GUTTER, RIGHT_PANE_W, SURFACE};
use crate::ui::{div, id, id_at, sub, Curve, Id, Ui};
use mochy_core::library::AppSettings;
use mochy_core::link::LinkStateView;
use mochy_core::lyrics::models::Lyrics;
use mochy_core::youtube::models::SongItem;
use std::collections::{HashSet, VecDeque};
use std::rc::Rc;
use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Home,
    Library,
    Search,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PaneTab {
    Queue,
    Lyrics,
}

// a genre opened from a home row has no tile colour to carry over, so it gets the tiles' plain grey
const GENRE_GREY: Color = Color::hex(0x333333);

pub struct Shell {
    pub tab: Tab,
    pub sidebar_open: bool,
    pub pane: Option<PaneTab>,
    pub shuffle: bool,
    pub repeat: bool,
    pub mac: bool,
    // what the custom window buttons asked the window to do, and whether it's maximised or fullscreen
    pub window_request: Option<WindowRequest>,
    pub maximized: bool,
    pub fullscreen: bool,
    // the window is covered or minimised, so nothing on screen needs moving pictures
    hidden: bool,
    // background restriction is active so decorative animations and decoders rest until the window is back
    restricted: bool,
    // a track changed while hidden or restricted, so lyrics and animated covers load when the window comes back
    bg_media_pending: bool,
    // gpu texture ids retired while the renderer was not in scope
    retired_images: Vec<crate::gfx::ImageId>,
    // the pane's tab while it slides shut, so its content doesn't vanish halfway out
    shown_pane: PaneTab,
    // the song playing (or loading), what's queued around it, and where it sits in that queue
    current: Option<SongItem>,
    queue: Vec<SongItem>,
    index: usize,
    lyrics: LyricsState,
    pub player: Player,
    // the last playback error already shown, so the same one isn't raised every frame
    reported: Option<String>,
    // stream requests, the song queued for crossfade, and autoplay's radio
    pub(crate) play: PlayQueue,
    // a popup over everything (a song that couldn't play, an update), the copy it fades out with, and the song it's about
    pub(crate) alert: Option<Alert>,
    alert_shown: Option<Alert>,
    alert_song: Option<usize>,
    // discord and the scrobble sites
    pub(crate) integrations: Integrations,
    pub(crate) update: update::UpdateState,
    pub(crate) profiles: profiles::ProfilesUi,
    pub(crate) modules: settings_modules::ModulesUi,
    // the lyrics source people picked for this song (none is automatic), and which sources have lyrics for it
    pub(crate) lyrics_source: Option<LyricsProvider>,
    pub(crate) lyrics_found: Option<(String, Vec<(LyricsProvider, i32)>)>,
    lyrics_scanning: bool,
    // the lyrics source picker, the button it opened from, and that button kept while the picker fades out
    lyrics_menu: Option<Id>,
    lyrics_menu_shown: Id,
    // replies that need the gpu, kept until the window draws again
    deferred: Vec<Reply>,
    // a message for the toast, and when it first showed
    toast: Option<(String, Option<f32>)>,
    // the full player and the queue over it
    pub full_open: bool,
    pub queue_open: bool,
    // the sheet every menu opens in, what it's about and where it opened from
    pub sheet: sheet::SheetState,
    // cached song about data for the shared song details menu pages
    pub song_about: song_details::SongAboutCache,
    // countdown state for the sleep timer inside the shared menu
    pub sleep_timer: sleep_timer::SleepTimer,
    // container and provider metadata for the playing audio stream and the prefetched next one
    pub stream_meta: Option<crate::backend::StreamMeta>,
    pub queued_stream_meta: Option<crate::backend::StreamMeta>,
    // the phone's sheet for making a playlist or changing one of yours
    pub playlist_form: playlist_form::PlaylistForm,
    // this computer's own queue set aside while the player shows the phone it steers
    pub steer: Option<steer::Steer>,
    // the steered phone's own settings, shown at the top of the settings window
    pub phone_settings: settings_remote::PhoneSettings,
    // the playhead the lyrics follow, smoothed onto the frame clock, and when it was last worked out
    clock: f64,
    clock_at: f32,
    // pins the player's opening to one point, for snapshots of the animation
    pub full_progress: Option<f32>,
    // where the pill was last drawn, which is where the full player grows from
    pill_rect: Option<Rect>,
    // the queue as it was before shuffle, so turning shuffle off puts it back
    unshuffled: Option<Vec<SongItem>>,
    // an album or playlist page open over the tab, its closing copy while shrinking back, and the card rect it grew from
    pub route: Option<CollectionPage>,
    closing_route: Option<CollectionPage>,
    route_from: Option<Rect>,
    pub route_progress: Option<f32>,
    // compiled lazily when the full player or lyrics first open so startup doesn't pay for them
    warp: Option<Rc<RuntimeShader>>,
    pub(crate) lyrics_bloom: Option<Rc<RuntimeShader>>,
    // live animated cover streams (full player + open album/playlist page)
    canvas: Option<crate::canvas::CanvasPlayer>,
    pub(crate) canvas_image: Option<crate::gfx::ImageId>,
    // a small blurred copy of the canvas's newest frame, mirrored to the right of the cover behind the player
    pub(crate) canvas_bg: Option<crate::gfx::ImageId>,
    // live youtube music video synced to the audio playhead and its eased edge colors for the player backdrop
    yt_video: Option<crate::video::YoutubeVideoPlayer>,
    pub(crate) yt_video_image: Option<crate::gfx::ImageId>,
    yt_ambient: player::VideoAmbient,
    col_canvas: Option<crate::canvas::CanvasPlayer>,
    col_canvas_image: Option<crate::gfx::ImageId>,
    wake: Wake,
    // the full player's controls hide after a while of no movement during playback and come back on hover or move
    pub(crate) fp_last_pointer: Option<(f32, f32)>,
    pub(crate) fp_controls_at: f32,
    // decoded covers waiting to upload to the gpu, dripped a few per frame so bursts never hitch
    pending_images: VecDeque<(String, Option<Pixels>)>,
    // shared settings, storage stats, mochy link state, and remote popover
    pub settings: AppSettings,
    pub storage: StorageStats,
    pub link_state: Option<LinkStateView>,
    pub remote_open: bool,
    pub(crate) settings_ui: settings::SettingsUi,
    pub(crate) onboarding: onboarding::OnboardingUi,
    settings_loaded: bool,
    library_empty: Option<bool>,
    liked_ids: HashSet<String>,
    mirror_pushed_at: f32,
    mirror_sig: u64,
    home: Home,
    library: LibraryPage,
    pub(crate) search: SearchPage,
    // the search field takes the keyboard the next time the search page draws
    focus_search: bool,
    // an artist's page over the tab (albums open over it), its closing copy, where it grew from, and its moving banner
    pub(crate) artist: Option<ArtistView>,
    closing_artist: Option<ArtistView>,
    artist_from: Option<Rect>,
    artist_canvas: Option<crate::canvas::CanvasPlayer>,
    artist_canvas_image: Option<crate::gfx::ImageId>,
    artist_banner_visible: bool,
    backend: Backend,
    images: Images,
    #[cfg(target_os = "linux")]
    mpris: MprisState,
}

#[cfg(target_os = "linux")]
#[derive(Default)]
struct MprisState {
    service: Option<crate::mpris::MprisService>,
    seek_seq: u64,
    seek_hold: Option<(f64, std::time::Instant)>,
    last_sent: Option<crate::mpris::MprisSnapshot>,
}

pub(crate) enum LyricsState {
    Nothing,
    Finding,
    Found(Lyrics),
    Missing,
}

// the stylesheet's breakpoints, worked out for this window size
pub(crate) struct Metrics {
    pub width: f32,
    pub height: f32,
    pub pane_w: f32,
    // wide windows push the page over for the pane, and below 860 it slides over the page with a scrim
    pub pane_beside: bool,
    pub gutter: f32,
    pub np_text: f32,
    pub compact: bool,
    pub corner_top: f32,
    // below 560 the rail stays away whatever the toggle says
    pub rail_allowed: bool,
}

impl Metrics {
    fn new(width: f32, height: f32, mac: bool) -> Self {
        let pane_beside = width > 860.0;
        let pane_w = match width {
            w if w <= 860.0 => 336.0f32.min(w * 0.88),
            w if w <= 1120.0 => 296.0,
            _ => RIGHT_PANE_W,
        };
        Self {
            width,
            height,
            pane_w,
            pane_beside,
            gutter: if width <= 1120.0 { 24.0 } else { GUTTER },
            np_text: match width {
                w if w <= 760.0 => 88.0,
                w if w <= 1120.0 => 118.0,
                _ => 150.0,
            },
            compact: width <= 760.0,
            // on the mac the finder-style unified toolbar traffic lights sit in the corner, so nav starts cleanly under them
            corner_top: if mac { 52.0 } else { 12.0 },
            rail_allowed: width >= 560.0,
        }
    }
}

impl Shell {
    pub fn new(gpu: &Gpu, renderer: &mut Renderer, wake: Wake) -> Result<Self, String> {
        let backend = Backend::start(wake.clone())?;
        backend.home();
        backend.library();
        Ok(Self {
            tab: Tab::Home,
            sidebar_open: false,
            pane: None,
            shuffle: false,
            repeat: false,
            mac: cfg!(target_os = "macos"),
            window_request: None,
            maximized: false,
            fullscreen: false,
            hidden: false,
            restricted: false,
            bg_media_pending: false,
            retired_images: Vec::new(),
            shown_pane: PaneTab::Lyrics,
            current: None,
            queue: Vec::new(),
            index: 0,
            lyrics: LyricsState::Nothing,
            player: Player::new(),
            reported: None,
            play: PlayQueue::default(),
            alert: None,
            alert_shown: None,
            alert_song: None,
            integrations: Integrations::default(),
            update: update::UpdateState::default(),
            modules: settings_modules::ModulesUi::default(),
            profiles: {
                let mut p = profiles::ProfilesUi::default();
                p.load();
                p
            },
            lyrics_source: None,
            lyrics_found: None,
            lyrics_scanning: false,
            lyrics_menu: None,
            lyrics_menu_shown: id("fp-lyrics-src"),
            deferred: Vec::new(),
            toast: None,
            full_open: false,
            queue_open: false,
            sheet: sheet::SheetState::default(),
            song_about: song_details::SongAboutCache::default(),
            sleep_timer: sleep_timer::SleepTimer::default(),
            stream_meta: None,
            queued_stream_meta: None,
            playlist_form: playlist_form::PlaylistForm::default(),
            steer: None,
            phone_settings: settings_remote::PhoneSettings::default(),
            clock: 0.0,
            clock_at: 0.0,
            full_progress: None,
            pill_rect: None,
            unshuffled: None,
            route: None,
            closing_route: None,
            route_from: None,
            route_progress: None,
            warp: None,
            lyrics_bloom: None,
            canvas: None,
            canvas_image: None,
            canvas_bg: None,
            yt_video: None,
            yt_video_image: None,
            yt_ambient: player::VideoAmbient::default(),
            col_canvas: None,
            col_canvas_image: None,
            wake,
            fp_last_pointer: None,
            fp_controls_at: 0.0,
            pending_images: VecDeque::new(),
            settings: AppSettings::default(),
            storage: StorageStats::default(),
            link_state: None,
            remote_open: false,
            settings_ui: settings::SettingsUi::default(),
            onboarding: onboarding::OnboardingUi::default(),
            settings_loaded: false,
            library_empty: None,
            liked_ids: HashSet::new(),
            mirror_pushed_at: -10.0,
            mirror_sig: 0,
            home: Home::new(gpu, renderer)?,
            library: LibraryPage::new(),
            search: SearchPage::default(),
            focus_search: false,
            artist: None,
            closing_artist: None,
            artist_from: None,
            artist_canvas: None,
            artist_canvas_image: None,
            artist_banner_visible: true,
            backend,
            images: Images::default(),
            #[cfg(target_os = "linux")]
            mpris: MprisState::default(),
        })
    }

    pub fn open_settings(&mut self, cat: Option<&str>, sub: Option<&str>) {
        let target = cat.and_then(settings_prefs::Category::from_str).unwrap_or(self.settings_ui.category);
        self.settings_ui.open_at(target, &self.backend);
        self.phone_settings.reopened();
        if let Some(s) = sub {
            match (target, s) {
                (settings_prefs::Category::AudioLab, "eq") => self.settings_ui.audio_lab_sub = Some("eq"),
                (settings_prefs::Category::AudioLab, "quality") => self.settings_ui.audio_lab_sub = Some("quality"),
                (settings_prefs::Category::Devices, "add") => {
                    self.settings_ui.devices.sub = devices::DevicesSub::Add;
                    self.backend.link_open_pairing();
                }
                _ => {}
            }
        }
    }

    pub fn launch_onboarding(&mut self) {
        self.onboarding.launch(&self.settings);
    }

    pub fn open_onboarding(&mut self, step: Option<&str>, modal: Option<&str>) {
        let s = step.and_then(onboarding::Step::from_str).unwrap_or(onboarding::Step::Splash);
        let m = modal.and_then(onboarding::PhoneModal::from_str).unwrap_or(onboarding::PhoneModal::Closed);
        self.onboarding.launch_at(s, m, &self.settings);
    }

    fn maybe_auto_launch_onboarding(&mut self) {
        if self.onboarding.auto_checked || self.onboarding.open || !self.settings_loaded {
            return;
        }
        let Some(empty) = self.library_empty else { return };
        self.onboarding.auto_checked = true;
        if empty && !settings_prefs::onboarding_completed(&self.settings) {
            self.onboarding.launch(&self.settings);
        }
    }

    pub(crate) fn apply_settings(&mut self) {
        self.player.set_eq(settings_prefs::build_eq_settings(&self.settings));
        self.player.set_crossfade(settings_prefs::crossfade_secs(&self.settings));
    }

    pub(crate) fn current_liked(&self) -> bool {
        if let Some(remote) = self.steered() {
            return remote.liked;
        }
        self.current.as_ref().is_some_and(|s| self.liked_ids.contains(&s.id))
    }

    pub(crate) fn steering_remote_name(&self) -> Option<String> {
        self.link_state.as_ref().and_then(|s| s.remote.as_ref()).map(|r| r.name.clone())
    }

    pub(crate) fn push_player_mirror(&mut self, force: bool) {
        // while the player shows the steered phone, what it shows isn't this computer's to tell anyone
        if self.steer.is_some() {
            return;
        }
        let now = self.clock_at;
        let song_id = self.current.as_ref().map(|s| s.id.as_str()).unwrap_or("");
        let mut sig = (self.playing() as u64) ^ ((self.index as u64) << 2) ^ ((self.queue.len() as u64) << 16) ^ ((self.current_liked() as u64) << 1);
        for b in song_id.bytes() {
            sig = (sig ^ b as u64).wrapping_mul(0x517c_c1b7_2722_0a95);
        }
        let changed = sig != self.mirror_sig;
        let interval = if changed { 0.25 } else if self.playing() { 5.0 } else { 30.0 };
        if force || (now - self.mirror_pushed_at) >= interval {
            self.mirror_sig = sig;
            self.mirror_pushed_at = now;
            self.backend.link_update_player(remote::build_mirror(self));
        }
    }

    // takes in whatever the backend finished since the last frame, capping gpu texture uploads per frame when max_uploads is above 0
    pub fn pump(&mut self, gpu: &Gpu, renderer: &mut Renderer) {
        self.pump_budget(gpu, renderer, 6);
    }

    pub fn pump_all(&mut self, gpu: &Gpu, renderer: &mut Renderer) {
        self.pump_budget(gpu, renderer, usize::MAX);
    }

    fn pump_budget(&mut self, gpu: &Gpu, renderer: &mut Renderer, max_uploads: usize) {
        for id in self.retired_images.drain(..) {
            renderer.remove_image(id);
        }
        self.onboarding.sync_resources(gpu, renderer);
        #[cfg(target_os = "linux")]
        self.poll_mpris();
        // compile the full player's warp and lyrics bloom shaders only once they're actually needed
        if self.warp.is_none() && (self.full_open || self.full_progress.is_some()) {
            if let Ok(shader) = renderer.shader(gpu, include_str!("../shaders/warp.agsl")) {
                self.warp = Some(shader);
            }
        }
        if self.lyrics_bloom.is_none() && (self.full_open || self.full_progress.is_some() || self.pane == Some(PaneTab::Lyrics)) {
            if let Ok(shader) = renderer.shader(gpu, include_str!("../shaders/lyrics_bloom.agsl")) {
                self.lyrics_bloom = Some(shader);
            }
        }
        let mut replies: Vec<Reply> = std::mem::take(&mut self.deferred);
        replies.extend(self.backend.replies());
        for reply in replies {
            match reply {
                Reply::Canvas { song_id, clip } => {
                    if self.current.as_ref().is_some_and(|s| s.id == song_id) && settings_prefs::animated_covers_enabled(&self.settings) {
                        if let Some(old) = self.canvas.take() {
                            old.dispose(renderer);
                            self.canvas_image = None;
                            self.canvas_bg = None;
                        }
                        if let Some(path) = clip {
                            let hq = settings_prefs::canvas_high_quality(&self.settings);
                            self.canvas = Some(crate::canvas::CanvasPlayer::start(song_id, path, hq, self.wake.clone()));
                        }
                    }
                }
                Reply::CollectionCanvas { key, clip } => {
                    let matches_route = self.route.as_ref().is_some_and(|p| format!("{:?}", p.opened.id) == key);
                    if matches_route && settings_prefs::animated_covers_enabled(&self.settings) {
                        if let Some(old) = self.col_canvas.take() {
                            old.dispose(renderer);
                            self.col_canvas_image = None;
                        }
                        if let Some(path) = clip {
                            let hq = settings_prefs::canvas_high_quality(&self.settings);
                            self.col_canvas = Some(crate::canvas::CanvasPlayer::start(key, path, hq, self.wake.clone()));
                        }
                    }
                }
                Reply::ArtistClip { id, clip } => {
                    if self.artist.as_ref().is_some_and(|a| a.id == id) && settings_prefs::animated_covers_enabled(&self.settings) {
                        if let Some(old) = self.artist_canvas.take() {
                            old.dispose(renderer);
                        }
                        self.artist_canvas_image = None;
                        if let Some(path) = clip {
                            let (bw, bh) = if settings_prefs::canvas_high_quality(&self.settings) { crate::canvas::BANNER_HQ } else { crate::canvas::BANNER_LQ };
                            self.artist_canvas = Some(crate::canvas::CanvasPlayer::start_sized(id, path, bw, bh, self.wake.clone()));
                        }
                    }
                }
                Reply::VideoStream { song_id, stream } => {
                    if self.current.as_ref().is_some_and(|s| s.id == song_id) && settings_prefs::yt_video_enabled(&self.settings) {
                        if let Some(old) = self.yt_video.take() {
                            old.dispose(renderer);
                            self.yt_video_image = None;
                        }
                        self.yt_ambient.reset();
                        if let Some(info) = stream {
                            let hq = settings_prefs::canvas_high_quality(&self.settings);
                            self.yt_video = Some(crate::video::YoutubeVideoPlayer::start(song_id, info, hq, self.wake.clone()));
                        }
                    }
                }
                other => self.take_reply(other),
            }
        }
        // the artist's banner moves only while their page and hero are on screen
        let artist_showing = settings_prefs::animated_covers_enabled(&self.settings)
            && self.artist.as_ref().is_some_and(|a| self.artist_canvas.as_ref().is_some_and(|c| c.song_id() == a.id));
        if !artist_showing {
            if let Some(old) = self.artist_canvas.take() {
                old.dispose(renderer);
                self.artist_canvas_image = None;
            }
        } else if let Some(c) = self.artist_canvas.as_mut() {
            let visible = !self.hidden && !self.restricted && !self.full_open && self.route.is_none() && self.artist_banner_visible;
            c.set_visible(visible);
            if visible {
                self.artist_canvas_image = c.upload(gpu, renderer);
            }
        }
        let mut uploaded = 0;
        while uploaded < max_uploads {
            let Some((key, pixels)) = self.pending_images.pop_front() else { break };
            self.images.accept(gpu, renderer, key, pixels);
            uploaded += 1;
        }
        // manage synced youtube music video playback and edge color adaptation when enabled in the player menu
        let yt_pos = self.position();
        let yt_paused = !self.playing();
        let want_yt = settings_prefs::yt_video_enabled(&self.settings)
            && self.current.as_ref().is_some_and(|s| self.yt_video.as_ref().is_some_and(|v| v.song_id() == s.id));
        if !want_yt {
            if let Some(old) = self.yt_video.take() {
                old.dispose(renderer);
                self.yt_video_image = None;
                self.yt_ambient.reset();
            }
        } else if let Some(yt) = self.yt_video.as_mut() {
            let showing = (self.full_open || self.full_progress.is_some()) && !self.hidden && !self.restricted;
            yt.sync_clock(yt_pos, yt_paused);
            yt.set_visible(showing);
            if showing {
                self.yt_video_image = yt.upload(gpu, renderer);
                if let Some(edges) = yt.take_edges() {
                    self.yt_ambient.follow(edges, self.clock_at);
                }
            }
        }
        // stop animated cover if disabled or song changed, otherwise upload its newest decoded frame in place
        let want_canvas = settings_prefs::animated_covers_enabled(&self.settings)
            && self.current.as_ref().is_some_and(|s| self.canvas.as_ref().is_some_and(|c| c.song_id() == s.id));
        if !want_canvas {
            if let Some(old) = self.canvas.take() {
                old.dispose(renderer);
                self.canvas_image = None;
                self.canvas_bg = None;
            }
        } else if let Some(canvas) = self.canvas.as_mut() {
            // rest the animated cover while a youtube video is actively drawing frames over it
            let showing = (self.full_open || self.full_progress.is_some()) && !self.hidden && !self.restricted && self.yt_video_image.is_none();
            let behind = settings_prefs::canvas_background_enabled(&self.settings);
            canvas.set_visible(showing);
            canvas.set_background(showing && behind);
            if showing {
                self.canvas_image = canvas.upload(gpu, renderer);
                self.canvas_bg = if behind { canvas.upload_bg(gpu, renderer) } else { None };
            }
        }
        // manage the album/playlist page's animated canvas lifecycle (auto-stops when leaving the page)
        let want_col_canvas = settings_prefs::animated_covers_enabled(&self.settings)
            && !self.full_open
            && self.route.as_ref().is_some_and(|r| self.col_canvas.as_ref().is_some_and(|c| c.song_id() == format!("{:?}", r.opened.id)));
        if !want_col_canvas {
            if let Some(old) = self.col_canvas.take() {
                old.dispose(renderer);
                self.col_canvas_image = None;
            }
        } else if let Some(c) = self.col_canvas.as_mut() {
            let visible = !self.hidden && !self.restricted;
            c.set_visible(visible);
            if visible {
                self.col_canvas_image = c.upload(gpu, renderer);
            }
        }
        self.take_side_replies();
    }

    // one answer from the backend that doesn't need the gpu, the ones that do wait for the next drawn frame
    fn take_reply(&mut self, reply: Reply) {
        match reply {
            Reply::Home(Ok(page)) => {
                self.home.set_feed(Feed::Ready(page));
                // asked for once the feed is in, so the settings are known by then
                self.backend.recommend(self.settings.hide_explicit);
            }
            Reply::Recommended(kind, rows) => self.home.set_recommended(kind, rows),
            Reply::ArtistVideos { live, music } => self.home.set_artist_videos(live, music),
            Reply::Home(Err(e)) => {
                eprintln!("home feed failed: {e}");
                self.home.set_feed(Feed::Failed);
            }
            Reply::Image { key, pixels } => {
                // drop decoded bitmaps that land while hidden so pending images never pile up in ram
                if !self.hidden {
                    while self.pending_images.len() >= 64 {
                        self.pending_images.pop_front();
                    }
                    self.pending_images.push_back((key, pixels));
                }
            }
            Reply::Lyrics { song_id, lyrics, picked } => {
                if self.current.as_ref().is_some_and(|s| s.id == song_id) {
                    self.lyrics = lyrics.map_or(LyricsState::Missing, LyricsState::Found);
                    self.lyrics_source = picked;
                }
            }
            Reply::LyricsScan { song_id, found } => {
                self.lyrics_scanning = false;
                self.lyrics_found = Some((song_id, found));
            }
            Reply::Stream { song_id, result } => self.accept_stream(song_id, result),
            Reply::Next { song_id, result } => self.accept_next(song_id, result),
            Reply::More { seed, result } => self.accept_more(seed, result),
            Reply::Collection { id, result } => {
                sheet::collection_arrived(self, &id, result.as_ref().ok().map(|c| c.songs.clone()));
                if let Some(page) = self.route.as_mut().filter(|p| p.opened.id == id) {
                    if let Ok(col_data) = &result {
                        if settings_prefs::animated_covers_enabled(&self.settings) {
                            let key = format!("{:?}", id);
                            let is_album = matches!(id, CollectionId::Album(_));
                            let first = col_data.songs.first().cloned();
                            let hq = settings_prefs::canvas_high_quality(&self.settings);
                            self.backend.collection_canvas(key, col_data.title.clone(), col_data.subtitle.clone(), is_album, first, hq);
                        }
                    }
                    page.loaded = Some(result);
                }
            }
            Reply::Settings(s) => {
                self.settings = s;
                self.settings_ui.devices.device_name_synced = false;
                self.apply_settings();
                self.maybe_check_update();
            }
            Reply::Storage(stats) => self.storage = stats,
            Reply::PickedPicture(path) => self.playlist_form.picked(path),
            Reply::Toast(msg) => {
                self.modules.adding = false;
                self.toast(msg);
            }
            Reply::Integration(news) => settings_integrations::accept(self, news),
            Reply::Update(news) => self.accept_update(news),
            Reply::Profiles(news) => self.accept_profiles(news),
            Reply::Modules(list) => {
                self.modules.adding = false;
                self.modules.list = list;
            }
            Reply::Search { query, filter, result } => self.search.accept(query, filter, result),
            Reply::SearchMore { query, filter, result } => self.search.accept_more(query, filter, result),
            Reply::SearchSuggestions { query, suggestions } => self.search.accept_suggestions(query, suggestions),
            Reply::Moods(result) => self.search.moods = Some(result),
            Reply::Category { browse_id, result } => self.search.accept_category(browse_id, result),
            Reply::Artist { id, result } => {
                sheet::artist_arrived(self, &id, result.as_ref().ok().map(|d| crate::pages::artist::artist_songs(&d.page)));
                if let Some(view) = self.artist.as_mut().filter(|a| a.id == id) {
                    if let Ok(data) = &result {
                        view.name = data.page.artist.title.clone();
                    }
                    view.loaded = Some(result);
                    let already_playing = self.artist_canvas.as_ref().is_some_and(|c| c.song_id() == id);
                    if !already_playing {
                        if let (Some(url), true) = (view.video().map(str::to_string), settings_prefs::animated_covers_enabled(&self.settings)) {
                            self.backend.artist_clip(&id, &url, settings_prefs::canvas_high_quality(&self.settings));
                        }
                    }
                }
            }
            Reply::ArtistEditorial { id, apple } => {
                if let Some(view) = self.artist.as_mut().filter(|a| a.id == id) {
                    if apple.is_some() {
                        view.apple = apple;
                    }
                    let already_playing = self.artist_canvas.as_ref().is_some_and(|c| c.song_id() == id);
                    if !already_playing {
                        if let (Some(url), true) = (view.video().map(str::to_string), settings_prefs::animated_covers_enabled(&self.settings)) {
                            self.backend.artist_clip(&id, &url, settings_prefs::canvas_high_quality(&self.settings));
                        }
                    }
                }
            }
            Reply::SongAbout { song_id, about } => self.song_about.accept(&song_id, about),
            gpu @ (Reply::Canvas { .. } | Reply::CollectionCanvas { .. } | Reply::ArtistClip { .. } | Reply::VideoStream { .. }) => {
                // keep only the newest pending gpu reply of each kind while hidden
                self.deferred.retain(|prev| std::mem::discriminant(prev) != std::mem::discriminant(&gpu));
                self.deferred.push(gpu);
            }
        }
    }

    // the library and mochy link come on channels of their own
    fn take_side_replies(&mut self) {
        let library: Vec<LibraryReply> = self.backend.library_replies().collect();
        for reply in library {
            match reply {
                LibraryReply::Snapshot(snapshot) => {
                    self.liked_ids = snapshot.liked_ids.iter().cloned().collect();
                    self.home.set_library(snapshot.clone());
                    self.library.accept(snapshot);
                }
                LibraryReply::CoverError(message) => self.toast(message),
            }
        }
        let link_events: Vec<LinkReply> = self.backend.link_replies().collect();
        for ev in link_events {
            match ev {
                LinkReply::State(state) => {
                    self.link_state = Some(state);
                    steer::follow(self);
                }
                LinkReply::Command(cmd) => remote::handle_command(self, cmd),
                LinkReply::Toast(msg) | LinkReply::RemoteError(msg) => self.toast(msg),
                LinkReply::RemoteSettings(list) => self.phone_settings.arrived(list),
                LinkReply::PairResult(Ok(dev)) => {
                    self.settings_ui.devices.on_paired(dev.name.clone());
                    self.toast(format!("Paired with {}.", dev.name));
                }
                LinkReply::PairResult(Err(err)) => {
                    self.settings_ui.devices.pair_note = Some((err, true));
                }
                LinkReply::PairingResult(Err(err)) => {
                    self.settings_ui.devices.pair_note = Some((err, true));
                }
                LinkReply::PairingResult(Ok(_)) => {}
                LinkReply::SyncResult { result: Ok(msg), .. } => self.toast(msg),
                LinkReply::SyncResult { result: Err(err), .. } => self.toast(err),
            }
        }
    }

    // keeps the music going while the window is hidden, taking the backend's answers and the player's news with nothing drawn
    pub fn background(&mut self, time: f32) {
        #[cfg(target_os = "linux")]
        self.poll_mpris();
        let replies: Vec<Reply> = self.backend.replies().collect();
        for reply in replies {
            self.take_reply(reply);
        }
        self.take_side_replies();
        self.tick_playback(time);
        self.tick_clock(time);
        #[cfg(target_os = "linux")]
        self.sync_mpris();
    }

    // the window was covered, minimised or shown again, and animated covers rest while nobody can see them
    pub fn set_hidden(&mut self, hidden: bool) {
        self.hidden = hidden;
        if hidden {
            self.pause_decoders();
        } else if !self.restricted {
            self.resume_foreground_media();
        }
    }

    pub fn is_hidden(&self) -> bool {
        self.hidden
    }

    pub fn is_restricted(&self) -> bool {
        self.restricted
    }

    pub fn background_restriction(&self) -> bool {
        settings_prefs::background_restriction_enabled(&self.settings)
    }

    pub fn has_cached_images(&self) -> bool {
        self.images.has_ready() || !self.retired_images.is_empty()
    }

    // sweeps expired cover textures and retired video textures while idle
    pub fn sweep_idle(&mut self, renderer: &mut Renderer) -> bool {
        let mut freed = false;
        for id in self.retired_images.drain(..) {
            renderer.remove_image(id);
            freed = true;
        }
        freed |= self.images.sweep(renderer);
        freed
    }

    pub fn set_restricted(&mut self, restricted: bool) {
        self.restricted = restricted;
        if restricted {
            self.pause_decoders();
        } else if !self.hidden {
            self.resume_foreground_media();
        }
    }

    // frees cover textures, video buffers and the japanese dictionary when hidden so background ram stays tiny
    pub fn enter_background(&mut self, renderer: &mut Renderer) {
        self.hidden = true;
        self.restricted = true;
        self.release_video_gpu(renderer);
        self.pending_images.clear();
        self.pending_images.shrink_to_fit();
        self.images.trim_background(renderer);
        romanize::unload_dictionary();
    }

    // trims video decoders, offscreen covers and the dictionary while unfocused so the app stays light behind other windows
    pub fn trim_unfocused(&mut self, renderer: &mut Renderer) {
        self.restricted = true;
        self.release_video_gpu(renderer);
        self.images.trim_offscreen(renderer, Duration::from_secs(5));
        romanize::unload_dictionary();
    }

    fn pause_decoders(&self) {
        for canvas in [self.canvas.as_ref(), self.col_canvas.as_ref(), self.artist_canvas.as_ref()].into_iter().flatten() {
            canvas.set_visible(false);
        }
        if let Some(yt) = self.yt_video.as_ref() {
            yt.set_visible(false);
        }
    }

    fn release_video_gpu(&mut self, renderer: &mut Renderer) {
        for id in self.retired_images.drain(..) {
            renderer.remove_image(id);
        }
        if let Some(c) = self.canvas.as_mut() {
            c.release_gpu(renderer);
        }
        if let Some(c) = self.col_canvas.as_mut() {
            c.release_gpu(renderer);
        }
        if let Some(c) = self.artist_canvas.as_mut() {
            c.release_gpu(renderer);
        }
        if let Some(yt) = self.yt_video.as_mut() {
            yt.release_gpu(renderer);
        }
        self.canvas_image = None;
        self.canvas_bg = None;
        self.col_canvas_image = None;
        self.artist_canvas_image = None;
        self.yt_video_image = None;
    }

    // fetches lyrics and animated media skipped while a track changed in the background
    fn resume_foreground_media(&mut self) {
        if !std::mem::take(&mut self.bg_media_pending) {
            return;
        }
        let Some(song) = self.current.clone() else { return };
        if matches!(self.lyrics, LyricsState::Nothing) {
            self.lyrics = LyricsState::Finding;
            self.backend.lyrics(song.clone(), crate::backend::LyricsPick::Usual);
        }
        let hq = settings_prefs::canvas_high_quality(&self.settings);
        if settings_prefs::animated_covers_enabled(&self.settings) && self.canvas.as_ref().is_none_or(|c| c.song_id() != song.id) {
            self.backend.canvas(song.clone(), hq);
        }
        if settings_prefs::yt_video_enabled(&self.settings) && self.yt_video.as_ref().is_none_or(|v| v.song_id() != song.id) {
            self.backend.video_stream(song, hq);
        }
    }

    // whether hidden window ticks are needed at all, only while there's a song or timer to look after
    pub fn needs_background(&self) -> bool {
        self.current.is_some() || self.play.want_now.is_some() || self.sleep_timer.is_running()
    }

    // how long the event loop can sleep before the next frame, zero for live animations, a timer for slow ticks, none when idle
    pub fn next_wakeup(&self, ui: &Ui, viewport_h: f32, time: f32) -> Option<Duration> {
        if self.restricted {
            // while unfocused with background restriction on, skip decorative animations and tick slowly only when playing
            if self.playing() || self.sleep_timer.is_running() || self.toast.is_some() {
                return Some(Duration::from_secs(1));
            }
            return None;
        }
        let closing_page = self.route_progress.is_none() && (self.closing_route.is_some() || (self.closing_artist.is_some() && self.route.is_none()));
        if self.onboarding.active() || !self.pending_images.is_empty() || self.full_progress.is_some() || closing_page {
            return Some(Duration::ZERO);
        }
        let buffering = self.current.is_some() && (self.player.buffering() || !self.player.has_song()) && self.player.error().is_none();
        if buffering {
            return Some(Duration::ZERO);
        }
        let synced_lyrics = matches!(&self.lyrics, LyricsState::Found(f) if f.is_synced);
        if self.full_open {
            if (self.playing() && !self.queue_open && synced_lyrics) || self.yt_ambient.is_fading(time) {
                return Some(Duration::ZERO);
            }
        } else if self.playing() && self.pane == Some(PaneTab::Lyrics) && synced_lyrics {
            return Some(Duration::ZERO);
        }
        let mut soonest: Option<Duration> = None;
        let mut push = |d: Duration| {
            soonest = Some(match soonest {
                Some(cur) => cur.min(d),
                None => d,
            });
        };
        if self.full_open {
            // the backdrop warp drifts gently over a 48px cover, so 30hz playing and 20hz paused look just as liquid at half the gpu cost
            if self.settings.animated_backgrounds && self.yt_video_image.is_none() {
                push(Duration::from_millis(if self.playing() { 33 } else { 50 }));
            }
            if let Some(left) = player::controls_hide_in(self, time) {
                push(Duration::from_secs_f32(left.max(0.05)));
            }
        }
        if !self.full_open && self.tab == Tab::Home && self.route.is_none() {
            if matches!(self.home.feed, Feed::Loading) {
                return Some(Duration::ZERO);
            }
            let scroll_y = ui.scroll_offset(id("home"));
            if self.home.hero.is_animating(scroll_y, viewport_h) {
                return Some(Duration::ZERO);
            }
            if let Some(secs) = self.home.hero.next_auto_turn(scroll_y, viewport_h, time) {
                push(Duration::from_secs_f32(secs.max(0.05)));
            }
        }
        if self.playing() {
            // a 2px progress line moves less than a pixel every 250ms, so 4hz looks identical and keeps idle gpu near zero
            push(Duration::from_millis(250));
        }
        if !self.full_open && ui.has_focus() {
            push(Duration::from_millis(500));
        }
        if !self.full_open && self.remote_open && self.link_state.as_ref().and_then(|s| s.remote.as_ref()).is_some_and(|r| r.playing) {
            push(Duration::from_millis(500));
        }
        if self.sleep_timer.is_running() {
            push(Duration::from_millis(500));
        }
        if let Some((_, shown)) = &self.toast {
            match shown {
                Some(since) => {
                    let left = (6.05 - (time - *since)).max(0.0);
                    push(Duration::from_secs_f32(left));
                }
                None => return Some(Duration::ZERO),
            }
        }
        soonest
    }

    // true while something the screen needs is still on its way, like the feed or covers it asked for
    pub fn waiting(&self) -> bool {
        matches!(self.home.feed, Feed::Loading) || self.images.loading() > 0 || !self.pending_images.is_empty() || matches!(self.lyrics, LyricsState::Finding)
    }

    pub fn open_menu_for_current(&mut self) {
        if let Some(song) = self.current.clone() {
            sheet::open(self, sheet::Target::Song { song, playlist: None, queued: None }, id("fp-more"), None);
        }
    }

    pub fn fake_word_timing(&mut self) {
        lyrics::fake_word_timing(&mut self.lyrics);
    }

    pub fn feed_ready(&self) -> bool {
        matches!(self.home.feed, Feed::Ready(_))
    }

    pub fn set_hero(&mut self, index: usize, time: f32) {
        self.home.hero.go_to(index, time);
    }

    pub fn end_frame(&mut self, renderer: &mut Renderer) {
        self.images.end_frame(renderer);
        // picked up from the next frame, so a change in settings shows right away
        renderer.blur_quality = settings_prefs::blur_quality(&self.settings);
    }

    // what pill.rs and pane.rs ask for covers through
    pub(crate) fn covers(&mut self, scale: f32) -> Covers<'_> {
        Covers::new(&mut self.images, &self.backend, scale)
    }

    // opens an album or playlist page over the current tab, morphing smoothly out of the clicked card's rect
    pub fn open(&mut self, opened: Opened, from: Option<Rect>) {
        self.backend.collection(opened.id.clone());
        self.closing_route = None;
        self.route_from = from;
        self.route = Some(CollectionPage::new(opened));
    }

    // an artist's page over whatever tab is showing, and an album page open on top of it goes away first
    pub(crate) fn open_artist(&mut self, id: String, name: String, from: Option<Rect>) {
        if id.trim().is_empty() {
            self.toast("This artist doesn't have a page on YouTube Music.".into());
            return;
        }
        self.close_route();
        self.full_open = false;
        self.backend.artist(&id);
        if !name.trim().is_empty() {
            self.backend.artist_editorial(&id, &name);
        }
        self.closing_artist = None;
        self.artist_from = from;
        self.artist = Some(ArtistView::new(id, name));
    }

    pub(crate) fn close_artist(&mut self) {
        if let Some(view) = self.artist.take() {
            self.closing_artist = Some(view);
        }
    }

    // what someone asked for on a page, a song to play, an album to open, an artist or a song's menu
    fn follow(&mut self, picks: Picks, ui: &Ui, from: Option<Rect>) {
        if let Some(song) = picks.picked {
            self.pick(song);
        }
        if let Some(opened) = picks.opened {
            self.open(opened, from);
        }
        if let Some((id, name)) = picks.artist {
            self.open_artist(id, name, from);
        }
        if let Some((browse_id, params, title)) = picks.category {
            self.open_category(browse_id, params, title);
        }
        if let Some(item) = picks.menu {
            sheet::open_item(self, item, id("pointer-menu"), ui.input.pointer);
        }
    }

    pub fn close_route(&mut self) {
        if let Some(page) = self.route.take() {
            self.closing_route = Some(page);
        }
    }

    // the first album or playlist on the home page, for snapshots of that page
    pub fn open_first(&mut self) -> bool {
        let Feed::Ready(page) = &self.home.feed else { return false };
        let first = page.sections.iter().flat_map(|s| s.items.iter()).find_map(crate::pages::opens);
        match first {
            Some(opened) => {
                self.open(opened, None);
                true
            }
            None => false,
        }
    }

    // plays the open album or playlist from its first song, for snapshots when the home page has no songs of its own
    pub fn play_route(&mut self) -> bool {
        let songs = self.route.as_ref().map(|r| r.songs().to_vec()).unwrap_or_default();
        if songs.is_empty() {
            return false;
        }
        self.play_list(songs, 0);
        true
    }

    // a genre row's header on home opens that genre the way its tile in search does
    fn open_category(&mut self, browse_id: String, params: Option<String>, title: String) {
        self.tab = Tab::Search;
        self.close_route();
        self.close_artist();
        self.backend.category(&browse_id, params.as_deref());
        self.search.category = Some(crate::pages::search::Category { title, color: GENRE_GREY, browse_id, items: None });
    }

    pub fn route_waiting(&self) -> bool {
        self.route.as_ref().is_some_and(|r| r.loaded.is_none()) || self.artist.as_ref().is_some_and(|a| a.loaded.is_none()) || self.search.loading
    }

    // snapshots only, types a search so the results page can be looked at
    pub fn snapshot_search(&mut self, query: &str) {
        self.tab = Tab::Search;
        self.search.query = query.to_string();
        self.search.loading = true;
        self.backend.search(query, None, self.settings.hide_explicit);
    }

    // snapshots only, plays the first song the search found
    pub fn snapshot_play_result(&mut self) -> bool {
        let found = match &self.search.results {
            Some(Ok(r)) => r.top.iter().chain(r.sections.iter().flat_map(|s| s.items.iter())).find_map(|i| match i {
                mochy_core::youtube::models::YTItem::Song(s) => Some(s.clone()),
                _ => None,
            }),
            _ => None,
        };
        found.map(|song| self.pick(song)).is_some()
    }

    // snapshots only, opens the first artist the search found
    pub fn snapshot_open_artist(&mut self) -> bool {
        let found = match &self.search.results {
            Some(Ok(r)) => r.top.iter().chain(r.sections.iter().flat_map(|s| s.items.iter())).find_map(|i| match i {
                mochy_core::youtube::models::YTItem::Artist(a) => Some((a.id.clone(), a.title.clone())),
                _ => None,
            }),
            _ => None,
        };
        match found {
            Some((id, name)) => {
                self.open_artist(id, name, None);
                self.route_progress = Some(1.0);
                true
            }
            None => false,
        }
    }

    pub fn frame(&mut self, ui: &mut Ui, scene: &mut Scene, text: &mut TextSystem, time: f32) {
        let m = Metrics::new(scene.width(), scene.height(), self.mac);
        self.tick_playback(time);
        self.tick_clock(time);
        self.handle_clicks(ui);
        if let Some(action) = alert::clicked(self, ui) {
            self.alert_action(action);
        }
        let rail_on = self.sidebar_open && m.rail_allowed;
        let rail = ui.flag(id("rail"), rail_on, if rail_on { 0.5 } else { 0.36 });
        let pane = ui.flag(id("pane"), self.pane.is_some(), if self.pane.is_some() { 0.52 } else { 0.42 });
        if let Some(tab) = self.pane {
            self.shown_pane = tab;
        }
        // the page moves in closer to the edge with the rail away, which is the push people see when it opens
        let content_x = CONTENT_X_RAIL_HIDDEN + (CONTENT_X - CONTENT_X_RAIL_HIDDEN) * rail;
        let pane_space = if m.pane_beside { m.pane_w * pane } else { 0.0 };
        let main = Rect::new(0.0, 0.0, m.width - pane_space, m.height);
        let full = ui.flag(id("full-player"), self.full_open, if self.full_open { player::OPEN_SECS } else { player::CLOSE_SECS });
        let full = self.full_progress.unwrap_or(full);

        scene.background = BG;
        if !self.onboarding.covers_app() {
            // once the player covers everything, nothing under it is drawn at all
            if full < 0.999 {
                scene.push_clip(main, 0.0);
                self.page(ui, scene, text, main, content_x, &m, time);
                scene.pop_clip();
                if rail > 0.001 {
                    rail::sidebar(self, ui, scene, text, &m, rail);
                }
                if m.pane_beside && pane > 0.001 {
                    pane::draw(self, ui, scene, text, &m, pane);
                }
                pill::draw(self, ui, scene, text, main, &m);
                if let Some(r) = ui.rect(id("pill-body")) {
                    self.pill_rect = Some(r);
                }
                rail::corner_nav(self, ui, scene, text, &m);
                if !m.pane_beside && pane > 0.001 {
                    pane::draw(self, ui, scene, text, &m, pane);
                }
            }
            if full > 0.001 {
                let from = self.pill_rect.unwrap_or(Rect::new(main.w * 0.5 - 230.0, 24.0, 460.0, 46.0));
                player::draw(self, ui, scene, text, m.width, m.height, full, from, time);
            }
            sheet::draw(self, ui, scene, text, m.width, m.height, scene.scale());
            playlist_form::draw(self, ui, scene, text, m.width, m.height, scene.scale());
            lyrics_menu::draw(self, ui, scene, text, m.width, m.height);
            remote::draw(self, ui, scene, text, m.width, m.height);
            settings::draw(self, ui, scene, text, m.width, m.height);
        }
        onboarding::draw(self, ui, scene, text, m.width, m.height, time);
        alert::draw(self, ui, scene, text, m.width, m.height);
        toast::draw(self, ui, scene, text, main, time);
        profiles::draw_gate(self, ui, scene, text, m.width, m.height);
        window_controls::draw(self, ui, scene, text, m.width);
        self.push_player_mirror(false);
        #[cfg(target_os = "linux")]
        self.sync_mpris();
    }

    pub(crate) fn note_mpris_seek(&mut self, target: f64) {
        #[cfg(target_os = "linux")]
        {
            self.mpris.seek_seq = self.mpris.seek_seq.wrapping_add(1);
            self.mpris.seek_hold = Some((target, std::time::Instant::now()));
        }
        #[cfg(not(target_os = "linux"))]
        let _ = target;
    }

    pub(crate) fn clear_mpris_seek_hold(&mut self) {
        #[cfg(target_os = "linux")]
        {
            self.mpris.seek_hold = None;
        }
    }

    // keyboard shortcuts, true when one was used
    pub fn shortcut(&mut self, key: &str, cmd: bool, alt: bool) -> bool {
        // nothing behind the who's listening screen answers the keyboard until someone's picked
        if self.profiles.gate {
            return false;
        }
        match (key, cmd, alt) {
            (",", true, false) => {
                if self.settings_ui.open {
                    self.settings_ui.close(&self.backend);
                } else {
                    self.open_settings(None, None);
                }
            }
            ("1", true, false) => self.tab = Tab::Home,
            ("3", true, false) => self.tab = Tab::Library,
            ("f", true, false) => {
                self.tab = Tab::Search;
                self.focus_search = true;
                self.close_route();
                self.close_artist();
            }
            ("b", true, true) => self.sidebar_open = !self.sidebar_open,
            ("l", true, false) => self.toggle_pane(PaneTab::Lyrics),
            (" ", false, false) => self.toggle_play(),
            ("right", true, false) => self.next(),
            ("left", true, false) => self.previous(),
            ("p", true, false) => self.full_open = !self.full_open && self.current.is_some(),
            ("media_play_pause", false, false) => self.toggle_play(),
            ("media_play", false, false) => self.resume_or_retry(),
            ("media_pause", false, false) => self.pause_playback(),
            ("media_stop", false, false) => self.stop_playback(),
            ("media_next", false, false) => self.next(),
            ("media_prev", false, false) => self.previous(),
            ("escape", false, false) => return self.step_back(),
            _ => return false,
        }
        true
    }

    // escape, the mouse's back button and a two finger swipe right step back one layer at a time through settings, a menu, the remote, the queue, the player, then an open page
    fn step_back(&mut self) -> bool {
        if self.onboarding.open {
            if self.onboarding.phone_modal != onboarding::PhoneModal::Closed {
                if self.onboarding.phone_modal == onboarding::PhoneModal::Connect {
                    self.backend.link_close_pairing();
                }
                self.onboarding.phone_modal = onboarding::PhoneModal::Closed;
            } else {
                match self.onboarding.step {
                    onboarding::Step::Welcome => self.onboarding.go(onboarding::Step::Profile, self.clock_at),
                    onboarding::Step::Profile => self.onboarding.go(onboarding::Step::Importer, self.clock_at),
                    onboarding::Step::Importer => self.onboarding.go(onboarding::Step::FirstTime, self.clock_at),
                    _ => self.onboarding.open = false,
                }
            }
        } else if self.settings_ui.open {
            self.settings_ui.close(&self.backend);
        } else if self.playlist_form.is_open() {
            self.playlist_form.close();
        } else if self.sheet.step_back() {
        } else if self.lyrics_menu.is_some() {
            self.lyrics_menu = None;
        } else if self.remote_open {
            self.remote_open = false;
            self.backend.link_remote_watch(false);
        } else if self.queue_open {
            self.queue_open = false;
        } else if self.fullscreen {
            self.window_request = Some(WindowRequest::ExitFullscreen);
        } else if self.full_open {
            self.full_open = false;
        } else if self.route.is_some() {
            self.close_route();
        } else if self.artist.is_some() {
            self.close_artist();
        } else if self.search.category.is_some() && self.tab == Tab::Search {
            self.search.category = None;
        } else if self.library.picker_open() {
            self.library.close_picker();
        } else {
            return false;
        }
        true
    }

    fn handle_clicks(&mut self, ui: &mut Ui) {
        if ui.went_back() {
            self.step_back();
        }
        if ui.clicked(id("nav-home")) || ui.clicked(id("corner-logo")) {
            self.tab = Tab::Home;
            self.close_route();
            self.close_artist();
        }
        if ui.clicked(id("nav-library")) {
            self.tab = Tab::Library;
            self.close_route();
            self.close_artist();
        }
        let library_shortcut = if ui.clicked(id("rail-liked")) {
            Some((2, false))
        } else if ui.clicked(id("rail-new")) {
            Some((1, true))
        } else {
            None
        };
        if let Some((filter, focus_name)) = library_shortcut {
            self.tab = Tab::Library;
            self.close_route();
            self.close_artist();
            self.library.close_picker();
            let _ = self.library.handle(LibraryAction::Filter(filter), &self.backend);
            if focus_name {
                ui.focus(id("lib-new-name"));
            }
        }
        if ui.clicked(id("nav-search")) {
            self.tab = Tab::Search;
            self.focus_search = true;
            self.close_route();
            self.close_artist();
        }
        // the song chip opens the full player, and with nothing playing it just starts playback
        if ui.clicked(id("pill-chip")) {
            if self.current.is_some() {
                self.full_open = true;
            } else {
                self.toggle_play();
            }
        }
        if ui.clicked(id("fp-close")) {
            self.full_open = false;
            self.queue_open = false;
            self.sheet.close();
        }
        if ui.clicked(id("fp-fullscreen")) {
            self.window_request = Some(WindowRequest::ToggleFullscreen);
        }
        if ui.clicked(id("fp-play")) {
            self.toggle_play();
        }
        if ui.clicked(id("fp-prev")) {
            self.previous();
        }
        if ui.clicked(id("fp-next")) {
            self.next();
        }
        if ui.clicked(id("fp-shuffle")) {
            self.set_shuffle(!self.shuffle);
            self.push_player_mirror(true);
        }
        if ui.clicked(id("fp-repeat")) {
            self.repeat = !self.repeat;
            self.push_player_mirror(true);
        }
        if ui.clicked(id("fp-seek")) {
            if let (Some(r), Some((x, _))) = (ui.rect(id("fp-seek")), ui.input.pointer) {
                let at = ((x - r.x) / r.w.max(1.0)).clamp(0.0, 1.0) as f64;
                self.seek(at * self.duration());
            }
        }
        if ui.clicked(id("fp-queue")) {
            self.queue_open = !self.queue_open;
        }
        sheet::clicks(self, ui);
        lyrics_menu::clicks(self, ui);
        window_controls::clicks(self, ui);
        if ui.clicked(id("fpq-shuffle")) {
            self.set_shuffle(!self.shuffle);
        }
        if ui.clicked(id("fpq-repeat")) {
            self.repeat = !self.repeat;
        }
        if let Some(i) = (0..self.queue.len()).find(|i| ui.clicked(id_at("fpq-row", *i))) {
            self.play_queued(i);
        }
        if ui.clicked(id("corner-toggle")) {
            self.sidebar_open = !self.sidebar_open;
        }
        if ui.clicked(id("rail-settings")) {
            self.open_settings(None, None);
        }
        if ui.clicked(id("rail-profile")) {
            self.open_settings(Some("profiles"), None);
        }
        if ui.clicked(id("pill-play")) {
            self.toggle_play();
        }
        if ui.clicked(id("pill-prev")) {
            self.previous();
        }
        if ui.clicked(id("pill-next")) {
            self.next();
        }
        // the progress line along the pill's foot, a click there jumps to that point in the song
        if ui.clicked(id("pill-seek")) {
            if let (Some(r), Some((x, _))) = (ui.rect(id("pill-seek")), ui.input.pointer) {
                let at = ((x - r.x) / r.w.max(1.0)).clamp(0.0, 1.0) as f64;
                self.seek(at * self.duration());
            }
        }
        if let Some(i) = (0..self.queue.len()).find(|i| ui.clicked(id_at("queue-row", *i))) {
            self.play_queued(i);
        }
        if ui.clicked(id("pill-shuffle")) {
            self.set_shuffle(!self.shuffle);
        }
        if ui.clicked(id("pill-repeat")) {
            self.repeat = !self.repeat;
        }
        if ui.clicked(id("pill-queue")) {
            self.toggle_pane(PaneTab::Queue);
        }
        if ui.clicked(id("pill-lyrics")) {
            self.toggle_pane(PaneTab::Lyrics);
        }
        if ui.clicked(id("pane-tab-queue")) {
            self.pane = Some(PaneTab::Queue);
        }
        if ui.clicked(id("pane-tab-lyrics")) {
            self.pane = Some(PaneTab::Lyrics);
        }
        if ui.clicked(id("pane-close")) || ui.clicked(id("pane-scrim")) {
            self.pane = None;
        }
        if ui.clicked(id("home-retry")) {
            self.home.set_feed(Feed::Loading);
            self.backend.home();
        }
    }

    fn toggle_pane(&mut self, tab: PaneTab) {
        self.pane = if self.pane == Some(tab) { None } else { Some(tab) };
    }

    #[allow(clippy::too_many_arguments)]
    fn page(&mut self, ui: &mut Ui, scene: &mut Scene, text: &mut TextSystem, main: Rect, content_x: f32, m: &Metrics, time: f32) {
        // close on back click before reading the route or artist flags so the closing transition starts on this frame
        if self.route.is_some() && ui.clicked(id("collection-back")) {
            self.close_route();
        } else if self.closing_route.is_none() && self.route.is_none() && self.artist.is_some() && ui.clicked(id("artist-back")) {
            self.close_artist();
        }
        let page_state = (self.route.is_some(), self.artist.is_some(), self.search.category.is_some());

        let anim = settings_prefs::animations_enabled(&self.settings);
        let dur = if !anim {
            0.0
        } else if self.route.is_some() {
            0.54
        } else {
            0.40
        };
        let route_open = self.route_progress.unwrap_or_else(|| ui.flag(id("route-open"), self.route.is_some(), dur));
        if route_open <= 0.001 {
            self.closing_route = None;
        }
        let has_route_layer = route_open > 0.001 && (self.route.is_some() || self.closing_route.is_some());

        // draw the underlying tab whenever no collection page covers it (or while the card morph is mid-flight)
        if !has_route_layer || route_open < 0.999 {
            let under_moving = has_route_layer && route_open < 0.999;
            if under_moving {
                let s = 1.0 - 0.024 * route_open;
                scene.push_transform(s, (main.x + main.w * 0.5, main.y + main.h * 0.5), (0.0, 0.0));
            }
            self.base_page(ui, scene, text, main, content_x, m, time);
            if under_moving {
                scene.pop_transform();
                scene.fill(main, 0.0, Color::BLACK.with_alpha(0.55 * route_open));
            }
        }

        if has_route_layer {
            let moving = route_open < 0.999;
            if moving {
                let fallback = Rect::new(main.x + main.w * 0.5 - 90.0, main.y + main.h * 0.5 - 90.0, 180.0, 180.0);
                let from = self.route_from.unwrap_or(fallback);
                let lerp = |a: f32, b: f32| a + (b - a) * route_open;
                let rect = Rect::new(lerp(from.x, main.x), lerp(from.y, main.y), lerp(from.w, main.w), lerp(from.h, main.h));
                let radius = 16.0 * (1.0 - route_open) + 28.0 * (std::f32::consts::PI * route_open).sin();
                let scale = (rect.w / main.w.max(1.0)).max(rect.h / main.h.max(1.0));
                let offset = (rect.x + (rect.w - main.w * scale) * 0.5, rect.y + (rect.h - main.h * scale) * 0.5);
                scene.push_clip(rect, radius);
                scene.push_transform(scale, (0.0, 0.0), offset);
                scene.push_opacity((route_open * 2.8).min(1.0));
            }
            self.collection_page(ui, scene, text, main, content_x, m);
            if moving {
                scene.pop_opacity();
                scene.pop_transform();
                scene.pop_clip();
            }
        }

        // keep redrawing if drawing a page opened or closed a layer after its flag was read
        if (self.route.is_some(), self.artist.is_some(), self.search.category.is_some()) != page_state {
            ui.keep_moving();
        }
    }

    // the tab, or an artist's page grown over it from the card that opened it
    #[allow(clippy::too_many_arguments)]
    fn base_page(&mut self, ui: &mut Ui, scene: &mut Scene, text: &mut TextSystem, main: Rect, content_x: f32, m: &Metrics, time: f32) {
        let anim = settings_prefs::animations_enabled(&self.settings);
        let dur = if !anim { 0.0 } else if self.artist.is_some() { 0.54 } else { 0.40 };
        let open = self.route_progress.filter(|_| self.artist.is_some()).unwrap_or_else(|| ui.flag(id("artist-open"), self.artist.is_some(), dur));
        if open <= 0.001 {
            self.closing_artist = None;
        }
        let layer = open > 0.001 && (self.artist.is_some() || self.closing_artist.is_some());
        if !layer || open < 0.999 {
            let moving = layer;
            if moving {
                scene.push_transform(1.0 - 0.024 * open, (main.x + main.w * 0.5, main.y + main.h * 0.5), (0.0, 0.0));
            }
            self.tab_page(ui, scene, text, main, content_x, m, time);
            if moving {
                scene.pop_transform();
                scene.fill(main, 0.0, Color::BLACK.with_alpha(0.55 * open));
            }
        }
        if !layer {
            return;
        }
        let moving = open < 0.999;
        if moving {
            let fallback = Rect::new(main.x + main.w * 0.5 - 90.0, main.y + main.h * 0.5 - 90.0, 180.0, 180.0);
            let from = self.artist_from.unwrap_or(fallback);
            let lerp = |a: f32, b: f32| a + (b - a) * open;
            let rect = Rect::new(lerp(from.x, main.x), lerp(from.y, main.y), lerp(from.w, main.w), lerp(from.h, main.h));
            let radius = from.w.min(from.h) * 0.5 * (1.0 - open) + 28.0 * (std::f32::consts::PI * open).sin();
            let scale = (rect.w / main.w.max(1.0)).max(rect.h / main.h.max(1.0));
            let offset = (rect.x + (rect.w - main.w * scale) * 0.5, rect.y + (rect.h - main.h * scale) * 0.5);
            scene.push_clip(rect, radius);
            scene.push_transform(scale, (0.0, 0.0), offset);
            scene.push_opacity((open * 2.8).min(1.0));
        }
        self.artist_page(ui, scene, text, main, content_x, m);
        if moving {
            scene.pop_opacity();
            scene.pop_transform();
            scene.pop_clip();
        }
    }

    fn artist_page(&mut self, ui: &mut Ui, scene: &mut Scene, text: &mut TextSystem, main: Rect, content_x: f32, m: &Metrics) {
        let scale = scene.scale();
        let closing = self.artist.is_none();
        let Some(view) = (if closing { self.closing_artist.take() } else { self.artist.take() }) else { return };
        scene.fill(main, 0.0, Color::BLACK);
        let live = self.artist_canvas_image;
        self.artist_banner_visible = ui.scroll_offset(id("artist")) < ArtistView::hero_height(main.h);
        let fade_id = sub(id("artist-canvas-fade"), id(&view.id));
        let fade = ui.flag(fade_id, live.is_some(), if settings_prefs::animations_enabled(&self.settings) { 0.6 } else { 0.0 });
        let clicked_rect = ui.clicked_rect();
        let (action, picks) = {
            let mut covers = Covers::new(&mut self.images, &self.backend, scale);
            let frame = Frame { content_x, gutter: m.gutter, width: main.w };
            let (el, action) = view.view(ui, &mut covers, &frame, main, m.corner_top + 4.0, live, fade);
            ui.render(scene, text, el, main);
            (action, covers.take())
        };
        let songs = view.songs();
        let reload = view.id.clone();
        if closing {
            self.closing_artist = Some(view);
            return;
        }
        self.artist = Some(view);
        match action {
            ArtistAction::None => {}
            ArtistAction::Back => self.close_artist(),
            ArtistAction::Retry => {
                if let Some(a) = self.artist.as_mut() {
                    a.loaded = None;
                }
                self.backend.artist(&reload);
            }
            ArtistAction::Play(list, shuffle) => {
                if list.is_empty() {
                    self.toast("There aren't any songs to play here yet.".into());
                } else {
                    self.play_list(list, 0);
                    if shuffle {
                        self.set_shuffle(true);
                    }
                }
            }
            ArtistAction::Radio => match songs.first().cloned() {
                Some(first) => self.pick(first),
                None => self.toast("There aren't any songs to start a radio from yet.".into()),
            },
            ArtistAction::Open(item) => {
                if let Some(opened) = crate::pages::opens(&item) {
                    self.open(opened, clicked_rect);
                }
            }
        }
        self.follow(picks, ui, clicked_rect);
    }

    // a search made it to a result, so the words are worth keeping in the history
    fn remember_search(&mut self) {
        let q = self.search.query.trim().to_string();
        if q.is_empty() || mochy_core::youtube::search::parse_youtube_url(&q).is_some() {
            return;
        }
        self.settings.recent_searches.retain(|s| !s.eq_ignore_ascii_case(&q));
        self.settings.recent_searches.insert(0, q);
        self.settings.recent_searches.truncate(20);
        self.backend.update_settings(self.settings.clone());
    }

    #[allow(clippy::too_many_arguments)]
    fn tab_page(&mut self, ui: &mut Ui, scene: &mut Scene, text: &mut TextSystem, main: Rect, content_x: f32, m: &Metrics, time: f32) {
        let scale = scene.scale();
        let clicked_rect = ui.clicked_rect().or_else(|| ui.input.pointer.map(|(x, y)| Rect::new(x - 84.0, y - 84.0, 168.0, 168.0)));
        match self.tab {
            Tab::Home => {
                let playing = self.playing();
                match self.home.update_hero(ui, main.h, self.current.as_ref(), playing, time) {
                    HeroAction::Play(song) => self.pick(song),
                    HeroAction::TogglePlay => self.toggle_play(),
                    HeroAction::Open(opened) => self.open(opened, clicked_rect),
                    HeroAction::None => {}
                }
                let cover = self.current.as_ref().map(|s| s.thumbnail.as_str()).or_else(|| self.home.first_cover());
                self.home.backdrop(scene, main, time, cover.and_then(|url| self.images.grid(url)));
                let playing = self.playing();
                let mut covers = Covers::new(&mut self.images, &self.backend, scale);
                let frame = Frame { content_x, gutter: m.gutter, width: main.w };
                let view = self.home.view(ui, &mut covers, &frame, main.h, self.current.as_ref(), playing, time);
                ui.render(scene, text, view, main);
                let picks = covers.take();
                self.follow(picks, ui, clicked_rect);
            }
            Tab::Library => {
                let mut covers = Covers::new(&mut self.images, &self.backend, scale);
                let frame = Frame { content_x, gutter: m.gutter, width: main.w };
                let (view, action) = self.library.view(ui, &mut covers, &frame);
                ui.render(scene, text, view, main);
                let picks = covers.take();
                match action {
                    LibraryAction::Play(songs, i) => self.play_list(songs, i),
                    LibraryAction::Menu(item) => sheet::open_item(self, item, id("pointer-menu"), ui.input.pointer),
                    LibraryAction::NewPlaylist => playlist_form::open_new(self, Vec::new()),
                    other => {
                        if let Some(opened) = self.library.handle(other, &self.backend) {
                            self.open(opened, clicked_rect);
                        }
                    }
                }
                self.follow(picks, ui, clicked_rect);
            }
            Tab::Search => {
                if std::mem::take(&mut self.focus_search) {
                    ui.focus(id(crate::pages::search::FIELD));
                }
                let history = self.settings.recent_searches.clone();
                let hide_explicit = self.settings.hide_explicit;
                let (actions, picks) = {
                    let mut covers = Covers::new(&mut self.images, &self.backend, scale);
                    let frame = Frame { content_x, gutter: m.gutter, width: main.w };
                    let (view, actions) = self.search.view(ui, &mut covers, &frame, &history, self.library.snapshot(), hide_explicit, m.corner_top + 40.0);
                    ui.render(scene, text, view, main);
                    (actions, covers.take())
                };
                for action in actions {
                    match action {
                        SearchAction::Search { query, filter, submit } => {
                            if submit {
                                self.remember_search();
                            }
                            self.backend.search(&query, filter, hide_explicit);
                        }
                        SearchAction::LoadMore { query, filter, token } => self.backend.search_more(&query, filter, &token, hide_explicit),
                        SearchAction::Suggest(q) => self.backend.search_suggestions(&q, hide_explicit),
                        SearchAction::Moods => self.backend.moods(),
                        SearchAction::OpenCategory { browse_id, params, title, color } => {
                            self.backend.category(&browse_id, params.as_deref());
                            self.search.category = Some(crate::pages::search::Category { title, color, browse_id, items: None });
                        }
                        SearchAction::CloseCategory => self.search.category = None,
                        SearchAction::Forget(i) => {
                            if i < self.settings.recent_searches.len() {
                                self.settings.recent_searches.remove(i);
                                self.backend.update_settings(self.settings.clone());
                            }
                        }
                    }
                }
                if picks.any() && self.search.category.is_none() {
                    self.remember_search();
                }
                self.follow(picks, ui, clicked_rect);
            }
        }
        self.home.top_bar(scene, main);
    }

    // an album or playlist page with the cover's own colour fading in behind it, the way the phone's detail pages tint
    fn collection_page(&mut self, ui: &mut Ui, scene: &mut Scene, text: &mut TextSystem, main: Rect, content_x: f32, m: &Metrics) {
        let scale = scene.scale();
        let is_closing = self.route.is_none();
        let Some(mut page) = (if is_closing { self.closing_route.take() } else { self.route.take() }) else { return };
        let target = page.cover().and_then(|url| self.images.theme(url)).unwrap_or(SURFACE);
        let fade = |ui: &mut Ui, part: u64, v: f32| ui.anim(sub(id("collection-theme"), part), v, 0.6, Curve::Ease);
        let theme = Color::rgba(fade(ui, 0, target.r), fade(ui, 1, target.g), fade(ui, 2, target.b), 1.0);
        let playing_id = self.current.as_ref().map(|s| s.id.clone());
        let sounding = self.playing();
        let col_canvas = self.col_canvas_image;
        let col_key = format!("{:?}", page.opened.id);
        let col_canvas_fade = ui.flag(sub(id("col-canvas-fade"), id(&col_key)), col_canvas.is_some(), if settings_prefs::animations_enabled(&self.settings) { 0.45 } else { 0.0 });
        // your own playlist's songs can be dragged into a new order, and a drop is saved by song id
        page.editable = matches!(&page.opened.id, CollectionId::Playlist(pid) if sheet::is_yours(self, pid));
        let (drag, moved) = page.reorder(ui);
        if let (Some((song_id, onto)), CollectionId::Playlist(pid)) = (moved, &page.opened.id) {
            self.backend.playlist(PlaylistEdit::Move { playlist_id: pid.clone(), song_id, onto });
        }
        let action = {
            let mut covers = Covers::new(&mut self.images, &self.backend, scale);
            page.backdrop(scene, &mut covers, main, theme, col_canvas, col_canvas_fade);
            let (view, action) = page.view(ui, &mut covers, main, m.corner_top + 4.0, playing_id.as_deref(), sounding, &drag);
            ui.render(scene, text, view, main);
            page.top_fade(scene, main, theme);
            action
        };
        let songs = page.songs().to_vec();
        let reload = page.opened.id.clone();
        if is_closing {
            self.closing_route = Some(page);
            return;
        }
        self.route = Some(page);
        match action {
            Action::None => {}
            Action::Back => self.close_route(),
            Action::Retry => {
                if let Some(r) = self.route.as_mut() {
                    r.loaded = None;
                }
                self.backend.collection(reload);
            }
            Action::Play(i) => self.play_list(songs, i),
            Action::Shuffle => {
                self.play_list(songs, 0);
                self.set_shuffle(true);
            }
            Action::Menu(i, at_pointer) => {
                if let Some(song) = songs.get(i).cloned() {
                    sheet::open_listed(self, song, &reload, id_at("collection-more", i), if at_pointer { ui.input.pointer } else { None });
                }
            }
        }
        self.home.top_bar(scene, main);
        // the back button goes on after the frosted bar, which would otherwise blur it away
        let back_x = (content_x + 20.0).max(72.0);
        if let Some(page) = self.route.as_ref() {
            let back = page.back_button(ui, back_x, m.corner_top + 4.0);
            ui.render(scene, text, div().w_full().h_full().child(back), main);
        }
    }
}

#[cfg(target_os = "linux")]
impl Shell {
    pub fn start_mpris(&mut self) {
        self.mpris.service = Some(crate::mpris::MprisService::start(self.wake.clone()));
        self.sync_mpris();
    }

    pub(crate) fn poll_mpris(&mut self) {
        let cmds: Vec<crate::mpris::MprisCommand> = match self.mpris.service.as_mut() {
            Some(service) => service.poll_commands().collect(),
            None => return,
        };
        for cmd in cmds {
            match cmd {
                crate::mpris::MprisCommand::Raise => {
                    self.window_request = Some(WindowRequest::Raise);
                }
                crate::mpris::MprisCommand::Quit => {
                    self.window_request = Some(WindowRequest::Close);
                }
                other if self.profiles.gate => {
                    let _ = other;
                }
                crate::mpris::MprisCommand::Play => self.resume_or_retry(),
                crate::mpris::MprisCommand::Pause => self.pause_playback(),
                crate::mpris::MprisCommand::PlayPause => self.toggle_play(),
                crate::mpris::MprisCommand::Stop => self.stop_playback(),
                crate::mpris::MprisCommand::Next => self.next(),
                crate::mpris::MprisCommand::Previous => self.previous(),
                crate::mpris::MprisCommand::SeekOffset(offset) => {
                    let dur = self.player.duration();
                    let target = self.current_mpris_position() + offset;
                    if dur > 0.0 && target >= dur {
                        self.next();
                    } else {
                        self.seek(target.max(0.0));
                    }
                }
                crate::mpris::MprisCommand::SeekTo(pos) => self.seek(pos),
                crate::mpris::MprisCommand::SetLoop(mode) => {
                    self.repeat = mode == crate::mpris::MprisLoop::Track;
                    self.push_player_mirror(true);
                }
                crate::mpris::MprisCommand::SetShuffle(on) => {
                    self.set_shuffle(on);
                    self.push_player_mirror(true);
                }
                crate::mpris::MprisCommand::SetVolume(vol) => {
                    self.player.set_volume(vol.clamp(0.0, 1.0) as f32);
                }
            }
        }
    }

    fn current_mpris_position(&self) -> f64 {
        self.mpris
            .seek_hold
            .map(|(target, _)| target)
            .unwrap_or_else(|| self.player.position().max(0.0))
    }

    pub(crate) fn sync_mpris(&mut self) {
        if self.mpris.service.is_none() {
            return;
        }
        let now = std::time::Instant::now();
        let snapshot = self.build_mpris_snapshot(now);
        if should_publish_mpris(self.mpris.last_sent.as_ref(), &snapshot, now) {
            self.mpris.last_sent = Some(snapshot.clone());
            if let Some(service) = &self.mpris.service {
                service.publish(snapshot);
            }
        }
    }

    fn resolve_mpris_position(
        &mut self,
        song_id: Option<&str>,
        playback: crate::mpris::MprisPlayback,
        now: std::time::Instant,
    ) -> f64 {
        let prev_id = self
            .mpris
            .last_sent
            .as_ref()
            .and_then(|s| s.track.as_ref())
            .map(|t| t.id.as_str());
        if song_id != prev_id {
            self.mpris.seek_hold = None;
        }
        if playback == crate::mpris::MprisPlayback::Stopped && song_id.is_none() {
            self.mpris.seek_hold = None;
            return 0.0;
        }
        let actual = self.player.position().max(0.0);
        if let Some((target, at)) = self.mpris.seek_hold {
            if (actual - target).abs() <= 1.2 || at.elapsed() > Duration::from_secs(2) {
                self.mpris.seek_hold = None;
                return actual;
            }
            return target;
        }
        if let Some(prev) = &self.mpris.last_sent {
            let same_track = prev.track.as_ref().map(|t| t.id.as_str()) == song_id;
            if same_track && playback != crate::mpris::MprisPlayback::Stopped {
                let expected = crate::mpris::estimated_position_secs(prev, now);
                if (actual - expected).abs() > 1.5 {
                    self.mpris.seek_seq = self.mpris.seek_seq.wrapping_add(1);
                }
            }
        }
        actual
    }

    fn build_mpris_snapshot(&mut self, now: std::time::Instant) -> crate::mpris::MprisSnapshot {
        let has_track = self.current.is_some();
        let playback = if !has_track || (!self.player.has_song() && self.play.want_now.is_none()) {
            crate::mpris::MprisPlayback::Stopped
        } else if self.playing() {
            crate::mpris::MprisPlayback::Playing
        } else {
            crate::mpris::MprisPlayback::Paused
        };
        let clock_running = playback == crate::mpris::MprisPlayback::Playing
            && self.player.has_song()
            && !self.player.buffering();
        let song_id = self.current.as_ref().map(|s| s.id.clone());
        let position_secs = self.resolve_mpris_position(song_id.as_deref(), playback, now);
        let player_dur = self.player.duration();
        let track = self.current.as_ref().map(|s| {
            let duration_secs = if player_dur.is_finite() && player_dur > 0.0 {
                Some(player_dur)
            } else {
                s.duration.filter(|d| *d > 0).map(|d| d as f64)
            };
            crate::mpris::MprisTrack {
                id: s.id.clone(),
                title: s.title.clone(),
                artists: s
                    .artists
                    .iter()
                    .map(|a| a.name.trim())
                    .filter(|n| !n.is_empty())
                    .map(str::to_string)
                    .collect(),
                album: s.album.as_ref().map(|a| a.name.clone()).unwrap_or_default(),
                art_url: s.thumbnail.clone(),
                duration_secs,
            }
        });
        crate::mpris::MprisSnapshot {
            playback,
            clock_running,
            track,
            position_secs,
            measured_at: now,
            seek_seq: self.mpris.seek_seq,
            loop_mode: if self.repeat {
                crate::mpris::MprisLoop::Track
            } else {
                crate::mpris::MprisLoop::None
            },
            shuffle: self.shuffle,
            volume: self.player.volume() as f64,
            can_next: self.can_go_next(),
            can_prev: has_track,
            can_play: has_track,
            can_pause: has_track && playback != crate::mpris::MprisPlayback::Stopped,
            can_seek: has_track && self.player.has_song() && player_dur > 0.0,
            can_control: !self.profiles.gate,
        }
    }
}

#[cfg(target_os = "linux")]
fn should_publish_mpris(
    last_sent: Option<&crate::mpris::MprisSnapshot>,
    next: &crate::mpris::MprisSnapshot,
    now: std::time::Instant,
) -> bool {
    let Some(prev) = last_sent else {
        return true;
    };
    let same_fields = prev.playback == next.playback
        && prev.clock_running == next.clock_running
        && prev.track == next.track
        && prev.seek_seq == next.seek_seq
        && prev.loop_mode == next.loop_mode
        && prev.shuffle == next.shuffle
        && (prev.volume - next.volume).abs() <= 1e-4
        && prev.can_next == next.can_next
        && prev.can_prev == next.can_prev
        && prev.can_play == next.can_play
        && prev.can_pause == next.can_pause
        && prev.can_seek == next.can_seek
        && prev.can_control == next.can_control;
    if !same_fields {
        return true;
    }
    let predicted = crate::mpris::estimated_position_secs(prev, now);
    (next.position_secs - predicted).abs() > 0.4
        || (next.clock_running
            && now.saturating_duration_since(prev.measured_at) >= Duration::from_secs(5))
}


