// SPDX-License-Identifier: CC0-1.0

//! The tests of ONE rule of the shared shell session: a removal asked to recurse takes a
//! DIRECTORY away with everything under it
//! ([`crate::posix_shell_files::ShellFiles::remove_tree`]), and one that was not asked removes
//! no directory at all — the `Is a directory` a removal reports for one.
//!
//! Their own file so that each file of this module stays inside this project's own length
//! limit.

use std::collections::BTreeMap;

use super::{OutputLimits, SessionConfig, ShellSession};
use crate::posix_shell_volume::{ShellVolume, VolumeLimits};

/// The directory the cases work in, which every machine has.
const WORKING: &str = "/tmp";

/// The bounds and the output every case is driven with.
fn configured() -> SessionConfig {
    SessionConfig {
        output: Some(OutputLimits {
            lines: 64,
            line_bytes: 4096,
        }),
        ..SessionConfig::default()
    }
}

/// A session over a MACHINE's tree, which keeps directory entries of its own.
fn in_a_machine_tree() -> ShellSession {
    let mut tree = ShellVolume::new(VolumeLimits::default());
    tree.make_directories(WORKING);
    ShellSession::in_volume(BTreeMap::new(), configured(), tree)
        .in_directory(WORKING)
        .reporting_both_streams()
}

/// A session over its OWN tree, which keys a file by its whole path — the working tree of an
/// environment that holds storage of its own and hands its program the file utilities.
fn in_its_own_tree() -> ShellSession {
    ShellSession::new(BTreeMap::new(), configured())
        .with_file_utilities()
        .reporting_both_streams()
}

/// Perform `line` and answer its status beside the lines THIS command wrote on standard error,
/// the session keeping everything written before it.
fn performed(held: &mut ShellSession, line: &str) -> (i32, String) {
    let written = held.errors().len();
    let status = held.run(line);
    (status, held.errors()[written..].join("\n"))
}

/// ONE case of the table below: what a removal asked for the hierarchy is given, and what it
/// has to take away.
struct Row {
    /// What the case is, as every assertion names it.
    case: &'static str,
    /// The commands that put the tree there.
    seeded: &'static [&'static str],
    /// The path the removal names.
    path: &'static str,
    /// The paths under it that go with it.
    beneath: &'static [&'static str],
    /// The option the removal carries.
    option: &'static str,
}

/// RULE: a removal asked for the hierarchy removes the directory it names and everything under
/// it, and a removal that was not asked removes no directory — it reports the directory it is
/// and leaves the whole tree where it was.
///
/// The rows differ along what the rule generalises over: how the hierarchy is asked for (`-r`,
/// `-R`, `--recursive`, clustered with `-f`), and what the path names (a directory holding one
/// file, a directory nesting several levels of files, an empty directory a program made, a
/// path written absolutely, and a plain file, which a recursive removal takes like any other).
/// Every row is driven over both trees a session of this workspace works over.
#[test]
fn a_removal_asked_for_the_hierarchy_takes_the_whole_tree_away() {
    let rows: [Row; 7] = [
        Row {
            case: "a directory holding one file, with -r",
            seeded: &["mkdir -p one", "echo kept > one/file"],
            path: "one",
            beneath: &["one/file"],
            option: "-r",
        },
        Row {
            case: "the same directory with -R",
            seeded: &["mkdir -p one", "echo kept > one/file"],
            path: "one",
            beneath: &["one/file"],
            option: "-R",
        },
        Row {
            case: "the same directory with --recursive",
            seeded: &["mkdir -p one", "echo kept > one/file"],
            path: "one",
            beneath: &["one/file"],
            option: "--recursive",
        },
        Row {
            case: "levels of directories and files, forced",
            seeded: &[
                "mkdir -p deep/below/further",
                "echo a > deep/file",
                "echo b > deep/below/file",
                "echo c > deep/below/further/file",
            ],
            path: "deep",
            beneath: &[
                "deep/file",
                "deep/below",
                "deep/below/file",
                "deep/below/further",
                "deep/below/further/file",
            ],
            option: "-rf",
        },
        Row {
            case: "an empty directory a program made",
            seeded: &["mkdir -p empty"],
            path: "empty",
            beneath: &[],
            option: "-rf",
        },
        Row {
            case: "a directory named by its absolute path",
            seeded: &["mkdir -p /tmp/absolute", "echo kept > /tmp/absolute/file"],
            path: "/tmp/absolute",
            beneath: &["/tmp/absolute/file"],
            option: "-rf",
        },
        Row {
            case: "a plain file, which the same option removes",
            seeded: &["echo kept > alone"],
            path: "alone",
            beneath: &[],
            option: "-rf",
        },
    ];

    for row in rows {
        let Row {
            case: named,
            seeded,
            path,
            beneath,
            option,
        } = row;
        for (tree, mut held) in [
            ("a machine's tree", in_a_machine_tree()),
            ("the session's own tree", in_its_own_tree()),
        ] {
            let case = format!("{named} in {tree}");
            for line in seeded {
                let (status, errors) = performed(&mut held, line);
                assert_eq!(
                    status, 0,
                    "case {case:?}: expected {line:?} to be performed, got {status} with \
                     {errors:?}"
                );
            }
            assert_eq!(
                held.run(&format!("test -e {path}")),
                0,
                "case {case:?}: expected {path:?} to be there before the removal"
            );

            // A removal that was NOT asked for the hierarchy leaves a directory where it is,
            // whatever else it was asked for.
            if !beneath.is_empty() || seeded.iter().any(|line| line.starts_with("mkdir")) {
                let (status, errors) = performed(&mut held, &format!("rm -f {path}"));
                assert_ne!(
                    status, 0,
                    "case {case:?}: expected the removal without the option to be refused"
                );
                assert_eq!(
                    errors,
                    format!("rm: cannot remove '{path}': Is a directory"),
                    "case {case:?}: expected the directory diagnostic, got {errors:?}"
                );
                assert_eq!(
                    held.run(&format!("test -e {path}")),
                    0,
                    "case {case:?}: expected {path:?} to stay after the refused removal"
                );
            }

            let (status, errors) = performed(&mut held, &format!("rm {option} {path}"));
            assert_eq!(
                status, 0,
                "case {case:?}: expected `rm {option} {path}` to be performed, got {status} \
                 with {errors:?}"
            );
            assert!(
                errors.is_empty(),
                "case {case:?}: expected the removal to write nothing, got {errors:?}"
            );
            assert_eq!(
                held.run(&format!("test -e {path}")),
                1,
                "case {case:?}: expected nothing at {path:?} after the removal"
            );
            for gone in beneath {
                assert_eq!(
                    held.run(&format!("test -e {gone}")),
                    1,
                    "case {case:?}: expected {gone:?} to go with the hierarchy"
                );
            }
        }
    }
}

