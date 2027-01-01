// SPDX-License-Identifier: CC0-1.0

//! The snapshots the EC2 CONTROL PLANE creates, as this store holds their CONTENT.
//!
//! "Creates a new Amazon EBS snapshot" (`StartSnapshot`) is one of two ways a snapshot of an
//! account comes into being; the other is an EC2 create — a snapshot taken of a volume, or a
//! copy of another snapshot. Both produce the SAME resource: a snapshot of the account, with
//! an id the EBS direct APIs read a snapshot's blocks by. So the direct API resolves a
//! snapshot id against every snapshot of the account, whichever plane created it, and serves
//! the blocks that snapshot holds — a client can list, read and diff an EC2-created
//! snapshot's blocks, and can start a direct-API snapshot on top of one.
//!
//! WHERE each half lives follows from which plane answers for it. The control plane keeps the
//! snapshot's own record — its state, its progress, its completion time, the volume it was
//! taken of — because `ec2:DescribeSnapshots` is the read that reports those and the direct
//! APIs model no read of them at all. This store keeps the BLOCKS, because the direct APIs
//! are the only plane that serves a block. [`ControlPlaneSnapshot`] is what the control plane
//! hands over when it creates one, and [`ComAmazonawsEbsEbsState::register_control_plane_snapshot`]
//! is the one way such a record enters this store.
//!
//! The record it writes is marked as the control plane's
//! ([`Snapshot::control_plane_completion`]), so the two planes never report one snapshot
//! twice: an EC2 read answers from the control plane's own record and skips these, and this
//! store answers only for their content.
//!
//! WHAT CONTENT: a snapshot holds the blocks of the source the create named — the snapshot a
//! copy duplicates, or the snapshot the volume it was taken of restores from — so the content
//! travels from snapshot to volume to snapshot as a client takes a snapshot of a restored
//! volume, copies it, and starts a direct-API snapshot from it. A create whose source holds
//! no block registers a snapshot that holds none, which is a snapshot a listing reports with
//! an empty set of blocks rather than one no read resolves.
//!
//! BOUNDS: the registration is charged against the very storage guards a `StartSnapshot` is
//! ([`MAX_STORED_SNAPSHOTS`], [`MAX_STORED_BLOCKS_PER_SNAPSHOT`],
//! [`MAX_STORED_BLOCKS_TOTAL`]), and answers whether it was stored, so no control-plane
//! create can grow this store past them.

use std::collections::BTreeMap;
use std::time::SystemTime;

use super::{
    BlockEntry, ComAmazonawsEbsEbsState, MAX_STORED_BLOCKS_PER_SNAPSHOT, MAX_STORED_BLOCKS_TOTAL,
    MAX_STORED_SNAPSHOTS, SNAPSHOT_BLOCK_SIZE_BYTES, Snapshot, SnapshotEncryption, SnapshotStatus,
    StoredTag, DEFAULT_SNAPSHOT_TIMEOUT_MINUTES, expiry_from_timeout, whole_seconds,
};

/// One snapshot the EC2 control plane created, as the facts this store needs to serve its
/// blocks.
///
/// Everything here is read off the control plane's own record of the snapshot — nothing is
/// derived from a request — so the two planes cannot disagree about the snapshot's size, its
/// encryption or when it was taken.
#[derive(Debug, Clone)]
pub struct ControlPlaneSnapshot {
    /// The id the control plane minted for the snapshot, which is the id a direct-API read
    /// resolves it by.
    pub snapshot_id: String,
    /// "The Amazon Web Services account ID of the snapshot owner"
    /// (`StartSnapshotResponse$OwnerId`).
    pub owner_id: String,
    /// "The size of the volume, in GiB" the snapshot was taken of.
    pub volume_size: i64,
    /// When the create that made the snapshot was served.
    pub start_time: SystemTime,
    /// The instant the clock owes the snapshot its `pending` -> `completed` move, which the
    /// control plane fixed when it stored the record.
    pub completes_at: SystemTime,
    /// "A description for the snapshot" the create carried, if any.
    pub description: Option<String>,
    /// The tags the create applied to the snapshot.
    pub tags: Vec<StoredTag>,
    /// The snapshot whose blocks this one holds — the snapshot a copy duplicates, or the one
    /// the source volume restores from — and `None` for a snapshot of a source that holds no
    /// block of this store's.
    ///
    /// It is the snapshot's LINEAGE as well as its content: "if snapshots share the same data
    /// encryption key identifier, then they belong to the same volume/snapshot lineage"
    /// (`Snapshot$DataEncryptionKeyId`), and a copy of a snapshot and a snapshot of a volume
    /// restored from one both descend from it, which is what lets `ListChangedBlocks` compare
    /// them.
    pub source_snapshot_id: Option<String>,
    /// The server-side encryption the snapshot has, as the control plane recorded it.
    pub encryption: SnapshotEncryption,
}

