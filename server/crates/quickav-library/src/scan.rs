//! Walking the media roots to find candidate media files.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::fs::{EntryKind, FileSystem};

/// File extensions (lower case) of the MPEG-4 files QuickAV serves.
pub const MEDIA_EXTENSIONS: [&str; 3] = ["mp4", "m4v", "m4a"];

/// Name of the import folder inside the first media root (decision Q-IMP-2). Files there
/// are not part of the library until the importer has moved them into place.
pub const IMPORT_FOLDER: &str = "Import";

/// A media file found by a scan.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ScannedFile {
    /// The path as found below the media root (symlinks not resolved).
    pub path: PathBuf,
    /// Size in bytes.
    pub size: u64,
    /// Modification time in nanoseconds since the Unix epoch.
    pub modified_ns: i64,
}

/// The outcome of walking part of the library.
#[derive(Clone, Default, Debug)]
pub struct ScanResult {
    /// Media files found, sorted by path.
    pub files: Vec<ScannedFile>,
    /// Directories that could not be read (permissions, I/O errors).
    pub unreadable: Vec<PathBuf>,
    /// Symlinks skipped because their target is outside the media roots, dangling, or
    /// already visited (a loop or a second link to the same file).
    pub skipped_links: Vec<PathBuf>,
}

/// Finds media files below the configured roots.
///
/// Rules (decisions Q-OPS-5, Q-SEC-3, carried from ApusDLNA):
/// * entries whose name starts with `.` are skipped (hidden files, `.Trashes`, AppleDouble);
/// * only `.mp4`, `.m4v` and `.m4a` files (any case) are reported;
/// * a symlink is followed only when its canonical target is inside one of the roots;
///   every directory and file is visited once by canonical path, which stops loops and
///   reports a file reachable through several links only once.
pub struct Scanner<'a> {
    /// The filesystem to walk.
    fs: &'a dyn FileSystem,
    /// The media roots, canonicalized.
    roots: Vec<PathBuf>,
    /// The import folder of the first root, left out of the library.
    import: Option<PathBuf>,
    /// Ends a walk early when set.
    stop: Option<&'a AtomicBool>,
}

impl<'a> Scanner<'a> {
    /// Creates a scanner over `roots`. Roots that do not exist are dropped (and reported
    /// by [`roots`](Self::roots) being shorter).
    pub fn new(fs: &'a dyn FileSystem, roots: &[PathBuf]) -> Self {
        let roots = roots
            .iter()
            .filter_map(|root| fs.canonicalize(root).ok())
            .collect::<Vec<_>>();
        let import = roots.first().map(|root| root.join(IMPORT_FOLDER));
        Self {
            fs,
            roots,
            import,
            stop: None,
        }
    }

    /// Ends a walk early, with an incomplete result, once `stop` is set.
    #[must_use]
    pub const fn stopping(mut self, stop: &'a AtomicBool) -> Self {
        self.stop = Some(stop);
        self
    }

    /// Returns whether a canonical path lies in the import folder (and so is not part of
    /// the library).
    #[must_use]
    pub fn is_in_import_folder(&self, canonical: &Path) -> bool {
        self.import
            .as_ref()
            .is_some_and(|import| canonical.starts_with(import))
    }

    /// Returns the canonical roots that exist.
    #[must_use]
    pub fn roots(&self) -> &[PathBuf] {
        &self.roots
    }

    /// Returns whether a canonical path lies inside one of the roots.
    #[must_use]
    pub fn is_inside_roots(&self, canonical: &Path) -> bool {
        self.roots.iter().any(|root| canonical.starts_with(root))
    }

    /// Returns whether a file name has one of the [`MEDIA_EXTENSIONS`].
    #[must_use]
    pub fn is_media_name(path: &Path) -> bool {
        path.extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| {
                MEDIA_EXTENSIONS
                    .iter()
                    .any(|known| extension.eq_ignore_ascii_case(known))
            })
    }

    /// Returns whether a path component is hidden (starts with a dot).
    fn is_hidden(path: &Path) -> bool {
        path.file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with('.'))
    }

    /// Walks all roots.
    #[must_use]
    pub fn scan_all(&self) -> ScanResult {
        self.scan(&self.roots.clone())
    }

    /// Walks the given paths (directories or single files), which should lie inside the
    /// roots. Paths that no longer exist yield nothing — the caller treats their previous
    /// contents as gone.
    #[must_use]
    pub fn scan(&self, scopes: &[PathBuf]) -> ScanResult {
        let mut result = ScanResult::default();
        let mut visited: HashSet<PathBuf> = HashSet::new();
        let mut stack: Vec<PathBuf> = scopes.to_vec();
        // Symlinks wait until every real entry has been walked, so a file's real path wins
        // over any link to it.
        let mut links: Vec<PathBuf> = Vec::new();
        while !self.stop.is_some_and(|stop| stop.load(Ordering::Relaxed)) {
            let (path, via_link) = match stack.pop() {
                Some(path) => (path, false),
                None => match links.pop() {
                    Some(path) => (path, true),
                    None => break,
                },
            };
            let canonical = self.fs.canonicalize(&path).ok();
            let accepted = canonical.filter(|canonical| {
                self.is_inside_roots(canonical)
                    && !self.is_in_import_folder(canonical)
                    && !visited.contains(canonical)
            });
            let Some(canonical) = accepted else {
                if via_link {
                    result.skipped_links.push(path);
                }
                continue;
            };
            let Ok(meta) = self.fs.metadata(&path) else {
                continue;
            };
            visited.insert(canonical);
            if !meta.is_dir {
                if Self::is_media_name(&path) && !Self::is_hidden(&path) {
                    result.files.push(ScannedFile {
                        path,
                        size: meta.size,
                        modified_ns: meta.modified_ns,
                    });
                }
                continue;
            }
            let Ok(entries) = self.fs.read_dir(&path) else {
                result.unreadable.push(path);
                continue;
            };
            for entry in entries {
                if Self::is_hidden(&entry.path) {
                    continue;
                }
                match entry.kind {
                    EntryKind::Directory => stack.push(entry.path),
                    EntryKind::File if Self::is_media_name(&entry.path) => stack.push(entry.path),
                    EntryKind::Symlink => links.push(entry.path),
                    EntryKind::File | EntryKind::Other => {}
                }
            }
        }
        result.files.sort_by(|a, b| a.path.cmp(&b.path));
        result
    }
}

