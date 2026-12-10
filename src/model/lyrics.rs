//! Song lyrics: time-synced lines when the source has them, plain text otherwise.

/// One synced line, shown from `at_ms` into the track.
#[derive(Clone, Debug, PartialEq)]
pub struct LyricLine {
    pub at_ms: u32,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lyrics {
    /// Time-synced lines, in order; empty when only plain text exists.
    pub synced: Vec<LyricLine>,
    /// The lyrics as plain lines (blank lines separate verses).
    pub plain: Vec<String>,
    pub writers: String,
    pub copyright: String,
}

impl Lyrics {
    /// Lyrics of these lines; None when there's nothing but blank lines (sources
    /// answer an empty text rather than "none").
    pub fn new(synced: Vec<LyricLine>, plain: Vec<String>, writers: String, copyright: String) -> Option<Lyrics> {
        if plain.iter().all(|l| l.trim().is_empty()) {
            return None;
        }
        Some(Lyrics { synced, plain, writers, copyright })
    }

    /// Lyrics from an LRC file (or LRC text in a file's lyrics tag): lines led by
    /// `[mm:ss.xx]` stamps (several for a repeated line) are synced, honouring an
    /// `[offset:±ms]` tag (positive shows lines sooner); `[ar:…]` and other tags
    /// are dropped. Text without stamps is plain lyrics.
    pub fn from_lrc(text: &str) -> Option<Lyrics> {
        let mut offset = 0i64;
        let mut stamped: Vec<(i64, String)> = Vec::new();
        let mut plain = Vec::new();
        for line in text.lines() {
            let line = line.trim_end_matches('\r');
            let (stamps, rest) = lrc_stamps(line);
            if !stamps.is_empty() {
                let words = rest.trim().to_string();
                stamped.extend(stamps.into_iter().map(|ms| (ms, words.clone())));
            } else if let Some(tag) = lrc_tag(line) {
                if let Some(ms) = tag.strip_prefix("offset:").and_then(|v| v.trim().parse::<i64>().ok()) {
                    offset = ms;
                }
            } else {
                plain.push(line.trim().to_string());
            }
        }
        if stamped.is_empty() {
            // Blank lines at either end are layout, not verses.
            let start = plain.iter().position(|l| !l.is_empty()).unwrap_or(plain.len());
            let end = plain.iter().rposition(|l| !l.is_empty()).map_or(start, |i| i + 1);
            return Lyrics::new(Vec::new(), plain[start..end].to_vec(), String::new(), String::new());
        }
        stamped.sort_by_key(|(ms, _)| *ms);
        let synced: Vec<LyricLine> = stamped
            .into_iter()
            .map(|(ms, text)| LyricLine { at_ms: u32::try_from((ms - offset).max(0)).unwrap_or(u32::MAX), text })
            .collect();
        let plain = synced.iter().map(|l| l.text.clone()).collect();
        Lyrics::new(synced, plain, String::new(), String::new())
    }

    /// Index of the synced line being sung at `ms`, if one has started.
    pub fn line_at(&self, ms: u32) -> Option<usize> {
        self.synced.partition_point(|l| l.at_ms <= ms).checked_sub(1)
    }
}

/// The time stamps leading an LRC line (ms), and the text after them.
fn lrc_stamps(line: &str) -> (Vec<i64>, &str) {
    let mut stamps = Vec::new();
    let mut rest = line.trim_start();
    while let Some(ms) = rest.strip_prefix('[').and_then(|r| r.split_once(']')).and_then(|(stamp, after)| Some((lrc_time(stamp)?, after))) {
        stamps.push(ms.0);
        rest = ms.1;
    }
    (stamps, rest)
}

/// `mm:ss`, `mm:ss.xx` or `mm:ss.xxx` (also `mm:ss:xx`) in ms.
fn lrc_time(stamp: &str) -> Option<i64> {
    let (min, sec) = stamp.split_once(':')?;
    let min: i64 = min.trim().parse().ok()?;
    let (sec, frac) = match sec.split_once(['.', ':']) {
        Some((s, f)) => (s, f),
        None => (sec, ""),
    };
    let sec: i64 = sec.parse().ok()?;
    if !(0..60).contains(&sec) || min < 0 || !frac.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    // Hundredths or thousandths, as written.
    let frac_ms = match frac.len() {
        0 => 0,
        1 => frac.parse::<i64>().ok()? * 100,
        2 => frac.parse::<i64>().ok()? * 10,
        _ => frac[..3].parse::<i64>().ok()?,
    };
    Some((min * 60 + sec) * 1000 + frac_ms)
}

/// The name and value of a whole-line LRC tag (`[ar:Björk]` → `ar:Björk`).
fn lrc_tag(line: &str) -> Option<&str> {
    let tag = line.trim().strip_prefix('[')?.strip_suffix(']')?;
    let (name, _) = tag.split_once(':')?;
    (!name.is_empty() && name.chars().all(|c| c.is_ascii_alphabetic())).then_some(tag)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lrc_lines_are_synced_in_time_order() {
        let lrc = "[ar:Björk]\n[ti:Hunter]\n[00:12.50]If travel is searching\n[01:02.05][00:20.00]And home what's been found\n[00:30]\n";
        let l = Lyrics::from_lrc(lrc).unwrap();
        let lines: Vec<(u32, &str)> = l.synced.iter().map(|x| (x.at_ms, x.text.as_str())).collect();
        assert_eq!(
            lines,
            vec![
                (12_500, "If travel is searching"),
                (20_000, "And home what's been found"),
                (30_000, ""),
                (62_050, "And home what's been found")
            ]
        );
        assert_eq!(l.plain.len(), 4, "plain follows the synced lines");
    }

    #[test]
    fn lrc_offsets_move_lines_sooner() {
        let l = Lyrics::from_lrc("[offset:+500]\n[00:01.000]a\n[00:00.200]b").unwrap();
        assert_eq!(l.synced.iter().map(|x| x.at_ms).collect::<Vec<_>>(), vec![0, 500]);
    }

    #[test]
    fn text_without_stamps_is_plain() {
        let l = Lyrics::from_lrc("\nFirst verse\n\nSecond verse\n\n").unwrap();
        assert!(l.synced.is_empty());
        assert_eq!(l.plain, vec!["First verse", "", "Second verse"]);
        assert_eq!(Lyrics::from_lrc("[ar:x]\n\n"), None);
        assert_eq!(lrc_time("99:61"), None);
    }
}
