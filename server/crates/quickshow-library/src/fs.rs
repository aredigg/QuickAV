//! The filesystem as seen by the library, behind a trait so tests can use an in-memory one.

use std::collections::{BTreeMap, VecDeque};
use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::UNIX_EPOCH;

use quickshow_media::ReadAt;

/// What kind of entry a directory listing returned (without following symlinks).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EntryKind {
    /// A regular file.
    File,
    /// A directory.
    Directory,
    /// A symbolic link (to be resolved and checked against the media roots).
    Symlink,
    /// Anything else (sockets, devices, FIFOs); always ignored.
    Other,
}

/// One entry of a directory listing.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct DirEntry {
    /// The full path of the entry.
    pub path: PathBuf,
    /// The entry kind, not following symlinks.
    pub kind: EntryKind,
}

/// Size and modification time of a file, following symlinks.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct FileMeta {
    /// Size in bytes.
    pub size: u64,
    /// Modification time in nanoseconds since the Unix epoch.
    pub modified_ns: i64,
    /// Whether the path is a directory.
    pub is_dir: bool,
}

/// The filesystem operations the library needs.
///
/// [`OsFileSystem`] is the real implementation; [`MemoryFileSystem`] lets tests build exact
/// trees (including symlinks and modification times) without touching the disk.
pub trait FileSystem: Send + Sync {
    /// Lists a directory.
    ///
    /// # Errors
    ///
    /// Fails when the directory cannot be read.
    fn read_dir(&self, dir: &Path) -> io::Result<Vec<DirEntry>>;

    /// Returns size, modification time and type of a path, following symlinks.
    ///
    /// # Errors
    ///
    /// Fails when the path does not exist or cannot be inspected.
    fn metadata(&self, path: &Path) -> io::Result<FileMeta>;

    /// Resolves a path to its canonical absolute form (all symlinks followed).
    ///
    /// # Errors
    ///
    /// Fails when the path or a link target does not exist.
    fn canonicalize(&self, path: &Path) -> io::Result<PathBuf>;

    /// Opens a file for positioned reads.
    ///
    /// # Errors
    ///
    /// Fails when the file cannot be opened.
    fn open(&self, path: &Path) -> io::Result<Box<dyn ReadAt + Send>>;
}

/// The real filesystem.
#[derive(Clone, Copy, Debug, Default)]
pub struct OsFileSystem;

impl FileSystem for OsFileSystem {
    /// Lists the directory with `std::fs::read_dir`; entries that fail to read are skipped.
    fn read_dir(&self, dir: &Path) -> io::Result<Vec<DirEntry>> {
        let mut entries = Vec::new();
        for entry in fs::read_dir(dir)? {
            let Ok(entry) = entry else { continue };
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            let kind = if file_type.is_symlink() {
                EntryKind::Symlink
            } else if file_type.is_dir() {
                EntryKind::Directory
            } else if file_type.is_file() {
                EntryKind::File
            } else {
                EntryKind::Other
            };
            entries.push(DirEntry {
                path: entry.path(),
                kind,
            });
        }
        Ok(entries)
    }

    /// Reads metadata with `std::fs::metadata` (follows symlinks).
    fn metadata(&self, path: &Path) -> io::Result<FileMeta> {
        let metadata = fs::metadata(path)?;
        let modified = metadata.modified()?;
        let modified_ns = match modified.duration_since(UNIX_EPOCH) {
            Ok(since) => i64::try_from(since.as_nanos()).unwrap_or(i64::MAX),
            Err(before) => -i64::try_from(before.duration().as_nanos()).unwrap_or(i64::MAX),
        };
        Ok(FileMeta {
            size: metadata.len(),
            modified_ns,
            is_dir: metadata.is_dir(),
        })
    }

    /// Canonicalizes with `std::fs::canonicalize`.
    fn canonicalize(&self, path: &Path) -> io::Result<PathBuf> {
        fs::canonicalize(path)
    }

    /// Opens the file read-only.
    fn open(&self, path: &Path) -> io::Result<Box<dyn ReadAt + Send>> {
        Ok(Box::new(fs::File::open(path)?))
    }
}

/// A node of the in-memory filesystem.
#[derive(Clone, Debug)]
enum Node {
    /// A file with shared contents and a modification time.
    File(Arc<Vec<u8>>, i64),
    /// A directory (its children are the paths below it).
    Directory,
    /// A symbolic link to an absolute or relative target.
    Symlink(PathBuf),
}

/// An in-memory filesystem for tests: absolute paths, files, directories and symlinks.
///
/// Parent directories are created automatically. Interior mutability lets tests change
/// the tree while a library holds a shared reference.
#[derive(Debug, Default)]
pub struct MemoryFileSystem {
    /// All nodes by absolute, normalized path.
    nodes: Mutex<BTreeMap<PathBuf, Node>>,
}

/// Most symlinks followed while resolving one path, like the OS limit (ELOOP).
const MAX_SYMLINK_HOPS: usize = 40;

