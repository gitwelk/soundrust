use regex::Regex;
use serde::Deserialize;
use std::sync::OnceLock;
use std::time::Duration;

const LRCLIB_BASE: &str = "https://lrclib.net/api";
const LYRICS_UA: &str = "Soundrust/0.1 (https://github.com/gitwelk/soundrust)";

fn shared_http() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .user_agent(LYRICS_UA)
            .timeout(Duration::from_secs(10))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new())
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LyricLine {
    pub time_ms: u64,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct TrackLyrics {
    pub track_name: String,
    pub artist_name: String,
    pub synced: Vec<LyricLine>,
    pub plain: Vec<String>,
    pub instrumental: bool,
    pub source: &'static str,
}

impl TrackLyrics {
    pub fn is_synced(&self) -> bool {
        !self.synced.is_empty()
    }

    pub fn active_line_index(&self, pos_sec: f64) -> Option<usize> {
        if self.synced.is_empty() {
            return None;
        }
        let target_ms = (pos_sec.max(0.0) * 1000.0 + 60.0) as u64;
        let idx = self.synced.partition_point(|line| line.time_ms <= target_ms);
        idx.checked_sub(1)
    }
}

#[derive(Debug, Clone)]
pub enum LyricsState {
    Loading,
    Loaded(TrackLyrics),
    NotFound,
    Error(String),
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LrcLibRecord {
    #[serde(default)]
    track_name: Option<String>,
    #[serde(default)]
    artist_name: Option<String>,
    #[serde(default)]
    duration: Option<f64>,
    #[serde(default)]
    instrumental: bool,
    #[serde(default)]
    plain_lyrics: Option<String>,
    #[serde(default)]
    synced_lyrics: Option<String>,
}

impl LrcLibRecord {
    fn into_track_lyrics(self) -> Option<TrackLyrics> {
        let synced = self
            .synced_lyrics
            .as_deref()
            .map(parse_lrc)
            .unwrap_or_default();
        let plain = self
            .plain_lyrics
            .as_deref()
            .map(parse_plain_lyrics)
            .unwrap_or_default();

        if !self.instrumental && synced.is_empty() && plain.is_empty() {
            return None;
        }

        Some(TrackLyrics {
            track_name: self.track_name.unwrap_or_default(),
            artist_name: self.artist_name.unwrap_or_default(),
            synced,
            plain,
            instrumental: self.instrumental,
            source: "LRCLIB",
        })
    }

    fn has_lyrics(&self) -> bool {
        self.instrumental
            || self
                .synced_lyrics
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty())
            || self
                .plain_lyrics
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty())
    }
}

pub fn parse_lrc(raw: &str) -> Vec<LyricLine> {
    static TAG_RE: OnceLock<Regex> = OnceLock::new();
    let tag_re = TAG_RE.get_or_init(|| Regex::new(r"\[(\d{1,3}):(\d{2})(?:[.:](\d{1,3}))?\]").unwrap());

    let mut lines = Vec::new();
    for raw_line in raw.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let mut timestamps = Vec::new();
        let mut last_end = 0usize;
        for cap in tag_re.captures_iter(line) {
            let m = cap.get(0).unwrap();
            if m.start() != last_end && !line[last_end..m.start()].trim().is_empty() {
                break;
            }
            let mins: u64 = cap.get(1).and_then(|g| g.as_str().parse().ok()).unwrap_or(0);
            let secs: u64 = cap.get(2).and_then(|g| g.as_str().parse().ok()).unwrap_or(0);
            let frac_ms: u64 = match cap.get(3).map(|g| g.as_str()) {
                Some(f) if f.len() == 1 => f.parse::<u64>().unwrap_or(0) * 100,
                Some(f) if f.len() == 2 => f.parse::<u64>().unwrap_or(0) * 10,
                Some(f) => f[..f.len().min(3)].parse::<u64>().unwrap_or(0),
                None => 0,
            };
            timestamps.push(mins * 60_000 + secs * 1_000 + frac_ms);
            last_end = m.end();
        }
        if timestamps.is_empty() {
            continue;
        }
        let text = line[last_end..].trim().to_string();
        if text.is_empty() {
            continue;
        }
        for time_ms in timestamps {
            lines.push(LyricLine {
                time_ms,
                text: text.clone(),
            });
        }
    }

    lines.sort_by_key(|l| l.time_ms);
    lines
}

