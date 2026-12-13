//! Anghami's replies read into Sonora's models, and the urls built from their ids.

/// Anghami's image server. It sizes any cover id to the pixels asked for, up to [`LARGEST`].
const ARTWORK: &str = "https://artwork.anghcdn.co/webp/?id=";
/// The biggest edge the image server hands out; it answers a larger ask with this one.
const LARGEST: u32 = 1024;

/// A cover id as an image url `edge` pixels square.
pub(crate) fn cover_at(id: &str, edge: u32) -> Option<String> {
    let id = id.trim();
    if id.is_empty() || id == "0" || !id.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    Some(format!("{ARTWORK}{id}&size={}", edge.clamp(1, LARGEST)))
}

/// A cover url this provider made, asked for again at `edge` pixels.
pub(crate) fn thumbnail_at(cover: &str, edge: u32) -> Option<String> {
    let rest = cover.strip_prefix(ARTWORK)?;
    let id = rest.split('&').next()?;
    cover_at(id, edge)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resizes_only_its_own_covers() {
        let cover = cover_at("257835068", 296).unwrap();
        assert_eq!(
            thumbnail_at(&cover, 64).as_deref(),
            Some("https://artwork.anghcdn.co/webp/?id=257835068&size=64")
        );
        assert_eq!(
            thumbnail_at(&cover, 4000).as_deref(),
            Some("https://artwork.anghcdn.co/webp/?id=257835068&size=1024")
        );
        assert_eq!(thumbnail_at("https://example.com/a.jpg", 64), None);
        assert_eq!(cover_at("", 64), None);
    }
}
