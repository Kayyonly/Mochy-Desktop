// home shelves with a title and chevron on top, then videos wide, songs as a three row list, playlists tall and the rest as covers

use super::artwork::{self, Art, CoverStyle};
use super::sections::Look;
use super::Covers;
use crate::backend::LOCAL_LIKED_ID;
use crate::gfx::Color;
use crate::theme::{bold, font, SURFACE, TEXT, TEXT_SECONDARY};
use crate::ui::{col, div, icon, id_at, id_pair, image, row, text, El, Ui};
use crate::widgets::{bounce, hover};
use mochy_core::library::{LibrarySnapshot, PlaylistSummary};
use mochy_core::youtube::models::{FeedSection, SongItem, YTItem};

// youtube's music video kinds, plain audio tracks are atv and podcasts have their own
const VIDEO_TYPES: [&str; 3] = ["MUSIC_VIDEO_TYPE_OMV", "MUSIC_VIDEO_TYPE_UGC", "MUSIC_VIDEO_TYPE_OFFICIAL_SOURCE_MUSIC"];
const GRID_MIN_SONGS: usize = 3;
const GRID_ROWS: usize = 3;

// the stylesheet's card sizes
const COVER_CARD: f32 = 152.0;
const COVER_PAD: f32 = 7.0;
const COVER_ART: f32 = COVER_CARD - COVER_PAD * 2.0;
const VIDEO_W: f32 = 304.0;
const VIDEO_H: f32 = 304.0 * 247.0 / 314.0;
const COLLECTION_W: f32 = 208.0;
const COLLECTION_H: f32 = 260.0;
const TRACK_ROW: f32 = 54.0;
const RANK_W: f32 = 34.0;

// the seed song's or artist's cover beside a recommendation row's title, 30dp on the phone
const HEADER_COVER: f32 = 30.0;

// the browse id every genre and mood page opens with, told apart by its params
const GENRE_PAGE: &str = "FEmusic_moods_and_genres_category";

enum Kind<'s> {
    Videos(Vec<&'s SongItem>),
    Tracks(Vec<&'s SongItem>),
    Ranked(Vec<&'s SongItem>),
    Collections,
    Covers,
}

// picks a shelf layout from the row's requested look, or from its items when look is auto
fn resolve_kind(section: &FeedSection, look: Look) -> Kind<'_> {
    match look {
        Look::Auto => kind(section),
        Look::Covers => Kind::Covers,
        Look::Tracks => Kind::Tracks(section.items.iter().filter_map(YTItem::song).collect()),
        Look::Ranked => Kind::Ranked(section.items.iter().filter_map(YTItem::song).collect()),
        Look::Videos => Kind::Videos(section.items.iter().filter_map(YTItem::song).collect()),
    }
}

// how a section is drawn depends on what's in it
fn kind(section: &FeedSection) -> Kind<'_> {
    let songs: Option<Vec<&SongItem>> = section
        .items
        .iter()
        .map(|i| match i {
            YTItem::Song(s) => Some(s),
            _ => None,
        })
        .collect();
    if let Some(songs) = songs.filter(|s| !s.is_empty()) {
        if songs.iter().all(|s| is_video(s)) {
            return Kind::Videos(songs);
        }
        if songs.len() >= GRID_MIN_SONGS {
            return Kind::Tracks(songs);
        }
    }
    if !section.items.is_empty() && section.items.iter().all(|i| matches!(i, YTItem::Playlist(_))) {
        return Kind::Collections;
    }
    Kind::Covers
}

fn is_video(song: &SongItem) -> bool {
    song.music_video_type.as_deref().is_some_and(|t| VIDEO_TYPES.contains(&t))
}

// the page's measurements a shelf lines itself up with
pub struct Frame {
    pub content_x: f32,
    pub gutter: f32,
    pub width: f32,
}

// exact vertical height of a shelf, used to skip building shelves far outside the viewport with zero scroll jump
pub fn shelf_height(section: &FeedSection, look: Look) -> f32 {
    let has_label = section.label.as_deref().is_some_and(|l| !l.is_empty());
    let header_h = 10.0 + 10.0 + (18.0f32 * 1.2).ceil() + if has_label { (12.5f32 * 1.25).ceil() } else { 0.0 };
    let body_h = match resolve_kind(section, look) {
        Kind::Videos(_) => 8.0 + VIDEO_H,
        Kind::Collections => 8.0 + COLLECTION_H,
        Kind::Covers => 8.0 + COVER_ART + COVER_PAD * 2.0 + 8.0 + (13.0f32 * 1.25).ceil() + 2.0 + (11.5f32 * 1.25).ceil(),
        Kind::Tracks(songs) | Kind::Ranked(songs) => {
            let rows = songs.len().clamp(1, GRID_ROWS) as f32;
            10.0 + rows * TRACK_ROW + (rows - 1.0) * 8.0
        }
    };
    34.0 + header_h + body_h
}