impl MemoryFileSystem {
    /// Creates an empty filesystem containing only `/`.
    #[must_use]
    pub fn new() -> Self {
        let fs = Self::default();
        fs.lock().insert(PathBuf::from("/"), Node::Directory);
        fs
    }

    /// Locks the node table; a poisoned lock is recovered because the data stays valid.
    fn lock(&self) -> std::sync::MutexGuard<'_, BTreeMap<PathBuf, Node>> {
        self.nodes
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Creates `path` and its parents as directories.
    pub fn add_dir(&self, path: impl AsRef<Path>) {
        let mut nodes = self.lock();
        for ancestor in path.as_ref().ancestors() {
            nodes
                .entry(ancestor.to_path_buf())
                .or_insert(Node::Directory);
        }
    }

    /// Creates or replaces a file with the given contents and modification time.
    pub fn add_file(
        &self,
        path: impl AsRef<Path>,
        contents: impl Into<Arc<Vec<u8>>>,
        modified_ns: i64,
    ) {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            self.add_dir(parent);
        }
        self.lock()
            .insert(path.to_path_buf(), Node::File(contents.into(), modified_ns));
    }

    /// Creates a symlink at `path` pointing to `target`.
    pub fn add_symlink(&self, path: impl AsRef<Path>, target: impl Into<PathBuf>) {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            self.add_dir(parent);
        }
        self.lock()
            .insert(path.to_path_buf(), Node::Symlink(target.into()));
    }

    /// Removes a path and everything below it.
    pub fn remove(&self, path: impl AsRef<Path>) {
        let path = path.as_ref();
        self.lock()
            .retain(|candidate, _| !candidate.starts_with(path));
    }

    /// Moves a path and everything below it to a new location.
    pub fn rename(&self, from: impl AsRef<Path>, to: impl AsRef<Path>) {
        let (from, to) = (from.as_ref(), to.as_ref());
        if let Some(parent) = to.parent() {
            self.add_dir(parent);
        }
        let mut nodes = self.lock();
        let moved: Vec<(PathBuf, Node)> = nodes
            .iter()
            .filter(|(path, _)| path.starts_with(from))
            .map(|(path, node)| (path.clone(), node.clone()))
            .collect();
        for (path, node) in moved {
            nodes.remove(&path);
            let suffix = path.strip_prefix(from).unwrap_or(Path::new(""));
            nodes.insert(to.join(suffix), node);
        }
    }

    /// Resolves every symlink in `path`, returning the canonical path of an existing node.
    ///
    /// Works like the kernel: path components are consumed from a queue; when a component
    /// is a symlink its target's components are put in front of the remaining ones (an
    /// absolute target restarts at `/`, a relative one continues from the link's parent).
    fn resolve(&self, path: &Path) -> io::Result<PathBuf> {
        let nodes = self.lock();
        let mut queue: VecDeque<Part> = parts(path).collect();
        let mut resolved = PathBuf::from("/");
        let mut hops = 0;
        while let Some(part) = queue.pop_front() {
            match part {
                Part::Root => resolved = PathBuf::from("/"),
                Part::Parent => {
                    resolved.pop();
                }
                Part::Name(name) => {
                    let candidate = resolved.join(&name);
                    match nodes.get(&candidate) {
                        Some(Node::Symlink(target)) => {
                            hops += 1;
                            if hops > MAX_SYMLINK_HOPS {
                                return Err(io::Error::other("too many levels of symbolic links"));
                            }
                            for part in parts(target).collect::<Vec<_>>().into_iter().rev() {
                                queue.push_front(part);
                            }
                        }
                        Some(_) => resolved = candidate,
                        None => return Err(io::ErrorKind::NotFound.into()),
                    }
                }
            }
        }
        Ok(resolved)
    }
}

/// One step of path resolution.
#[derive(Clone, Debug)]
enum Part {
    /// Restart at the root directory.
    Root,
    /// Go to the parent directory.
    Parent,
    /// Enter the named entry.
    Name(OsString),
}

/// Splits a path into resolution steps (`.` components are dropped).
fn parts(path: &Path) -> impl Iterator<Item = Part> + '_ {
    path.components().filter_map(|component| match component {
        Component::RootDir => Some(Part::Root),
        Component::ParentDir => Some(Part::Parent),
        Component::Normal(name) => Some(Part::Name(name.to_os_string())),
        Component::CurDir | Component::Prefix(_) => None,
    })
}

impl FileSystem for MemoryFileSystem {
    /// Lists the direct children of a directory (symlinks are not followed).
    fn read_dir(&self, dir: &Path) -> io::Result<Vec<DirEntry>> {
        let dir = self.resolve(dir)?;
        let nodes = self.lock();
        match nodes.get(&dir) {
            Some(Node::Directory) => {}
            Some(_) => return Err(io::Error::other("not a directory")),
            None => return Err(io::ErrorKind::NotFound.into()),
        }
        Ok(nodes
            .iter()
            .filter(|(path, _)| path.parent() == Some(dir.as_path()) && **path != dir)
            .map(|(path, node)| DirEntry {
                path: path.clone(),
                kind: match node {
                    Node::File(..) => EntryKind::File,
                    Node::Directory => EntryKind::Directory,
                    Node::Symlink(_) => EntryKind::Symlink,
                },
            })
            .collect())
    }

