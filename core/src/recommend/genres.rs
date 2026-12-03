// which youtube genres someone listens to, itunes knows an artist's genre and youtube doesn't, so top artists are looked up there once a session (ListeningGenres.kt)

use crate::youtube::models::MoodItem;
use reqwest::Client;
use serde_json::Value;
use std::collections::HashMap;
use std::time::Duration;
use tokio::sync::Mutex;

const LOOKUP_TIMEOUT: Duration = Duration::from_secs(8);

// genre families, most specific first, so k-pop is tried before pop, latin before pop, alternative before rock and pop, and metal before rock
const FAMILIES: &[(&[&str], &[&str])] = &[
    (&["k-pop"], &["k-pop", "kpop"]),
    (&["j-pop", "anime"], &["j-pop", "jpop"]),
    (&["mandopop", "cantopop", "c-pop", "chinese"], &["mandopop", "cantopop"]),
    (&["hip-hop", "hip hop", "rap"], &["hip-hop", "hip hop", "hiphop", "rap"]),
    (&["r&b", "soul", "funk"], &["r&b", "soul"]),
    (&["electronic", "dance", "house", "techno", "trance", "edm", "dubstep"], &["dance", "electr", "elektr", "dansa", "électr", "eletr"]),
    (&["metal"], &["metal"]),
    (&["latin", "reggaeton", "salsa", "bachata"], &["latin"]),
    (&["alternative", "indie"], &["indie", "altern"]),
    (&["rock", "punk", "grunge"], &["rock"]),
    (&["jazz"], &["jazz"]),
    (&["classical", "opera"], &["classical", "klasik", "clásic", "classiq", "klassik", "clássic", "classic"]),
    (&["country", "americana"], &["country"]),
    (&["reggae", "dancehall", "caribbean"], &["reggae"]),
    (&["blues"], &["blues"]),
    (&["folk", "singer/songwriter", "acoustic"], &["folk", "akustik", "acoustic", "acústic"]),
    (&["christian", "gospel"], &["christian", "gospel", "kristen", "rohani", "cristian", "chrétien"]),
    (&["soundtrack"], &["soundtrack", "musical"]),
    (&["afro", "african", "amapiano"], &["afric", "afrika", "afro"]),
    (&["arabic"], &["arab"]),
    (&["bollywood", "indian", "hindi", "punjabi", "tamil"], &["india"]),
    (&["brazil", "mpb", "sertanejo", "samba", "bossa"], &["brazil", "brasil"]),
    (&["dangdut"], &["dangdut"]),
    (&["pop"], &["pop"]),
];

// artist name to its itunes genre, and a miss is remembered too so it isn't asked about again
#[derive(Default)]
pub(super) struct ArtistGenres {
    known: Mutex<HashMap<String, Option<String>>>,
}

impl ArtistGenres {
    // itunes' main genre for an artist, like hip-hop/rap, k-pop or alternative
    pub async fn lookup(&self, http: &Client, artist: &str) -> Option<String> {
        let name = artist.trim();
        let key = name.to_lowercase();
        if key.is_empty() {
            return None;
        }
        if let Some(known) = self.known.lock().await.get(&key) {
            return known.clone();
        }
        let genre = ask_itunes(http, name).await;
        let mut known = self.known.lock().await;
        if known.len() >= 256 {
            known.clear();
        }
        known.insert(key, genre.clone());
        genre
    }
}

// the same name if itunes has one, otherwise its top hit
async fn ask_itunes(http: &Client, name: &str) -> Option<String> {
    let params = [("term", name), ("media", "music"), ("entity", "musicArtist"), ("limit", "5")];
    let url = url::Url::parse_with_params("https://itunes.apple.com/search", &params).ok()?;
    let answer = http.get(url).header("User-Agent", "Mozilla/5.0").timeout(LOOKUP_TIMEOUT).send().await.ok()?;
    let body: Value = answer.error_for_status().ok()?.json().await.ok()?;
    let results = body.get("results")?.as_array()?;
    let wanted = name.to_lowercase();
    let artist_name = |r: &Value| r.get("artistName").and_then(Value::as_str).unwrap_or_default().trim().to_lowercase();
    let hit = results.iter().find(|r| artist_name(r) == wanted).or_else(|| results.first())?;
    let genre = hit.get("primaryGenreName")?.as_str()?.trim();
    (!genre.is_empty()).then(|| genre.to_string())
}

// the youtube tile an itunes genre belongs to, tiles come in the listener's language so they match on stems, an exact title first so pop never lands on k-pop
pub(super) fn matching_tile(itunes: &str, tiles: &[MoodItem]) -> Option<usize> {
    let genre = itunes.to_lowercase();
    let (_, youtube) = FAMILIES.iter().find(|(names, _)| names.iter().any(|n| genre.contains(n)))?;
    let titles: Vec<String> = tiles.iter().map(|t| t.title.trim().to_lowercase()).collect();
    titles.iter().position(|t| youtube.contains(&t.as_str())).or_else(|| titles.iter().position(|t| youtube.iter().any(|y| t.contains(y))))
}

// false for the grid's odd ones out, like decades or family
pub(super) fn is_genre(title: &str) -> bool {
    let t = title.to_lowercase();
    FAMILIES.iter().any(|(_, youtube)| youtube.iter().any(|y| t.contains(y)))
}

// how many tiles read as genres, to tell youtube's genres grid from its moods grid
pub(super) fn genre_score(tiles: &[MoodItem]) -> usize {
    tiles.iter().filter(|t| is_genre(&t.title)).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tile(title: &str) -> MoodItem {
        MoodItem { title: title.into(), stripe_color: None, browse_id: title.into(), params: None }
    }

    #[test]
    fn pop_lands_on_pop_and_not_k_pop() {
        let tiles = [tile("K-Pop"), tile("Pop"), tile("Rock")];
        assert_eq!(matching_tile("Pop", &tiles), Some(1));
        assert_eq!(matching_tile("K-Pop", &tiles), Some(0));
        assert_eq!(matching_tile("Hard Rock", &tiles), Some(2));
        assert_eq!(matching_tile("Polka", &tiles), None);
    }

    #[test]
    fn odd_tiles_are_not_genres() {
        assert!(is_genre("Hip-Hop"));
        assert!(!is_genre("Decades"));
        assert!(!is_genre("Family"));
    }
}