// visible slice of fixed-width items in a horizontal shelf plus exact left/right spacers so offscreen cards cost nothing
fn visible_window(scroll: f32, viewport: f32, lead: f32, item: f32, gap: f32, count: usize) -> (usize, usize, f32, f32) {
    if count == 0 {
        return (0, 0, 0.0, 0.0);
    }
    let stride = item + gap;
    let start = (((scroll - lead) / stride).floor() as isize - 1).clamp(0, count as isize) as usize;
    let end = (((scroll - lead + viewport) / stride).ceil() as isize + 1).clamp(start as isize, count as isize) as usize;
    let left = if start > 0 { (start as f32 * stride - gap).max(0.0) } else { 0.0 };
    let right = if end < count { ((count - end) as f32 * stride - gap).max(0.0) } else { 0.0 };
    (start, end, left, right)
}

pub fn shelf<'a>(
    ui: &mut Ui,
    covers: &mut Covers<'_>,
    section: &'a FeedSection,
    look: Look,
    index: usize,
    frame: &Frame,
    library: Option<&'a LibrarySnapshot>,
) -> El<'a> {
    let scroll_x = ui.scroll_offset(id_at("shelf", index));
    let body = match resolve_kind(section, look) {
        Kind::Videos(songs) => {
            let (start, end, left, right) = visible_window(scroll_x, frame.width, frame.content_x, VIDEO_W, 16.0, songs.len());
            let cards = songs[start..end].iter().enumerate().map(|(k, s)| video_card(ui, covers, s, index, start + k));
            shelf_row(index, frame)
                .gap(16.0)
                .child_if(left > 0.0, || div().w(left).h(1.0).no_shrink())
                .children(cards)
                .child_if(right > 0.0, || div().w(right).h(1.0).no_shrink())
        }
        Kind::Tracks(songs) => track_grid(ui, covers, songs, index, frame, false, scroll_x),
        Kind::Ranked(songs) => track_grid(ui, covers, songs, index, frame, true, scroll_x),
        Kind::Collections => {
            let (start, end, left, right) = visible_window(scroll_x, frame.width, frame.content_x, COLLECTION_W, 16.0, section.items.len());
            let cards = section.items[start..end].iter().enumerate().map(|(k, item)| collection_card(ui, covers, item, index, start + k));
            shelf_row(index, frame)
                .gap(16.0)
                .child_if(left > 0.0, || div().w(left).h(1.0).no_shrink())
                .children(cards)
                .child_if(right > 0.0, || div().w(right).h(1.0).no_shrink())
        }
        Kind::Covers => {
            let (start, end, left, right) = visible_window(scroll_x, frame.width, frame.content_x, COVER_CARD, 16.0, section.items.len());
            let cards = section.items[start..end].iter().enumerate().map(|(k, item)| cover_card(ui, covers, item, index, start + k, library));
            shelf_row(index, frame)
                .gap(16.0)
                .child_if(left > 0.0, || div().w(left).h(1.0).no_shrink())
                .children(cards)
                .child_if(right > 0.0, || div().w(right).h(1.0).no_shrink())
        }
    };
    col().pad(14.0, 0.0, 20.0, 0.0).child(header(ui, covers, section, index, frame)).child(body)
}

// a row that scrolls sideways, starting at the page's left edge and running off the window's right
fn shelf_row<'a>(index: usize, frame: &Frame) -> El<'a> {
    row().align_start().scroll_x(id_at("shelf", index)).pad(2.0, frame.gutter, 6.0, frame.content_x)
}

