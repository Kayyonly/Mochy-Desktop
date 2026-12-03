// search page with live suggestions, instant library hits, spell corrections, filter chips and pagination

use super::artwork::{self, CoverChoice};
use super::library::parse_cover_choice;
use super::shelves::Frame;
use super::Covers;
use crate::backend::SearchOutcome;
use crate::gfx::{Color, Fill, Rect};
use crate::theme::{bold, font, TEXT, TEXT_SECONDARY, TEXT_TERTIARY};
use crate::ui::{col, div, icon, id, id_at, paint, row, sub, text, El, Painter, Ui};
use crate::widgets::{bounce, hover, text_field, TextFieldOpts};
use mochy_core::library::{LibrarySnapshot, PlaylistSummary};
use mochy_core::youtube::models::{MoodSection, PlaylistItem, SearchSuggestions, SongItem, YTItem};
use mochy_core::youtube::search::{fold_phrase, parse_youtube_url, search_words};
use std::collections::HashSet;

pub const FIELD: &str = "search-field";
const FIELD_W: f32 = 460.0;
const CARD_GREY: Color = Color::hex(0x333333);
const CHIP_GREY: Color = Color::hex(0x2c2c2c);
const BADGE_BG: Color = Color::rgba(1.0, 1.0, 1.0, 0.14);

// short settle delays so autocomplete feels instant while full search avoids wasted requests
const SETTLE: f32 = 0.28;
const SUGGEST_SETTLE: f32 = 0.14;
const SECTION_PREVIEW_LIMIT: usize = 5;

pub const FILTERS: [(&str, Option<&str>); 6] = [
    ("All", None),
    ("Songs", Some("songs")),
    ("Videos", Some("videos")),
    ("Albums", Some("albums")),
    ("Artists", Some("artists")),
    ("Playlists", Some("playlists")),
];

// a category opened from the genre cards, shown as a page of its playlists
pub struct Category {
    pub title: String,
    pub color: Color,
    pub browse_id: String,
    pub items: Option<Result<Vec<YTItem>, String>>,
}

#[derive(Clone, PartialEq, Eq)]
struct LibraryCacheKey {
    query: String,
    filter: usize,
    hide_explicit: bool,
    counts: (usize, usize, usize, usize),
}

#[derive(Default)]
pub struct SearchPage {
    pub query: String,
    // which query and filter the current results belong to
    pub shown: Option<(String, usize)>,
    pub results: Option<Result<SearchOutcome, String>>,
    pub loading: bool,
    pub loading_more: bool,
    pub filter: usize,
    pub moods: Option<Result<Vec<MoodSection>, String>>,
    pub moods_asked: bool,
    pub category: Option<Category>,
    pub suggestions: Option<(String, SearchSuggestions)>,
    typed_at: f32,
    last_asked: Option<(String, usize)>,
    suggest_asked: String,
    library_hits: Vec<YTItem>,
    library_key: Option<LibraryCacheKey>,
}

