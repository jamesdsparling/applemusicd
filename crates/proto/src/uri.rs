#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Song,
    LibrarySong,
    Album,
    LibraryAlbum,
    Artist,
    LibraryArtist,
    LibraryPlaylist,
}

impl Kind {
    const ALL: [(Kind, &'static str); 7] = [
        (Kind::Song, "song"),
        (Kind::LibrarySong, "library-song"),
        (Kind::Album, "album"),
        (Kind::LibraryAlbum, "library-album"),
        (Kind::Artist, "artist"),
        (Kind::LibraryArtist, "library-artist"),
        (Kind::LibraryPlaylist, "library-playlist"),
    ];

    pub fn name(self) -> &'static str {
        Self::ALL.iter().find(|(k, _)| *k == self).unwrap().1
    }

    pub fn is_library(self) -> bool {
        matches!(
            self,
            Kind::LibrarySong | Kind::LibraryAlbum | Kind::LibraryArtist | Kind::LibraryPlaylist
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Uri {
    pub kind: Kind,
    pub id: String,
}

impl Uri {
    pub fn new(kind: Kind, id: impl Into<String>) -> Self {
        Self {
            kind,
            id: id.into(),
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        let rest = s.strip_prefix("am:")?;
        let (kind, id) = rest.split_once(':')?;
        let kind = Kind::ALL.iter().find(|(_, n)| *n == kind)?.0;
        let valid = !id.is_empty()
            && id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-');
        valid.then(|| Self::new(kind, id))
    }
}

impl std::fmt::Display for Uri {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "am:{}:{}", self.kind.name(), self.id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        for s in [
            "am:song:617154366",
            "am:library-song:i.YJMA5erHR6AGGZ2",
            "am:library-album:l.Goo63Sc",
            "am:artist:5468295",
            "am:library-playlist:p.abc",
        ] {
            assert_eq!(Uri::parse(s).unwrap().to_string(), s);
        }
        assert_eq!(Uri::parse("am:album:1").unwrap().kind, Kind::Album);
        assert!(Uri::parse("am:video:1").is_none());
        assert!(Uri::parse("am:song:").is_none());
        assert!(Uri::parse("am:song:a/b").is_none());
        assert!(Kind::LibraryAlbum.is_library());
    }
}
