//! The import folder (decisions Q-IMP-1…5): media files copied into `Import` in the first
//! media root are checked and moved into the library, sorted by their tags.
//!
//! For each file in the import folder (subfolders included):
//!
//! - Files and folders whose names start with a dot are never touched: copy tools write
//!   their temporary files that way.
//! - A file is handled once it has not been written for [`ImportOptions::settle`].
//! - Not an MP4 file: deleted without a warning (the library owner decides what to copy).
//! - Damaged (see `quickav_media::Probe::verify`): an incomplete copy looks the same, so
//!   the file is only deleted — with a warning — once it has been left alone for
//!   [`ImportOptions::damaged_grace`]; until then it waits.
//! - The same media data as a present library item (fingerprint): deleted without a
//!   warning.
//! - Otherwise it is moved to its place: `Movies/Title (Year)`, `Shows/Show/Season NN/Show
//!   SNNENN Title`, `Channels/Channel/YYYY-MM-DD Title`, `Music/Artist/Album/D-TT Title`,
//!   `Standalone/Title`. When that name is taken by different content, every file of the
//!   name is numbered ` (1)`, ` (2)`, … by date — the metadata date, else the file date,
//!   else the clock — not by which arrived last.
//!
//! Moves within one filesystem are renames; across filesystems the file is copied next to
//! its target, synced, verified (same fingerprint) and renamed into place before the
//! original is deleted. Emptied subfolders of the import folder are removed.
//!
//! Background images (decision Q-IMP-6) travel with their media, after the media of a run:
//! `<name>.background.jpg|jpeg|webp` follows the media file `<name>.*` beside it and takes
//! its new name; `background.*` in a subfolder goes to the show, channel or album folder of
//! the media from that subfolder, or becomes the own image of a single movie or standalone
//! file. An image waits while its media waits; the importer remembers where media went for
//! an hour, so an image that settles later still finds it. Any other image is deleted like
//! every file that is not MP4. Library files renumbered for a clash keep their own images.

use std::cmp::Ordering;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use quickav_core::{Category, Fingerprint, MediaInfo, Metadata};
use quickav_media::{Probe, VerifyError};

use crate::error::Result;
use crate::library::Library;
use crate::scan::MEDIA_EXTENSIONS;

/// Timing of the importer.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ImportOptions {
    /// How long a file must stay unchanged before it is imported. Default: 10 s.
    pub settle: Duration,
    /// How long a damaged file must stay unchanged before it is deleted (it may be an
    /// unfinished copy). Default: 10 min.
    pub damaged_grace: Duration,
}

impl Default for ImportOptions {
    /// 10 s to settle, 10 min before damaged files are deleted.
    fn default() -> Self {
        Self {
            settle: Duration::from_secs(10),
            damaged_grace: Duration::from_secs(600),
        }
    }
}

/// What happened to one file.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum ImportOutcome {
    /// Moved into the library.
    Imported {
        /// Where it was in the import folder.
        from: PathBuf,
        /// Where it is now.
        to: PathBuf,
    },
    /// A library file renumbered because an imported file has the same name.
    Renamed {
        /// The old name.
        from: PathBuf,
        /// The new name.
        to: PathBuf,
    },
    /// Not an MP4 file; deleted without a warning.
    NotMp4 {
        /// The deleted file.
        path: PathBuf,
    },
    /// A damaged MP4 file; deleted, and worth a warning.
    Damaged {
        /// The deleted file.
        path: PathBuf,
        /// What is wrong with it.
        reason: String,
    },
    /// The same media data is already in the library; deleted without a warning.
    Duplicate {
        /// The deleted file.
        path: PathBuf,
    },
    /// Not ready yet (still being written, or damaged and maybe still arriving).
    Waiting {
        /// The file.
        path: PathBuf,
        /// When to look again.
        until: SystemTime,
    },
    /// Could not be handled now (unreadable, or moving failed); left in place.
    Failed {
        /// The file.
        path: PathBuf,
        /// The error.
        error: String,
    },
}