pub enum SearchAction {
    Search { query: String, filter: Option<&'static str>, submit: bool },
    LoadMore { query: String, filter: &'static str, token: String },
    Suggest(String),
    Moods,
    OpenCategory { browse_id: String, params: Option<String>, title: String, color: Color },
    CloseCategory,
    Forget(usize),
}

impl SearchPage {
    pub fn accept(&mut self, query: String, filter: Option<String>, result: Result<SearchOutcome, String>) {
        let index = FILTERS.iter().position(|(_, f)| f.map(str::to_string) == filter).unwrap_or(0);
        if self.query.trim() == query && self.filter == index {
            self.loading = false;
            self.loading_more = false;
            self.shown = Some((query, index));
            self.results = Some(result);
        }
    }

    pub fn accept_more(&mut self, query: String, filter: String, result: Result<(Vec<YTItem>, Option<String>), String>) {
        let index = FILTERS.iter().position(|(_, f)| *f == Some(filter.as_str())).unwrap_or(0);
        if self.query.trim() != query || self.filter != index {
            return;
        }
        self.loading_more = false;
        if let (Ok((more, next)), Some(Ok(found))) = (result, self.results.as_mut()) {
            let mut seen: HashSet<String> = found.items.iter().map(YTItem::id).collect();
            for item in more {
                if seen.insert(item.id()) {
                    found.items.push(item);
                }
            }
            found.continuation = next;
        }
    }

    pub fn accept_suggestions(&mut self, query: String, suggestions: SearchSuggestions) {
        let current = self.query.trim();
        if current.is_empty() {
            return;
        }
        let fresh = current.eq_ignore_ascii_case(&query)
            || current.to_lowercase().starts_with(&query.to_lowercase())
            || query.to_lowercase().starts_with(&current.to_lowercase());
        if fresh {
            self.suggestions = Some((query, suggestions));
        }
    }

    pub fn accept_category(&mut self, browse_id: String, result: Result<Vec<YTItem>, String>) {
        if let Some(c) = self.category.as_mut().filter(|c| c.browse_id == browse_id) {
            c.items = Some(result);
        }
    }

    pub fn view<'a>(
        &'a mut self,
        ui: &mut Ui,
        covers: &mut Covers<'_>,
        frame: &Frame,
        history: &'a [String],
        library: Option<&LibrarySnapshot>,
        hide_explicit: bool,
        top: f32,
    ) -> (El<'a>, Vec<SearchAction>) {
        let mut actions = Vec::new();
        if !self.moods_asked {
            self.moods_asked = true;
            actions.push(SearchAction::Moods);
        }
        if self.category.is_some() {
            if ui.clicked(id("search-category-back")) {
                actions.push(SearchAction::CloseCategory);
            }
            let this: &'a Self = self;
            return (this.category_view(ui, covers, frame, top), actions);
        }

        let (field, changed, submitted) = text_field(
            ui,
            id(FIELD),
            &mut self.query,
            TextFieldOpts {
                placeholder: "Songs, artists, albums, playlists, or a YouTube link",
                max_len: 160,
                icon: Some("search"),
                clearable: true,
                height: 46.0,
                radius: 23.0,
                font_size: 15.0,
                ..TextFieldOpts::default()
            },
        );
        let now = ui.time();
        if changed {
            self.typed_at = now;
        }

        let mut forced_submit = submitted;
        self.handle_interactive_clicks(ui, history, now, &mut forced_submit, &mut actions);

        let query = self.query.trim().to_string();
        if query.is_empty() {
            self.shown = None;
            self.results = None;
            self.loading = false;
            self.loading_more = false;
            self.last_asked = None;
            self.suggestions = None;
            self.suggest_asked.clear();
            self.library_hits.clear();
            self.library_key = None;
        } else {
            self.refresh_library_hits(&query, library, hide_explicit);
            let is_url = parse_youtube_url(&query).is_some();
            if !is_url && query.chars().count() >= 2 && self.suggest_asked != query {
                if now - self.typed_at > SUGGEST_SETTLE {
                    self.suggest_asked = query.clone();
                    actions.push(SearchAction::Suggest(query.clone()));
                } else {
                    ui.keep_moving();
                }
            }
            let wanted = (query.clone(), self.filter);
            let settled = is_url || now - self.typed_at > SETTLE;
            let already_sent = self.loading && self.last_asked.as_ref() == Some(&wanted);
            if (forced_submit || settled) && self.shown.as_ref() != Some(&wanted) && !already_sent {
                self.loading = true;
                self.loading_more = false;
                self.last_asked = Some(wanted);
                actions.push(SearchAction::Search {
                    query: query.clone(),
                    filter: FILTERS[self.filter].1,
                    submit: forced_submit,
                });
            } else if !settled && self.shown.as_ref() != Some(&wanted) {
                ui.keep_moving();
            }
        }

        let this: &'a Self = self;
        let usable = (frame.width - frame.content_x - frame.gutter).max(320.0);
        let wide = usable > 760.0;
        let left_w = if wide { (usable * 0.56).min(660.0) } else { usable };
        let title = text("Search", bold(44.0, TEXT).tracking(-0.05)).margin(0.0, 0.0, 18.0, 0.0);
        let mut left = col().w(left_w).no_shrink().child(title).child(div().w(FIELD_W.min(left_w)).child(field));
        let right;
        if query.is_empty() {
            left = left.child(history_list(ui, history, false).margin(26.0, 0.0, 0.0, 0.0));
            right = Some(this.categories(ui, &mut actions));
        } else {
            left = left
                .child(this.chips(ui, left_w).margin(20.0, 0.0, 0.0, 0.0))
                .child(this.results_view(ui, covers, left_w, &query).margin(18.0, 0.0, 0.0, 0.0));
            right = Some(this.side_panel(ui, history).margin(if wide { 84.0 } else { 12.0 }, 0.0, 0.0, 0.0));
        }
        let body = if wide {
            row().w_full().gap(40.0).align_start().child(left).child_opt(right.map(|r| col().grow(1.0).min_w(0.0).child(r)))
        } else {
            col().w_full().child(left).child_opt(right.map(|r| r.margin(28.0, 0.0, 0.0, 0.0)))
        };
        let page = col().scroll_y(id("search")).w_full().h_full().pad(top + 16.0, frame.gutter, 140.0, frame.content_x + 8.0).child(body);
        (page, actions)
    }

    // processes clicks on history, suggestions, spell corrections, chips, see all and load more before layout borrows self
    fn handle_interactive_clicks(&mut self, ui: &mut Ui, history: &[String], now: f32, forced_submit: &mut bool, actions: &mut Vec<SearchAction>) {
        for (i, item) in history.iter().enumerate() {
            if ui.clicked(id_at("search-history", i)) {
                self.query = item.clone();
                self.typed_at = now - SETTLE;
                self.suggest_asked = item.trim().to_string();
                *forced_submit = true;
                ui.blur();
            }
            if ui.clicked(id_at("search-forget", i)) {
                actions.push(SearchAction::Forget(i));
            }
        }

        if let Some((_, sug)) = &self.suggestions {
            let picked = sug.queries.iter().take(6).enumerate().find_map(|(i, q)| ui.clicked(id_at("search-suggest", i)).then(|| q.clone()));
            if let Some(q) = picked {
                self.query = q.clone();
                self.typed_at = now - SETTLE;
                self.suggest_asked = q.trim().to_string();
                *forced_submit = true;
                ui.blur();
            }
        }

        if ui.clicked(id("search-correction")) {
            let corrected = self.results.as_ref().and_then(|r| r.as_ref().ok()).and_then(|found| {
                found.corrected_query.clone().or_else(|| found.did_you_mean.clone())
            });
            if let Some(next_q) = corrected {
                self.query = next_q.clone();
                self.typed_at = now - SETTLE;
                self.suggest_asked = next_q.trim().to_string();
                *forced_submit = true;
                ui.blur();
            }
        }

        for i in 0..FILTERS.len() {
            let via_chip = ui.clicked(id_at("search-chip", i));
            let via_see_all = i > 0 && ui.clicked(id_at("search-see-all", i));
            if (via_chip || via_see_all) && self.filter != i {
                self.filter = i;
                self.loading_more = false;
                self.typed_at = now - SETTLE;
            }
        }

        if self.filter > 0 && !self.loading_more && ui.clicked(id("search-load-more")) {
            if let (Some(Ok(found)), Some(filter_key)) = (&self.results, FILTERS[self.filter].1) {
                if let Some(token) = found.continuation.clone() {
                    let q = self.query.trim().to_string();
                    if !q.is_empty() {
                        self.loading_more = true;
                        actions.push(SearchAction::LoadMore { query: q, filter: filter_key, token });
                    }
                }
            }
        }
    }

    fn refresh_library_hits(&mut self, query: &str, library: Option<&LibrarySnapshot>, hide_explicit: bool) {
        let Some(snap) = library else {
            self.library_hits.clear();
            self.library_key = None;
            return;
        };
        let key = LibraryCacheKey {
            query: query.to_string(),
            filter: self.filter,
            hide_explicit,
            counts: (snap.liked_ids.len(), snap.recent_songs.len(), snap.playlists.len(), snap.device_playlists.len()),
        };
        if self.library_key.as_ref() == Some(&key) {
            return;
        }
        self.library_hits = match_library(snap, query, self.filter, hide_explicit);
        self.library_key = Some(key);
    }

    fn chips<'a>(&self, ui: &mut Ui, width: f32) -> El<'a> {
        let mut strip = row().gap(10.0).scroll_x(id("search-chips")).pad(0.0, 40.0, 0.0, 0.0);
        for (i, (label, _)) in FILTERS.iter().enumerate() {
            let me = id_at("search-chip", i);
            let on = self.filter == i;
            let lit = hover(ui, me);
            let press = bounce(ui, me, 1.03, 0.95);
            strip = strip.child(
                row()
                    .id(me)
                    .h(40.0)
                    .px(22.0)
                    .radius(20.0)
                    .center()
                    .no_shrink()
                    .bg(if on { Color::WHITE } else { CHIP_GREY.lerp(Color::hex(0x3a3a3a), lit) })
                    .scale(press)
                    .child(text(*label, bold(14.0, if on { Color::BLACK } else { TEXT }))),
            );
        }
        // soft edge fade on the right of the chip strip
        let fade = paint(|p: &mut Painter<'_>, r: Rect| {
            p.scene.fill(r, 0.0, Fill::Linear { from: (r.x, 0.0), to: (r.right(), 0.0), start: Color::TRANSPARENT, end: Color::BLACK });
        })
        .absolute(Some(0.0), Some(0.0), Some(0.0), None)
        .w(56.0);
        div().w(width).h(40.0).clip().child(strip).child(fade)
    }

