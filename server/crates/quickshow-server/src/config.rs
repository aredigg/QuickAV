//! The configuration file (decision Q-OPS-7, explained in `docs/configuration.md`).

use std::path::{Path, PathBuf};

use serde::Deserialize;

/// How much the server logs to standard error.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogLevel {
    /// Only the ready line.
    #[default]
    Off,
    /// Startup, scans, errors.
    Info,
    /// Also every change batch and request-level detail.
    Debug,
}

/// The configuration file as written; every option is optional.
#[derive(Clone, PartialEq, Eq, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfigFile {
    /// The server name.
    pub name: Option<String>,
    /// The media folders.
    pub media: Option<Vec<PathBuf>>,
    /// The TCP port.
    pub port: Option<u16>,
    /// The database file.
    pub database: Option<PathBuf>,
    /// Whether DLNA is enabled.
    pub dlna: Option<bool>,
    /// Extra accepted host names.
    pub hostnames: Option<Vec<String>>,
    /// Logging.
    pub log: Option<LogLevel>,
}

/// The effective settings after defaults are applied.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Settings {
    /// The server name.
    pub name: String,
    /// The media folders.
    pub media: Vec<PathBuf>,
    /// The TCP port (0 picks a free port; for tests).
    pub port: u16,
    /// The database file.
    pub database: PathBuf,
    /// Whether DLNA is enabled.
    pub dlna: bool,
    /// Extra accepted host names.
    pub hostnames: Vec<String>,
    /// Logging.
    pub log: LogLevel,
    /// Announce the server with Bonjour. Always on from the configuration file; tests turn
    /// it off so they do not announce on the network.
    pub announce: bool,
}

/// The default port (decision Q-OPS-6).
pub const DEFAULT_PORT: u16 = 9393;

/// Why the configuration could not be loaded.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    /// The file could not be read.
    #[error("cannot read {path}: {source}")]
    Read {
        /// The file.
        path: PathBuf,
        /// The cause.
        source: std::io::Error,
    },
    /// The file is not valid JSON or has unknown or mistyped options.
    #[error("invalid configuration in {path}: {source}")]
    Invalid {
        /// The file.
        path: PathBuf,
        /// The cause, with line and column.
        source: serde_json::Error,
    },
    /// No media folder is configured.
    #[error("no media folders configured")]
    NoMedia,
}

/// Platform-specific default locations.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Defaults {
    /// The configuration file.
    pub config: PathBuf,
    /// The database file.
    pub database: PathBuf,
    /// The media folder.
    pub media: PathBuf,
}

impl Defaults {
    /// The defaults of the platform this binary was built for. `home` is the user's home
    /// directory (used on macOS only).
    #[must_use]
    pub fn for_platform(home: Option<&Path>) -> Self {
        if cfg!(target_os = "macos") {
            let home = home.unwrap_or(Path::new("/"));
            let support = home.join("Library/Application Support/QuickShow");
            Self {
                config: support.join("quickshowd.json"),
                database: support.join("library.db"),
                media: home.join("Movies"),
            }
        } else if cfg!(target_os = "freebsd") {
            Self {
                config: PathBuf::from("/usr/local/etc/quickshow/quickshowd.json"),
                database: PathBuf::from("/var/db/quickshow/library.db"),
                media: PathBuf::from("/srv/media"),
            }
        } else {
            Self {
                config: PathBuf::from("/etc/quickshow/quickshowd.json"),
                database: PathBuf::from("/var/lib/quickshow/library.db"),
                media: PathBuf::from("/srv/media"),
            }
        }
    }
}

impl ConfigFile {
    /// Parses configuration JSON.
    ///
    /// # Errors
    ///
    /// [`ConfigError::Invalid`] for malformed JSON, unknown options or wrong types.
    pub fn parse(text: &str, path: &Path) -> Result<Self, ConfigError> {
        serde_json::from_str(text).map_err(|source| ConfigError::Invalid {
            path: path.to_path_buf(),
            source,
        })
    }

    /// Loads the file at `path`. A missing file gives an empty configuration when
    /// `optional` (the default location), and an error otherwise (`--config`).
    ///
    /// # Errors
    ///
    /// [`ConfigError::Read`] or [`ConfigError::Invalid`].
    pub fn load(path: &Path, optional: bool) -> Result<Self, ConfigError> {
        match std::fs::read_to_string(path) {
            Ok(text) => Self::parse(&text, path),
            Err(error) if optional && error.kind() == std::io::ErrorKind::NotFound => {
                Ok(Self::default())
            }
            Err(source) => Err(ConfigError::Read {
                path: path.to_path_buf(),
                source,
            }),
        }
    }

