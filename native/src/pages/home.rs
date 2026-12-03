// the home page, a full bleed hero carousel and then youtube music's own home shelves over the ambient wash

use super::artwork::CoverStyle;
use super::hero::{Hero, HeroAction};
use super::sections::{self, Look, Own, Row};
use super::shelves::{self, Frame};
use super::Covers;
use crate::backend::LOCAL_LIKED_ID;
use crate::gfx::{Backdrop, Color, Edge, Fill, Gpu, Rect, Renderer, RuntimeShader, Scene};
use crate::theme::{bold, font, ACCENT, SURFACE, TEXT, TEXT_SECONDARY};
use crate::ui::{col, div, id, row, text, El, Ui};
use crate::widgets::bounce;
use mochy_core::library::{LibrarySnapshot, PlaylistSummary};
use mochy_core::recommend::RowKind;
use mochy_core::youtube::models::{FeedSection, HomePage, PlaylistItem, SongItem, YTItem};
use std::collections::HashMap;
use std::rc::Rc;

// the top bar's height, deep enough for the pill and sharp where it meets the page
const TOP_BAR: f32 = 112.0;

// the wash before any cover has loaded, mochy's own deep plum and rose dimmed like a cover's grid is
const RESTING_GRID: [[f32; 3]; 4] = [[0.18, 0.08, 0.22], [0.32, 0.1, 0.2], [0.12, 0.06, 0.16], [0.24, 0.12, 0.1]];

pub enum Feed {
    Loading,
    Ready(HomePage),
    Failed,
}

pub struct Home {
    pub feed: Feed,
    pub hero: Hero,
    ambient: Rc<RuntimeShader>,
    library: Option<LibrarySnapshot>,
    recommended: Recommended,
    // built once when the feed, library or recommendations change, never inside a frame
    rows: Vec<Row>,
    rows_built: bool,
}

// home's recommendation rows by kind as they arrive, put in the phone's order, and the video rows from the artists played most
#[derive(Default)]
struct Recommended {
    by_kind: HashMap<RowKind, Vec<FeedSection>>,
    categories: Vec<FeedSection>,
    live_shows: Vec<SongItem>,
    music_videos: Vec<SongItem>,
}

impl Home {
    pub fn new(gpu: &Gpu, renderer: &mut Renderer) -> Result<Self, String> {
        Ok(Self {
            feed: Feed::Loading,
            hero: Hero::new(greeting()),
            ambient: renderer.shader(gpu, include_str!("../shaders/ambient.agsl"))?,
            library: None,
            recommended: Recommended::default(),
            rows: Vec::new(),
            rows_built: false,
        })
    }

    // one kind of recommendation row landed, and an empty one is a failed request so the rows already shown stay
    pub fn set_recommended(&mut self, kind: RowKind, rows: Vec<FeedSection>) {
        if rows.is_empty() {
            return;
        }
        let r = &mut self.recommended;
        r.by_kind.insert(kind, rows);
        let of = |kind| r.by_kind.get(&kind).map_or(&[][..], Vec::as_slice);
        r.categories = sections::categories(of(RowKind::BecauseYouLike), of(RowKind::MoreLike), of(RowKind::YourGenre), of(RowKind::NewFromArtists), of(RowKind::NewGenre));
        self.rebuild_rows();
    }

    pub fn set_artist_videos(&mut self, live: Vec<SongItem>, music: Vec<SongItem>) {
        if !live.is_empty() {
            self.recommended.live_shows = live;
        }
        if !music.is_empty() {
            self.recommended.music_videos = music;
        }
        self.rebuild_rows();
    }

    // updates the hero greeting when the user sets a profile name in onboarding
    pub fn set_greeting_name(&mut self, name: &str) {
        let trimmed = name.trim();
        let next = if trimmed.is_empty() { greeting() } else { format!("Hello, {trimmed}") };
        self.hero.set_greeting(next);
    }

    // stores a new feed state and rebuilds the ordered rows once
    #[allow(dead_code)]
    pub fn set_feed(&mut self, feed: Feed) {
        self.feed = feed;
        self.rebuild_rows();
    }

