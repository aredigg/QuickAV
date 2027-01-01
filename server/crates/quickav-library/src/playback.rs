//! How videos play on each device, and what follows from it: which videos it gets in
//! segments instead of from the file (decision Q-API-11).
//!
//! Everything is kept per device and kind of network: a phone on a mobile network tells
//! nothing about the same phone on Wi-Fi, or about a wired Apple TV.

use std::collections::HashSet;

use quickav_media::SegmentLimits;
use rusqlite::params;

use crate::error::Result;
use crate::library::Library;
use crate::model::ItemId;

/// How long reports count, in seconds: a problem that went away is forgotten.
const REMEMBERED: i64 = 30 * DAY;
/// A day in seconds.
const DAY: i64 = 24 * 60 * 60;
/// A shorter playback without a stall says nothing, in seconds.
const TELLING: u32 = 60;
/// Videos that must have stalled before a limit changes, and on how many days: one bad video
/// or one bad evening is not enough.
const ENOUGH_VIDEOS: usize = 3;
/// See [`ENOUGH_VIDEOS`].
const ENOUGH_DAYS: i64 = 2;
/// How many smooth playbacks one stall outweighs: segments pay off when more than a fifth
/// of the playbacks stall.
const STALL_WEIGHT: usize = 4;

/// A device on a kind of network.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Place<'a> {
    /// The device's own random ID.
    pub device: &'a str,
    /// The kind of network it is on (`wired`, `wifi`, `mobile` or `other`).
    pub network: &'a str,
}

/// How a video played on a device.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Playback {
    /// The video.
    pub item: ItemId,
    /// Its length in seconds and bits per second.
    pub size: SegmentLimits,
    /// How many seconds were played.
    pub seconds: u32,
    /// How often it stopped to wait for data.
    pub stalls: u32,
    /// Whether it was played in segments.
    pub segments: bool,
}

/// A playback from the file, as the limits see it.
#[derive(Clone, Copy, Debug)]
struct Play {
    /// The video.
    item: i64,
    /// The day it was played.
    day: i64,
    /// Its length in seconds or its bits per second.
    value: u64,
    /// Whether it stalled.
    stalled: bool,
}

/// The value from which playing in segments would have been right most often, or `usual`
/// when there is too little to go by or nothing lower is better.
fn limit(mut plays: Vec<Play>, usual: u64) -> u64 {
    plays.retain(|play| play.value < usual);
    // From the largest value down: what would be won by including everything so far.
    plays.sort_unstable_by_key(|play| std::cmp::Reverse(play.value));
    let (mut best, mut found) = (0, usual);
    let (mut stalled, mut smooth) = (0, 0);
    let (mut videos, mut days) = (HashSet::new(), HashSet::new());
    for same in plays.chunk_by(|a, b| a.value == b.value) {
        for play in same {
            if play.stalled {
                stalled += STALL_WEIGHT;
                videos.insert(play.item);
                days.insert(play.day);
            } else {
                smooth += 1;
            }
        }
        let enough = videos.len() >= ENOUGH_VIDEOS
            && i64::try_from(days.len()).is_ok_and(|days| days >= ENOUGH_DAYS);
        if enough && stalled > smooth && stalled - smooth > best {
            best = stalled - smooth;
            found = same[0].value;
        }
    }
    found
}

