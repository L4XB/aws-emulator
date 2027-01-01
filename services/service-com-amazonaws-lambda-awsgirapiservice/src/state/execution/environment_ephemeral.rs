// SPDX-License-Identifier: CC0-1.0

//! The `/tmp` of ONE execution environment, as the programs of that environment — rather than
//! its handler alone — leave it.
//!
//! # The rule
//!
//! "Each execution environment provides […] `/tmp`", and it is the environment's own: the one
//! writable directory every program the environment runs shares. An execution environment runs
//! more programs than the handler — the program `AWS_LAMBDA_EXEC_WRAPPER` names, which is what
//! starts the runtime ([`super::exec_wrapper`]), and each external extension the function's
//! layers ship ([`super::external_extensions`]) — and each of them writes to that same
//! directory. So a file one of them leaves under `/tmp` is a file the others find, the handler
//! among them, which is the documented way of handing something from a wrapper or an extension
//! to the handler other than through the environment.
//!
//! # What is held
//!
//! The files those programs left, by the absolute path each is at. They are held per EXECUTION
//! ENVIRONMENT, keyed exactly as the environment's metadata session is
//! ([`super::instance_metadata::session_of`]): the invocations a standing environment serves
//! share one `/tmp`, an environment the pool has retired leaves nothing behind for the one
//! built after it, and what this process holds is bounded whatever a caller's programs write.
//!
//! The handler's own `/tmp` is the interpreter's ([`super::guest_ephemeral`], and the
//! filesystem module of [`super::node`]), charged against the function's
//! `EphemeralStorage.Size` there; what travels from here into it is the entries the
//! environment's other programs left, which the initialization of the environment seeds it
//! with and each invocation served in it is handed again.

use ::std::collections::BTreeMap;
use ::std::sync::{Arc, Mutex, OnceLock, PoisonError};
use ::std::time::Instant;

use ::service_common::posix_shell_volume::ShellVolume;

use super::warm_pool::EnvironmentKey;

/// The one writable directory a Lambda execution environment has, which is the whole of what is
/// held here: a program of the environment writes everywhere else into a read-only mount.
pub(super) const EPHEMERAL_ROOT: &str = "/tmp";

/// How many files of one environment's `/tmp` are kept for its other programs, and how many
/// bytes they come to.
///
/// THE EMULATOR's own figures, for the reason every other bound on what a caller's program may
/// leave in this process is one: the size a function configures is what its handler's own
/// storage reports and is charged against ([`super::guest_ephemeral`]), while these bound what
/// this host holds BESIDE that storage for the environment's other programs.
const MAX_ENTRIES: usize = 256;

/// See [`MAX_ENTRIES`].
const MAX_BYTES: usize = 4 * 1024 * 1024;

/// How many environments' storage this process keeps at once, which is what bounds the whole of
/// it: the environments that have gone longest without a read are dropped to make room, exactly
/// as the metadata sessions of this process are ([`super::instance_metadata`]).
const MAX_ENVIRONMENTS: usize = 64;

/// What one execution environment's own programs have left under `/tmp`.
#[derive(Debug, Default)]
pub(super) struct EphemeralFiles {
    /// The files, by the absolute path each is at.
    held: Mutex<BTreeMap<String, String>>,
}