// the label and title with a chevron as one pill shaped line that lights up under the pointer when it opens more, and the seed's cover beside them when there is one
fn header<'a>(ui: &mut Ui, covers: &mut Covers<'_>, section: &'a FeedSection, index: usize, frame: &Frame) -> El<'a> {
    let me = id_at("shelf head", index);
    let more = section.more_browse_id.is_some();
    let h = if more { hover(ui, me) } else { 0.0 };
    // artist channels show round like everywhere else, songs keep a soft square
    let round = section.more_browse_id.as_deref().is_some_and(|b| b.starts_with("UC"));
    // artist rows open the artist and genre rows open the genre, other shelves' more pages can't be shown yet
    if let (true, Some(browse_id)) = (ui.clicked(me), section.more_browse_id.as_ref()) {
        if round {
            covers.artist = Some((browse_id.clone(), section.title.clone()));
        } else if browse_id == GENRE_PAGE {
            covers.category = Some((browse_id.clone(), section.more_params.clone(), section.title.clone()));
        }
    }
    let seed = section.thumbnail.as_deref().and_then(|url| covers.get(url, HEADER_COVER, HEADER_COVER));
    let mut titles = col().min_w(0.0);
    if let Some(label) = section.label.as_deref().filter(|l| !l.is_empty()) {
        titles = titles.child(text(label, font(12.5, Color::WHITE.with_alpha(0.45)).tracking(-0.02).lines(1)));
    }
    titles = titles.child(text(section.title.as_str(), bold(18.0, Color::WHITE.with_alpha(0.69 + 0.31 * h)).tracking(-0.06).line_height(1.2).lines(1)));
    let mut head = row()
        .self_start()
        .gap(8.0)
        .pad(5.0, 12.0, 5.0, 12.0)
        .radius(999.0)
        .margin(0.0, 0.0, 10.0, frame.content_x - 12.0)
        .max_w((frame.width - frame.content_x - frame.gutter + 12.0).max(120.0))
        .bg(Color::WHITE.with_alpha(0.06 * h))
        .child_opt(seed.map(|p| image(p).size(HEADER_COVER, HEADER_COVER).radius(if round { HEADER_COVER / 2.0 } else { 6.0 })))
        .child(titles);
    if more {
        head = head.id(me).child(icon("chevron", 16.0, Color::WHITE.with_alpha(0.55)).margin(0.0, 0.0, 0.0, -3.0));
    }
    head
}

// resolves local playlists and liked songs to their real artwork so home cards match the library tab
fn card_art<'a>(item: &'a YTItem, library: Option<&'a LibrarySnapshot>) -> Art<'a> {
    if let (YTItem::Playlist(p), Some(snap)) = (item, library) {
        if p.id == LOCAL_LIKED_ID {
            return artwork::liked_art(&snap.liked_songs);
        }
        if let Some(summary) = snap.playlists.iter().chain(&snap.device_playlists).find(|s| s.id == p.id) {
            return local_playlist_art(summary);
        }
    }
    artwork::item_art(item)
}

fn local_playlist_art(summary: &PlaylistSummary) -> Art<'_> {
    if let Some(raw) = summary.cover.as_deref().map(str::trim).filter(|c| !c.is_empty()) {
        return match CoverStyle::from_key(raw) {
            Some(style) => Art::Generated {
                style,
                title: &summary.name,
                seed: &summary.id,
                artwork: summary.covers.iter().map(String::as_str).find(|c| !c.is_empty()),
            },
            None => Art::Custom(raw),
        };
    }
    artwork::summary_art(summary, None)
}

// a square cover with two lines under it, artists get a circle and centred words, songs and albums a play button on hover
fn cover_card<'a>(ui: &mut Ui, covers: &mut Covers<'_>, item: &'a YTItem, shelf: usize, index: usize, library: Option<&'a LibrarySnapshot>) -> El<'a> {
    let me = id_pair("cover", shelf, index);
    let h = hover(ui, me);
    let press = bounce(ui, me, 1.0, 0.97);
    let round = matches!(item, YTItem::Artist(_));
    let playable = matches!(item, YTItem::Song(_) | YTItem::Album(_));
    if ui.clicked(me) {
        covers.activate(item);
    }
    if ui.context_clicked(me) {
        covers.menu = Some(item.clone());
    }
    let art = artwork::artwork(covers, card_art(item, library), artwork::shape(item, 12.0), COVER_ART, COVER_ART)
        .shadow(8.0 + 4.0 * h, 22.0 + 6.0 * h, Color::BLACK.with_alpha(0.38 + 0.14 * h))
        .scale(1.0 + 0.025 * h)
        .child_if(playable && h > 0.001, || play_button(h));
    let words = if round { col().align_center() } else { col() };
    col()
        .id(me)
        .w(COVER_CARD)
        .no_shrink()
        .p(COVER_PAD)
        .radius(14.0)
        .bg(Color::WHITE.with_alpha(0.06 * h))
        .scale(press)
        .child(art)
        .child(
            words
                .margin(8.0, 0.0, 0.0, 0.0)
                .min_w(0.0)
                .child(text(item.title(), font(13.0, TEXT).lines(1)))
                .child(text(subtitle(item), font(11.5, TEXT_SECONDARY).lines(1)).margin(2.0, 0.0, 0.0, 0.0)),
        )
}