    // stores a fresh library snapshot and rebuilds the ordered rows once
    #[allow(dead_code)]
    pub fn set_library(&mut self, snapshot: LibrarySnapshot) {
        self.library = Some(snapshot);
        self.rebuild_rows();
    }

    fn rebuild_rows(&mut self) {
        let Feed::Ready(page) = &self.feed else {
            self.rows.clear();
            self.rows_built = false;
            return;
        };
        self.rows = arrange_rows(&page.sections, self.library.as_ref(), &self.recommended);
        self.rows_built = true;
    }

    // the first cover on the page, which colours the wash until something's picked
    pub fn first_cover(&self) -> Option<&str> {
        if let Some(url) = self.hero.active_cover() {
            return Some(url);
        }
        let Feed::Ready(page) = &self.feed else { return None };
        page.sections.iter().flat_map(|s| s.items.iter()).find_map(|i| i.thumbnail())
    }

    // updates the hero carousel cards, transitions, gacha spin, and swipe/click input
    pub fn update_hero(&mut self, ui: &Ui, viewport_h: f32, current: Option<&SongItem>, playing: bool, time: f32) -> HeroAction {
        let page = match &self.feed {
            Feed::Ready(p) => Some(p),
            _ => None,
        };
        self.hero.sync(page, current, time);
        let scroll_y = ui.scroll_offset(id("home"));
        let scroll_p = (scroll_y / Hero::height(viewport_h).max(1.0)).clamp(0.0, 1.0);
        self.hero.update(ui, current, playing, scroll_p, time)
    }

    // the moving colour wash behind the page while it loads, and once the feed is in the page under the hero stays black
    pub fn backdrop(&self, scene: &mut Scene, area: Rect, time: f32, grid: Option<&[f32]>) {
        if matches!(self.feed, Feed::Ready(_)) {
            return;
        }
        let s = scene.scale();
        let wash = Rect::new(area.x, area.y, area.w, area.h.min(620.0));
        let resting: Vec<f32> = (0..16).flat_map(|i| { let c = RESTING_GRID[i % 4]; [c[0], c[1], c[2], 1.0] }).collect();
        let grid = grid.unwrap_or(&resting);
        let ambient = self.ambient.effect().float2("resolution", wash.w * s, wash.h * s).float("time", time).floats("grid", grid);
        // quarter resolution is still well above the 4x4 grid's frequency and cuts ambient gpu work by four
        scene.shader_scaled(wash, ambient, 0.25);
        let fade = Fill::Linear { from: (0.0, wash.y), to: (0.0, wash.bottom()), start: Color::BLACK.with_alpha(0.25), end: Color::BLACK };
        scene.fill(wash, 0.0, fade);
    }