impl EphemeralFiles {
    /// The files this environment's programs have left there, as a tree a program of it is
    /// seeded with and the interpreter's own storage is handed.
    pub(super) fn entries(&self) -> BTreeMap<String, String> {
        self.held
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Take everything a program of this environment left under `/tmp` out of the tree it ran
    /// over, now that the program has ended.
    ///
    /// Only that directory: everything else such a program can reach is a read-only mount of
    /// the environment, so nothing of the deployment's own files travels here.
    pub(super) fn left_behind(&self, volume: Option<&ShellVolume>) {
        let Some(volume) = volume else {
            return;
        };
        let written: Vec<(String, String)> = volume
            .stored_files()
            .filter(|(path, _)| under_the_root(path))
            .map(|(path, contents)| (path.to_string(), contents.to_string()))
            .collect();
        if written.is_empty() {
            return;
        }
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        for (path, contents) in written {
            let room = held.len() < MAX_ENTRIES || held.contains_key(&path);
            if !room || contents.len() > MAX_BYTES {
                continue;
            }
            let held_bytes: usize = held
                .iter()
                .filter(|(at, _)| *at != &path)
                .map(|(_, text)| text.len())
                .sum();
            if held_bytes.saturating_add(contents.len()) > MAX_BYTES {
                continue;
            }
            held.insert(path, contents);
        }
    }
}

/// Whether `path` is a path of the environment's ephemeral storage.
fn under_the_root(path: &str) -> bool {
    path == EPHEMERAL_ROOT || path.starts_with(&format!("{EPHEMERAL_ROOT}/"))
}

/// The storage this process holds: the environment each belongs to, when it was last reached,
/// and the storage itself — in the order they were last reached in.
type HeldStorage = Vec<(EnvironmentKey, Instant, Arc<EphemeralFiles>)>;

/// The `/tmp` of the execution environment `key` names: the SAME storage for every program that
/// environment runs and every invocation it serves.
///
/// A key no invocation has been served under yet opens storage of its own, so nothing one
/// environment's programs wrote is reachable from another's — and storage is RETIRED when its
/// environment has gone as long without a read as the pool keeps an idle environment standing
/// (`super::warm_pool::IDLE_LIFETIME`), so a fresh environment starts with an empty `/tmp` as a
/// real one does.
pub(super) fn of(key: &EnvironmentKey) -> Arc<EphemeralFiles> {
    static HELD: OnceLock<Mutex<HeldStorage>> = OnceLock::new();
    let mut held = HELD
        .get_or_init(|| Mutex::new(Vec::new()))
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let now = Instant::now();
    held.retain(|(_key, reached, _files)| {
        now.duration_since(*reached) < super::warm_pool::IDLE_LIFETIME
    });
    if let Some(at) = held.iter().position(|(named, _reached, _files)| named == key) {
        let (key, _reached, files) = held.remove(at);
        held.push((key, now, Arc::clone(&files)));
        return files;
    }
    let files = Arc::new(EphemeralFiles::default());
    held.push((key.clone(), now, Arc::clone(&files)));
    while held.len() > MAX_ENVIRONMENTS {
        held.remove(0);
    }
    files
}

#[cfg(test)]
mod tests {
    use ::service_common::posix_shell_volume::VolumeLimits;

    use super::*;

    /// RULE: what a program of the execution environment leaves under `/tmp` is what the
    /// environment keeps for its other programs — and nothing else it could reach is.
    ///
    /// The rows differ along what the rule generalises over: where in the tree the file is, how
    /// deep under the writable root, and which read-only mount of the environment it is on.
    #[test]
    fn only_what_a_program_left_under_the_writable_root_is_kept() {
        // (case, the path the program wrote, whether the environment keeps it)
        let rows: &[(&str, &str, bool)] = &[
            ("a file in the writable root", "/tmp/record.json", true),
            ("one in a directory of it", "/tmp/agent/state", true),
            ("one the deployment ships", "/var/task/handler.py", false),
            ("one a layer ships", "/opt/extensions/agent", false),
            ("one named like the root", "/tmpfile", false),
        ];
        for (case, path, kept) in rows {
            let mut volume = ShellVolume::new(VolumeLimits::default());
            for directory in ["/tmp", "/tmp/agent", "/var/task", "/opt/extensions"] {
                volume.make_directories(directory);
            }
            assert!(
                volume.write(path, "written", false),
                "case {case:?}: the program's own write did not happen"
            );
            let files = EphemeralFiles::default();
            files.left_behind(Some(&volume));
            let entries = files.entries();
            assert_eq!(
                entries.contains_key(*path),
                *kept,
                "case {case:?}: expected kept={kept}, got {entries:?}"
            );
        }
    }

    /// RULE: the storage belongs to the EXECUTION ENVIRONMENT — the same storage answers for
    /// every program of one environment, and an environment of another key gets its own.
    #[test]
    fn one_environment_has_one_ephemeral_storage() {
        let key = |handler: &str| EnvironmentKey {
            function_name: "probe".to_string(),
            executed_version: "$LATEST".to_string(),
            region: "us-east-1".to_string(),
            code_revision: "revision".to_string(),
            runtime: "python3.12".to_string(),
            handler: handler.to_string(),
            memory_size: 128,
            architecture: "x86_64".to_string(),
            initialization_type: "on-demand",
            tenant_id: None,
        };
        let first = of(&key("one.handler"));
        let mut volume = ShellVolume::new(VolumeLimits::default());
        volume.make_directories("/tmp");
        assert!(
            volume.write("/tmp/left", "by the wrapper", false),
            "the first program's own write did not happen"
        );
        first.left_behind(Some(&volume));
        assert_eq!(
            of(&key("one.handler")).entries().get("/tmp/left").cloned(),
            Some("by the wrapper".to_string()),
            "case \"a second program of the same environment\": expected the file the first left"
        );
        assert!(
            of(&key("another.handler")).entries().is_empty(),
            "case \"a program of another environment\": expected an empty /tmp"
        );
    }
}
