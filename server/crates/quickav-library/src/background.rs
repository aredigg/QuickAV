//! Background images: JPEG or WebP files beside the media (decision Q-MEDIA-2c, the one
//! exception to embedded-only metadata; naming in Design.md Q-UX-34).
//!
//! They are looked up when asked for, not indexed, so adding or replacing one needs no
//! rescan. Only these names are read, only inside a media root (a shared `background.*` in
//! the root itself never counts), and a symlink counts only when its target stays inside
//! the same root.

use std::path::{Path, PathBuf};

use crate::fs::FileSystem;

/// The extensions looked for, in order of preference, with their formats.
const EXTENSIONS: [(&str, BackgroundFormat); 3] = [
    ("jpg", BackgroundFormat::Jpeg),
    ("jpeg", BackgroundFormat::Jpeg),
    ("webp", BackgroundFormat::Webp),
];

/// What a background is wanted for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BackgroundScope {
    /// The item itself: `<file name>.background.*` beside it, then `background.*` in its
    /// folder, then in the folder above (an episode in `Show/Season 01/` gets the show's).
    Item,
    /// The show, channel or album the item belongs to: `background.*` in the item's folder,
    /// then in the folder above.
    Group,
    /// The artist of an album: `background.*` in the folder above the album's.
    Artist,
}

/// The image format of a background.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BackgroundFormat {
    /// JPEG.
    Jpeg,
    /// WebP.
    Webp,
}

impl BackgroundFormat {
    /// The MIME type used when serving the image.
    #[must_use]
    pub const fn mime_type(self) -> &'static str {
        match self {
            Self::Jpeg => "image/jpeg",
            Self::Webp => "image/webp",
        }
    }
}

/// A background image found for an item.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Background {
    /// The image file.
    pub path: PathBuf,
    /// Its format.
    pub format: BackgroundFormat,
    /// Its size in bytes.
    pub size: u64,
}

/// Finds the background for the media file `file` inside `root`.
pub(crate) fn find(
    fs: &dyn FileSystem,
    root: &Path,
    file: &Path,
    scope: BackgroundScope,
) -> Option<Background> {
    let canonical_root = fs.canonicalize(root).ok()?;
    let folder = file.parent()?;
    let mut candidates: Vec<PathBuf> = Vec::new();
    let folder_images =
        |dir: &Path| EXTENSIONS.map(|(ext, _)| dir.join(format!("background.{ext}")));
    match scope {
        BackgroundScope::Item => {
            let name = file.file_name()?.to_string_lossy().into_owned();
            let stem = file
                .file_stem()
                .map_or(name, |s| s.to_string_lossy().into_owned());
            candidates
                .extend(EXTENSIONS.map(|(ext, _)| folder.join(format!("{stem}.background.{ext}"))));
            candidates.extend(folder_images(folder));
            candidates.extend(folder.parent().map(folder_images).into_iter().flatten());
        }
        BackgroundScope::Group => {
            candidates.extend(folder_images(folder));
            candidates.extend(folder.parent().map(folder_images).into_iter().flatten());
        }
        BackgroundScope::Artist => {
            candidates.extend(folder.parent().map(folder_images).into_iter().flatten());
        }
    }
    candidates
        .into_iter()
        .filter(|path| {
            // A file's own image may sit in the root; a shared `background.*` may not.
            let dir = path.parent().unwrap_or(path);
            let shared = path.file_stem().is_some_and(|stem| stem == "background");
            dir.starts_with(root) && !(shared && dir == root)
        })
        .find_map(|path| {
            let meta = fs.metadata(&path).ok()?;
            if meta.is_dir || !fs.canonicalize(&path).ok()?.starts_with(&canonical_root) {
                return None;
            }
            let extension = path.extension()?.to_str()?;
            let format = EXTENSIONS
                .iter()
                .find(|(ext, _)| *ext == extension)
                .map(|&(_, format)| format)?;
            Some(Background {
                path,
                format,
                size: meta.size,
            })
        })
}
