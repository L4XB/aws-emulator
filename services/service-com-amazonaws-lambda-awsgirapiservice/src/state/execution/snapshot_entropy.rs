// SPDX-License-Identifier: CC0-1.0

//! What a SnapStart SNAPSHOT of an initialized execution environment holds, and how an
//! environment RESTORED from one reads it back.
//!
//! SnapStart "create[s] a snapshot of the initialized execution environment when you publish a
//! function version" (`SnapStart$ApplyOn`), and every invocation of that version is then served
//! by RESTORING that snapshot rather than by initializing the package again. So the state the
//! handler of a restored environment sees is the state the snapshot was taken of — the module
//! globals the initialization left, including every value the initialization MINTED — and that
//! is what makes a value minted while the snapshot was taken identical in every environment
//! restored from it, while a value minted AFTER the restore differs per environment.
//!
//! An environment of this emulator is an interpreter rather than a frozen address space
//! ([`super::warm_pool`]), so restoring the snapshot means REPLAYING the initialization the
//! snapshot was taken of. Replaying it answers the same state only if the initialization reads
//! the same values a second time, and the one reading of an initialization that is not a
//! function of its own code is the ENTROPY it draws from its execution environment — the bytes
//! `os.urandom` answers, which is where a Python program's randomness (`uuid4`, `secrets`, a
//! re-seeded generator) comes from. So that is what a snapshot of this emulator holds:
//!
//! * while the snapshot is being TAKEN, the environment reads this host's own generator and
//!   every byte it reads is recorded ([`EntropyTape::recording`]);
//! * while it is being RESTORED, those same bytes are answered in the same order
//!   ([`EntropyTape::replaying`]), so the initialization reaches the state it reached under the
//!   snapshot;
//! * once the restore is over ([`EntropyTape::restored`]), the environment reads this host's
//!   generator again — the entropy source of a restored environment is the one the platform
//!   gives it, which is why a value minted by an after-restore hook or by the handler differs
//!   per environment.
//!
//! The same reading is what the generator of the standard library's `random` is seeded from:
//! the seed is part of the snapshot ([`SnapshotCapture::seed`]), so a restored environment
//! starts with the generator state the snapshot froze — which is exactly why AWS documents
//! re-seeding it in an after-restore hook as the caller's own job.
//!
//! Nothing here reaches the host beyond that generator, and what one snapshot holds is bounded
//! ([`MAX_SNAPSHOT_ENTROPY_BYTES`]): an initialization that draws more entropy than a snapshot
//! keeps has the rest of it answered live, in the taking and in every restore alike, so the two
//! phases still read the same source for the same read.

use std::sync::{Arc, Mutex, PoisonError};

/// How much ENTROPY one snapshot keeps of the initialization it was taken of.
///
/// An emulator-chosen ceiling, for the reason every other store bound of this slice is one: the
/// bytes are held in memory for as long as the published version is, and how many of them an
/// initialization draws is the function's own code to decide. It is far above the few reads an
/// initialization that mints identifiers makes (a `uuid4` is sixteen bytes) and far below a
/// package that streams randomness at import, which reads past it from this host's own
/// generator — in the taking and in every restore alike, so both phases read one source.
pub const MAX_SNAPSHOT_ENTROPY_BYTES: usize = 64 * 1024;

/// The SNAPSHOT one published version carries: what the initialization it was taken of drew
/// from its execution environment, so that restoring it reaches the same state.
#[derive(Debug, Clone, Default)]
pub struct SnapshotCapture {
    /// The state the generator of the standard library's `random` was left at, which a restored
    /// environment starts from.
    pub seed: u64,
    /// The entropy the initialization read, in the order it read it.
    pub entropy: Vec<u8>,
}

/// WHICH SnapStart phase an execution environment is being built in, as the run that builds it
/// states it — and `None` on every run of a function SnapStart does not apply to, whose
/// environment reads this host's own generator throughout.
#[derive(Debug, Clone, Copy)]
pub enum SnapStartPhase<'a> {
    /// The snapshot of this environment is being TAKEN: the initialization reads this host's
    /// own generator and every byte of it is recorded into the snapshot.
    Taking,
    /// This environment is being RESTORED from a snapshot: the initialization reads the entropy
    /// that snapshot was taken of, so it reaches the state the snapshot holds.
    Restoring(&'a SnapshotCapture),
}

impl SnapStartPhase<'_> {
    /// The tape an environment in this phase reads its entropy through.
    #[must_use]
    pub fn tape(self) -> Arc<EntropyTape> {
        match self {
            Self::Taking => EntropyTape::recording(),
            Self::Restoring(capture) => EntropyTape::replaying(capture),
        }
    }
}