    fn side_panel<'a>(&'a self, ui: &mut Ui, history: &'a [String]) -> El<'a> {
        let mut panel = col().w_full().gap(22.0);
        if let Some((_, sug)) = &self.suggestions {
            if !sug.queries.is_empty() {
                let mut block = col().w_full().gap(4.0).child(text("Suggestions", bold(15.0, TEXT_SECONDARY)).margin(0.0, 0.0, 6.0, 6.0));
                for (i, q) in sug.queries.iter().take(6).enumerate() {
                    let me = id_at("search-suggest", i);
                    let lit = hover(ui, me);
                    block = block.child(
                        row()
                            .id(me)
                            .gap(14.0)
                            .pad(9.0, 12.0, 9.0, 8.0)
                            .radius(20.0)
                            .align_center()
                            .bg(Color::WHITE.with_alpha(0.06 * lit))
                            .child(row().size(34.0, 34.0).radius(17.0).center().no_shrink().bg(Color::WHITE.with_alpha(0.1)).child(icon("search", 15.0, TEXT)))
                            .child(text(q.as_str(), bold(15.0, TEXT).lines(1)).grow(1.0).min_w(0.0))
                            .child_if(lit > 0.01, || icon("arrowRight", 14.0, TEXT_SECONDARY).opacity(lit)),
                    );
                }
                panel = panel.child(block);
            }
        }
        let show_heading = self.suggestions.as_ref().is_some_and(|(_, s)| !s.queries.is_empty());
        panel.child(history_list(ui, history, show_heading))
    }

    fn results_view<'a>(&'a self, ui: &mut Ui, covers: &mut Covers<'_>, width: f32, query: &str) -> El<'a> {
        let mut list = col().w(width).gap(6.0);
        let top_id = self
            .results
            .as_ref()
            .and_then(|r| r.as_ref().ok())
            .and_then(|f| f.top.as_ref())
            .map(YTItem::id);

        match &self.results {
            None => {
                if !self.library_hits.is_empty() {
                    list = list.child(self.library_block(ui, covers, None));
                }
                if let Some((_, sug)) = &self.suggestions {
                    if !sug.items.is_empty() {
                        list = list.child(text("Instant matches", bold(17.0, TEXT_SECONDARY)).margin(10.0, 0.0, 4.0, 4.0));
                        for (i, item) in sug.items.iter().take(5).enumerate() {
                            list = list.child(result_row(ui, covers, item, id_at("search-instant", i), id_at("search-instant-more", i)));
                        }
                    }
                }
                return list.child(text("Searching...", font(14.0, TEXT_SECONDARY)).margin(8.0, 0.0, 0.0, 4.0));
            }
            Some(Err(message)) => {
                if !self.library_hits.is_empty() {
                    list = list.child(self.library_block(ui, covers, None));
                }
                return list.child(text(message.clone(), font(14.0, TEXT_SECONDARY)).margin(8.0, 0.0, 0.0, 4.0));
            }
            Some(Ok(found)) => {
                if let Some(banner) = correction_banner(ui, query, found) {
                    list = list.child(banner.margin(0.0, 0.0, 8.0, 2.0));
                }
                let mut index = 0usize;
                if let Some(top) = &found.top {
                    list = list.child(top_card(ui, covers, top).margin(0.0, 0.0, 12.0, 0.0));
                }
                if !self.library_hits.is_empty() {
                    let lib_block = self.library_block(ui, covers, top_id.as_deref());
                    list = list.child(lib_block);
                }
                for section in &found.sections {
                    if section.items.is_empty() {
                        continue;
                    }
                    list = list.child(section_header(ui, &section.title, section.items.len() > SECTION_PREVIEW_LIMIT));
                    for item in section.items.iter().take(SECTION_PREVIEW_LIMIT) {
                        list = list.child(result_row(ui, covers, item, id_at("search-row", index), id_at("search-more", index)));
                        index += 1;
                    }
                }
                for item in &found.items {
                    list = list.child(result_row(ui, covers, item, id_at("search-row", index), id_at("search-more", index)));
                    index += 1;
                }
                if self.filter > 0 && found.continuation.is_some() {
                    list = list.child(load_more_button(ui, self.loading_more).margin(14.0, 0.0, 0.0, 0.0));
                }
                if index == 0 && found.top.is_none() && self.library_hits.is_empty() {
                    list = list.child(text("Nothing came up. Try other words.", font(14.0, TEXT_SECONDARY)));
                }
            }
        }
        list.opacity(if self.loading { 0.55 } else { 1.0 })
    }