fn parse_plain_lyrics(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut prev_blank = false;
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            if !out.is_empty() && !prev_blank {
                out.push(String::new());
            }
            prev_blank = true;
        } else {
            out.push(trimmed.to_string());
            prev_blank = false;
        }
    }
    while out.last().is_some_and(|s| s.is_empty()) {
        out.pop();
    }
    out
}

pub fn build_query_candidates(raw_title: &str, raw_artist: &str) -> Vec<(String, String)> {
    let cleaned_title = clean_metadata_text(raw_title);
    let cleaned_artist = clean_metadata_text(raw_artist);

    let mut candidates = Vec::new();

    for sep in [" - ", " – ", " — "] {
        if let Some((left, right)) = cleaned_title.split_once(sep) {
            let a = strip_feat_suffix(left.trim());
            let t = strip_feat_suffix(right.trim());
            if !a.is_empty() && !t.is_empty() {
                push_unique_candidate(&mut candidates, a, t);
            }
        }
    }

    let artist_no_feat = strip_feat_suffix(&cleaned_artist);
    let title_no_feat = strip_feat_suffix(&cleaned_title);
    if !title_no_feat.is_empty() {
        push_unique_candidate(&mut candidates, artist_no_feat, title_no_feat);
    }

    if candidates.is_empty() {
        push_unique_candidate(
            &mut candidates,
            raw_artist.trim().to_string(),
            raw_title.trim().to_string(),
        );
    }

    candidates
}

fn push_unique_candidate(list: &mut Vec<(String, String)>, artist: String, title: String) {
    let key_a = artist.to_lowercase();
    let key_t = title.to_lowercase();
    if !list
        .iter()
        .any(|(ea, et)| ea.to_lowercase() == key_a && et.to_lowercase() == key_t)
    {
        list.push((artist, title));
    }
}

fn clean_metadata_text(raw: &str) -> String {
    static BRACKET_NOISE_RE: OnceLock<Regex> = OnceLock::new();
    static PAREN_NOISE_RE: OnceLock<Regex> = OnceLock::new();
    static WS_RE: OnceLock<Regex> = OnceLock::new();

    let bracket_re = BRACKET_NOISE_RE.get_or_init(|| {
        Regex::new(r"(?i)\[[^\]]*(official|audio|video|lyric|music|free\s*d(?:own)?l(?:oad)?|hd|hq|4k|visualizer|clip|prod\.?|remix\s+free|out\s+now|premiere|master)[^\]]*\]").unwrap()
    });
    let paren_re = PAREN_NOISE_RE.get_or_init(|| {
        Regex::new(r"(?i)\([^\)]*(official|audio|video|lyric|music|free\s*d(?:own)?l(?:oad)?|hd|hq|4k|visualizer|clip|prod\.?|out\s+now|premiere|explicit|clean|radio\s+edit)[^\)]*\)").unwrap()
    });
    let ws_re = WS_RE.get_or_init(|| Regex::new(r"\s+").unwrap());

    let s = bracket_re.replace_all(raw, " ");
    let s = paren_re.replace_all(&s, " ");
    let s = s.split('|').next().unwrap_or(&s);
    ws_re.replace_all(s.trim(), " ").trim().to_string()
}

fn strip_feat_suffix(raw: &str) -> String {
    static FEAT_RE: OnceLock<Regex> = OnceLock::new();
    static WS_RE: OnceLock<Regex> = OnceLock::new();
    let feat_re = FEAT_RE.get_or_init(|| {
        Regex::new(r"(?i)\s*[\(\[]?\b(feat\.?|ft\.?|featuring|prod\.?\s+by)\b.*$").unwrap()
    });
    let ws_re = WS_RE.get_or_init(|| Regex::new(r"\s+").unwrap());
    let s = feat_re.replace(raw, " ");
    ws_re.replace_all(s.trim(), " ").trim().to_string()
}

