//! DIDL-Lite documents: the container and item descriptions in Browse results.

use std::fmt::Write as _;
use std::time::Duration;

use quickshow_core::{Category, MediaKind};
use quickshow_library::LibraryItem;

use crate::xml::escape;

/// `protocolInfo` fourth field for original-file streaming: seekable by byte range
/// (`OP=01`), not converted (`CI=0`), streaming transfer mode with DLNA 1.5 flags.
pub const DLNA_FEATURES: &str =
    "DLNA.ORG_OP=01;DLNA.ORG_CI=0;DLNA.ORG_FLAGS=01700000000000000000000000000000";

/// Formats a duration as DLNA wants it: `H:MM:SS`.
#[must_use]
pub fn duration(duration: Duration) -> String {
    let seconds = duration.as_secs();
    format!(
        "{}:{:02}:{:02}",
        seconds / 3600,
        seconds % 3600 / 60,
        seconds % 60
    )
}

/// Builds a DIDL-Lite document from containers and items.
#[derive(Debug)]
pub struct Didl {
    /// The document so far.
    out: String,
    /// Number of objects written.
    count: u32,
}

impl Default for Didl {
    /// An empty document with the usual namespaces.
    fn default() -> Self {
        Self {
            out: String::from(
                r#"<DIDL-Lite xmlns="urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:upnp="urn:schemas-upnp-org:metadata-1-0/upnp/" xmlns:dlna="urn:schemas-dlna-org:metadata-1-0/">"#,
            ),
            count: 0,
        }
    }
}

impl Didl {
    /// Adds a container.
    pub fn container(
        &mut self,
        id: &str,
        parent: &str,
        title: &str,
        class: &str,
        child_count: Option<u32>,
        artist: Option<&str>,
    ) {
        let count = child_count
            .map(|count| format!(r#" childCount="{count}""#))
            .unwrap_or_default();
        let _ = write!(
            self.out,
            r#"<container id="{}" parentID="{}" restricted="1" searchable="0"{count}><dc:title>{}</dc:title><upnp:class>{class}</upnp:class>"#,
            escape(id),
            escape(parent),
            escape(title)
        );
        if let Some(artist) = artist {
            let _ = write!(self.out, "<upnp:artist>{}</upnp:artist>", escape(artist));
        }
        self.out.push_str("</container>");
        self.count += 1;
    }

    /// Adds a media item. `base` is the server's base URL (`http://ip:port`).
    pub fn item(&mut self, id: &str, parent: &str, item: &LibraryItem, base: &str) {
        let summary = &item.summary;
        let info = &item.info;
        let audio_only = !info.has_video();
        let class = match (summary.category, info.metadata.kind) {
            (Category::Music, _) if audio_only => "object.item.audioItem.musicTrack",
            (_, Some(MediaKind::MusicVideo)) => "object.item.videoItem.musicVideoClip",
            (Category::Movies, _) => "object.item.videoItem.movie",
            _ if audio_only => "object.item.audioItem",
            _ => "object.item.videoItem",
        };
        let mime = if audio_only { "audio/mp4" } else { "video/mp4" };
        let _ = write!(
            self.out,
            r#"<item id="{}" parentID="{}" restricted="1"><dc:title>{}</dc:title><upnp:class>{class}</upnp:class>"#,
            escape(id),
            escape(parent),
            escape(&summary.title)
        );
        if let Some(year) = summary.year {
            let _ = write!(self.out, "<dc:date>{year}-01-01</dc:date>");
        }
        for (tag, value) in [
            ("upnp:artist", summary.artist.as_deref()),
            ("upnp:album", summary.album.as_deref()),
            ("upnp:genre", info.metadata.genre.as_deref()),
            ("upnp:seriesTitle", summary.show.as_deref()),
            ("dc:description", info.metadata.description.as_deref()),
        ] {
            if let Some(value) = value {
                let _ = write!(self.out, "<{tag}>{}</{tag}>", escape(value));
            }
        }
        if let Some(track) = summary.track {
            let _ = write!(
                self.out,
                "<upnp:originalTrackNumber>{track}</upnp:originalTrackNumber>"
            );
        }
        if let Some(episode) = summary.episode {
            let _ = write!(
                self.out,
                "<upnp:episodeNumber>{episode}</upnp:episodeNumber>"
            );
        }
        if !info.metadata.artwork.is_empty() {
            let _ = write!(
                self.out,
                "<upnp:albumArtURI>{base}/api/v1/items/{}/artwork</upnp:albumArtURI>",
                summary.id
            );
        }
        let mut attributes = format!(
            r#" protocolInfo="http-get:*:{mime}:{DLNA_FEATURES}" size="{}""#,
            item.size
        );
        if let Some(length) = info.duration {
            let _ = write!(attributes, r#" duration="{}""#, duration(length));
        }
        if let Some(video) = info.video_tracks().next() {
            let _ = write!(
                attributes,
                r#" resolution="{}x{}""#,
                video.width, video.height
            );
        }
        let _ = write!(
            self.out,
            "<res{attributes}>{base}/dlna/media/{}</res></item>",
            summary.id
        );
        self.count += 1;
    }

    /// Returns the number of objects written.
    #[must_use]
    pub const fn count(&self) -> u32 {
        self.count
    }

    /// Finishes the document.
    #[must_use]
    pub fn finish(mut self) -> String {
        self.out.push_str("</DIDL-Lite>");
        self.out
    }
}

/// Unit tests for DIDL output.
#[cfg(test)]
mod tests {
    use super::{Didl, duration};
    use std::time::Duration;

    /// Durations use H:MM:SS without fractions (as ApusDLNA learned renderers expect).
    #[test]
    fn durations() {
        assert_eq!(duration(Duration::from_millis(2002)), "0:00:02");
        assert_eq!(duration(Duration::from_secs(3 * 3600 + 61)), "3:01:01");
    }

    /// Containers are escaped and counted.
    #[test]
    fn containers() {
        let mut didl = Didl::default();
        didl.container(
            "s/Tom%20&",
            "shows",
            "Tom & Jerry",
            "object.container.storageFolder",
            Some(3),
            None,
        );
        assert_eq!(didl.count(), 1);
        let xml = didl.finish();
        assert!(xml.contains(r#"<container id="s/Tom%20&amp;" parentID="shows" restricted="1" searchable="0" childCount="3">"#));
        assert!(xml.contains("<dc:title>Tom &amp; Jerry</dc:title>"));
        assert!(xml.ends_with("</DIDL-Lite>"));
    }
}