    fn library_block<'a>(&'a self, ui: &mut Ui, covers: &mut Covers<'_>, skip_id: Option<&str>) -> El<'a> {
        let mut items = self
            .library_hits
            .iter()
            .filter(|item| skip_id != Some(item.id().as_str()))
            .peekable();
        if items.peek().is_none() {
            return col();
        }
        let mut block = col().w_full().gap(4.0).child(
            row()
                .gap(7.0)
                .align_center()
                .margin(6.0, 0.0, 4.0, 4.0)
                .child(icon("library", 14.0, TEXT_SECONDARY))
                .child(text("From your library", bold(16.0, TEXT_SECONDARY))),
        );
        for (i, item) in items.enumerate() {
            block = block.child(result_row(ui, covers, item, id_at("search-lib", i), id_at("search-lib-more", i)));
        }
        block.margin(0.0, 0.0, 8.0, 0.0)
    }

    // moods and genres, two to a row, each card tinted with its own colour
    fn categories<'a>(&self, ui: &mut Ui, actions: &mut Vec<SearchAction>) -> El<'a> {
        let Some(Ok(sections)) = &self.moods else {
            let line = if matches!(self.moods, Some(Err(_))) { "Couldn't load the categories." } else { "" };
            return col().child(text(line, font(14.0, TEXT_SECONDARY)));
        };
        let mut grid = col().w_full().gap(26.0);
        let mut n = 0usize;
        for section in sections.iter().take(3) {
            let mut rows = col().w_full().gap(14.0).child(text(section.title.clone(), bold(17.0, TEXT_SECONDARY)).margin(0.0, 0.0, 0.0, 4.0));
            for pair in section.items.chunks(2) {
                let mut r = row().w_full().gap(14.0);
                for item in pair {
                    let me = id_at("search-mood", n);
                    n += 1;
                    let color = item.stripe_color.map(|c| Color::hex((c & 0xff_ffff) as u32)).unwrap_or(CARD_GREY);
                    if ui.clicked(me) {
                        actions.push(SearchAction::OpenCategory {
                            browse_id: item.browse_id.clone(),
                            params: item.params.clone(),
                            title: item.title.clone(),
                            color,
                        });
                    }
                    let lit = hover(ui, me);
                    let press = bounce(ui, me, 1.02, 0.97);
                    let dark = Color::rgba(color.r * 0.55, color.g * 0.55, color.b * 0.55, 1.0);
                    let card = div()
                        .id(me)
                        .grow(1.0)
                        .min_w(0.0)
                        .h(84.0)
                        .radius(26.0)
                        .clip()
                        .scale(press)
                        .child(
                            paint(move |p: &mut Painter<'_>, rect: Rect| {
                                p.scene.fill(
                                    rect,
                                    26.0,
                                    Fill::Linear { from: (rect.x, rect.y), to: (rect.right(), rect.bottom()), start: color.lerp(dark, 0.35 - 0.2 * lit), end: dark },
                                );
                                // tilted stand in tile in the corner like the phone genre cards
                                let tile = Rect::new(rect.right() - 58.0, rect.bottom() - 52.0, 64.0, 64.0);
                                p.scene.fill(tile, 12.0, Color::WHITE.with_alpha(0.14 + 0.06 * lit));
                            })
                            .absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0)),
                        )
                        .child(text(item.title.clone(), bold(16.0, TEXT).lines(2)).absolute(Some(16.0), Some(70.0), None, Some(18.0)));
                    r = r.child(card);
                }
                if pair.len() == 1 {
                    r = r.child(div().grow(1.0));
                }
                rows = rows.child(r);
            }
            grid = grid.child(rows);
        }
        grid
    }

    // a category page of playlists under a soft wash of its colour
    fn category_view<'a>(&'a self, ui: &mut Ui, covers: &mut Covers<'_>, frame: &Frame, top: f32) -> El<'a> {
        let Some(cat) = &self.category else { return col() };
        let color = cat.color;
        let wash = paint(move |p: &mut Painter<'_>, r: Rect| {
            p.scene.fill(r, 0.0, Fill::Linear { from: (0.0, r.y), to: (0.0, r.bottom()), start: Color::rgba(color.r * 0.7, color.g * 0.7, color.b * 0.7, 0.85), end: Color::TRANSPARENT });
        })
        .absolute(Some(0.0), Some(0.0), None, Some(0.0))
        .h(360.0);
        let back_me = id("search-category-back");
        let lit = hover(ui, back_me);
        let back = row()
            .id(back_me)
            .self_start()
            .gap(6.0)
            .px(14.0)
            .py(8.0)
            .radius(999.0)
            .bg(Color::BLACK.with_alpha(0.25 + 0.15 * lit))
            .child(icon("arrowLeft", 14.0, TEXT))
            .child(text("Search", bold(13.0, TEXT)));
        let mut body = col().w_full().gap(18.0).child(back).child(text(cat.title.clone(), bold(48.0, TEXT).tracking(-0.05)));
        match &cat.items {
            None => body = body.child(text("Opening...", font(14.0, TEXT_SECONDARY))),
            Some(Err(message)) => body = body.child(text(message.clone(), font(14.0, TEXT_SECONDARY))),
            Some(Ok(items)) => {
                let usable = (frame.width - frame.content_x - frame.gutter - 8.0).max(200.0);
                let per_row = ((usable + 18.0) / (190.0 + 18.0)).floor().max(2.0) as usize;
                let card_w = (usable - 18.0 * (per_row as f32 - 1.0)) / per_row as f32;
                let mut grid = col().w_full().gap(22.0);
                for (r, chunk) in items.chunks(per_row).enumerate() {
                    let mut line = row().w_full().gap(18.0).align_start();
                    for (k, item) in chunk.iter().enumerate() {
                        line = line.child(grid_card(ui, covers, item, r * per_row + k, card_w));
                    }
                    grid = grid.child(line);
                }
                body = body.child(grid);
            }
        }
        col()
            .scroll_y(id("search-category"))
            .w_full()
            .h_full()
            .child(wash)
            .child(col().w_full().pad(top + 16.0, frame.gutter, 140.0, frame.content_x + 8.0).child(body))
    }
}

