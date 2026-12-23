//! Radio Browser (radio-browser.info): an open directory of internet radio
//! stations, free and without an account. Its servers are found through
//! `all.api.radio-browser.info`; it asks for a User-Agent saying who's asking,
//! and for a "click" when a station is played (that's how its popular list works).

use super::station_track;
use crate::model::Track;
use crate::source::json::{number, text};
use serde_json::Value;
use std::sync::Mutex;
use std::time::Duration;

const USER_AGENT: &str = concat!("dust/", env!("CARGO_PKG_VERSION"), " ( https://github.com/domknez/dust )");
const DIRECTORY: &str = "https://all.api.radio-browser.info/json/servers";
/// Used when the list of servers can't be had.
const FALLBACK: &str = "de1.api.radio-browser.info";
/// Stations in a list.
const STATIONS: u32 = 100;
/// Genres offered.
const TAGS: u32 = 200;
/// What dust can play: no HLS, no codecs it has no decoder for.
const CODECS: [&str; 5] = ["MP3", "AAC", "AAC+", "OGG", "VORBIS"];

/// The server picked for this run.
static SERVER: Mutex<Option<String>> = Mutex::new(None);

fn agent() -> ureq::Agent {
    crate::http::agent(USER_AGENT, Some(Duration::from_secs(15)))
}

/// A server of the directory's, picked at random once per run.
fn server() -> String {
    let mut server = SERVER.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(name) = server.as_ref() {
        return name.clone();
    }
    let names: Vec<String> = agent()
        .get(DIRECTORY)
        .call()
        .ok()
        .and_then(|mut r| r.body_mut().read_json::<Value>().ok())
        .and_then(|v| v.as_array().map(|a| a.iter().filter_map(|s| s["name"].as_str().map(str::to_string)).collect()))
        .unwrap_or_default();
    let picked = if names.is_empty() { FALLBACK.to_string() } else { names[fastrand::usize(..names.len())].clone() };
    *server = Some(picked.clone());
    picked
}

fn get(path: &str, query: &[(&str, &str)]) -> Result<Value, String> {
    let mut request = agent().get(format!("https://{}{path}", server()));
    for (k, v) in query {
        request = request.query(*k, *v);
    }
    let mut reply = request.call().map_err(|e| {
        // Another server may do better next time.
        *SERVER.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = None;
        format!("Radio Browser: {e}")
    })?;
    reply.body_mut().read_json().map_err(|e| format!("Radio Browser: {e}"))
}

/// What to list: the most played, or those matching a name, a genre or a country.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Search {
    pub name: String,
    pub tag: String,
    /// Two-letter code.
    pub country: String,
    /// The least bitrate, kbps; 0 for any (stations that don't say theirs too).
    pub min_bitrate: u16,
}

/// Stations matching `search`, the most played first.
pub fn stations(search: &Search) -> Result<Vec<Track>, String> {
    let limit = STATIONS.to_string();
    let mut query = vec![("hidebroken", "true"), ("order", "clickcount"), ("reverse", "true"), ("limit", limit.as_str())];
    if !search.name.trim().is_empty() {
        query.push(("name", search.name.trim()));
    }
    if !search.tag.is_empty() {
        query.push(("tag", &search.tag));
        query.push(("tagExact", "true"));
    }
    if !search.country.is_empty() {
        query.push(("countrycode", &search.country));
    }
    let min_bitrate = search.min_bitrate.to_string();
    if search.min_bitrate > 0 {
        query.push(("bitrateMin", &min_bitrate));
    }
    let stations = parse_stations(&get("/json/stations/search", &query)?);
    Ok(at_least(stations, search.min_bitrate))
}

/// The genres with the most stations. Stations tag themselves with places and
/// words like "music" too: those are left out.
pub fn tags() -> Result<Vec<String>, String> {
    let limit = (TAGS * 3).to_string();
    let v = get("/json/tags", &[("order", "stationcount"), ("reverse", "true"), ("hidebroken", "true"), ("limit", &limit)])?;
    let places: Vec<String> =
        countries().unwrap_or_default().into_iter().flat_map(|(code, name)| [code.to_lowercase(), name.to_lowercase()]).collect();
    let names = v.as_array().map(|a| a.iter().filter_map(|t| t["name"].as_str().map(str::to_string)).collect()).unwrap_or_default();
    Ok(genres(names, &places))
}

/// Words stations tag themselves with that aren't genres.
const NOT_GENRES: [&str; 22] = [
    "music",
    "radio",
    "fm",
    "am",
    "online",
    "internet",
    "webradio",
    "web radio",
    "station",
    "local",
    "community",
    "public radio",
    "usa",
    "united states",
    "uk",
    "united kingdom",
    "english",
    "spanish",
    "deutsch",
    "german",
    "french",
    "español",
];