/// How long the importer remembers where a media file went (for images arriving later).
const REMEMBER_MOVES: Duration = Duration::from_secs(3600);

/// The image extensions that travel with media, lower case.
const IMAGE_EXTENSIONS: [&str; 3] = ["jpg", "jpeg", "webp"];

/// A media file moved (or found already in place) recently.
#[derive(Clone, Debug)]
struct Moved {
    /// Where it was in the import folder.
    from: PathBuf,
    /// Where it is in the library.
    to: PathBuf,
    /// Its category.
    category: Option<Category>,
    /// When.
    at: SystemTime,
}

/// A background image in the import folder.
#[derive(Clone, PartialEq, Eq, Debug)]
enum Image {
    /// `<stem>.background.<extension>`: the own image of the media file `<stem>.*`.
    Own {
        /// The media file's stem.
        stem: String,
        /// The image extension (lower case).
        extension: String,
    },
    /// `background.<extension>`: the image of the folder's show, channel or album.
    Folder {
        /// The image extension (lower case).
        extension: String,
    },
}

impl Image {
    /// Recognises a background image by its name.
    fn of(path: &Path) -> Option<Self> {
        let (stem, extension) = split_name(path);
        let extension = extension.to_ascii_lowercase();
        if !IMAGE_EXTENSIONS.contains(&extension.as_str()) {
            return None;
        }
        if stem == "background" {
            return Some(Self::Folder { extension });
        }
        let stem = stem.strip_suffix(".background")?;
        (!stem.is_empty()).then(|| Self::Own {
            stem: stem.to_owned(),
            extension,
        })
    }
}

/// Moves files from the import folder into the library.
pub struct Importer {
    /// The import folder.
    folder: PathBuf,
    /// The media root files are sorted into.
    target: PathBuf,
    /// Timing.
    options: ImportOptions,
    /// The prober (strict check and tags).
    probe: Probe,
    /// Media moved recently, so images can follow them.
    moved: Mutex<Vec<Moved>>,
}

impl Importer {
    /// Creates an importer that sorts files from `folder` into `target`.
    #[must_use]
    pub fn new(folder: PathBuf, target: PathBuf, options: ImportOptions) -> Self {
        Self {
            folder,
            target,
            options,
            probe: Probe::default(),
            moved: Mutex::new(Vec::new()),
        }
    }

    /// Returns the import folder.
    #[must_use]
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// Creates the import folder when it does not exist.
    ///
    /// # Errors
    ///
    /// Fails when the folder cannot be created.
    pub fn ensure_folder(&self) -> io::Result<()> {
        fs::create_dir_all(&self.folder)
    }

    /// Handles every file in the import folder once. Returns what happened and, when files
    /// are waiting, the time the next run is due.
    ///
    /// # Errors
    ///
    /// Fails on library database errors; problems with single files are reported as
    /// [`ImportOutcome::Failed`].
    pub fn run(
        &self,
        library: &Library,
        now: SystemTime,
    ) -> Result<(Vec<ImportOutcome>, Option<SystemTime>)> {
        let mut files = Vec::new();
        collect_files(&self.folder, &mut files);
        files.sort();
        let (images, media): (Vec<PathBuf>, Vec<PathBuf>) = files
            .into_iter()
            .partition(|path| Image::of(path).is_some());
        self.moved_lock().retain(|moved| {
            now.duration_since(moved.at).unwrap_or(Duration::ZERO) < REMEMBER_MOVES
        });
        let mut outcomes = Vec::new();
        for path in &media {
            self.handle(library, path, now, &mut outcomes)?;
        }
        for path in images {
            outcomes.push(self.handle_image(&path, &media, now));
        }
        remove_empty_folders(&self.folder, true);
        let next = outcomes
            .iter()
            .filter_map(|outcome| match outcome {
                ImportOutcome::Waiting { until, .. } => Some(*until),
                _ => None,
            })
            .min();
        Ok((outcomes, next))
    }

