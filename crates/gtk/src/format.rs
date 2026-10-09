pub fn time(ms: u64) -> String {
    let s = ms / 1000;
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

pub fn year(date: Option<&str>) -> Option<&str> {
    date.and_then(|d| d.get(..4))
}

pub fn info_line(year: Option<&str>, songs: usize, total_ms: u64) -> String {
    let mut parts = Vec::new();
    if let Some(y) = year {
        parts.push(y.to_string());
    }
    parts.push(if songs == 1 {
        "1 song".to_string()
    } else {
        format!("{songs} songs")
    });
    let minutes = (total_ms + 30_000) / 60_000;
    if minutes > 0 {
        parts.push(match (minutes / 60, minutes % 60) {
            (0, m) => format!("{m} min"),
            (h, 0) => format!("{h} h"),
            (h, m) => format!("{h} h {m} min"),
        });
    }
    parts.join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn info_lines() {
        assert_eq!(
            info_line(Some("2013"), 13, 4_465_000),
            "2013 · 13 songs · 1 h 14 min"
        );
        assert_eq!(info_line(None, 1, 200_000), "1 song · 3 min");
        assert_eq!(info_line(None, 2, 3_600_000), "2 songs · 1 h");
        assert_eq!(year(Some("2013-05-17")), Some("2013"));
    }

    #[test]
    fn formats_times() {
        assert_eq!(time(0), "0:00");
        assert_eq!(time(61_999), "1:01");
        assert_eq!(time(3_600_000), "1:00:00");
    }
}