    /// Applies defaults: `host_name` names the server when no name is configured.
    ///
    /// # Errors
    ///
    /// [`ConfigError::NoMedia`] when the media list is empty.
    pub fn resolve(self, defaults: &Defaults, host_name: &str) -> Result<Settings, ConfigError> {
        let media = self.media.unwrap_or_else(|| vec![defaults.media.clone()]);
        if media.is_empty() {
            return Err(ConfigError::NoMedia);
        }
        Ok(Settings {
            name: self
                .name
                .filter(|name| !name.trim().is_empty())
                .unwrap_or_else(|| host_name.to_owned()),
            media,
            port: self.port.unwrap_or(DEFAULT_PORT),
            database: self.database.unwrap_or_else(|| defaults.database.clone()),
            dlna: self.dlna.unwrap_or(true),
            hostnames: self.hostnames.unwrap_or_default(),
            log: self.log.unwrap_or_default(),
            announce: true,
        })
    }
}

/// Unit tests for configuration parsing and defaults.
#[cfg(test)]
mod tests {
    use super::{ConfigError, ConfigFile, Defaults, LogLevel};
    use std::path::{Path, PathBuf};

    /// Defaults for a fixed layout.
    fn defaults() -> Defaults {
        Defaults {
            config: "/etc/q.json".into(),
            database: "/var/lib/q.db".into(),
            media: "/srv/media".into(),
        }
    }

    /// The guide's example parses; everything else takes its default.
    #[test]
    fn example_and_defaults() {
        let file = ConfigFile::parse(
            r#"{"name": "Living Room", "media": ["/srv/media/movies", "/srv/media/music"], "port": 9393, "dlna": true}"#,
            Path::new("x.json"),
        )
        .unwrap();
        let settings = file.resolve(&defaults(), "host").unwrap();
        assert_eq!(settings.name, "Living Room");
        assert_eq!(settings.media.len(), 2);
        assert_eq!(settings.database, PathBuf::from("/var/lib/q.db"));
        assert_eq!(settings.log, LogLevel::Off);

        let empty = ConfigFile::default().resolve(&defaults(), "nas").unwrap();
        assert_eq!(
            (empty.name.as_str(), empty.port, empty.dlna),
            ("nas", 9393, true)
        );
        assert_eq!(empty.media, [PathBuf::from("/srv/media")]);
    }

    /// Typos, wrong types and an empty media list are errors.
    #[test]
    fn rejects_mistakes() {
        assert!(matches!(
            ConfigFile::parse(r#"{"mediaa": []}"#, Path::new("x")),
            Err(ConfigError::Invalid { .. })
        ));
        assert!(matches!(
            ConfigFile::parse(r#"{"port": "9393"}"#, Path::new("x")),
            Err(ConfigError::Invalid { .. })
        ));
        assert!(matches!(
            ConfigFile::parse(r#"{"log": "verbose"}"#, Path::new("x")),
            Err(ConfigError::Invalid { .. })
        ));
        let no_media = ConfigFile::parse(r#"{"media": []}"#, Path::new("x")).unwrap();
        assert!(matches!(
            no_media.resolve(&defaults(), "h"),
            Err(ConfigError::NoMedia)
        ));
    }

    /// A missing default file is fine; a missing explicit file is not.
    #[test]
    fn missing_files() {
        let missing = Path::new("/nonexistent/quickshowd.json");
        assert_eq!(
            ConfigFile::load(missing, true).unwrap(),
            ConfigFile::default()
        );
        assert!(matches!(
            ConfigFile::load(missing, false),
            Err(ConfigError::Read { .. })
        ));
    }

    /// Platform defaults point at the documented places.
    #[test]
    fn platform_defaults() {
        let defaults = Defaults::for_platform(Some(Path::new("/Users/test")));
        if cfg!(target_os = "macos") {
            assert_eq!(
                defaults.config,
                PathBuf::from("/Users/test/Library/Application Support/QuickShow/quickshowd.json")
            );
        } else if cfg!(target_os = "linux") {
            assert_eq!(
                defaults.config,
                PathBuf::from("/etc/quickshow/quickshowd.json")
            );
            assert_eq!(
                defaults.database,
                PathBuf::from("/var/lib/quickshow/library.db")
            );
        }
    }
}