// the white round play button that rises into the corner of a cover under the pointer
fn play_button<'a>(shown: f32) -> El<'a> {
    row()
        .absolute(None, Some(8.0), Some(8.0), None)
        .size(34.0, 34.0)
        .radius(17.0)
        .center()
        .bg(Color::WHITE.with_alpha(0.94))
        .shadow(6.0, 16.0, Color::BLACK.with_alpha(0.45))
        .opacity(shown)
        .scale(0.9 + 0.1 * shown)
        .offset(0.0, 6.0 * (1.0 - shown))
        .child(icon("play", 12.0, Color::BLACK).size(12.0, 14.0).margin(0.0, 0.0, 0.0, 2.0))
}

// a wide card with the video's still and its words over a dark top fade
fn video_card<'a>(ui: &mut Ui, covers: &mut Covers<'_>, song: &'a SongItem, shelf: usize, index: usize) -> El<'a> {
    let me = id_pair("video", shelf, index);
    let press = bounce(ui, me, 1.02, 0.97);
    if ui.clicked(me) {
        covers.picked = Some(song.clone());
    }
    if ui.context_clicked(me) {
        covers.menu = Some(YTItem::Song(song.clone()));
    }
    let still = format!("https://i.ytimg.com/vi/{}/hq720.jpg", song.id);
    let picture = covers.get(&still, VIDEO_W, VIDEO_H);
    div()
        .id(me)
        .size(VIDEO_W, VIDEO_H)
        .no_shrink()
        .radius(20.0)
        .bg(SURFACE)
        .scale(press)
        .clip()
        .child_opt(picture.map(|p| image(p).absolute(Some(0.0), None, None, Some(0.0)).size(VIDEO_W, VIDEO_H)))
        .child(div().absolute(Some(0.0), Some(0.0), None, Some(0.0)).h(VIDEO_H * 0.52).bg_vertical(Color::BLACK.with_alpha(0.62), Color::TRANSPARENT))
        .child(
            col()
                .absolute(Some(16.0), Some(18.0), None, Some(18.0))
                .child(text(video_title(&song.title), bold(15.0, TEXT).line_height(1.2).lines(2)))
                .child(text(song.artist_names(), font(13.0, Color::WHITE.with_alpha(0.72)).lines(1)).margin(2.0, 0.0, 0.0, 0.0)),
        )
}

// drops the official music video tag from a title on a card that already looks like a video
fn video_title(title: &str) -> String {
    const TAGS: [&str; 12] = ["official", "video", "mv", "m/v", "lyric", "lyrics", "audio", "visualizer", "visualiser", "4k", "hd", "uhd"];
    let mut out = String::with_capacity(title.len());
    let mut rest = title;
    while let Some(start) = rest.find(['(', '[']) {
        let close = if rest[start..].starts_with('(') { ')' } else { ']' };
        let Some(len) = rest[start..].find(close) else { break };
        let group = &rest[start..=start + len];
        out.push_str(&rest[..start]);
        // whole words only, so a feat. credit in brackets stays
        let lower = group.to_lowercase();
        let tagged = lower.split(|c: char| !(c.is_alphanumeric() || c == '/')).any(|w| TAGS.contains(&w));
        if !tagged {
            out.push_str(group);
        }
        rest = &rest[start + len + 1..];
    }
    out.push_str(rest);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

// the tall collections card, the cover fills it and the words sit on a dark foot with a chevron
fn collection_card<'a>(ui: &mut Ui, covers: &mut Covers<'_>, item: &'a YTItem, shelf: usize, index: usize) -> El<'a> {
    let me = id_pair("collection", shelf, index);
    let press = bounce(ui, me, 1.02, 0.97);
    if ui.clicked(me) {
        covers.opened = super::opens(item);
    }
    if ui.context_clicked(me) {
        covers.menu = Some(item.clone());
    }
    let picture = item.thumbnail().and_then(|url| covers.get(url, COLLECTION_W, COLLECTION_H));
    let foot = row()
        .absolute(None, Some(0.0), Some(0.0), Some(0.0))
        .align_start()
        .gap(8.0)
        .pad(56.0, 14.0, 16.0, 16.0)
        .bg_vertical(Color::TRANSPARENT, Color::BLACK.with_alpha(0.86))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(text(item.title(), bold(15.0, TEXT).line_height(1.2).lines(2)))
                .child(text(subtitle(item), font(12.5, Color::WHITE.with_alpha(0.68)).lines(1)).margin(2.0, 0.0, 0.0, 0.0)),
        )
        .child(icon("chevron", 16.0, Color::WHITE.with_alpha(0.8)));
    div()
        .id(me)
        .size(COLLECTION_W, COLLECTION_H)
        .no_shrink()
        .radius(20.0)
        .bg(SURFACE)
        .scale(press)
        .clip()
        .child_opt(picture.map(|p| image(p).absolute(Some(0.0), None, None, Some(0.0)).size(COLLECTION_W, COLLECTION_H)))
        .child(foot)
}

