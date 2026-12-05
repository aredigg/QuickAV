//! `quickshow-admin` — administration of a QuickShow library (decision Q-ADMIN-1).
//!
//! Works directly on the library database and the media files, next to a running
//! `quickshowd` (SQLite's write-ahead log allows both; the daemon announces the changes to
//! its clients). The network API deliberately has no admin endpoints: whoever can run this
//! tool on the server and write the database is the admin.
//!
//! All output goes to the writer given to [`execute`], so the commands are testable; the binary
//! passes standard output.

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use quickshow_core::build_info;
use quickshow_library::{Access, ItemId, Library, LibraryOptions, OsFileSystem, SystemClock};
use quickshow_server::{ConfigFile, Defaults, Settings, host_name};

/// Usage text.
pub const USAGE: &str = "usage: quickshow-admin [--config FILE] COMMAND

commands:
  status                     library numbers, PIN and locks
  scan                       rescan all media folders now
  duplicates list            groups of files with the same media data
  duplicates hide ID         hide an item (no file is touched)
  duplicates unhide ID       show a hidden item again
  duplicates remove ID --yes delete the item's file from disk
  pin set                    set the server PIN (read from standard input)
  pin remove                 remove the PIN (unlocks everything)
  lock list                  locked folders and the explicit switch
  lock add FOLDER            lock a folder (needs a PIN to take effect)
  lock remove FOLDER         unlock a folder
  lock explicit on|off       lock or unlock everything tagged explicit";

/// A parsed command line.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Invocation {
    /// An explicit configuration file.
    pub config: Option<PathBuf>,
    /// The command and its arguments.
    pub command: Command,
}

/// The commands.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Command {
    /// Print usage.
    Help,
    /// Print the version.
    Version,
    /// Library numbers, PIN state and locks.
    Status,
    /// Rescan all media folders.
    Scan,
    /// List duplicate groups.
    DuplicatesList,
    /// Hide (true) or unhide (false) an item.
    DuplicatesHide(ItemId, bool),
    /// Delete an item's file.
    DuplicatesRemove(ItemId),
    /// Set the PIN from standard input.
    PinSet,
    /// Remove the PIN.
    PinRemove,
    /// List locks.
    LockList,
    /// Lock a folder.
    LockAdd(PathBuf),
    /// Unlock a folder.
    LockRemove(PathBuf),
    /// Switch the explicit lock.
    LockExplicit(bool),
}

/// Parses the arguments after the program name.
///
/// # Errors
///
/// A message for the user when the arguments are not understood.
pub fn parse(args: &[String]) -> Result<Invocation, String> {
    let mut config = None;
    let mut rest: Vec<&str> = Vec::new();
    let mut iter = args.iter();
    while let Some(argument) = iter.next() {
        match argument.as_str() {
            "--config" | "-c" => {
                config = Some(PathBuf::from(
                    iter.next().ok_or("--config needs a file path")?,
                ));
            }
            other => rest.push(other),
        }
    }
    let id = |text: &str| {
        text.parse::<i64>()
            .map(ItemId)
            .map_err(|_| format!("not an item ID: {text}"))
    };
    let command = match rest.as_slice() {
        [] | ["help" | "--help" | "-h"] => Command::Help,
        ["version" | "--version" | "-V"] => Command::Version,
        ["status"] => Command::Status,
        ["scan"] => Command::Scan,
        ["duplicates", "list"] => Command::DuplicatesList,
        ["duplicates", "hide", item] => Command::DuplicatesHide(id(item)?, true),
        ["duplicates", "unhide", item] => Command::DuplicatesHide(id(item)?, false),
        ["duplicates", "remove", item, "--yes"] => Command::DuplicatesRemove(id(item)?),
        ["duplicates", "remove", _] => {
            return Err("removing deletes the file; add --yes to confirm".to_owned());
        }
        ["pin", "set"] => Command::PinSet,
        ["pin", "remove"] => Command::PinRemove,
        ["lock", "list"] => Command::LockList,
        ["lock", "add", folder] => Command::LockAdd(PathBuf::from(folder)),
        ["lock", "remove", folder] => Command::LockRemove(PathBuf::from(folder)),
        ["lock", "explicit", "on"] => Command::LockExplicit(true),
        ["lock", "explicit", "off"] => Command::LockExplicit(false),
        _ => return Err(format!("unknown command: {}", rest.join(" "))),
    };
    Ok(Invocation { config, command })
}