impl Library {
    /// Remembers how a video played, and forgets what is too old.
    ///
    /// # Errors
    ///
    /// Fails on database errors.
    pub fn add_playback(&self, place: Place<'_>, playback: &Playback) -> Result<()> {
        if playback.stalls == 0 && playback.seconds < TELLING {
            return Ok(());
        }
        let now = self.clock.now();
        let conn = self.conn()?;
        conn.execute(
            "DELETE FROM playbacks WHERE at < ?1",
            params![now - REMEMBERED],
        )?;
        conn.execute(
            "INSERT INTO playbacks (device, network, item, at, length, bitrate, segments, stalled)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                place.device,
                place.network,
                playback.item.0,
                now,
                i64::try_from(playback.size.seconds).unwrap_or(i64::MAX),
                i64::try_from(playback.size.bitrate).unwrap_or(i64::MAX),
                playback.segments,
                playback.stalls > 0,
            ],
        )?;
        Ok(())
    }

    /// From which length and bitrate a device gets videos in segments: the usual limits,
    /// or lower ones where videos below them stalled.
    ///
    /// # Errors
    ///
    /// Fails on database errors.
    pub fn segment_limits(&self, place: Place<'_>) -> Result<SegmentLimits> {
        let conn = self.read()?;
        let mut statement = conn.prepare_cached(
            "SELECT item, at, length, bitrate, stalled FROM playbacks
             WHERE device = ?1 AND network = ?2 AND at >= ?3 AND segments = 0",
        )?;
        let since = self.clock.now() - REMEMBERED;
        let rows = statement.query_map(params![place.device, place.network, since], |row| {
            let play = Play {
                item: row.get(0)?,
                day: row.get::<_, i64>(1)? / DAY,
                value: 0,
                stalled: row.get(4)?,
            };
            let value = |value: i64| u64::try_from(value).unwrap_or(0);
            Ok((
                Play {
                    value: value(row.get(2)?),
                    ..play
                },
                Play {
                    value: value(row.get(3)?),
                    ..play
                },
            ))
        })?;
        let (lengths, bitrates) = rows.collect::<rusqlite::Result<(Vec<_>, Vec<_>)>>()?;
        let usual = SegmentLimits::default();
        Ok(SegmentLimits {
            seconds: limit(lengths, usual.seconds),
            bitrate: limit(bitrates, usual.bitrate),
        })
    }

    /// Whether a video stalled on a device on different days, played from the file.
    ///
    /// # Errors
    ///
    /// Fails on database errors.
    pub fn stalls_often(&self, place: Place<'_>, item: ItemId) -> Result<bool> {
        let conn = self.read()?;
        let days: i64 = conn.query_row(
            "SELECT count(DISTINCT at / ?5) FROM playbacks
             WHERE device = ?1 AND network = ?2 AND item = ?3 AND at >= ?4
               AND segments = 0 AND stalled = 1",
            params![
                place.device,
                place.network,
                item.0,
                self.clock.now() - REMEMBERED,
                DAY
            ],
            |row| row.get(0),
        )?;
        Ok(days >= ENOUGH_DAYS)
    }
}