/// Parts of the world stations tag themselves with ("western-europe").
const REGIONS: [&str; 5] = ["america", "europe", "asia", "africa", "oceania"];

/// The `names` that are genres, at most [`TAGS`]: not places or [`REGIONS`], not
/// [`NOT_GENRES`].
fn genres(names: Vec<String>, places: &[String]) -> Vec<String> {
    names
        .into_iter()
        .map(|n| n.trim().to_string())
        .filter(|n| {
            !n.is_empty()
                && !NOT_GENRES.contains(&n.as_str())
                && !places.iter().any(|p| p == n)
                && !n.split([' ', '-', '_']).any(|word| REGIONS.contains(&word))
        })
        .take(TAGS as usize)
        .collect()
}

/// Countries with stations: (code, name), those with the most first.
pub fn countries() -> Result<Vec<(String, String)>, String> {
    let v = get("/json/countries", &[("order", "stationcount"), ("reverse", "true"), ("hidebroken", "true")])?;
    Ok(v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|c| Some((c["iso_3166_1"].as_str()?.to_string(), country_name(c["name"].as_str()?))))
                .filter(|(code, _)| code.len() == 2)
                .collect()
        })
        .unwrap_or_default())
}

/// Official names as the directory has them, said the usual way.
const COUNTRY_NAMES: [(&str, &str); 18] = [
    ("United States Of America", "United States"),
    ("United Kingdom Of Great Britain And Northern Ireland", "United Kingdom"),
    ("Russian Federation", "Russia"),
    ("Bolivarian Republic Of Venezuela", "Venezuela"),
    ("Plurinational State Of Bolivia", "Bolivia"),
    ("Islamic Republic Of Iran", "Iran"),
    ("Republic Of Korea", "South Korea"),
    ("Democratic Peoples Republic Of Korea", "North Korea"),
    ("Democratic Republic Of The Congo", "DR Congo"),
    ("Republic Of North Macedonia", "North Macedonia"),
    ("State Of Palestine", "Palestine"),
    ("Holy See", "Vatican City"),
    ("Republic Of Moldova", "Moldova"),
    ("United Republic Of Tanzania", "Tanzania"),
    ("Syrian Arab Republic", "Syria"),
    ("Lao Peoples Democratic Republic", "Laos"),
    ("Viet Nam", "Vietnam"),
    ("Taiwan, Republic Of China", "Taiwan"),
];