impl ComAmazonawsEbsEbsState {
    /// Register `registration` as a snapshot of this account whose blocks the direct APIs
    /// serve, and answer whether it was stored.
    ///
    /// The blocks are the ones the source it names holds, each under a token MINTED for this
    /// snapshot: a block token names a block OF one snapshot, so a snapshot never hands out
    /// another's. They are recorded as inherited rather than written, exactly as the blocks a
    /// `StartSnapshot` copies from a `ParentSnapshotId` are: no `PutSnapshotBlock` wrote them
    /// into this snapshot.
    ///
    /// `false` when this store has no room for the record or its blocks (see the module docs)
    /// — the control plane's own record stands either way, and such a snapshot is one the
    /// direct APIs hold no content for.
    pub fn register_control_plane_snapshot(
        &mut self,
        registration: ControlPlaneSnapshot,
    ) -> bool {
        // A re-registration of the same id would mint a second set of tokens for one
        // snapshot; the control plane mints a fresh id per create, so this is the guard and
        // not a path.
        if self.snapshots.contains_key(&registration.snapshot_id) {
            return false;
        }
        if self.snapshots.len() >= MAX_STORED_SNAPSHOTS {
            return false;
        }
        let inherited: Vec<(i32, BlockEntry)> = registration
            .source_snapshot_id
            .as_deref()
            .and_then(|source_id| self.snapshots.get(source_id))
            .map(|source| {
                source
                    .blocks
                    .iter()
                    .map(|(index, entry)| (*index, entry.clone()))
                    .collect()
            })
            .unwrap_or_default();
        if inherited.len() > MAX_STORED_BLOCKS_PER_SNAPSHOT
            || self.stored_block_count().saturating_add(inherited.len()) > MAX_STORED_BLOCKS_TOTAL
        {
            return false;
        }

        let mut blocks: BTreeMap<i32, BlockEntry> = BTreeMap::new();
        for (block_index, entry) in inherited {
            let block_token = self.mint_block_token(&registration.snapshot_id, block_index);
            blocks.insert(
                block_index,
                BlockEntry {
                    block_token,
                    written: false,
                    ..entry
                },
            );
        }

        let ControlPlaneSnapshot {
            snapshot_id,
            owner_id,
            volume_size,
            start_time,
            completes_at,
            description,
            tags,
            source_snapshot_id,
            encryption,
        } = registration;
        let snapshot = Snapshot {
            snapshot_id: snapshot_id.clone(),
            owner_id,
            // Every snapshot an EC2 create hands back is `pending`, and the clock settles it
            // ([`Snapshot::control_plane_completion`]).
            status: SnapshotStatus::Pending,
            volume_size,
            block_size: SNAPSHOT_BLOCK_SIZE_BYTES,
            start_time: whole_seconds(start_time),
            // Stamped when the clock settles the snapshot, not before: nothing has completed
            // yet.
            completed_at: None,
            // The instant the block tokens this snapshot hands out stop resolving
            // ("The time when the `BlockToken` expires", `ListSnapshotBlocksResponse$ExpiryTime`).
            // A control-plane create asks for no `Timeout`, so the window is the one a
            // `StartSnapshot` that names none gets: "if no value is specified, the timeout
            // defaults to 60 minutes" (`StartSnapshotRequest$Timeout`).
            expiry_time: expiry_from_timeout(start_time, DEFAULT_SNAPSHOT_TIMEOUT_MINUTES),
            description,
            tags,
            parent_snapshot_id: source_snapshot_id,
            kms_key_arn: encryption.kms_key_arn,
            encrypted: encryption.encrypted,
            sse_type: encryption.sse_type,
            timeout_minutes: DEFAULT_SNAPSHOT_TIMEOUT_MINUTES,
            // No `CompleteSnapshot` has been accepted for it, and none ever is.
            accepted_completion: None,
            blocks,
            control_plane_completion: Some(whole_seconds(completes_at)),
        };
        self.snapshots.insert(snapshot_id, snapshot);
        self.refresh_transition_schedule();
        true
    }
}
