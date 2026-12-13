//! Anghami's links: play.anghami.com and anghami.com pages, and the open.anghami.com short links
//! its share sheet hands out.

use music::link::{self, Linked};

const HOSTS: [&str; 3] = ["play.anghami.com", "anghami.com", "www.anghami.com"];
const SHORT_HOST: &str = "open.anghami.com";

/// What an Anghami link points at.
pub(super) fn read(text: &str) -> Option<Linked> {
    let url = link::address(text)?;
    let host = link::host(&url)?;
    if !matches!(url.scheme(), "https" | "http") {
        return None;
    }
    if host == SHORT_HOST {
        return Some(Linked::Short);
    }
    if !HOSTS.contains(&host) {
        return None;
    }
    let segments = link::segments(&url);
    let at = segments
        .iter()
        .position(|part| matches!(*part, "song" | "album" | "artist" | "playlist"))?;
    let id = segments
        .get(at + 1)
        .filter(|id| !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit()))?
        .to_string();
    match segments[at] {
        "song" => Some(Linked::Track(id)),
        "album" => Some(Linked::Album(id)),
        "artist" => Some(Linked::Artist(id)),
        _ => Some(Linked::Playlist(id)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_share_links() {
        assert_eq!(
            read("https://play.anghami.com/song/1269651946"),
            Some(Linked::Track("1269651946".into()))
        );
        assert_eq!(
            read("https://play.anghami.com/album/1087910726?ref=x"),
            Some(Linked::Album("1087910726".into()))
        );
        assert_eq!(
            read("https://open.anghami.com/AsoTUIsj5Wb"),
            Some(Linked::Short)
        );
        assert_eq!(read("https://www.deezer.com/track/1"), None);
    }
}