fn score_record(record: &LrcLibRecord, target_artist: &str, target_title: &str, duration_sec: f64) -> i32 {
    if !record.has_lyrics() {
        return i32::MIN;
    }
    let mut score = 0i32;
    if record
        .synced_lyrics
        .as_deref()
        .is_some_and(|s| !s.trim().is_empty())
    {
        score += 120;
    } else if record
        .plain_lyrics
        .as_deref()
        .is_some_and(|s| !s.trim().is_empty())
    {
        score += 40;
    }

    let rec_title = record.track_name.as_deref().unwrap_or("").to_lowercase();
    let rec_artist = record.artist_name.as_deref().unwrap_or("").to_lowercase();
    let q_title = target_title.to_lowercase();
    let q_artist = target_artist.to_lowercase();

    if !q_title.is_empty() {
        if rec_title == q_title {
            score += 90;
        } else if rec_title.contains(&q_title) || q_title.contains(&rec_title) {
            score += 45;
        } else {
            let matches = token_overlap(&rec_title, &q_title);
            score += (matches * 20).min(45) as i32;
        }
    }

    if !q_artist.is_empty() {
        if rec_artist == q_artist {
            score += 60;
        } else if rec_artist.contains(&q_artist) || q_artist.contains(&rec_artist) {
            score += 30;
        } else {
            let matches = token_overlap(&rec_artist, &q_artist);
            score += (matches * 15).min(30) as i32;
        }
    }

    if duration_sec > 0.0
        && let Some(rec_dur) = record.duration
        && rec_dur > 0.0
    {
        let diff = (rec_dur - duration_sec).abs();
        if diff <= 2.5 {
            score += 55;
        } else if diff <= 8.0 {
            score += 35;
        } else if diff <= 18.0 {
            score += 15;
        } else if diff > 45.0 {
            score -= 40;
        }
    }

    score
}

fn token_overlap(a: &str, b: &str) -> usize {
    let tokens_a: Vec<&str> = a
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| t.len() >= 2)
        .collect();
    let tokens_b: Vec<&str> = b
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| t.len() >= 2)
        .collect();
    tokens_b
        .iter()
        .filter(|tb| tokens_a.contains(tb))
        .count()
}

pub async fn fetch_lyrics(
    raw_title: &str,
    raw_artist: &str,
    duration_sec: f64,
) -> Result<Option<TrackLyrics>, String> {
    let client = shared_http();
    let candidates = build_query_candidates(raw_title, raw_artist);

    for (artist, title) in &candidates {
        if title.is_empty() {
            continue;
        }
        if !artist.is_empty() {
            let mut url = format!(
                "{LRCLIB_BASE}/get?artist_name={}&track_name={}",
                urlencoding::encode(artist),
                urlencoding::encode(title),
            );
            if duration_sec > 1.0 {
                url.push_str(&format!("&duration={}", duration_sec.round() as u64));
            }
            if let Ok(resp) = client.get(&url).send().await
                && resp.status().is_success()
                && let Ok(record) = resp.json::<LrcLibRecord>().await
                && record
                    .synced_lyrics
                    .as_deref()
                    .is_some_and(|s| !s.trim().is_empty())
                && let Some(lyrics) = record.into_track_lyrics()
            {
                return Ok(Some(lyrics));
            }
        }
    }

    let mut best: Option<(i32, LrcLibRecord)> = None;
    let mut last_err: Option<String> = None;
    for (artist, title) in &candidates {
        let q = if artist.is_empty() {
            title.clone()
        } else {
            format!("{artist} {title}")
        };
        if q.trim().is_empty() {
            continue;
        }
        let url = format!("{LRCLIB_BASE}/search?q={}", urlencoding::encode(&q));
        let resp = match client.get(&url).send().await {
            Ok(r) => r,
            Err(e) => {
                last_err = Some(e.to_string());
                continue;
            }
        };
        if !resp.status().is_success() {
            if resp.status().as_u16() != 404 {
                last_err = Some(format!("LRCLIB returned HTTP {}", resp.status().as_u16()));
            }
            continue;
        }
        let records = match resp.json::<Vec<LrcLibRecord>>().await {
            Ok(r) => r,
            Err(e) => {
                last_err = Some(e.to_string());
                continue;
            }
        };
        for rec in records {
            let s = score_record(&rec, artist, title, duration_sec);
            if s > 50 && best.as_ref().is_none_or(|(prev, _)| s > *prev) {
                best = Some((s, rec));
            }
        }
        if best.as_ref().is_some_and(|(s, r)| {
            *s >= 180
                && r.synced_lyrics
                    .as_deref()
                    .is_some_and(|t| !t.trim().is_empty())
        }) {
            break;
        }
    }

    if let Some((_, rec)) = best {
        return Ok(rec.into_track_lyrics());
    }

    if let Some(err) = last_err {
        return Err(err);
    }

    Ok(None)
}

