//! Lists made from the play history ([`Plays`](crate::ui::plays)), opened like
//! playlists: on repeat, found lately, not heard in a while, never skipped.

use crate::model::Track;
use crate::ui::plays::Play;
use std::collections::HashMap;

pub const DAY: u64 = 24 * 60 * 60;

/// Lists made from the play history, opened like playlists.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Smart {
    /// Most heard in the last [`ON_REPEAT_DAYS`].
    OnRepeat,
    /// First heard in the last [`DISCOVERED_DAYS`] and heard again since.
    Discovered,
    /// Liked, or heard through [`OFTEN`] or more, but not in the last
    /// [`FORGOTTEN_DAYS`].
    Forgotten,
    /// Heard through [`OFTEN`] or more and never skipped.
    NeverSkipped,
}

/// Tracks in each list, at most.
const SMART_MOST: usize = 50;
/// The lists' windows, in days, and how often a track must be heard through.
const ON_REPEAT_DAYS: u64 = 30;
const DISCOVERED_DAYS: u64 = 45;
const FORGOTTEN_DAYS: u64 = 60;
/// Heard through this often: again (on repeat, found lately), often (the rest).
const AGAIN: u32 = 2;
const OFTEN: u32 = 3;

impl Smart {
    pub const ALL: [Smart; 4] = [Smart::OnRepeat, Smart::Discovered, Smart::Forgotten, Smart::NeverSkipped];

    pub fn title(self) -> &'static str {
        match self {
            Smart::OnRepeat => "On repeat",
            Smart::Discovered => "Found lately",
            Smart::Forgotten => "Not heard in a while",
            Smart::NeverSkipped => "Never skipped",
        }
    }

    pub fn about(self) -> String {
        match self {
            Smart::OnRepeat => format!("What you played most in the last {ON_REPEAT_DAYS} days"),
            Smart::Discovered => format!("First heard in the last {DISCOVERED_DAYS} days, and played again since"),
            Smart::Forgotten => format!("Liked or played often, but not in the last {FORGOTTEN_DAYS} days"),
            Smart::NeverSkipped => format!("Played {OFTEN} times or more and never skipped"),
        }
    }
}

/// One track's plays, for the lists.
struct TrackPlays<'a> {
    track: &'a Track,
    first: u64,
    last: u64,
    heard: u32,
    skipped: u32,
}

/// The tracks of list `which` from `plays` (oldest first), most heard first;
/// `liked` says which tracks the account likes.
pub fn smart_list(plays: &[&Play], which: Smart, now: u64, liked: &dyn Fn(&crate::model::TrackId) -> bool) -> Vec<Track> {
    let window = match which {
        Smart::OnRepeat => Some(now.saturating_sub(ON_REPEAT_DAYS * DAY)),
        _ => None,
    };
    let mut by_track: HashMap<&crate::model::TrackId, TrackPlays> = HashMap::new();
    for play in plays.iter().filter(|p| window.is_none_or(|from| p.at >= from)) {
        let entry = by_track.entry(&play.track.id).or_insert(TrackPlays {
            track: &play.track,
            first: play.at,
            last: play.at,
            heard: 0,
            skipped: 0,
        });
        entry.track = &play.track;
        entry.last = entry.last.max(play.at);
        entry.first = entry.first.min(play.at);
        if play.skipped {
            entry.skipped += 1;
        } else {
            entry.heard += 1;
        }
    }
    let keep = |t: &TrackPlays| match which {
        Smart::OnRepeat => t.heard >= AGAIN,
        Smart::Discovered => t.first >= now.saturating_sub(DISCOVERED_DAYS * DAY) && t.heard >= AGAIN,
        Smart::Forgotten => t.last < now.saturating_sub(FORGOTTEN_DAYS * DAY) && (t.heard >= OFTEN || liked(&t.track.id)),
        Smart::NeverSkipped => t.heard >= OFTEN && t.skipped == 0,
    };
    let mut kept: Vec<TrackPlays> = by_track.into_values().filter(|t| keep(t) && !t.track.is_episode()).collect();
    kept.sort_by(|a, b| b.heard.cmp(&a.heard).then(b.last.cmp(&a.last)));
    kept.into_iter().take(SMART_MOST).map(|t| t.track.clone()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ArtistRef, TrackId};

    /// 2026-11-16 12:00 UTC.
    const NOW: u64 = 1_794_830_400;

    fn track(id: u64, artist: &str, album: &str) -> Track {
        Track {
            artist: artist.into(),
            artists: vec![ArtistRef { id: format!("a-{artist}"), name: artist.into() }],
            album: album.into(),
            album_id: format!("al-{album}"),
            ..Track::test(id)
        }
    }

    fn play(days_ago: u64, id: u64, artist: &str, album: &str, skipped: bool) -> Play {
        Play {
            source: "deezer".into(),
            at: NOW - days_ago * DAY,
            heard_secs: if skipped { 20 } else { 200 },
            skipped,
            flow: None,
            track: track(id, artist, album),
        }
    }

    #[test]
    fn lists_from_the_history() {
        let mut plays = vec![
            play(200, 1, "Old", "O", false),
            play(190, 1, "Old", "O", false),
            play(180, 1, "Old", "O", false),
            play(150, 2, "Liked", "L", false),
            play(20, 3, "New", "N", false),
            play(10, 3, "New", "N", false),
            play(5, 4, "Mixed", "M", false),
            play(4, 4, "Mixed", "M", true),
            play(3, 4, "Mixed", "M", false),
            play(2, 4, "Mixed", "M", false),
        ];
        plays.sort_by_key(|p| p.at);
        let refs: Vec<&Play> = plays.iter().collect();
        let liked = |id: &TrackId| *id == TrackId::from(2);
        let ids = |which| smart_list(&refs, which, NOW, &liked).iter().map(|t| t.id.to_string()).collect::<Vec<_>>();
        assert_eq!(ids(Smart::OnRepeat), ["4", "3"]);
        assert_eq!(ids(Smart::Discovered), ["4", "3"]);
        assert_eq!(ids(Smart::Forgotten), ["1", "2"], "played often, or liked; not lately");
        assert_eq!(ids(Smart::NeverSkipped), ["1"]);
    }
}