/// Loads the server configuration the same way `quickshowd` does.
///
/// # Errors
///
/// A message when the configuration cannot be read or is invalid.
pub fn load_settings(config: Option<&Path>) -> Result<Settings, String> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let defaults = Defaults::for_platform(home.as_deref());
    let (path, optional) = config.map_or((defaults.config.clone(), true), |path| {
        (path.to_path_buf(), false)
    });
    ConfigFile::load(&path, optional)
        .and_then(|file| file.resolve(&defaults, &host_name()))
        .map_err(|error| error.to_string())
}

/// Opens the library described by the settings.
///
/// # Errors
///
/// A message when the database cannot be opened.
pub fn open_library(settings: &Settings) -> Result<Library, String> {
    if !settings.database.exists() {
        return Err(format!(
            "no library database at {} (start quickshowd first)",
            settings.database.display()
        ));
    }
    Library::open(
        &settings.database,
        settings.media.clone(),
        Arc::new(OsFileSystem),
        Arc::new(SystemClock),
        LibraryOptions::default(),
    )
    .map_err(|error| error.to_string())
}

/// Converts any displayable error into the message shown to the user.
fn message(error: impl std::fmt::Display) -> String {
    error.to_string()
}

/// Runs a command against a library, writing results to `out` and reading the PIN from
/// `input`.
///
/// # Errors
///
/// A message for the user when the command fails; I/O errors writing `out` are reported
/// the same way.
pub fn execute(
    library: &Library,
    command: &Command,
    input: &mut dyn BufRead,
    out: &mut dyn Write,
) -> Result<(), String> {
    match command {
        Command::Help => writeln!(out, "{USAGE}").map_err(message),
        Command::Version => {
            writeln!(out, "quickshow-admin {}", build_info::VERSION).map_err(message)
        }
        Command::Status => status(library, out),
        Command::Scan => scan(library, out),
        Command::DuplicatesList | Command::DuplicatesHide(..) | Command::DuplicatesRemove(_) => {
            duplicates(library, command, out)
        }
        Command::PinSet | Command::PinRemove => pin(library, command, input, out),
        Command::LockList
        | Command::LockAdd(_)
        | Command::LockRemove(_)
        | Command::LockExplicit(_) => lock(library, command, out),
    }
}

/// `status`: library numbers, categories, PIN and update ID.
fn status(library: &Library, out: &mut dyn Write) -> Result<(), String> {
    let stats = library.stats().map_err(message)?;
    writeln!(out, "items:      {}", stats.items).map_err(message)?;
    writeln!(out, "missing:    {}", stats.missing).map_err(message)?;
    writeln!(out, "hidden:     {}", stats.hidden).map_err(message)?;
    writeln!(out, "locked:     {}", stats.locked).map_err(message)?;
    writeln!(out, "unusable:   {}", stats.failures).map_err(message)?;
    writeln!(out, "profiles:   {}", stats.profiles).map_err(message)?;
    for (category, count) in library.category_counts(Access::Full).map_err(message)? {
        writeln!(out, "{:<11} {count}", format!("{}:", category.id())).map_err(message)?;
    }
    let pin = if library.has_pin().map_err(message)? {
        "set"
    } else {
        "not set"
    };
    writeln!(out, "pin:        {pin}").map_err(message)?;
    writeln!(out, "update id:  {}", library.update_id().map_err(message)?).map_err(message)
}

/// `scan`: a full rescan with its report.
fn scan(library: &Library, out: &mut dyn Write) -> Result<(), String> {
    let report = library.scan_all().map_err(message)?;
    writeln!(
        out,
        "{} added, {} updated, {} moved, {} removed, {} unchanged, {} unusable",
        report.added,
        report.updated,
        report.moved,
        report.removed,
        report.unchanged,
        report.failed.len()
    )
    .map_err(message)?;
    for (path, error) in &report.failed {
        writeln!(out, "  {}: {error}", path.display()).map_err(message)?;
    }
    Ok(())
}

/// `duplicates list | hide | unhide | remove`.
fn duplicates(library: &Library, command: &Command, out: &mut dyn Write) -> Result<(), String> {
    match command {
        Command::DuplicatesHide(id, hidden) => {
            if !library.set_hidden(*id, *hidden).map_err(message)? {
                return Err(format!("no item {id}"));
            }
            writeln!(
                out,
                "item {id} {}",
                if *hidden { "hidden" } else { "shown" }
            )
            .map_err(message)
        }
        Command::DuplicatesRemove(id) => {
            let item = library
                .item(*id, Access::Full)
                .map_err(message)?
                .ok_or_else(|| format!("no item {id}"))?;
            std::fs::remove_file(&item.path)
                .map_err(|error| format!("cannot delete {}: {error}", item.path.display()))?;
            library
                .scan_paths(std::slice::from_ref(&item.path))
                .map_err(message)?;
            writeln!(out, "deleted {}", item.path.display()).map_err(message)
        }
        _ => {
            let groups = library.duplicates(Access::Full).map_err(message)?;
            if groups.is_empty() {
                return writeln!(out, "no duplicates").map_err(message);
            }
            for group in groups {
                writeln!(out, "---").map_err(message)?;
                for item in group {
                    let path = library
                        .item(item.id, Access::Full)
                        .map_err(message)?
                        .map(|i| i.path);
                    let hidden = if item.hidden { " (hidden)" } else { "" };
                    let path = path.map_or_else(String::new, |p| p.display().to_string());
                    writeln!(out, "{:>6}  {}{hidden}  {path}", item.id, item.title)
                        .map_err(message)?;
                }
            }
            Ok(())
        }
    }
}