    /// Handles one file.
    fn handle(
        &self,
        library: &Library,
        path: &Path,
        now: SystemTime,
        outcomes: &mut Vec<ImportOutcome>,
    ) -> Result<()> {
        let modified = fs::metadata(path)
            .and_then(|meta| meta.modified())
            .unwrap_or(now);
        let age = now.duration_since(modified).unwrap_or(Duration::ZERO);
        let path_buf = path.to_path_buf();
        if age < self.options.settle {
            outcomes.push(ImportOutcome::Waiting {
                path: path_buf,
                until: modified + self.options.settle,
            });
            return Ok(());
        }
        let verdict = File::open(path)
            .map_err(VerifyError::Io)
            .and_then(|file| self.probe.verify(&file));
        let outcome = match verdict {
            Err(VerifyError::NotMp4) => delete(path, ImportOutcome::NotMp4 { path: path_buf }),
            Err(VerifyError::Damaged(_)) if age < self.options.damaged_grace => {
                ImportOutcome::Waiting {
                    path: path_buf,
                    until: modified + self.options.damaged_grace,
                }
            }
            Err(VerifyError::Damaged(reason)) => delete(
                path,
                ImportOutcome::Damaged {
                    path: path_buf,
                    reason,
                },
            ),
            Err(VerifyError::Io(error)) => ImportOutcome::Failed {
                path: path_buf,
                error: error.to_string(),
            },
            Ok(probed) if library.has_present_fingerprint(&probed.fingerprint)? => {
                delete(path, ImportOutcome::Duplicate { path: path_buf })
            }
            Ok(probed) => {
                match self.place(path, &probed.info, &probed.fingerprint, now, outcomes) {
                    Ok(to) => {
                        self.moved_lock().push(Moved {
                            from: path_buf.clone(),
                            to: to.clone(),
                            category: probed.info.category(),
                            at: now,
                        });
                        ImportOutcome::Imported { from: path_buf, to }
                    }
                    Err(error) => ImportOutcome::Failed {
                        path: path_buf,
                        error: error.to_string(),
                    },
                }
            }
        };
        outcomes.push(outcome);
        Ok(())
    }

    /// The list of recent moves (a poisoned lock still holds usable data).
    fn moved_lock(&self) -> std::sync::MutexGuard<'_, Vec<Moved>> {
        self.moved.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Handles one background image, after the run's media.
    fn handle_image(&self, path: &Path, media: &[PathBuf], now: SystemTime) -> ImportOutcome {
        let path_buf = path.to_path_buf();
        let modified = fs::metadata(path)
            .and_then(|meta| meta.modified())
            .unwrap_or(now);
        if now.duration_since(modified).unwrap_or(Duration::ZERO) < self.options.settle {
            return ImportOutcome::Waiting {
                path: path_buf,
                until: modified + self.options.settle,
            };
        }
        let Some(image) = Image::of(path) else {
            return delete(path, ImportOutcome::NotMp4 { path: path_buf });
        };
        let folder = path.parent().unwrap_or(&self.folder);
        // Media of this image still in the import folder (waiting or failed).
        let belongs = |media: &Path| match &image {
            Image::Own { stem, .. } => media
                .file_stem()
                .is_some_and(|s| s.to_string_lossy() == *stem),
            Image::Folder { .. } => true,
        };
        let pending = media
            .iter()
            .any(|file| file.parent() == Some(folder) && belongs(file) && file.exists());
        let target = self.image_target(&image, folder);
        match target {
            Some(target) => match move_image(path, &target) {
                Ok(()) => ImportOutcome::Imported {
                    from: path_buf,
                    to: target,
                },
                Err(error) => ImportOutcome::Failed {
                    path: path_buf,
                    error: error.to_string(),
                },
            },
            None if pending => ImportOutcome::Waiting {
                path: path_buf,
                until: now + self.options.settle,
            },
            None => delete(path, ImportOutcome::NotMp4 { path: path_buf }),
        }
    }

