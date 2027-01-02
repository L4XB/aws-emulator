// SPDX-License-Identifier: CC0-1.0

//! `FileInformation`: the per-file block every read of a read set's or a reference's
//! files reports.
//!
//! This is the ONE `FileInformation` type of this crate — `GetReadSetMetadata` reports
//! `files.source1`, `files.source2` and `files.index` through it, `GetReferenceMetadata`
//! reports `files.source` and `files.index` — so what it declares is what every read of a
//! file block puts on the wire.
//!
//! It is declared here rather than beside the other shared shapes because AWS answers a
//! file block with two members the published model snapshot does not declare, and that
//! snapshot is kept as shipped (see `smithy-model/LOCAL-ADDITIONS.md`):
//!
//! * `md5` — the MD5 digest of the file as the service ingested it, which a client uses
//!   to confirm that the file it reads back is the file it sent;
//! * `s3Etag` — the entity tag of the S3 object that file is stored as, which a client
//!   compares against the one S3 itself reports for the object.
//!
//! So the type is generated, like every other modelled shape of this crate, from a model
//! file — the small overlay `smithy-model/local-additions.json`, which restates the four
//! members the snapshot declares, in the snapshot's own order and against the snapshot's
//! own targets and ranges, and adds the ones AWS carries. Nothing about the wire is
//! hand-written: the member names, the shape ids and the constraints all come from that
//! file.
//!
//! The VALUES of the added members are not decided here: `md5` is the digest of the bytes
//! the file was ingested with ([`crate::state::content_md5`]), so a file reports the
//! digest of what this emulator actually stored for it — and it is left unset where the
//! service reports no digest in the block at all, which is what a REFERENCE's files are
//! read with; `s3Etag` is the entity tag of the stored object, computed from those same
//! stored bytes ([`crate::state::reference_file_information`]).
#![allow(unused_imports)]

use super::*;

smithy_macros::smithy_model!("smithy-model/local-additions.json");

/// Details about one file of a read set or a reference: the modelled members in the
/// model's own order, then the one member AWS carries and the snapshot does not declare.
#[smithy_macros::smithy(shape = "com.amazonaws.omics#FileInformation")]
#[derive(Debug, Clone, Default)]
pub struct FileInformation {
    pub total_parts: Option<i32>,
    pub part_size: Option<i64>,
    pub content_length: Option<i64>,
    pub s3_access: Option<ReadSetS3Access>,
    /// The member the snapshot does not declare: the MD5 digest of the file as the
    /// service ingested it, reported for a read set's files and unset for a reference's.
    pub md5: Option<String>,
    /// The other member the snapshot does not declare: the entity tag of the S3 object
    /// this file is stored as, read off the stored bytes.
    pub s3_etag: Option<String>,
}