fn section_filter_index(title: &str) -> Option<usize> {
    match title {
        "Songs" => Some(1),
        "Videos" => Some(2),
        "Albums" => Some(3),
        "Artists" => Some(4),
        "Playlists" => Some(5),
        _ => None,
    }
}

fn section_header<'a>(ui: &mut Ui, title: &str, has_more: bool) -> El<'a> {
    let chip = section_filter_index(title);
    let mut header = row()
        .w_full()
        .align_center()
        .margin(14.0, 0.0, 4.0, 4.0)
        .child(text(title.to_string(), bold(17.0, TEXT_SECONDARY)).grow(1.0).min_w(0.0));
    if let Some(chip_idx) = chip {
        let me = id_at("search-see-all", chip_idx);
        let lit = hover(ui, me);
        let label = if has_more { "See all" } else { "More" };
        header = header.child(
            row()
                .id(me)
                .gap(4.0)
                .px(10.0)
                .py(5.0)
                .radius(999.0)
                .align_center()
                .bg(Color::WHITE.with_alpha(0.08 * lit))
                .child(text(label, bold(12.5, TEXT_SECONDARY.lerp(TEXT, lit))))
                .child(icon("chevron", 11.0, TEXT_SECONDARY.lerp(TEXT, lit))),
        );
    }
    header
}

fn correction_banner<'a>(ui: &mut Ui, query: &str, found: &SearchOutcome) -> Option<El<'a>> {
    let (prefix, target) = if let Some(c) = found.corrected_query.as_deref().filter(|c| !c.eq_ignore_ascii_case(query)) {
        ("Showing results for", c)
    } else if let Some(d) = found.did_you_mean.as_deref().filter(|d| !d.eq_ignore_ascii_case(query)) {
        ("Did you mean", d)
    } else {
        return None;
    };
    let me = id("search-correction");
    let lit = hover(ui, me);
    Some(
        row()
            .gap(8.0)
            .align_center()
            .child(text(prefix, font(13.5, TEXT_SECONDARY)))
            .child(
                row()
                    .id(me)
                    .px(12.0)
                    .py(5.0)
                    .radius(999.0)
                    .bg(Color::WHITE.with_alpha(0.1 + 0.08 * lit))
                    .child(text(target.to_string(), bold(13.5, TEXT))),
            ),
    )
}

fn load_more_button<'a>(ui: &mut Ui, loading: bool) -> El<'a> {
    let me = id("search-load-more");
    let lit = hover(ui, me);
    let press = bounce(ui, me, 1.02, 0.97);
    row()
        .id(me)
        .self_start()
        .h(38.0)
        .px(20.0)
        .radius(19.0)
        .center()
        .bg(CHIP_GREY.lerp(Color::hex(0x3a3a3a), lit))
        .scale(press)
        .opacity(if loading { 0.6 } else { 1.0 })
        .child(text(if loading { "Loading more..." } else { "Load more" }, bold(13.5, TEXT)))
}

fn history_list<'a>(ui: &mut Ui, history: &'a [String], show_heading: bool) -> El<'a> {
    let mut list = col().gap(4.0);
    if show_heading && !history.is_empty() {
        list = list.child(text("Recent searches", bold(15.0, TEXT_SECONDARY)).margin(0.0, 0.0, 6.0, 6.0));
    }
    if history.is_empty() {
        if show_heading {
            return list;
        }
        return list.child(text("Your searches show up here.", font(14.0, TEXT_TERTIARY)).margin(6.0, 0.0, 0.0, 4.0));
    }
    for (i, item) in history.iter().enumerate().take(12) {
        let me = id_at("search-history", i);
        let forget = id_at("search-forget", i);
        let lit = hover(ui, me).max(hover(ui, forget));
        list = list.child(
            row()
                .id(me)
                .gap(16.0)
                .pad(9.0, 10.0, 9.0, 6.0)
                .radius(22.0)
                .align_center()
                .bg(Color::WHITE.with_alpha(0.05 * lit))
                .child(row().size(36.0, 36.0).radius(18.0).center().no_shrink().bg(Color::hex(0xd9d9d9)).child(icon("clock", 16.0, Color::hex(0x1a1a1a))))
                .child(text(item.as_str(), bold(16.0, TEXT).lines(1)).grow(1.0).min_w(0.0))
                .child_if(lit > 0.01, || {
                    row()
                        .id(forget)
                        .size(28.0, 28.0)
                        .radius(14.0)
                        .center()
                        .opacity(lit)
                        .bg(Color::WHITE.with_alpha(0.1))
                        .child(icon("close", 11.0, TEXT))
                }),
        );
    }
    list
}