/// A country's name without "The" in front, shortened when it's an official
/// mouthful, and with "of", "and" and "the" in lower case inside it.
fn country_name(name: &str) -> String {
    let name = name.trim();
    let name = name.strip_prefix("The ").unwrap_or(name);
    if let Some((_, short)) = COUNTRY_NAMES.iter().find(|(long, _)| long.eq_ignore_ascii_case(name)) {
        return short.to_string();
    }
    name.split(' ')
        .enumerate()
        .map(|(i, word)| match word {
            "Of" | "And" | "The" if i > 0 => word.to_lowercase(),
            _ => word.to_string(),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Tell the directory a station was played; in the background, nothing if it fails.
pub fn click(uuid: &str) {
    let uuid = uuid.to_string();
    let _ = std::thread::Builder::new().name("radio-click".into()).spawn(move || {
        if let Err(e) = get(&format!("/json/url/{uuid}"), &[]) {
            log_debug!("radio: click not counted: {e}");
        }
    });
}

/// The `stations` streaming at least `kbps` (all when 0); the directory is asked
/// for those already, this makes sure.
fn at_least(stations: Vec<Track>, kbps: u16) -> Vec<Track> {
    if kbps == 0 {
        return stations;
    }
    stations.into_iter().filter(|t| t.station().is_some_and(|s| s.bitrate >= u32::from(kbps))).collect()
}

/// Stations dust can play, as tracks.
fn parse_stations(v: &Value) -> Vec<Track> {
    v.as_array().map(|a| a.iter().filter_map(parse_station).collect()).unwrap_or_default()
}

fn parse_station(v: &Value) -> Option<Track> {
    let codec = text(&v["codec"]).to_ascii_uppercase();
    if number(&v["hls"]) == 1 || !CODECS.contains(&codec.as_str()) {
        return None;
    }
    let url = Some(text(&v["url_resolved"])).filter(|u| !u.is_empty()).unwrap_or_else(|| text(&v["url"]));
    let uuid = text(&v["stationuuid"]);
    if url.is_empty() || uuid.is_empty() {
        return None;
    }
    let station = crate::model::Station {
        uuid,
        url,
        homepage: text(&v["homepage"]),
        country: text(&v["countrycode"]).to_ascii_uppercase(),
        tags: text(&v["tags"]).split(',').map(str::trim).filter(|t| !t.is_empty()).map(str::to_string).collect(),
        codec,
        bitrate: number(&v["bitrate"]) as u32,
    };
    Some(station_track(text(&v["name"]).trim(), &text(&v["favicon"]), station))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn genres_are_not_places_or_plain_words() {
        let names = ["pop", "usa", "music", "croatia", "rock", "south-america", " jazz ", "", "americana", "western europe"]
            .map(String::from)
            .to_vec();
        assert_eq!(genres(names, &["croatia".into(), "hr".into()]), ["pop", "rock", "jazz", "americana"]);
    }

    #[test]
    fn countries_are_named_the_usual_way() {
        assert_eq!(country_name("The United States Of America"), "United States");
        assert_eq!(country_name("The United Kingdom Of Great Britain And Northern Ireland"), "United Kingdom");
        assert_eq!(country_name("The Netherlands"), "Netherlands");
        assert_eq!(country_name("Bosnia And Herzegovina"), "Bosnia and Herzegovina");
        assert_eq!(country_name("The Republic Of Korea"), "South Korea");
        assert_eq!(country_name("Saint Vincent And The Grenadines"), "Saint Vincent and the Grenadines");
        assert_eq!(country_name("Croatia"), "Croatia");
    }

    #[test]
    fn stations_dust_can_play_are_kept() {
        let v = json!([
            {"stationuuid": "a1", "name": " Jazz FM ", "url": "http://x/pls", "url_resolved": "http://x/live", "homepage": "https://jazz",
             "favicon": "https://jazz/logo.png", "countrycode": "gb", "tags": "jazz, smooth,", "codec": "MP3", "bitrate": 128, "hls": 0},
            {"stationuuid": "a2", "name": "HLS", "url_resolved": "http://y/live.m3u8", "codec": "AAC", "hls": 1},
            {"stationuuid": "a3", "name": "Opus", "url_resolved": "http://z/live", "codec": "OPUS", "hls": 0},
            {"stationuuid": "a4", "name": "Old", "url": "http://w/live", "url_resolved": "", "codec": "aac+", "hls": 0}
        ]);
        let tracks = parse_stations(&v);
        assert_eq!(tracks.iter().map(|t| t.title.as_str()).collect::<Vec<_>>(), ["Jazz FM", "Old"]);
        let jazz = tracks[0].station().unwrap();
        assert_eq!(
            (jazz.url.as_str(), jazz.country.as_str(), jazz.tags.clone(), jazz.bitrate),
            ("http://x/live", "GB", vec!["jazz".to_string(), "smooth".into()], 128)
        );
        assert_eq!(tracks[0].art.as_ref().unwrap().as_str(), "radio:https://jazz/logo.png");
        assert_eq!(tracks[1].station().unwrap().url, "http://w/live", "the url as given when there's no resolved one");
    }

    #[test]
    fn stations_below_the_least_bitrate_are_left_out() {
        let v = json!([
            {"stationuuid": "a", "name": "Low", "url": "http://a", "codec": "MP3", "bitrate": 128},
            {"stationuuid": "b", "name": "High", "url": "http://b", "codec": "MP3", "bitrate": 320},
            {"stationuuid": "c", "name": "Unknown", "url": "http://c", "codec": "AAC", "bitrate": 0}
        ]);
        let names = |kbps| at_least(parse_stations(&v), kbps).into_iter().map(|t| t.title).collect::<Vec<_>>();
        assert_eq!(names(0), ["Low", "High", "Unknown"]);
        assert_eq!(names(320), ["High"], "a station that doesn't say its bitrate isn't known to be good");
    }
}

/// Live: `cargo test radio::browser::live -- --ignored --nocapture`.
#[cfg(test)]
mod live {
    use super::*;

    #[test]
    #[ignore]
    fn live() {
        let popular = stations(&Search::default()).unwrap();
        let jazz = stations(&Search { tag: "jazz".into(), ..Default::default() }).unwrap();
        let croatia = stations(&Search { country: "HR".into(), ..Default::default() }).unwrap();
        let found = stations(&Search { name: "paradise".into(), ..Default::default() }).unwrap();
        let best = stations(&Search { min_bitrate: 320, ..Default::default() }).unwrap();
        assert!(!best.is_empty() && best.iter().all(|t| t.station().unwrap().bitrate >= 320));
        let (tags, countries) = (tags().unwrap(), countries().unwrap());
        eprintln!(
            "popular {} (first {:?}), jazz {}, HR {}, 'paradise' {}",
            popular.len(),
            popular.first().map(|t| &t.title),
            jazz.len(),
            croatia.len(),
            found.len()
        );
        eprintln!("tags {:?}…, countries {} (first {:?})", &tags[..5.min(tags.len())], countries.len(), countries.first());
        assert!(
            !popular.is_empty()
                && !jazz.is_empty()
                && !croatia.is_empty()
                && !found.is_empty()
                && !tags.is_empty()
                && !countries.is_empty()
        );
    }
}
