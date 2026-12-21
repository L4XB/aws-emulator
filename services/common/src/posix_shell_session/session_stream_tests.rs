// SPDX-License-Identifier: CC0-1.0

//! The tests of the one rule about where the SESSION's OWN streams go
//! ([`ShellSession::redirect_session_streams`]) — their own file, so each file of this module
//! stays inside this project's own length limit.

use super::{OutputLimits, SessionConfig, ShellSession, ShellVolume, Statuses};
use std::collections::BTreeMap;

/// A session that runs in a tree holding the directory a boot program writes its log under and
/// the two devices a machine has — the shape of a machine a boot script runs on.
fn in_volume() -> ShellSession {
    let mut volume = ShellVolume::default();
    volume.put_file("/var/lib/counter", "1\n");
    volume.add_keeping_device("/dev/console");
    volume.add_discarding_device("/dev/null");
    ShellSession::in_volume(
        BTreeMap::new(),
        SessionConfig {
            output: Some(OutputLimits {
                lines: 16,
                line_bytes: 256,
            }),
            ..SessionConfig::default()
        },
        volume,
    )
}

/// RULE: a bare `exec` carrying redirections moves the SESSION's own streams — "if `exec` is
/// specified without command, any redirections shall take effect in the current shell
/// execution environment" (POSIX, *exec*) — so every command after it writes where they now
/// point, a command stating a redirection of its own still writes where IT says, and a command
/// whose output the program itself captures is captured whatever the session's streams point
/// at.
#[test]
fn a_bare_exec_moves_the_sessions_own_streams() {
    let statuses = Statuses::default();
    /// One row: the program, the file the session's streams were moved to and what it then
    /// holds, and what the session kept for its own caller.
    struct Row {
        case: &'static str,
        program: &'static str,
        log: &'static str,
        held: &'static str,
        kept: &'static [&'static str],
    }
    // Rows differ along what the move states (output alone, output with the diagnostics
    // duplicated onto it, an appending move, a move of the diagnostics alone) and along what
    // the commands after it do with their own streams.
    let rows: &[Row] = &[
        Row {
            case: "the output of every later command",
            program: "exec > /var/lib/boot.log\necho first\necho second",
            log: "/var/lib/boot.log",
            held: "first\nsecond\n",
            kept: &[],
        },
        Row {
            case: "the diagnostics duplicated onto that output",
            program: "exec > /var/lib/boot.log 2>&1\necho first\nnothing-of-this-session",
            log: "/var/lib/boot.log",
            held: "first\nsh: nothing-of-this-session: command not found\n",
            kept: &[],
        },
        Row {
            case: "a command that states a redirection of its own",
            program: "exec > /var/lib/boot.log\necho first\necho own > /var/lib/own.log",
            log: "/var/lib/own.log",
            held: "own\n",
            kept: &[],
        },
        Row {
            case: "a move that ADDS to what the file holds",
            program: "echo before > /var/lib/boot.log\nexec >> /var/lib/boot.log\necho after",
            log: "/var/lib/boot.log",
            held: "before\nafter\n",
            kept: &[],
        },
        Row {
            case: "the diagnostics alone, leaving the output where it was",
            program: "exec 2> /var/lib/boot.log\necho kept\nnothing-of-this-session",
            log: "/var/lib/boot.log",
            held: "sh: nothing-of-this-session: command not found\n",
            kept: &["kept"],
        },
        Row {
            case: "a command whose output the program itself captures",
            program: "exec > /var/lib/boot.log\nkept=$(echo captured)\necho $kept",
            log: "/var/lib/boot.log",
            held: "captured\n",
            kept: &[],
        },
    ];

    for Row {
        case,
        program,
        log,
        held: expected,
        kept,
    } in rows
    {
        let mut held = in_volume();
        for line in program.lines() {
            let status = held.run(line);
            // Every line of these programs is one the session performs: a move the session
            // did not take would leave the rest of the program writing somewhere else.
            assert!(
                status == statuses.success || line.contains("nothing-of-this-session"),
                "case {case:?}: expected {line:?} to be performed, got status {status}"
            );
        }
        // What the session kept for ITS caller: nothing of a stream the program moved into a
        // file of the machine's own storage.
        assert_eq!(
            held.output(),
            *kept,
            "case {case:?}: expected the session to keep {kept:?}, got {:?}",
            held.output()
        );
        let volume = held.into_volume().expect("the session ran in a volume");
        assert_eq!(
            volume.read(log).as_deref(),
            Some(*expected),
            "case {case:?}: expected {log} to hold {expected:?}, got {:?}",
            volume.read(log)
        );
    }
}