    // the page under the pill, sharp where it meets the content and blurring harder toward the window edge
    pub fn top_bar(&self, scene: &mut Scene, area: Rect) {
        let bar = Rect::new(area.x, area.y, area.w, TOP_BAR);
        scene.backdrop(Backdrop::progressive(bar, 48.0, Edge::Top));
        let scrim = Fill::Linear { from: (0.0, bar.y), to: (0.0, bar.bottom()), start: Color::BLACK.with_alpha(0.45), end: Color::TRANSPARENT };
        scene.fill(bar, 0.0, scrim);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn view<'a>(&'a self, ui: &mut Ui, covers: &mut Covers<'_>, frame: &Frame, viewport_h: f32, current: Option<&SongItem>, playing: bool, time: f32) -> El<'a> {
        let scroll_y = ui.scroll_offset(id("home"));
        let page = col().scroll_y(id("home")).w_full().h_full().pad(0.0, 0.0, 78.0, 0.0);
        match &self.feed {
            Feed::Loading => {
                let hero_h = Hero::height(viewport_h);
                page.child(div().w_full().h(hero_h).no_shrink().bg(SURFACE.with_alpha(0.45)))
                    .children((0..3).map(|i| skeleton_shelf(i, frame)))
            }
            Feed::Failed => page.pad(96.0, 0.0, 78.0, 0.0).child(failed(ui, frame)),
            Feed::Ready(home) => {
                let hero_h = Hero::height(viewport_h);
                let hero = self.hero.view(ui, covers, frame, viewport_h, scroll_y, current, playing, time);
                // only build shelves overlapping the viewport plus a generous overscan, replacing far ones with exact-height spacers
                let vis_top = scroll_y - 360.0;
                let vis_bot = scroll_y + viewport_h + 360.0;
                let mut y = hero_h - 6.0;
                let mut body = col().margin(-6.0, 0.0, 0.0, 0.0);
                if self.rows_built {
                    for (i, row) in self.rows.iter().enumerate() {
                        let h = shelves::shelf_height(&row.section, row.look);
                        if y + h >= vis_top && y <= vis_bot {
                            body = body.child(shelves::shelf(ui, covers, &row.section, row.look, i, frame, self.library.as_ref()));
                        } else {
                            body = body.child(div().w_full().h(h).no_shrink());
                        }
                        y += h;
                    }
                } else {
                    for (i, s) in home.sections.iter().enumerate() {
                        let h = shelves::shelf_height(s, Look::Auto);
                        if y + h >= vis_top && y <= vis_bot {
                            body = body.child(shelves::shelf(ui, covers, s, Look::Auto, i, frame, self.library.as_ref()));
                        } else {
                            body = body.child(div().w_full().h(h).no_shrink());
                        }
                        y += h;
                    }
                }
                page.child(hero).child(body)
            }
        }
    }
}

// a shelf's shape in plain blocks while the real one is on its way
fn skeleton_shelf<'a>(index: usize, frame: &Frame) -> El<'a> {
    let block = |w: f32, h: f32| div().size(w, h).no_shrink().radius(6.0).bg(SURFACE);
    let mut cards = row().align_start().gap(16.0).pad(2.0, 0.0, 6.0, frame.content_x).clip();
    for _ in 0..8 {
        cards = cards.child(col().gap(8.0).p(7.0).child(block(138.0, 138.0).radius(12.0)).child(block(110.0, 12.0)).child(block(70.0, 10.0)));
    }
    col()
        .pad(14.0, 0.0, 20.0, 0.0)
        .opacity(1.0 - index as f32 * 0.25)
        .child(block(160.0, 18.0).margin(5.0, 0.0, 15.0, frame.content_x))
        .child(cards)
}

// said plainly, with a way to try again
fn failed<'a>(ui: &mut Ui, frame: &Frame) -> El<'a> {
    let retry = id("home-retry");
    let press = bounce(ui, retry, 1.04, 0.94);
    col()
        .gap(8.0)
        .pad(12.0, frame.gutter, 0.0, frame.content_x)
        .child(text("Couldn't load your home.", bold(20.0, TEXT)))
        .child(text("Check your connection and try again.", font(14.0, TEXT_SECONDARY)))
        .child(row().id(retry).self_start().h(34.0).px(18.0).radius(17.0).margin(8.0, 0.0, 0.0, 0.0).bg(ACCENT).scale(press).child(text("Try again", bold(13.0, TEXT))))
}

// says hello with the name from this computer's account, or a plain welcome when there's no name
fn greeting() -> String {
    let name = whoami::realname().ok().and_then(|n| n.split_whitespace().next().map(str::to_string)).unwrap_or_default();
    if name.is_empty() {
        "Welcome back".into()
    } else {
        format!("Hello, {name}")
    }
}

// fills the own sections from the library snapshot and the recommendations, and orders every home row the phone's way
fn arrange_rows(feed: &[FeedSection], library: Option<&LibrarySnapshot>, picked: &Recommended) -> Vec<Row> {
    let recommended = Own { categories: &picked.categories, live_shows: &picked.live_shows, music_videos: &picked.music_videos, ..Own::default() };
    let Some(snap) = library else {
        return sections::arrange(feed, &recommended);
    };
    let liked = (!snap.liked_songs.is_empty()).then(|| PlaylistItem {
        id: LOCAL_LIKED_ID.to_string(),
        title: "Liked songs".into(),
        author: None,
        song_count_text: Some(song_count(snap.liked_songs.len())),
        thumbnail: snap.liked_songs.first().map(|s| s.thumbnail.clone()).filter(|u| !u.is_empty()),
    });
    let pinned: Vec<YTItem> = snap.playlists.iter().filter(|p| p.is_pinned).map(|p| YTItem::Playlist(playlist_card(p))).collect();
    let most_played: Vec<SongItem> = snap.recap.top_songs.iter().map(|e| e.song.clone()).collect();
    let your_playlists: Vec<YTItem> = snap.playlists.iter().chain(&snap.device_playlists).map(|p| YTItem::Playlist(playlist_card(p))).collect();
    let own = Own {
        recent_songs: &snap.recent_songs,
        liked: liked.as_ref(),
        pinned: &pinned,
        most_played: &most_played,
        // the phone's history is the same recent plays, shown as a track list
        history: &snap.recent_songs,
        your_playlists: &your_playlists,
        forgotten: &snap.forgotten_favorites,
        ..recommended
    };
    sections::arrange(feed, &own)
}

fn playlist_card(summary: &PlaylistSummary) -> PlaylistItem {
    let picked = summary
        .cover
        .as_deref()
        .map(str::trim)
        .filter(|c| !c.is_empty() && CoverStyle::from_key(c).is_none())
        .map(str::to_string);
    PlaylistItem {
        id: summary.id.clone(),
        title: summary.name.clone(),
        author: summary.device_name.clone(),
        song_count_text: Some(song_count(summary.song_ids.len())),
        thumbnail: picked.or_else(|| summary.covers.first().cloned()),
    }
}

fn song_count(count: usize) -> String {
    match count {
        0 => "No songs yet".into(),
        1 => "1 song".into(),
        n => format!("{n} songs"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pages::sections::Kind;
    use mochy_core::library::{MonthRecap, TopSongEntry};

    fn song(id: &str) -> SongItem {
        SongItem { id: id.into(), title: id.into(), artists: vec![], album: None, duration: None, thumbnail: format!("https://covers/{id}"), explicit: false, music_video_type: None, source: None }
    }

    #[test]
    fn library_snapshot_feeds_home_rows_in_phone_order() {
        let snap = LibrarySnapshot {
            liked_ids: vec!["l1".into()],
            liked_songs: vec![song("l1")],
            recent_songs: vec![song("r1")],
            playlists: vec![
                PlaylistSummary { id: "p1".into(), name: "Gym".into(), created_at: 1, song_ids: vec!["r1".into()], is_pinned: true, covers: vec!["https://covers/r1".into()], cover: Some("bl".into()), description: None, device_name: None, device_id: None },
                PlaylistSummary { id: "p2".into(), name: "Chill".into(), created_at: 2, song_ids: vec![], is_pinned: false, covers: vec![], cover: None, description: None, device_name: None, device_id: None },
            ],
            on_repeat: None,
            forgotten_favorites: vec![song("f1")],
            gacha_pool: vec![],
            recap: MonthRecap { month_label: "NOVEMBER".into(), plays: 5, minutes: 15, top_songs: vec![TopSongEntry { song: song("m1"), plays: 5 }], top_artists: vec![] },
            device_playlists: vec![],
        };
        let feed = vec![FeedSection { title: "Quick picks".into(), label: None, thumbnail: None, more_browse_id: None, more_params: None, items: vec![YTItem::Song(song("y1"))] }];
        let rows = arrange_rows(&feed, Some(&snap), &Recommended::default());
        let summary: Vec<(Kind, Look)> = rows.iter().map(|r| (r.kind, r.look)).collect();
        assert_eq!(
            summary,
            vec![
                (Kind::RecentlyPlayed, Look::Covers),
                (Kind::Pinned, Look::Covers),
                (Kind::MostPlayed, Look::Ranked),
                (Kind::History, Look::Tracks),
                (Kind::YourPlaylists, Look::Covers),
                (Kind::DontForget, Look::Tracks),
                (Kind::Feed(0), Look::Auto),
            ]
        );
    }
}