pub async fn search_lyrics_manual(
    query: &str,
    duration_sec: f64,
) -> Result<Option<TrackLyrics>, String> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let client = shared_http();
    let url = format!("{LRCLIB_BASE}/search?q={}", urlencoding::encode(trimmed));
    let resp = client.get(&url).send().await.map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("LRCLIB returned HTTP {}", resp.status().as_u16()));
    }
    let records = resp
        .json::<Vec<LrcLibRecord>>()
        .await
        .map_err(|e| e.to_string())?;

    let (artist_hint, title_hint) = build_query_candidates(trimmed, "")
        .into_iter()
        .next()
        .unwrap_or_else(|| (String::new(), trimmed.to_string()));

    let best = records
        .into_iter()
        .filter(|r| r.has_lyrics())
        .max_by_key(|r| score_record(r, &artist_hint, &title_hint, duration_sec));

    Ok(best.and_then(LrcLibRecord::into_track_lyrics))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_lrc_handles_timestamps_and_multi_tags() {
        let raw = "\
[ar: Test]
[00:12.50] First line
[00:05.00][01:02.345] Repeated line
[00:20] No fraction
[00:25.00]
";
        let lines = parse_lrc(raw);
        assert_eq!(lines.len(), 4);
        assert_eq!(lines[0].time_ms, 5_000);
        assert_eq!(lines[0].text, "Repeated line");
        assert_eq!(lines[1].time_ms, 12_500);
        assert_eq!(lines[1].text, "First line");
        assert_eq!(lines[2].time_ms, 20_000);
        assert_eq!(lines[3].time_ms, 62_345);
    }

    #[test]
    fn build_query_candidates_splits_artist_title_and_strips_noise() {
        let candidates = build_query_candidates(
            "Daft Punk - One More Time (Official Video) [Free DL]",
            "random-reuploader",
        );
        assert_eq!(candidates[0].0, "Daft Punk");
        assert_eq!(candidates[0].1, "One More Time");
        assert_eq!(candidates[1].0, "random-reuploader");
    }

    #[test]
    fn active_line_index_tracks_playback_position() {
        let lyrics = TrackLyrics {
            track_name: "Demo".into(),
            artist_name: "Artist".into(),
            synced: vec![
                LyricLine {
                    time_ms: 5_000,
                    text: "A".into(),
                },
                LyricLine {
                    time_ms: 10_000,
                    text: "B".into(),
                },
            ],
            plain: Vec::new(),
            instrumental: false,
            source: "LRCLIB",
        };
        assert_eq!(lyrics.active_line_index(0.0), None);
        assert_eq!(lyrics.active_line_index(4.95), Some(0));
        assert_eq!(lyrics.active_line_index(9.95), Some(1));
    }
}