/// Unit tests for scanning rules.
#[cfg(test)]
mod tests {
    use super::Scanner;
    use crate::fs::MemoryFileSystem;
    use std::path::{Path, PathBuf};

    /// Paths of the files a scan found, as strings.
    fn found(fs: &MemoryFileSystem, roots: &[&str]) -> Vec<String> {
        let roots: Vec<PathBuf> = roots.iter().map(PathBuf::from).collect();
        Scanner::new(fs, &roots)
            .scan_all()
            .files
            .into_iter()
            .map(|file| file.path.display().to_string())
            .collect()
    }

    /// Extensions are matched case-insensitively; hidden entries and other files skipped.
    #[test]
    fn filters_names() {
        let fs = MemoryFileSystem::new();
        for name in [
            "a.mp4",
            "b.M4V",
            "c.m4a",
            "d.mov",
            "e.mkv",
            ".hidden.mp4",
            "notes.txt",
        ] {
            fs.add_file(format!("/media/{name}"), vec![0], 1);
        }
        fs.add_file("/media/.Trashes/f.mp4", vec![0], 1);
        fs.add_file("/media/sub/g.mp4", vec![0], 1);
        assert_eq!(
            found(&fs, &["/media"]),
            [
                "/media/a.mp4",
                "/media/b.M4V",
                "/media/c.m4a",
                "/media/sub/g.mp4"
            ]
        );
    }

    /// The import folder of the first root is not part of the library; a folder of the same
    /// name elsewhere is.
    #[test]
    fn skips_the_import_folder() {
        let fs = MemoryFileSystem::new();
        fs.add_file("/disk1/Import/new.mp4", vec![0], 1);
        fs.add_file("/disk1/Movies/a.mp4", vec![0], 1);
        fs.add_file("/disk2/Import/b.mp4", vec![0], 1);
        assert_eq!(
            found(&fs, &["/disk1", "/disk2"]),
            ["/disk1/Movies/a.mp4", "/disk2/Import/b.mp4"]
        );
    }

    /// Several roots are merged; a missing root is ignored.
    #[test]
    fn multiple_roots() {
        let fs = MemoryFileSystem::new();
        fs.add_file("/disk1/a.mp4", vec![0], 1);
        fs.add_file("/disk2/b.mp4", vec![0], 1);
        assert_eq!(
            found(&fs, &["/disk1", "/disk2", "/missing"]),
            ["/disk1/a.mp4", "/disk2/b.mp4"]
        );
    }

    /// Links inside the roots are followed once; links out of the roots, dangling links
    /// and loops are skipped and reported.
    #[test]
    fn symlink_policy() {
        let fs = MemoryFileSystem::new();
        fs.add_file("/media/movies/film.mp4", vec![0], 1);
        fs.add_file("/elsewhere/secret.mp4", vec![0], 1);
        fs.add_symlink("/media/favourites/film.mp4", "/media/movies/film.mp4");
        fs.add_symlink("/media/linked-dir", "/media/movies");
        fs.add_symlink("/media/escape", "/elsewhere");
        fs.add_symlink("/media/dangling.mp4", "/nowhere.mp4");
        fs.add_symlink("/media/movies/loop", "/media");

        let roots = [PathBuf::from("/media")];
        let result = Scanner::new(&fs, &roots).scan_all();
        let files: Vec<_> = result.files.iter().map(|f| f.path.clone()).collect();
        assert_eq!(
            files,
            [PathBuf::from("/media/movies/film.mp4")],
            "real path, reported once"
        );
        assert!(
            result
                .skipped_links
                .iter()
                .any(|p| p == Path::new("/media/favourites/film.mp4"))
        );
        assert!(
            result
                .skipped_links
                .iter()
                .any(|p| p == Path::new("/media/movies/loop"))
        );
        assert!(
            result
                .skipped_links
                .iter()
                .any(|p| p == Path::new("/media/escape"))
        );
        assert!(
            result
                .skipped_links
                .iter()
                .any(|p| p == Path::new("/media/dangling.mp4"))
        );
    }

    /// Scoped scans only walk the given subtree; vanished scopes yield nothing.
    #[test]
    fn scoped_scan() {
        let fs = MemoryFileSystem::new();
        fs.add_file("/media/a/one.mp4", vec![0], 1);
        fs.add_file("/media/b/two.mp4", vec![0], 1);
        let roots = [PathBuf::from("/media")];
        let scanner = Scanner::new(&fs, &roots);
        let scoped = scanner.scan(&[PathBuf::from("/media/b")]);
        assert_eq!(scoped.files.len(), 1);
        assert_eq!(scanner.scan(&[PathBuf::from("/media/gone")]).files, []);
        assert_eq!(scanner.scan(&[PathBuf::from("/outside")]).files, []);
    }
}