/// `pin set | remove`; the new PIN is read from `input` so it stays out of the shell
/// history.
fn pin(
    library: &Library,
    command: &Command,
    input: &mut dyn BufRead,
    out: &mut dyn Write,
) -> Result<(), String> {
    if *command == Command::PinRemove {
        library.set_pin(None).map_err(message)?;
        return writeln!(out, "PIN removed; nothing is locked now").map_err(message);
    }
    writeln!(out, "new PIN (4 to 8 digits):").map_err(message)?;
    out.flush().map_err(message)?;
    let mut line = String::new();
    input.read_line(&mut line).map_err(message)?;
    library.set_pin(Some(line.trim())).map_err(message)?;
    writeln!(out, "PIN set").map_err(message)
}

/// `lock list | add | remove | explicit`.
fn lock(library: &Library, command: &Command, out: &mut dyn Write) -> Result<(), String> {
    match command {
        Command::LockAdd(folder) => {
            library.add_lock(folder).map_err(message)?;
            writeln!(out, "locked {}", folder.display()).map_err(message)
        }
        Command::LockRemove(folder) => {
            if !library.remove_lock(folder).map_err(message)? {
                return Err(format!("{} was not locked", folder.display()));
            }
            writeln!(out, "unlocked {}", folder.display()).map_err(message)
        }
        Command::LockExplicit(on) => {
            library.set_lock_explicit(*on).map_err(message)?;
            writeln!(
                out,
                "explicit items {}",
                if *on { "locked" } else { "unlocked" }
            )
            .map_err(message)
        }
        _ => {
            for folder in library.locks().map_err(message)? {
                writeln!(out, "{}", folder.display()).map_err(message)?;
            }
            let explicit = if library.lock_explicit().map_err(message)? {
                "on"
            } else {
                "off"
            };
            writeln!(out, "explicit: {explicit}").map_err(message)?;
            if !library.has_pin().map_err(message)? {
                writeln!(
                    out,
                    "note: no PIN is set, so locks have no effect (quickshow-admin pin set)"
                )
                .map_err(message)?;
            }
            Ok(())
        }
    }
}

/// Unit tests for argument parsing.
#[cfg(test)]
mod tests {
    use super::{Command, parse};
    use quickshow_library::ItemId;
    use std::path::PathBuf;

    /// Parses string arguments.
    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|&argument| argument.to_owned()).collect()
    }

    /// Every command and the config option.
    #[test]
    fn commands() {
        let cases: [(&[&str], Command); 9] = [
            (&[], Command::Help),
            (&["status"], Command::Status),
            (
                &["duplicates", "hide", "7"],
                Command::DuplicatesHide(ItemId(7), true),
            ),
            (
                &["duplicates", "remove", "7", "--yes"],
                Command::DuplicatesRemove(ItemId(7)),
            ),
            (&["pin", "set"], Command::PinSet),
            (
                &["lock", "add", "/srv/media/private"],
                Command::LockAdd(PathBuf::from("/srv/media/private")),
            ),
            (&["lock", "explicit", "on"], Command::LockExplicit(true)),
            (&["lock", "list"], Command::LockList),
            (&["--version"], Command::Version),
        ];
        for (arguments, expected) in cases {
            assert_eq!(
                parse(&args(arguments)).unwrap().command,
                expected,
                "{arguments:?}"
            );
        }
        let with_config = parse(&args(&["-c", "/etc/q.json", "scan"])).unwrap();
        assert_eq!(with_config.config, Some(PathBuf::from("/etc/q.json")));
    }

    /// Mistakes and unconfirmed deletion are refused.
    #[test]
    fn refusals() {
        assert!(
            parse(&args(&["duplicates", "remove", "7"]))
                .unwrap_err()
                .contains("--yes")
        );
        assert!(parse(&args(&["duplicates", "hide", "x"])).is_err());
        assert!(parse(&args(&["lock", "explicit", "maybe"])).is_err());
        assert!(parse(&args(&["--config"])).is_err());
    }
}