    /// Returns the metadata of the node a path resolves to.
    fn metadata(&self, path: &Path) -> io::Result<FileMeta> {
        let resolved = self.resolve(path)?;
        match self.lock().get(&resolved) {
            Some(Node::File(contents, modified_ns)) => Ok(FileMeta {
                size: contents.len() as u64,
                modified_ns: *modified_ns,
                is_dir: false,
            }),
            Some(Node::Directory) => Ok(FileMeta {
                size: 0,
                modified_ns: 0,
                is_dir: true,
            }),
            _ => Err(io::ErrorKind::NotFound.into()),
        }
    }

    /// Resolves all symlinks in the path.
    fn canonicalize(&self, path: &Path) -> io::Result<PathBuf> {
        self.resolve(path)
    }

    /// Opens a file as a shared in-memory buffer.
    fn open(&self, path: &Path) -> io::Result<Box<dyn ReadAt + Send>> {
        let resolved = self.resolve(path)?;
        match self.lock().get(&resolved) {
            Some(Node::File(contents, _)) => Ok(Box::new(SharedBytes(Arc::clone(contents)))),
            _ => Err(io::ErrorKind::NotFound.into()),
        }
    }
}

/// File contents shared between the in-memory filesystem and open readers.
struct SharedBytes(Arc<Vec<u8>>);

impl ReadAt for SharedBytes {
    /// Delegates to the byte-vector implementation.
    fn read_exact_at(&self, buf: &mut [u8], offset: u64) -> io::Result<()> {
        self.0.as_slice().read_exact_at(buf, offset)
    }

    /// Returns the content length.
    fn len(&self) -> io::Result<u64> {
        Ok(self.0.len() as u64)
    }
}

/// Unit tests for the in-memory filesystem.
#[cfg(test)]
mod tests {
    use super::{EntryKind, FileSystem, MemoryFileSystem};
    use std::path::{Path, PathBuf};

    /// Files, directories, listings and metadata behave like a real filesystem.
    #[test]
    fn files_and_listings() {
        let fs = MemoryFileSystem::new();
        fs.add_file("/media/a/one.mp4", vec![1, 2, 3], 42);
        fs.add_dir("/media/b");
        let mut kinds: Vec<_> = fs
            .read_dir(Path::new("/media"))
            .unwrap()
            .into_iter()
            .map(|entry| (entry.path, entry.kind))
            .collect();
        kinds.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(
            kinds,
            [
                (PathBuf::from("/media/a"), EntryKind::Directory),
                (PathBuf::from("/media/b"), EntryKind::Directory)
            ]
        );
        let meta = fs.metadata(Path::new("/media/a/one.mp4")).unwrap();
        assert_eq!((meta.size, meta.modified_ns, meta.is_dir), (3, 42, false));
        assert!(fs.metadata(Path::new("/media/missing")).is_err());
    }

    /// Absolute and relative symlinks resolve, loops are detected.
    #[test]
    fn symlinks_resolve() {
        let fs = MemoryFileSystem::new();
        fs.add_file("/data/film.mp4", vec![0; 4], 1);
        fs.add_symlink("/media/link.mp4", "/data/film.mp4");
        fs.add_symlink("/media/dir", "../data");
        assert_eq!(
            fs.canonicalize(Path::new("/media/link.mp4")).unwrap(),
            PathBuf::from("/data/film.mp4")
        );
        assert_eq!(
            fs.canonicalize(Path::new("/media/dir/film.mp4")).unwrap(),
            PathBuf::from("/data/film.mp4")
        );
        assert_eq!(
            fs.metadata(Path::new("/media/dir/film.mp4")).unwrap().size,
            4
        );

        fs.add_file("/x/x/x.mp4", vec![1], 1);
        fs.add_symlink("/x/link", "x");
        assert_eq!(
            fs.canonicalize(Path::new("/x/link/x.mp4")).unwrap(),
            PathBuf::from("/x/x/x.mp4")
        );

        fs.add_symlink("/loop/a", "/loop/b");
        fs.add_symlink("/loop/b", "/loop/a");
        assert!(fs.canonicalize(Path::new("/loop/a")).is_err());
    }

    /// Renaming moves a whole subtree; removing deletes it.
    #[test]
    fn rename_and_remove() {
        let fs = MemoryFileSystem::new();
        fs.add_file("/m/old/x.mp4", vec![9], 1);
        fs.rename("/m/old", "/m/new");
        assert!(fs.metadata(Path::new("/m/new/x.mp4")).is_ok());
        assert!(fs.metadata(Path::new("/m/old/x.mp4")).is_err());
        fs.remove("/m/new");
        assert!(fs.metadata(Path::new("/m/new")).is_err());
    }
}