    /// Where an image from `folder` goes, from the media that moved from there; `None`
    /// when no media (or media going to different places) came from there.
    fn image_target(&self, image: &Image, folder: &Path) -> Option<PathBuf> {
        let moved = self.moved_lock();
        let mut from_folder = moved.iter().filter(|m| m.from.parent() == Some(folder));
        match image {
            Image::Own { stem, extension } => {
                // The latest move of that name wins.
                let source = from_folder.rfind(|m| {
                    m.from
                        .file_stem()
                        .is_some_and(|s| s.to_string_lossy() == *stem)
                })?;
                Some(own_image(&source.to, extension))
            }
            Image::Folder { extension } => {
                if folder == self.folder {
                    return None;
                }
                let mut targets: Vec<PathBuf> = from_folder
                    .filter_map(|m| {
                        let parent = m.to.parent()?;
                        Some(match m.category {
                            Some(Category::Shows) => {
                                parent.parent()?.join(format!("background.{extension}"))
                            }
                            Some(Category::Channels | Category::Music) => {
                                parent.join(format!("background.{extension}"))
                            }
                            Some(Category::Movies | Category::Standalone) | None => {
                                own_image(&m.to, extension)
                            }
                        })
                    })
                    .collect();
                targets.sort();
                targets.dedup();
                match &targets[..] {
                    [single] => Some(single.clone()),
                    _ => None,
                }
            }
        }
    }

    /// Moves a verified file to its place, numbering clashing names. Renames of existing
    /// files are added to `outcomes`. Returns the final path.
    fn place(
        &self,
        source: &Path,
        info: &MediaInfo,
        fingerprint: &Fingerprint,
        now: SystemTime,
        outcomes: &mut Vec<ImportOutcome>,
    ) -> io::Result<PathBuf> {
        let wanted = self.target.join(destination(info, source));
        let folder = wanted
            .parent()
            .map_or_else(|| self.target.clone(), Path::to_path_buf);
        fs::create_dir_all(&folder)?;
        let (stem, extension) = split_name(&wanted);
        let mut members = clashing_files(&folder, &stem, &extension)?;
        if members.is_empty() {
            move_file(&self.probe, source, &wanted, fingerprint)?;
            return Ok(wanted);
        }

        // Every file of the name, numbered by date.
        let mut entries: Vec<(DateKey, Option<PathBuf>)> = members
            .drain(..)
            .map(|path| (self.date_key(&path, None, now), Some(path)))
            .collect();
        entries.push((self.date_key(source, Some(info), now), None));
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        let numbered: Vec<(Option<PathBuf>, PathBuf)> = entries
            .into_iter()
            .enumerate()
            .map(|(index, (_, path))| {
                let name = format!("{stem} ({}).{extension}", index + 1);
                (path, folder.join(name))
            })
            .collect();

        // Existing files first move to temporary (hidden) names, so no rename overwrites
        // another file of the group.
        // Their own background images move along the same way.
        let mut staged = Vec::new();
        let mut staged_images = Vec::new();
        for (index, (path, target)) in numbered.iter().enumerate() {
            if let Some(path) = path
                && path != target
            {
                let temporary = folder.join(format!(".quickav-import-{index}.tmp"));
                fs::rename(path, &temporary)?;
                staged.push((path.clone(), temporary, target.clone()));
                for extension in IMAGE_EXTENSIONS {
                    let image = own_image(path, extension);
                    if image.is_file() {
                        let temporary =
                            folder.join(format!(".quickav-import-{index}.{extension}.tmp"));
                        fs::rename(&image, &temporary)?;
                        staged_images.push((temporary, own_image(target, extension)));
                    }
                }
            }
        }
        for (old, temporary, target) in staged {
            fs::rename(&temporary, &target)?;
            outcomes.push(ImportOutcome::Renamed {
                from: old,
                to: target,
            });
        }
        for (temporary, target) in staged_images {
            fs::rename(&temporary, &target)?;
        }
        let new_target = numbered
            .iter()
            .find(|(path, _)| path.is_none())
            .map(|(_, target)| target.clone())
            .ok_or_else(|| io::Error::other("lost the new file's name"))?;
        move_file(&self.probe, source, &new_target, fingerprint)?;
        Ok(new_target)
    }

