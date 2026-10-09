use applemusicd_client::proto::{
    ItemId, LibraryStatus, PlaybackState, PlayerStatus, QueueItem, QueueState, RepeatMode,
    SearchResults, SeekParams, SyncState,
};

pub fn time(ms: u64) -> String {
    let s = ms / 1000;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

pub fn parse_time(s: &str) -> Result<u64, String> {
    let parts: Vec<&str> = s.split(':').collect();
    if parts.is_empty() || parts.len() > 3 {
        return Err(format!("invalid time {s:?}"));
    }
    let mut secs = 0f64;
    for (i, p) in parts.iter().enumerate() {
        let v: f64 = p.parse().map_err(|_| format!("invalid time {s:?}"))?;
        if v < 0.0 || (i > 0 && v >= 60.0) {
            return Err(format!("invalid time {s:?}"));
        }
        secs = secs * 60.0 + v;
    }
    Ok((secs * 1000.0).round() as u64)
}

pub fn parse_seek(s: &str) -> Result<SeekParams, String> {
    if let Some(rest) = s.strip_prefix('+') {
        Ok(SeekParams::Relative {
            offset_ms: parse_time(rest)? as i64,
        })
    } else if let Some(rest) = s.strip_prefix('-') {
        Ok(SeekParams::Relative {
            offset_ms: -(parse_time(rest)? as i64),
        })
    } else {
        Ok(SeekParams::Absolute {
            position_ms: parse_time(s)?,
        })
    }
}

pub fn parse_uri(s: &str) -> Result<String, String> {
    if s.starts_with("am:") {
        return Ok(s.to_string());
    }
    if !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()) {
        return Ok(format!("am:song:{s}"));
    }
    if let Some(rest) = s
        .strip_prefix("https://music.apple.com/")
        .or_else(|| s.strip_prefix("http://music.apple.com/"))
    {
        let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
        if let Some(id) = query
            .split('&')
            .find_map(|kv| kv.strip_prefix("i="))
            .filter(|id| id.chars().all(|c| c.is_ascii_digit()))
        {
            return Ok(format!("am:song:{id}"));
        }
        let segs: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
        if let Some(i) = segs.iter().position(|s| *s == "song")
            && let Some(id) = segs
                .last()
                .filter(|id| id.chars().all(|c| c.is_ascii_digit()))
            && segs.len() > i + 1
        {
            return Ok(format!("am:song:{id}"));
        }
        if let Some(i) = segs.iter().position(|s| *s == "album")
            && let Some(id) = segs
                .last()
                .filter(|id| id.chars().all(|c| c.is_ascii_digit()))
            && segs.len() > i + 1
        {
            return Ok(format!("am:album:{id}"));
        }
    }
    Err(format!(
        "cannot use {s:?}: expected a catalog song id, am:song:<id>, am:album:<id> or a music.apple.com link"
    ))
}

pub fn search(r: &SearchResults) -> String {
    let mut out = String::new();
    for s in &r.songs {
        out += &format!("{}  {} – {}\n", s.uri, s.artist, s.title);
    }
    for a in &r.albums {
        out += &format!("{}  {} – {}\n", a.uri, a.artist, a.title);
    }
    for a in &r.artists {
        out += &format!("{}  {}\n", a.uri, a.name);
    }
    if out.is_empty() {
        out = "no results\n".into();
    }
    out
}

pub fn library(s: &LibraryStatus) -> String {
    let state = match s.state {
        SyncState::Idle => "idle",
        SyncState::Syncing => "syncing",
        SyncState::SignedOut => "signed out",
        SyncState::Error => "error",
    };
    let c = &s.counts;
    let mut out = format!(
        "library {state}, synced {}: {} songs, {} albums, {} artists, {} playlists\n",
        s.synced_at.as_deref().unwrap_or("never"),
        c.songs,
        c.albums,
        c.artists,
        c.playlists
    );
    if let Some(e) = &s.error {
        out += &format!("  error: {e}\n");
    }
    out
}