// rounded card for the best answer with kind badge, explicit pill and play button
fn top_card<'a>(ui: &mut Ui, covers: &mut Covers<'_>, item: &'a YTItem) -> El<'a> {
    let me = id("search-top");
    let play = sub(me, 4);
    let lit = hover(ui, me);
    if ui.clicked(me) || ui.clicked(play) {
        covers.activate(item);
    }
    if ui.context_clicked(me) {
        covers.menu = Some(item.clone());
    }
    let round = matches!(item, YTItem::Artist(_));
    let art = artwork::artwork(covers, artwork::item_art(item), artwork::shape(item, 20.0), 112.0, 112.0).shadow(10.0, 28.0, Color::BLACK.with_alpha(0.4));
    let kind = item_kind(item);
    let explicit = item_explicit(item);
    let sub_line = item_top_subtitle(item);
    let meta = row()
        .gap(8.0)
        .align_center()
        .child(row().px(9.0).py(3.0).radius(999.0).no_shrink().bg(BADGE_BG).child(text(kind, bold(11.5, TEXT))))
        .child_if(explicit, explicit_badge)
        .child(text(sub_line, font(13.5, TEXT_SECONDARY).lines(1)).min_w(0.0));
    let words = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(6.0)
        .child(text(item_title(item), bold(26.0, TEXT).tracking(-0.04).lines(2)))
        .child(meta);
    let plays = !round;
    let play_lit = hover(ui, play);
    row()
        .id(me)
        .w_full()
        .p(22.0)
        .gap(20.0)
        .radius(36.0)
        .align_center()
        .bg(CARD_GREY.lerp(Color::hex(0x3d3d3d), lit))
        .child(art)
        .child(words)
        .child_if(plays, || {
            row()
                .id(play)
                .size(52.0, 52.0)
                .radius(26.0)
                .center()
                .no_shrink()
                .bg(Color::WHITE)
                .scale(1.0 + 0.06 * play_lit)
                .child(icon("play", 18.0, Color::BLACK).margin(0.0, 0.0, 0.0, 3.0))
        })
}

fn result_row<'a>(ui: &mut Ui, covers: &mut Covers<'_>, item: &'a YTItem, me: crate::ui::Id, more: crate::ui::Id) -> El<'a> {
    let lit = hover(ui, me).max(hover(ui, more));
    if ui.clicked(me) {
        covers.activate(item);
    }
    if ui.context_clicked(me) || ui.clicked(more) {
        covers.menu = Some(item.clone());
    }
    let art = artwork::artwork(covers, artwork::item_art(item), artwork::shape(item, 16.0), 62.0, 62.0);
    let explicit = item_explicit(item);
    let duration = item_duration(item);
    let sub_row = row()
        .gap(6.0)
        .align_center()
        .child_if(explicit, explicit_badge)
        .child(text(item_subtitle(item), font(13.0, TEXT_SECONDARY).lines(1)).grow(1.0).min_w(0.0));
    row()
        .id(me)
        .w_full()
        .gap(16.0)
        .p(6.0)
        .radius(22.0)
        .align_center()
        .bg(Color::WHITE.with_alpha(0.05 * lit))
        .child(art)
        .child(col().grow(1.0).min_w(0.0).gap(4.0).child(text(item_title(item), bold(15.5, TEXT).lines(1))).child(sub_row))
        .child_opt(duration.map(|d| text(d, font(12.5, TEXT_TERTIARY)).no_shrink().margin(0.0, 4.0, 0.0, 0.0)))
        .child_if(lit > 0.01, || {
            row()
                .id(more)
                .size(32.0, 32.0)
                .radius(16.0)
                .center()
                .no_shrink()
                .opacity(lit)
                .bg(Color::WHITE.with_alpha(0.1))
                .child(icon("more", 15.0, TEXT))
        })
}

fn explicit_badge<'a>() -> El<'a> {
    row()
        .size(16.0, 16.0)
        .radius(4.0)
        .center()
        .no_shrink()
        .bg(BADGE_BG)
        .child(text("E", bold(10.0, TEXT_SECONDARY)))
}

// a card in a category grid with cover on top and title underneath
fn grid_card<'a>(ui: &mut Ui, covers: &mut Covers<'_>, item: &'a YTItem, index: usize, w: f32) -> El<'a> {
    let me = id_at("search-grid", index);
    let lit = hover(ui, me);
    let press = bounce(ui, me, 1.0, 0.97);
    if ui.clicked(me) {
        covers.activate(item);
    }
    let art = artwork::artwork(covers, artwork::item_art(item), artwork::shape(item, 18.0), w, w)
        .shadow(8.0 + 4.0 * lit, 22.0, Color::BLACK.with_alpha(0.4))
        .scale(1.0 + 0.02 * lit);
    col()
        .id(me)
        .w(w)
        .no_shrink()
        .gap(8.0)
        .scale(press)
        .child(art)
        .child(text(item_title(item), bold(14.0, TEXT).lines(2)))
        .child(text(item_subtitle(item), font(12.5, TEXT_SECONDARY).lines(1)))
}

fn item_kind(item: &YTItem) -> &'static str {
    match item {
        YTItem::Song(s) if s.is_video() => "Video",
        YTItem::Song(_) => "Song",
        YTItem::Album(_) => "Album",
        YTItem::Artist(_) => "Artist",
        YTItem::Playlist(_) => "Playlist",
    }
}

fn item_explicit(item: &YTItem) -> bool {
    match item {
        YTItem::Song(s) => s.explicit,
        YTItem::Album(a) => a.explicit,
        _ => false,
    }
}