    /// The date a file is ordered by: its metadata date, else its file date, else now.
    fn date_key(&self, path: &Path, info: Option<&MediaInfo>, now: SystemTime) -> DateKey {
        let probed = if info.is_none() {
            self.probe.probe_path(path).ok()
        } else {
            None
        };
        let info = info.or(probed.as_ref());
        let modified = fs::metadata(path)
            .and_then(|meta| meta.modified())
            .unwrap_or(now);
        let file_date = date_of(modified);
        let metadata_date = info.and_then(|info| parse_date(info.metadata.date.as_deref()?));
        DateKey {
            date: metadata_date.unwrap_or(file_date),
            modified,
            path: path.to_path_buf(),
        }
    }
}

/// Sort key of a clashing file.
#[derive(Clone, PartialEq, Eq, Debug)]
struct DateKey {
    /// The metadata date, or the file date, as (year, month, day); unknown parts are 0.
    date: (u32, u32, u32),
    /// The file date.
    modified: SystemTime,
    /// The path, so the order is total.
    path: PathBuf,
}

impl PartialOrd for DateKey {
    /// See [`Ord`].
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for DateKey {
    /// Date first, then file date, then path.
    fn cmp(&self, other: &Self) -> Ordering {
        self.date
            .cmp(&other.date)
            .then(self.modified.cmp(&other.modified))
            .then(self.path.cmp(&other.path))
    }
}

/// Deletes a file and returns `outcome`, or a failure when deleting fails.
fn delete(path: &Path, outcome: ImportOutcome) -> ImportOutcome {
    match fs::remove_file(path) {
        Ok(()) => outcome,
        Err(error) => ImportOutcome::Failed {
            path: path.to_path_buf(),
            error: format!("cannot delete: {error}"),
        },
    }
}

/// Returns whether a path's file name starts with a dot.
fn is_hidden(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.starts_with('.'))
}

/// Collects the regular files below `folder`, skipping hidden entries and symlinks.
fn collect_files(folder: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries.map_while(std::result::Result::ok) {
        let path = entry.path();
        if is_hidden(&path) {
            continue;
        }
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => collect_files(&path, out),
            Ok(kind) if kind.is_file() => out.push(path),
            _ => {}
        }
    }
}

/// Removes empty subfolders below `folder` (and `folder` itself unless `keep`). Folders
/// holding hidden files are kept.
fn remove_empty_folders(folder: &Path, keep: bool) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries.map_while(std::result::Result::ok) {
        let path = entry.path();
        if !is_hidden(&path) && entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            remove_empty_folders(&path, false);
        }
    }
    if !keep {
        // Fails (and keeps the folder) when anything is left in it.
        let _ = fs::remove_dir(folder);
    }
}

/// The files in `folder` named `stem.extension` or `stem (N).extension`.
fn clashing_files(folder: &Path, stem: &str, extension: &str) -> io::Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    for entry in fs::read_dir(folder)?.map_while(std::result::Result::ok) {
        let path = entry.path();
        let (name_stem, name_extension) = split_name(&path);
        if !name_extension.eq_ignore_ascii_case(extension) {
            continue;
        }
        let numbered = name_stem
            .strip_prefix(stem)
            .and_then(|rest| rest.strip_prefix(" ("))
            .and_then(|rest| rest.strip_suffix(')'))
            .is_some_and(|number| !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()));
        if name_stem == stem || numbered {
            found.push(path);
        }
    }
    Ok(found)
}

/// Splits a file name into stem and extension.
fn split_name(path: &Path) -> (String, String) {
    let stem = path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default();
    let extension = path
        .extension()
        .map(|extension| extension.to_string_lossy().into_owned())
        .unwrap_or_default();
    (stem, extension)
}

/// The own background image of a media file: `<stem>.background.<extension>` beside it.
fn own_image(media: &Path, extension: &str) -> PathBuf {
    let (stem, _) = split_name(media);
    media.with_file_name(format!("{stem}.background.{extension}"))
}