/// Tests with a clock that is moved by hand.
#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicI64, Ordering};

    use super::{DAY, Place, Playback};
    use crate::fs::MemoryFileSystem;
    use crate::library::{Clock, Library, LibraryOptions};
    use crate::model::ItemId;
    use quickav_media::SegmentLimits;

    /// A clock for tests.
    #[derive(Debug)]
    struct Hand(AtomicI64);

    impl Clock for Hand {
        fn now(&self) -> i64 {
            self.0.load(Ordering::Relaxed)
        }
    }

    /// The wired Apple TV most tests are about.
    const TV: Place<'static> = Place {
        device: "tv",
        network: "wired",
    };
    /// A million.
    const MBIT: u64 = 1_000_000;

    /// An empty library and its clock.
    fn library() -> (Library, Arc<Hand>) {
        let clock = Arc::new(Hand(AtomicI64::new(1000 * DAY)));
        let library = Library::open_in_memory(
            vec![],
            Arc::new(MemoryFileSystem::default()),
            Arc::<Hand>::clone(&clock),
            LibraryOptions::default(),
        )
        .unwrap();
        (library, clock)
    }

    /// Reports an hour of a two-hour video.
    fn play(library: &Library, place: Place<'_>, item: i64, mbit: u64, stalls: u32) {
        let playback = Playback {
            item: ItemId(item),
            size: SegmentLimits {
                seconds: 7200,
                bitrate: mbit * MBIT,
            },
            seconds: 3600,
            stalls,
            segments: false,
        };
        library.add_playback(place, &playback).unwrap();
    }

    /// The limit follows the bitrate the stalls begin at, not one odd stall far below, and
    /// needs several videos and days.
    #[test]
    fn heavy_videos_that_stall_lower_the_limit() {
        let (library, clock) = library();
        for item in 0..10 {
            play(&library, TV, item, 4, 0);
        }
        play(&library, TV, 20, 2, 1);
        play(&library, TV, 30, 18, 2);
        play(&library, TV, 31, 15, 1);
        play(&library, TV, 32, 20, 1);
        let usual = SegmentLimits::default();
        assert_eq!(library.segment_limits(TV).unwrap(), usual, "one evening");
        clock.0.fetch_add(DAY, Ordering::Relaxed);
        play(&library, TV, 30, 18, 1);
        let limits = library.segment_limits(TV).unwrap();
        assert_eq!(limits.bitrate, 15 * MBIT);
        assert_eq!(
            limits.seconds, 7200,
            "they are all two hours long, and more stalled than a fifth"
        );
    }

    /// One video that stalls day after day says nothing about others, but gets segments.
    #[test]
    fn one_bad_video_is_only_itself() {
        let (library, clock) = library();
        play(&library, TV, 7, 10, 1);
        play(&library, TV, 7, 10, 1);
        assert!(!library.stalls_often(TV, ItemId(7)).unwrap(), "one day");
        for _ in 0..4 {
            clock.0.fetch_add(DAY, Ordering::Relaxed);
            play(&library, TV, 7, 10, 1);
        }
        assert!(library.stalls_often(TV, ItemId(7)).unwrap());
        assert!(!library.stalls_often(TV, ItemId(8)).unwrap());
        let usual = SegmentLimits::default();
        assert_eq!(library.segment_limits(TV).unwrap(), usual);
    }

    /// Devices, and networks of one device, know nothing of each other.
    #[test]
    fn devices_and_networks_are_apart() {
        let (library, clock) = library();
        let phone = |network| Place {
            device: "phone",
            network,
        };
        for _ in 0..2 {
            for item in 0..3 {
                play(&library, phone("mobile"), item, 5, 3);
                play(&library, phone("wifi"), item, 5, 0);
            }
            clock.0.fetch_add(DAY, Ordering::Relaxed);
        }
        let usual = SegmentLimits::default();
        let bitrate = |place| library.segment_limits(place).unwrap().bitrate;
        assert_eq!(bitrate(phone("mobile")), 5 * MBIT);
        assert_eq!(bitrate(phone("wifi")), usual.bitrate);
        assert_eq!(bitrate(TV), usual.bitrate);
        assert!(library.stalls_often(phone("mobile"), ItemId(1)).unwrap());
        assert!(!library.stalls_often(phone("wifi"), ItemId(1)).unwrap());
    }

    /// A few stalls among many smooth playbacks change nothing; playbacks in segments and
    /// short ones do not count.
    #[test]
    fn smooth_playbacks_keep_the_limit() {
        let (library, clock) = library();
        for day in 0..3 {
            for item in 0..10 {
                play(&library, TV, item, 12, u32::from(item == day));
            }
            clock.0.fetch_add(DAY, Ordering::Relaxed);
        }
        let usual = SegmentLimits::default();
        assert_eq!(library.segment_limits(TV).unwrap(), usual);
        let count = || -> i64 {
            let conn = library.conn().unwrap();
            conn.query_row("SELECT count(*) FROM playbacks", [], |row| row.get(0))
                .unwrap()
        };
        let before = count();
        let mut playback = Playback {
            item: ItemId(1),
            size: usual,
            seconds: 59,
            stalls: 0,
            segments: false,
        };
        library.add_playback(TV, &playback).unwrap();
        assert_eq!(count(), before, "too short");
        playback.size.bitrate = 12 * MBIT;
        playback.stalls = 9;
        playback.segments = true;
        for _ in 0..20 {
            library.add_playback(TV, &playback).unwrap();
        }
        assert_eq!(library.segment_limits(TV).unwrap(), usual);
        assert!(!library.stalls_often(TV, ItemId(1)).unwrap());
    }

    /// After 30 days without trouble everything is as before, and the reports are gone.
    #[test]
    fn trouble_is_forgotten() {
        let (library, clock) = library();
        for _ in 0..2 {
            for item in 0..3 {
                play(&library, TV, item, 8, 1);
            }
            clock.0.fetch_add(DAY, Ordering::Relaxed);
        }
        assert_eq!(library.segment_limits(TV).unwrap().bitrate, 8 * MBIT);
        clock.0.fetch_add(30 * DAY, Ordering::Relaxed);
        let usual = SegmentLimits::default();
        assert_eq!(library.segment_limits(TV).unwrap(), usual);
        assert!(!library.stalls_often(TV, ItemId(1)).unwrap());
        play(&library, TV, 9, 8, 0);
        let conn = library.conn().unwrap();
        let left: i64 = conn
            .query_row("SELECT count(*) FROM playbacks", [], |row| row.get(0))
            .unwrap();
        assert_eq!(left, 1);
    }
}