// the paged song list, columns of three rows each as wide as a third of the window within limits
fn track_grid<'a>(ui: &mut Ui, covers: &mut Covers<'_>, songs: Vec<&'a SongItem>, shelf: usize, frame: &Frame, ranked: bool, scroll_x: f32) -> El<'a> {
    let extra = if ranked { RANK_W } else { 0.0 };
    let column_w = (frame.width * 0.31 + extra).clamp(270.0 + extra, 360.0 + extra);
    let cols = songs.len().div_ceil(GRID_ROWS);
    let (start, end, left, right) = visible_window(scroll_x, frame.width, frame.content_x, column_w, 36.0, cols);
    let mut grid = row()
        .align_start()
        .scroll_x(id_at("shelf", shelf))
        .gap(36.0)
        .pad(4.0, frame.gutter, 6.0, frame.content_x)
        .child_if(left > 0.0, || div().w(left).h(1.0).no_shrink());
    for c in start..end {
        let from = c * GRID_ROWS;
        let to = (from + GRID_ROWS).min(songs.len());
        let mut rows = col().w(column_w).no_shrink().gap(8.0);
        for (r, song) in songs[from..to].iter().enumerate() {
            let idx = from + r;
            let rank = ranked.then_some(idx + 1);
            rows = rows.child(track_row(ui, covers, song, shelf, idx, rank));
        }
        grid = grid.child(rows);
    }
    grid.child_if(right > 0.0, || div().w(right).h(1.0).no_shrink())
}

fn track_row<'a>(ui: &mut Ui, covers: &mut Covers<'_>, song: &'a SongItem, shelf: usize, index: usize, rank: Option<usize>) -> El<'a> {
    let me = id_pair("track", shelf, index);
    let h = hover(ui, me);
    if ui.clicked(me) {
        covers.picked = Some(song.clone());
    }
    if ui.context_clicked(me) {
        covers.menu = Some(YTItem::Song(song.clone()));
    }
    row()
        .id(me)
        .h(TRACK_ROW)
        .gap(12.0)
        .radius(12.0)
        .bg(Color::WHITE.with_alpha(0.05 * h))
        .child_opt(rank.map(|n| row().w(RANK_W).no_shrink().justify_center().child(text(n.to_string(), bold(20.0, Color::WHITE.with_alpha(0.9)).tracking(-0.05).lines(1)))))
        .child(artwork::artwork(covers, artwork::song_art(song), artwork::Shape::Rounded(12.0), TRACK_ROW, TRACK_ROW))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(text(song.title.as_str(), font(14.5, Color::WHITE.with_alpha(0.92)).tracking(-0.03).lines(1)))
                .child(text(song.artist_names(), font(12.0, Color::WHITE.with_alpha(0.5)).lines(1)).margin(2.0, 0.0, 0.0, 0.0)),
        )
}

// the line under a card's title, worded for each kind of thing
fn subtitle(item: &YTItem) -> String {
    match item {
        YTItem::Song(s) => s.artist_names(),
        YTItem::Album(a) => {
            let names = a.artists.iter().map(|x| x.name.as_str()).collect::<Vec<_>>().join(", ");
            if !names.is_empty() {
                names
            } else {
                a.year.map(|y| y.to_string()).unwrap_or_else(|| "Album".into())
            }
        }
        YTItem::Artist(a) => a.subtitle.clone().unwrap_or_else(|| "Artist".into()),
        YTItem::Playlist(p) => p.author.clone().or_else(|| p.song_count_text.clone()).unwrap_or_else(|| "Playlist".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::video_title;

    #[test]
    fn video_tags_come_off_titles() {
        assert_eq!(video_title("Song (Official Music Video)"), "Song");
        assert_eq!(video_title("Song [Lyric Video] (4K)"), "Song");
        assert_eq!(video_title("Song (feat. Hudson) (Official Video)"), "Song (feat. Hudson)");
        assert_eq!(video_title("夜に駆ける (Official Music Video)"), "夜に駆ける");
    }
}