fn item_duration(item: &YTItem) -> Option<String> {
    match item {
        YTItem::Song(s) => s.duration.filter(|&d| d > 0).map(format_duration),
        _ => None,
    }
}

fn format_duration(secs: i64) -> String {
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    let s = secs % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

fn item_title(item: &YTItem) -> String {
    match item {
        YTItem::Song(s) => s.title.clone(),
        YTItem::Album(a) => a.title.clone(),
        YTItem::Artist(a) => a.title.clone(),
        YTItem::Playlist(p) => p.title.clone(),
    }
}

fn item_top_subtitle(item: &YTItem) -> String {
    match item {
        YTItem::Song(s) => {
            let mut parts = Vec::new();
            let names = s.artist_names();
            if !names.is_empty() {
                parts.push(names);
            }
            if let Some(album) = &s.album {
                if !album.name.is_empty() && !album.name.eq_ignore_ascii_case(&s.title) {
                    parts.push(album.name.clone());
                }
            }
            if let Some(dur) = s.duration.filter(|&d| d > 0) {
                parts.push(format_duration(dur));
            }
            parts.join(" · ")
        }
        YTItem::Artist(a) => strip_leading_kind(a.subtitle.as_deref().unwrap_or(""), "Artist"),
        other => item_subtitle(other),
    }
}

fn strip_leading_kind(sub: &str, kind: &str) -> String {
    for sep in [" · ", " • ", " - "] {
        let prefix = format!("{kind}{sep}");
        if let Some(rest) = sub.strip_prefix(&prefix) {
            return rest.to_string();
        }
    }
    if sub.eq_ignore_ascii_case(kind) {
        String::new()
    } else {
        sub.to_string()
    }
}

fn item_subtitle(item: &YTItem) -> String {
    match item {
        YTItem::Song(s) => {
            let names = s.artist_names();
            let album = s.album.as_ref().map(|a| a.name.as_str()).filter(|a| !a.is_empty() && !a.eq_ignore_ascii_case(&s.title));
            match (!names.is_empty(), album) {
                (true, Some(alb)) => format!("{names} · {alb}"),
                (true, None) => names,
                (false, Some(alb)) => alb.to_string(),
                (false, None) if s.is_video() => "Video".into(),
                (false, None) => "Song".into(),
            }
        }
        YTItem::Album(a) => {
            let names = a.artists.iter().map(|x| x.name.as_str()).collect::<Vec<_>>().join(", ");
            match a.year {
                Some(y) if !names.is_empty() => format!("{names} · {y}"),
                Some(y) => y.to_string(),
                None => names,
            }
        }
        YTItem::Artist(a) => a.subtitle.clone().unwrap_or_else(|| "Artist".into()),
        YTItem::Playlist(p) => match (&p.author, &p.song_count_text) {
            (Some(a), Some(c)) if !a.is_empty() && !c.is_empty() => format!("{a} · {c}"),
            (Some(a), _) if !a.is_empty() => a.clone(),
            (_, Some(c)) if !c.is_empty() => c.clone(),
            _ => "Playlist".into(),
        },
    }
}

// instant accent folded search across liked songs, listening history and playlists
fn match_library(snap: &LibrarySnapshot, query: &str, filter: usize, hide_explicit: bool) -> Vec<YTItem> {
    if parse_youtube_url(query).is_some() {
        return Vec::new();
    }
    let q_phrase = fold_phrase(query);
    let q_words = search_words(query);
    if q_phrase.is_empty() || q_words.is_empty() {
        return Vec::new();
    }

    let want_songs = matches!(filter, 0 | 1 | 2);
    let want_playlists = matches!(filter, 0 | 5);
    let mut scored: Vec<(i32, YTItem)> = Vec::new();

    if want_songs {
        let liked: HashSet<&str> = snap.liked_ids.iter().map(String::as_str).collect();
        let mut seen: HashSet<&str> = HashSet::new();
        let pool = snap
            .liked_songs
            .iter()
            .chain(snap.recent_songs.iter())
            .chain(snap.forgotten_favorites.iter())
            .chain(snap.gacha_pool.iter());
        for song in pool {
            if !seen.insert(song.id.as_str()) {
                continue;
            }
            if hide_explicit && song.explicit {
                continue;
            }
            if filter == 1 && song.is_video() {
                continue;
            }
            if filter == 2 && !song.is_video() {
                continue;
            }
            if let Some(score) = score_library_song(song, &q_phrase, &q_words, liked.contains(song.id.as_str())) {
                scored.push((score, YTItem::Song(song.clone())));
            }
        }
    }

    if want_playlists {
        for pl in snap.playlists.iter().chain(snap.device_playlists.iter()) {
            if let Some(score) = score_library_playlist(pl, &q_phrase, &q_words) {
                scored.push((score, playlist_summary_to_item(pl)));
            }
        }
    }

    scored.sort_by(|a, b| b.0.cmp(&a.0));
    scored.into_iter().take(4).map(|(_, item)| item).collect()
}

fn words_match(haystack: &str, words: &[String]) -> bool {
    let tokens: Vec<&str> = haystack.split_whitespace().collect();
    words.iter().all(|w| {
        tokens.iter().any(|t| t.starts_with(w.as_str())) || (words.len() == 1 && w.chars().count() >= 3 && haystack.contains(w.as_str()))
    })
}

fn score_library_song(song: &SongItem, q_phrase: &str, q_words: &[String], is_liked: bool) -> Option<i32> {
    let title_p = fold_phrase(&song.title);
    let artist_p = fold_phrase(&song.artist_names());
    let album_p = song.album.as_ref().map(|a| fold_phrase(&a.name)).unwrap_or_default();
    let haystack = format!("{title_p} {artist_p} {album_p}");
    if !words_match(&haystack, q_words) {
        return None;
    }
    let mut score = 40;
    if title_p == q_phrase {
        score += 200;
    } else if title_p.starts_with(q_phrase) {
        score += 120;
    } else if title_p.contains(q_phrase) {
        score += 80;
    }
    if artist_p == q_phrase || artist_p.starts_with(q_phrase) {
        score += 70;
    } else if !artist_p.is_empty() && artist_p.contains(q_phrase) {
        score += 35;
    }
    if is_liked {
        score += 30;
    }
    Some(score)
}

fn score_library_playlist(pl: &PlaylistSummary, q_phrase: &str, q_words: &[String]) -> Option<i32> {
    let name_p = fold_phrase(&pl.name);
    let desc_p = pl.description.as_deref().map(fold_phrase).unwrap_or_default();
    let haystack = format!("{name_p} {desc_p}");
    if !words_match(&haystack, q_words) {
        return None;
    }
    let mut score = 30;
    if name_p == q_phrase {
        score += 200;
    } else if name_p.starts_with(q_phrase) {
        score += 120;
    } else if name_p.contains(q_phrase) {
        score += 80;
    }
    if pl.is_pinned {
        score += 25;
    }
    Some(score)
}

fn playlist_summary_to_item(pl: &PlaylistSummary) -> YTItem {
    let picked_cover = pl.cover.as_deref().and_then(|c| match parse_cover_choice(Some(c)) {
        Some(CoverChoice::Picked(path)) => Some(path),
        _ => None,
    });
    let count = pl.song_ids.len();
    let count_text = if count == 1 { "1 song".to_string() } else { format!("{count} songs") };
    YTItem::Playlist(PlaylistItem {
        id: pl.id.clone(),
        title: pl.name.clone(),
        author: pl.device_name.clone().or_else(|| Some("Your playlist".into())),
        song_count_text: Some(count_text),
        thumbnail: picked_cover.or_else(|| pl.covers.first().cloned()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use mochy_core::library::MonthRecap;
    use mochy_core::youtube::models::{AlbumRef, ArtistRef};

    fn sample_song(id: &str, title: &str, artist: &str, explicit: bool) -> SongItem {
        SongItem {
            id: id.into(),
            title: title.into(),
            artists: vec![ArtistRef { name: artist.into(), id: None }],
            album: Some(AlbumRef { name: "After Hours".into(), id: "MPREb_1".into() }),
            duration: Some(200),
            thumbnail: String::new(),
            explicit,
            music_video_type: Some("MUSIC_VIDEO_TYPE_ATV".into()),
            source: None,
        }
    }

    fn sample_snapshot() -> LibrarySnapshot {
        LibrarySnapshot {
            liked_ids: vec!["s1".into(), "s2".into()],
            liked_songs: vec![
                sample_song("s1", "Crazy In Love", "Beyoncé", false),
                sample_song("s2", "Explicit Track", "The Weeknd", true),
            ],
            recent_songs: vec![sample_song("s3", "Blinding Lights", "The Weeknd", false)],
            playlists: vec![PlaylistSummary {
                id: "pl1".into(),
                name: "Late Night Drive".into(),
                created_at: 0,
                song_ids: vec!["s1".into(), "s3".into()],
                is_pinned: true,
                covers: vec![],
                cover: Some("gt".into()),
                description: Some("synthwave and pop".into()),
                device_name: None,
                device_id: None,
            }],
            on_repeat: None,
            forgotten_favorites: vec![],
            gacha_pool: vec![],
            recap: MonthRecap { month_label: String::new(), plays: 0, minutes: 0, top_songs: vec![], top_artists: vec![] },
            device_playlists: vec![],
        }
    }

    #[test]
    fn match_library_finds_accented_songs_playlists_and_hides_explicit() {
        let snap = sample_snapshot();
        let hits = match_library(&snap, "beyonce", 0, false);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].title(), "Crazy In Love");

        let explicit_hidden = match_library(&snap, "weeknd", 0, true);
        assert_eq!(explicit_hidden.len(), 1);
        assert_eq!(explicit_hidden[0].title(), "Blinding Lights");

        let pl_hits = match_library(&snap, "late night", 5, false);
        assert_eq!(pl_hits.len(), 1);
        assert_eq!(pl_hits[0].title(), "Late Night Drive");

        assert!(match_library(&snap, "beyonce", 4, false).is_empty());
    }

    #[test]
    fn accept_more_dedups_items_and_updates_token() {
        let mut page = SearchPage::default();
        page.query = "weeknd".into();
        page.filter = 1;
        page.loading_more = true;
        page.results = Some(Ok(SearchOutcome {
            items: vec![YTItem::Song(sample_song("s1", "Blinding Lights", "The Weeknd", false))],
            continuation: Some("tok1".into()),
            ..SearchOutcome::default()
        }));
        page.accept_more(
            "weeknd".into(),
            "songs".into(),
            Ok((
                vec![
                    YTItem::Song(sample_song("s1", "Blinding Lights", "The Weeknd", false)),
                    YTItem::Song(sample_song("s2", "Starboy", "The Weeknd", false)),
                ],
                Some("tok2".into()),
            )),
        );
        assert!(!page.loading_more);
        let outcome = page.results.as_ref().unwrap().as_ref().unwrap();
        assert_eq!(outcome.items.len(), 2);
        assert_eq!(outcome.continuation.as_deref(), Some("tok2"));
    }

    #[test]
    fn section_filter_index_maps_all_known_sections() {
        assert_eq!(section_filter_index("Songs"), Some(1));
        assert_eq!(section_filter_index("Videos"), Some(2));
        assert_eq!(section_filter_index("Albums"), Some(3));
        assert_eq!(section_filter_index("Artists"), Some(4));
        assert_eq!(section_filter_index("Playlists"), Some(5));
        assert_eq!(section_filter_index("Other"), None);
    }
}