/// RULE: the removals that are NOT a hierarchy taken away are told apart by their own
/// diagnostic — a path there is nothing at (passed over when forced, reported when not), and a
/// tree a program may not write, which keeps every byte of itself.
#[test]
fn the_refusals_of_a_recursive_removal_are_told_apart() {
    /// A read-only filesystem of the machine, with a tree under it.
    const SEALED: &str = "/sealed";

    let mut tree = ShellVolume::new(VolumeLimits::default());
    tree.make_directories(WORKING);
    tree.seal_directory(SEALED);
    assert!(
        tree.seal_file(&format!("{SEALED}/below/file"), "published"),
        "the read-only filesystem's own file must be seeded"
    );
    // A WRITABLE directory holding one entry no program of the machine removes.
    assert!(
        tree.seal_file(&format!("{WORKING}/keep/sealed"), "published"),
        "the entry no program removes must be seeded"
    );
    let mut held = ShellSession::in_volume(BTreeMap::new(), configured(), tree)
        .in_directory(WORKING)
        .reporting_both_streams();
    assert_eq!(
        held.run("echo written > keep/plain"),
        0,
        "the writable entry beside it must be written, got {:?}",
        held.errors()
    );

    // (case, the removal, whether it succeeds, the diagnostic it writes)
    let rows: [(&str, &str, bool, &str); 5] = [
        (
            "a path there is nothing at, forced",
            "rm -rf absent",
            true,
            "",
        ),
        (
            "the same path, not forced",
            "rm -r absent",
            false,
            "rm: cannot remove 'absent': No such file or directory",
        ),
        (
            "a directory of a read-only filesystem",
            "rm -rf /sealed/below",
            false,
            "rm: cannot remove '/sealed/below': Read-only file system",
        ),
        (
            "the root of that filesystem",
            "rm -rf /sealed",
            false,
            "rm: cannot remove '/sealed': Read-only file system",
        ),
        (
            "a hierarchy holding an entry no program removes",
            "rm -rf /tmp/keep",
            false,
            "rm: cannot remove '/tmp/keep': Read-only file system",
        ),
    ];

    for (case, removal, succeeds, diagnostic) in rows {
        let (status, errors) = performed(&mut held, removal);
        assert_eq!(
            status == 0,
            succeeds,
            "case {case:?}: expected {removal:?} to succeed = {succeeds}, got {status} with \
             {errors:?}"
        );
        assert_eq!(
            errors, diagnostic,
            "case {case:?}: expected {diagnostic:?} on standard error, got {errors:?}"
        );
    }

    // Nothing of the read-only filesystem went.
    assert_eq!(
        held.run(&format!("cat {SEALED}/below/file")),
        0,
        "the file of the read-only filesystem must still be readable, got {:?}",
        held.errors()
    );
    assert_eq!(
        held.output().last().map(String::as_str),
        Some("published"),
        "the file of the read-only filesystem must still hold its bytes, got {:?}",
        held.output()
    );

    // Nor did the entry no program removes, while the writable one beside it went.
    assert_eq!(
        held.run(&format!("cat {WORKING}/keep/sealed")),
        0,
        "the entry no program removes must still be readable, got {:?}",
        held.errors()
    );
    assert!(
        held.output()
            .last()
            .is_some_and(|written| written.ends_with("published")),
        "the entry no program removes must still hold its bytes, got {:?}",
        held.output()
    );
    assert_eq!(
        held.run(&format!("test -e {WORKING}/keep/plain")),
        1,
        "the writable entry of that hierarchy must be gone"
    );
}
