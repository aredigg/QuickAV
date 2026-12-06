//! Chapter markers.

use std::time::Duration;

/// One chapter: where it starts and what it is called.
#[derive(serde::Serialize, serde::Deserialize, Clone, PartialEq, Eq, Debug)]
pub struct Chapter {
    /// Offset of the chapter start from the beginning of the media.
    pub start: Duration,
    /// The chapter title; may be empty when the file gives none.
    pub title: String,
}