pub fn item_line(item: &QueueItem) -> String {
    format!("{} – {}", item.song.artist, item.song.title)
}

fn state_symbol(state: PlaybackState) -> &'static str {
    match state {
        PlaybackState::Playing => "▶",
        PlaybackState::Paused => "⏸",
        PlaybackState::Loading => "…",
        PlaybackState::Stopped => "■",
    }
}

fn state_name(state: PlaybackState) -> &'static str {
    match state {
        PlaybackState::Playing => "playing",
        PlaybackState::Paused => "paused",
        PlaybackState::Loading => "loading",
        PlaybackState::Stopped => "stopped",
    }
}

pub fn status(s: &PlayerStatus, now_ms: u64) -> String {
    let mut out = String::new();
    match &s.current {
        Some(item) => out.push_str(&format!("{} {}\n", state_symbol(s.state), item_line(item))),
        None => out.push_str(&format!(
            "{} nothing queued at the cursor\n",
            state_symbol(s.state)
        )),
    }
    let pos = time(s.position_at(now_ms));
    let dur = s.duration_ms.map(time).unwrap_or_else(|| "-:--".into());
    let mut modes = String::new();
    match s.repeat {
        RepeatMode::Off => {}
        RepeatMode::One => modes.push_str("  repeat one"),
        RepeatMode::All => modes.push_str("  repeat all"),
    }
    if s.shuffle {
        modes.push_str("  shuffle");
    }
    out.push_str(&format!(
        "  {pos} / {dur}  [{}]  vol {}%{modes}\n",
        state_name(s.state),
        s.volume
    ));
    if let Some(e) = &s.error {
        out.push_str(&format!("  error: {e}\n"));
    }
    out
}

pub fn queue(q: &QueueState, current: Option<ItemId>) -> String {
    if q.items.is_empty() {
        return "queue is empty\n".into();
    }
    let width = q
        .items
        .iter()
        .map(|i| i.id.to_string().len())
        .max()
        .unwrap_or(1);
    let mut out = String::new();
    for item in &q.items {
        let mark = if Some(item.id) == current { "▶" } else { " " };
        let dur = item.song.duration_ms.map(time).unwrap_or_default();
        out.push_str(&format!(
            "{mark} {:>width$}  {}  {dur}\n",
            item.id,
            item_line(item)
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times() {
        assert_eq!(time(0), "0:00");
        assert_eq!(time(248_000), "4:08");
        assert_eq!(time(3_725_000), "1:02:05");
        assert_eq!(parse_time("90").unwrap(), 90_000);
        assert_eq!(parse_time("1:30").unwrap(), 90_000);
        assert_eq!(parse_time("1:02:05").unwrap(), 3_725_000);
        assert_eq!(parse_time("2.5").unwrap(), 2_500);
        assert!(parse_time("1:60").is_err());
        assert!(parse_time("x").is_err());
    }

    #[test]
    fn seeks() {
        assert_eq!(
            parse_seek("1:00").unwrap(),
            SeekParams::Absolute {
                position_ms: 60_000
            }
        );
        assert_eq!(
            parse_seek("+10").unwrap(),
            SeekParams::Relative { offset_ms: 10_000 }
        );
        assert_eq!(
            parse_seek("-0:05").unwrap(),
            SeekParams::Relative { offset_ms: -5_000 }
        );
    }

    #[test]
    fn uris() {
        assert_eq!(parse_uri("636968288").unwrap(), "am:song:636968288");
        assert_eq!(parse_uri("am:song:1").unwrap(), "am:song:1");
        assert_eq!(
            parse_uri("https://music.apple.com/gb/album/get-lucky/636967993?i=636968288").unwrap(),
            "am:song:636968288"
        );
        assert_eq!(
            parse_uri("https://music.apple.com/gb/song/get-lucky/636968288").unwrap(),
            "am:song:636968288"
        );
        assert_eq!(
            parse_uri("https://music.apple.com/gb/album/x/636967993").unwrap(),
            "am:album:636967993"
        );
        assert!(parse_uri("spotify:track:1").is_err());
    }
}