/// The entropy SOURCE one execution environment reads through, in whichever of the three
/// phases it is in.
#[derive(Debug)]
pub struct EntropyTape {
    /// The seed the environment's `random` is started from, which is the snapshot's own in a
    /// restore and a freshly minted one while a snapshot is being taken.
    seed: u64,
    /// Which phase the environment is in, and what it has read or has left to read.
    phase: Mutex<Phase>,
}

/// Which phase an environment reading through a tape is in.
#[derive(Debug)]
enum Phase {
    /// The snapshot is being TAKEN: every byte read comes from this host's generator and is
    /// kept, up to [`MAX_SNAPSHOT_ENTROPY_BYTES`].
    Taking {
        /// What has been read so far.
        read: Vec<u8>,
    },
    /// The snapshot is being RESTORED: the recorded bytes are answered from `cursor` on.
    Restoring {
        /// The bytes the snapshot holds.
        recorded: Vec<u8>,
        /// How many of them have been answered.
        cursor: usize,
    },
    /// The restore is over: the environment reads this host's own generator, like every other
    /// environment.
    Live,
}

impl EntropyTape {
    /// The tape the environment a snapshot is being TAKEN of reads through: this host's
    /// generator, recorded.
    #[must_use]
    pub fn recording() -> Arc<Self> {
        Arc::new(Self {
            seed: minted_seed(),
            phase: Mutex::new(Phase::Taking { read: Vec::new() }),
        })
    }

    /// The tape an environment being RESTORED from `capture` reads through: the snapshot's own
    /// bytes, in the order the initialization read them.
    #[must_use]
    pub fn replaying(capture: &SnapshotCapture) -> Arc<Self> {
        Arc::new(Self {
            seed: capture.seed,
            phase: Mutex::new(Phase::Restoring {
                recorded: capture.entropy.clone(),
                cursor: 0,
            }),
        })
    }

    /// The seed the environment's `random` starts from.
    #[must_use]
    pub fn seed(&self) -> u64 {
        self.seed
    }

    /// `wanted` bytes of entropy for the environment reading through this tape, or `None` when
    /// the read is one this host's own generator answers — which is every read past the restore
    /// and every read past what a snapshot keeps.
    #[must_use]
    pub fn read(&self, wanted: usize) -> Option<Vec<u8>> {
        let mut phase = self.phase.lock().unwrap_or_else(PoisonError::into_inner);
        match &mut *phase {
            Phase::Taking { read } => {
                // Past what a snapshot keeps the read is this host's, and nothing further is
                // recorded: the restore reads past the same point from the same source.
                if read.len().saturating_add(wanted) > MAX_SNAPSHOT_ENTROPY_BYTES {
                    return None;
                }
                let bytes = host_entropy(wanted);
                read.extend_from_slice(&bytes);
                Some(bytes)
            }
            Phase::Restoring { recorded, cursor } => {
                let from = *cursor;
                let until = from.saturating_add(wanted);
                // A read past the end of what the snapshot holds is one the taking answered
                // live too, so it is answered live here.
                if until > recorded.len() {
                    return None;
                }
                *cursor = until;
                Some(recorded[from..until].to_vec())
            }
            Phase::Live => None,
        }
    }

    /// Mark the restore of this environment OVER: from here the environment reads this host's
    /// own generator, which is what makes a value minted after the restore differ per
    /// environment.
    pub fn restored(&self) {
        *self.phase.lock().unwrap_or_else(PoisonError::into_inner) = Phase::Live;
    }

    /// The snapshot this tape recorded, for the environment it was taken of.
    #[must_use]
    pub fn captured(&self) -> SnapshotCapture {
        let phase = self.phase.lock().unwrap_or_else(PoisonError::into_inner);
        let entropy = match &*phase {
            Phase::Taking { read } => read.clone(),
            Phase::Restoring { recorded, .. } => recorded.clone(),
            Phase::Live => Vec::new(),
        };
        SnapshotCapture {
            seed: self.seed,
            entropy,
        }
    }
}

/// `wanted` bytes from the generator this emulator mints identifiers with, which is where a
/// Python program's randomness comes from in an environment reading no snapshot.
#[must_use]
pub fn host_entropy(wanted: usize) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(wanted);
    while bytes.len() < wanted {
        bytes.extend_from_slice(::uuid::Uuid::new_v4().as_bytes());
    }
    bytes.truncate(wanted);
    bytes
}