/// Moves an image into place (replacing an older one): a rename, or across filesystems
/// copy → sync → rename → delete.
fn move_image(from: &Path, to: &Path) -> io::Result<()> {
    if let Some(folder) = to.parent() {
        fs::create_dir_all(folder)?;
    }
    match fs::rename(from, to) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::CrossesDevices => {
            let temporary = to.with_file_name(".quickav-import-image.tmp");
            fs::copy(from, &temporary)?;
            File::open(&temporary)?.sync_all()?;
            fs::rename(&temporary, to)?;
            fs::remove_file(from)
        }
        Err(error) => Err(error),
    }
}

/// Moves a file: a rename, or across filesystems copy → sync → verify → rename → delete.
fn move_file(probe: &Probe, from: &Path, to: &Path, fingerprint: &Fingerprint) -> io::Result<()> {
    match fs::rename(from, to) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::CrossesDevices => {
            copy_verified(probe, from, to, fingerprint)
        }
        Err(error) => Err(error),
    }
}

/// Copies a file to another filesystem, verifies the copy and removes the original.
fn copy_verified(
    probe: &Probe,
    from: &Path,
    to: &Path,
    fingerprint: &Fingerprint,
) -> io::Result<()> {
    let folder = to.parent().unwrap_or(Path::new("."));
    let temporary = folder.join(".quickav-import-copy.tmp");
    fs::copy(from, &temporary)?;
    File::open(&temporary)?.sync_all()?;
    let same = File::open(&temporary)
        .map_err(VerifyError::Io)
        .and_then(|file| probe.verify(&file))
        .is_ok_and(|probed| probed.fingerprint == *fingerprint);
    if !same {
        let _ = fs::remove_file(&temporary);
        return Err(io::Error::other("the copy differs from the original"));
    }
    fs::rename(&temporary, to)?;
    fs::remove_file(from)
}

/// The place of a file in the library, relative to the media root, from its tags.
#[must_use]
fn destination(info: &MediaInfo, source: &Path) -> PathBuf {
    let metadata = &info.metadata;
    let extension = extension_for(info, source);
    let fallback = source.file_stem().map_or_else(
        || "Untitled".to_owned(),
        |stem| stem.to_string_lossy().into_owned(),
    );
    let title = clean(metadata.title.as_deref().unwrap_or(&fallback));
    let date = metadata.date.as_deref().and_then(parse_date);
    let file = |name: String| format!("{name}.{extension}");
    match info.category() {
        Some(Category::Movies) => {
            let name = match date {
                Some((year, _, _)) => format!("{title} ({year})"),
                None => title,
            };
            PathBuf::from("Movies").join(file(name))
        }
        Some(Category::Shows) => {
            let show = clean(metadata.show.as_deref().unwrap_or("Unknown Show"));
            let season = metadata.season.unwrap_or(0);
            let code = match metadata.episode {
                Some(episode) => format!("S{season:02}E{episode:02}"),
                None => format!("S{season:02}"),
            };
            PathBuf::from("Shows")
                .join(&show)
                .join(format!("Season {season:02}"))
                .join(file(format!("{show} {code} {title}")))
        }
        Some(Category::Channels) => {
            let channel = clean(
                metadata
                    .show
                    .as_deref()
                    .or(metadata.artist.as_deref())
                    .unwrap_or("Unknown Channel"),
            );
            let name = match date {
                Some((year, month, day)) if month > 0 && day > 0 => {
                    format!("{year:04}-{month:02}-{day:02} {title}")
                }
                _ => title,
            };
            PathBuf::from("Channels").join(channel).join(file(name))
        }
        Some(Category::Music) => {
            let artist = clean(
                metadata
                    .album_artist
                    .as_deref()
                    .or(metadata.artist.as_deref())
                    .unwrap_or("Unknown Artist"),
            );
            let album = clean(metadata.album.as_deref().unwrap_or("Unknown Album"));
            PathBuf::from("Music")
                .join(artist)
                .join(album)
                .join(file(track_name(metadata, &title)))
        }
        Some(Category::Standalone) | None => PathBuf::from("Standalone").join(file(title)),
    }
}

