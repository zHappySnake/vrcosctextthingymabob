//! Picks the current song from the places it can come from.

use crate::api::{self, Song};
use crate::ytmdesktop;

/// The current song from Spotify or YTMDesktop, or `None` if nothing is playing.
pub fn song() -> Option<Song> {
    pick(api::song(), ytmdesktop::song())
}

/// A playing song beats a paused one.
fn pick(spotify: Option<Song>, ytmdesktop: Option<Song>) -> Option<Song> {
    match (spotify, ytmdesktop) {
        (Some(s), Some(y)) if y.update.playing && !s.update.playing => Some(y),
        (s, y) => s.or(y),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::SongUpdate;

    #[test]
    fn a_playing_song_wins() {
        let song = |title: &str, playing| {
            let update = SongUpdate { title: title.into(), playing, ..Default::default() };
            Some(Song { update, received_at: std::time::Instant::now() })
        };
        let title = |s, y| pick(s, y).map(|s| s.update.title);
        assert_eq!(title(song("s", false), song("y", true)).as_deref(), Some("y"));
        assert_eq!(title(song("s", true), song("y", false)).as_deref(), Some("s"));
        assert_eq!(title(song("s", true), song("y", true)).as_deref(), Some("s"));
        assert_eq!(title(None, song("y", false)).as_deref(), Some("y"));
        assert_eq!(title(None, None), None);
    }
}