/// A seed from that same generator.
fn minted_seed() -> u64 {
    let bytes = host_entropy(8);
    let mut eight = [0u8; 8];
    eight.copy_from_slice(&bytes);
    u64::from_le_bytes(eight)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a restored environment reads the entropy the snapshotted initialization read, in
    /// the same order, and reads this host's own generator again once the restore is over.
    ///
    /// The rows span what the rule generalises over: the size of one read, how many reads the
    /// initialization makes, and a read past what the snapshot holds.
    #[test]
    fn a_restore_reads_the_entropy_the_snapshot_was_taken_of() {
        // (case, the reads the initialization makes, in order)
        let rows: &[(&str, &[usize])] = &[
            ("one read of the size a uuid is", &[16]),
            ("several reads of one size", &[16, 16, 16]),
            ("reads of differing sizes", &[1, 8, 32, 7]),
            ("no read at all", &[]),
            ("one read of a whole page", &[4096]),
        ];
        for (case, reads) in rows {
            let taking = EntropyTape::recording();
            let mut taken: Vec<Vec<u8>> = Vec::new();
            for wanted in *reads {
                let answered = taking.read(*wanted).unwrap_or_else(|| {
                    panic!("case {case:?}: expected the taking to answer {wanted} byte(s)")
                });
                assert_eq!(
                    answered.len(),
                    *wanted,
                    "case {case:?}: expected {wanted} byte(s), got {}",
                    answered.len()
                );
                taken.push(answered);
            }
            let capture = taking.captured();
            // The restore reads the same bytes, read for read.
            let restoring = EntropyTape::replaying(&capture);
            assert_eq!(
                restoring.seed(),
                capture.seed,
                "case {case:?}: expected the restore to start from the snapshot's own seed"
            );
            for (index, wanted) in reads.iter().enumerate() {
                let answered = restoring.read(*wanted).unwrap_or_else(|| {
                    panic!("case {case:?}: expected the restore to answer read {index}")
                });
                assert_eq!(
                    answered, taken[index],
                    "case {case:?}: expected read {index} of the restore to answer the bytes the \
                     snapshot was taken of, got {answered:?}"
                );
            }
            // A read PAST what the snapshot holds is one this host's generator answers.
            assert!(
                restoring.read(1).is_none(),
                "case {case:?}: expected a read past the snapshot to be answered live"
            );
            // And so is every read once the restore is over.
            let restoring = EntropyTape::replaying(&capture);
            restoring.restored();
            assert!(
                restoring.read(16).is_none(),
                "case {case:?}: expected a read past the restore to be answered live"
            );
        }
    }

    /// RULE: two environments restored from ONE snapshot read identical entropy, and the same
    /// read past their restore does not.
    #[test]
    fn restored_environments_share_the_snapshots_entropy_and_not_what_follows_it() {
        let taking = EntropyTape::recording();
        let minted = taking
            .read(16)
            .expect("the taking answers this host's generator");
        let capture = taking.captured();
        let first = EntropyTape::replaying(&capture);
        let second = EntropyTape::replaying(&capture);
        let one = first.read(16).expect("the restore answers the snapshot");
        let other = second.read(16).expect("the restore answers the snapshot");
        assert_eq!(
            one, minted,
            "expected the restore to read what the snapshot was taken of, got {one:?}"
        );
        assert_eq!(
            one, other,
            "expected two restores of one snapshot to read the same entropy, got {one:?} and \
             {other:?}"
        );
        first.restored();
        second.restored();
        assert!(
            first.read(16).is_none() && second.read(16).is_none(),
            "expected a read past the restore to be answered live in both environments"
        );
    }

    /// RULE: a snapshot keeps at most [`MAX_SNAPSHOT_ENTROPY_BYTES`], and an initialization
    /// reading past that has the rest answered live rather than recorded.
    #[test]
    fn a_snapshot_keeps_at_most_the_entropy_bound_says() {
        let taking = EntropyTape::recording();
        // (case, the read, whether the snapshot answers it)
        let rows: &[(&str, usize, bool)] = &[
            ("a read inside the bound", MAX_SNAPSHOT_ENTROPY_BYTES - 16, true),
            ("a read that fills it exactly", 16, true),
            ("a read past it", 1, false),
        ];
        for (case, wanted, recorded) in rows {
            let answered = taking.read(*wanted).is_some();
            assert_eq!(
                answered, *recorded,
                "case {case:?}: expected the snapshot to answer the read {recorded}, got \
                 {answered}"
            );
        }
        let held = taking.captured().entropy.len();
        assert_eq!(
            held, MAX_SNAPSHOT_ENTROPY_BYTES,
            "expected the snapshot to hold at most {MAX_SNAPSHOT_ENTROPY_BYTES} byte(s), got \
             {held}"
        );
    }
}