/// `D-TT Title` (disc only when the album has several discs), `TT Title`, or the title.
fn track_name(metadata: &Metadata, title: &str) -> String {
    let disc = metadata
        .disc_number
        .filter(|disc| disc.number > 1 || disc.total.is_some_and(|total| total > 1))
        .map(|disc| format!("{}-", disc.number));
    match metadata.track_number {
        Some(track) => format!("{}{:02} {title}", disc.unwrap_or_default(), track.number),
        None => title.to_owned(),
    }
}

/// The file extension: the original when it is a media extension, else `mp4` for video
/// and `m4a` for audio only.
fn extension_for(info: &MediaInfo, source: &Path) -> String {
    let original = source
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase);
    match original {
        Some(extension) if MEDIA_EXTENSIONS.contains(&extension.as_str()) => extension,
        _ if info.has_video() => "mp4".to_owned(),
        _ => "m4a".to_owned(),
    }
}

/// Makes a tag usable as a file or folder name: no path separators or characters other
/// systems reject (SMB shares), no control characters, no leading dot (hidden), collapsed
/// spaces, at most 180 bytes.
#[must_use]
fn clean(name: &str) -> String {
    let replaced: String = name
        .chars()
        .filter_map(|c| match c {
            '/' | '\\' | ':' => Some('-'),
            '*' | '?' | '"' | '<' | '>' | '|' => None,
            c if c.is_control() => Some(' '),
            c => Some(c),
        })
        .collect();
    let collapsed = replaced.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed = collapsed.trim_matches(|c: char| c == '.' || c == ' ');
    let mut out = String::new();
    for c in trimmed.chars() {
        if out.len() + c.len_utf8() > 180 {
            break;
        }
        out.push(c);
    }
    let out = out.trim_end().to_owned();
    if out.is_empty() {
        "Untitled".to_owned()
    } else {
        out
    }
}

/// Parses `YYYY`, `YYYY-MM` or `YYYY-MM-DD…` into (year, month, day), unknown parts 0.
fn parse_date(text: &str) -> Option<(u32, u32, u32)> {
    let mut parts = text.get(..10.min(text.len()))?.split('-');
    let year: u32 = parts.next()?.get(..4)?.parse().ok()?;
    let month = parts.next().and_then(|part| part.parse().ok()).unwrap_or(0);
    let day = parts
        .next()
        .and_then(|part| part.get(..2).unwrap_or(part).parse().ok())
        .unwrap_or(0);
    Some((year, month, day))
}

/// The UTC calendar date of a time.
fn date_of(time: SystemTime) -> (u32, u32, u32) {
    let days = time
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs() / 86_400);
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z / 146_097;
    let day_of_era = z % 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + u64::from(month <= 2);
    (
        u32::try_from(year).unwrap_or(u32::MAX),
        u32::try_from(month).unwrap_or(0),
        u32::try_from(day).unwrap_or(0),
    )
}

/// Unit tests for names and dates.
#[cfg(test)]
mod tests {
    use super::{clean, date_of, parse_date};
    use std::time::{Duration, UNIX_EPOCH};

    /// Names lose separators and unsafe characters, never become hidden, stay short.
    #[test]
    fn cleans_names() {
        assert_eq!(clean("AC/DC: Live"), "AC-DC- Live");
        assert_eq!(clean("  What?  \"Now\" *  "), "What Now");
        assert_eq!(clean(".hidden."), "hidden");
        assert_eq!(clean("..."), "Untitled");
        assert_eq!(clean("a\tb\nc"), "a b c");
        assert!(clean(&"æ".repeat(200)).len() <= 180);
    }

    /// Dates from tags and from file times.
    #[test]
    fn dates() {
        assert_eq!(parse_date("2024-05-01"), Some((2024, 5, 1)));
        assert_eq!(parse_date("2024-05-01T12:00:00Z"), Some((2024, 5, 1)));
        assert_eq!(parse_date("1999"), Some((1999, 0, 0)));
        assert_eq!(parse_date("soon"), None);
        assert_eq!(
            date_of(UNIX_EPOCH + Duration::from_secs(20_794 * 86_400)),
            (2026, 12, 7)
        );
    }
}
