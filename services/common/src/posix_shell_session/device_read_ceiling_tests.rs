// SPDX-License-Identifier: CC0-1.0

//! The tests of ONE rule of the shared shell session: a COUNTED read of a character device
//! ([`ShellSession::read_path_bytes_up_to`]) materialises at most what this run may hold — the
//! allowance its caller stated ([`ShellSession::holding_at_most`]) and, where it stated none,
//! the figure the TREE's own owner stated for one such read
//! ([`crate::posix_shell_volume::ShellVolume::device_read_ceiling`]).
//!
//! The count is the PROGRAM's own text (`head -c <n> /dev/zero`), so "no allowance" may not
//! mean "no ceiling": what this process materialises for one command has to follow from a
//! stated figure rather than from the number a caller wrote.
//!
//! Their own file so that each file of this module stays inside this project's own length
//! limit.

use std::collections::BTreeMap;

use super::{OutputLimits, SessionConfig, ShellSession};
use crate::posix_shell_volume::{
    ShellVolume, VolumeLimits, MAX_DEVICE_READ_BYTES, ZERO_DEVICE,
};

/// The bounds every case is driven with.
fn configured() -> SessionConfig {
    SessionConfig {
        output: Some(OutputLimits {
            lines: 8,
            line_bytes: 64,
        }),
        ..SessionConfig::default()
    }
}

/// A session over a MACHINE's tree — which is where a character device is read at all — whose
/// owner states `ceiling` as the most one counted read of such a device may materialise, and
/// `None` for an owner that states nothing and takes the default.
fn session(ceiling: Option<usize>) -> ShellSession {
    let mut tree = ShellVolume::new(VolumeLimits::default());
    tree.make_directories("/tmp");
    if let Some(ceiling) = ceiling {
        tree = tree.reading_devices_up_to(ceiling);
    }
    ShellSession::in_volume(BTreeMap::new(), configured(), tree).in_directory("/tmp")
}

/// ONE case of the table below.
struct Row {
    /// What the case is, as every assertion names it.
    case: &'static str,
    /// The figure the tree's owner states for one counted device read, if any.
    ceiling: Option<usize>,
    /// The allowance the caller states for what the run may hold, if any.
    stated: Option<usize>,
    /// The count the program writes.
    wanted: usize,
    /// How many bytes the read is answered with.
    expected: usize,
}

/// RULE: a counted read of a character device answers the bytes the count asked for, up to the
/// ceiling the run is held to — the caller's allowance where it stated one, and the figure the
/// tree's owner stated for one such read where it did not. A count past that ceiling is
/// answered with the bytes up to it, and nothing of the number the program wrote is
/// materialised beyond it.
///
/// The rows differ along what the rule generalises over: what the tree's owner stated (nothing,
/// a figure above the default, a figure below it), whether the caller stated an allowance, and
/// where the count falls relative to the ceiling that applies (well under it, exactly at it, a
/// multiple past it, and the largest count a program can write at all).
#[test]
fn a_counted_device_read_is_held_to_what_the_run_may_hold() {
    let default = MAX_DEVICE_READ_BYTES;
    // What an owner that states its own figure states: one above the default, for a session
    // whose answer may carry a larger block, and one far below it.
    let raised = default * 2;
    let lowered = 4_096;
    // The allowance a caller states for the rows that have one: below every ceiling above, so
    // which of the two bounds applied is visible in the answer.
    let allowance = default / 4;

    // (case, the owner's figure, the allowance stated, the count written, the bytes answered)
    let rows: [Row; 9] = [
        Row {
            case: "the default ceiling, a short count",
            ceiling: None,
            stated: None,
            wanted: 1_024,
            expected: 1_024,
        },
        Row {
            case: "the default ceiling, exactly it",
            ceiling: None,
            stated: None,
            wanted: default,
            expected: default,
        },
        Row {
            case: "the default ceiling, a multiple past it",
            ceiling: None,
            stated: None,
            wanted: default * 4,
            expected: default,
        },
        Row {
            case: "the default ceiling, the largest count there is",
            ceiling: None,
            stated: None,
            wanted: usize::MAX,
            expected: default,
        },
        Row {
            case: "an owner that raised it, a count inside the figure it stated",
            ceiling: Some(raised),
            stated: None,
            wanted: raised,
            expected: raised,
        },
        Row {
            case: "an owner that raised it, the largest count there is",
            ceiling: Some(raised),
            stated: None,
            wanted: usize::MAX,
            expected: raised,
        },
        Row {
            case: "an owner that lowered it, the largest count there is",
            ceiling: Some(lowered),
            stated: None,
            wanted: usize::MAX,
            expected: lowered,
        },
        Row {
            case: "an allowance, a count under it",
            ceiling: None,
            stated: Some(allowance),
            wanted: 1_024,
            expected: 1_024,
        },
        Row {
            case: "an allowance below the owner's figure, a count past both",
            ceiling: Some(raised),
            stated: Some(allowance),
            wanted: usize::MAX,
            expected: allowance,
        },
    ];

    for row in rows {
        let Row {
            case,
            ceiling,
            stated,
            wanted,
            expected,
        } = row;
        let held = match stated {
            Some(bytes) => session(ceiling).holding_at_most(bytes),
            None => session(ceiling),
        };
        let read = held
            .read_path_bytes_up_to(ZERO_DEVICE, Some(wanted))
            .unwrap_or_else(|| panic!("case {case:?}: the device must answer a counted read"));
        assert_eq!(
            read.len(),
            expected,
            "case {case:?}: expected {expected} byte(s) for a count of {wanted}, got {}",
            read.len()
        );
        assert!(
            read.iter().all(|byte| *byte == 0),
            "case {case:?}: the zero device yields zero bytes"
        );
    }
}
