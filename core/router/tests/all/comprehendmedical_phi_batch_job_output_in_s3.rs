// SPDX-License-Identifier: CC0-1.0

//! SUPERSEDED — every rule this suite read is pinned by the suites of the crate that OWNS the
//! service, each over a table at least as wide and each with the service mounted beside the
//! very services these rows reached, so its rows live there and this module holds none.
//!
//! What it held: an asynchronous PHI-detection job submitted with a data-access role this
//! emulator's own IAM answered for, whose run read the documents staged in this emulator's own
//! Amazon S3, wrote their analysis back under the submitted output prefix and reported the
//! `ManifestFilePath` of the file describing the results; the same analysis the synchronous
//! `DetectPHI` answers with; `ClientRequestToken` identifying ONE submission; the fixed
//! sentence a `JobId` the family holds no job for is refused with; and the refusals a role IAM
//! holds nothing under, a role trusting another service, and an input location holding no
//! document each ground.
//!
//! Who holds those rules now, in
//! `services/service-com-amazonaws-comprehendmedical-comprehendmedical-20181030/tests/all/`:
//!
//! * the RUN — what a job reads, what it writes, where it writes it and the
//!   `ManifestFilePath` it then reports, with Amazon S3 mounted beside the service on one
//!   engine and every document staged through S3's own `PutObject` — is `phi_detection_job_run.rs`,
//!   over a wider table (how many documents an input holds and how they are keyed, how deep the
//!   input folder is, whether input and output share a bucket, whether an output prefix was
//!   given at all, and what the documents say), which also pins that a document's output is the
//!   analysis the synchronous `DetectPHI` answers with, that a repeat of one submission names
//!   the job it already created while the same token with different parameters starts its own,
//!   and that a location the object store holds no document under starts no job;
//! * the data-access ROLE resolved against this account's IAM records before a `JobId` is
//!   minted, with IAM mounted beside the service on one engine and every role created through
//!   IAM's own `CreateRole`, is `async_job_data_access_role.rs` — over every FORM a trust policy
//!   can take and through BOTH job families this service implements, which is wider than the
//!   trusted/untrusted/absent triple this suite read — beside
//!   `data_access_role_refusal_classes.rs` for the two refusal classes together on one mounted
//!   emulator;
//! * the refusal of a `JobId` the family holds no job for, its fixed sentence and the
//!   constraint report a value outside the member's modelled shape keeps, is
//!   `absent_job_refusal.rs`, over every per-id job operation and every way an id can name no
//!   job of its family.
//!
//! Why this module is empty rather than absent: the `core/router/tests/all` binary links every
//! service crate and every router suite, and it stands at the size ceiling the x86-64 release
//! links under — a binary that does not link blocks every release, and the merge gate refuses
//! every fix while it is over. A second driving of rules the owning crate pins over wider
//! tables, on the heaviest harness in this workspace, is the coverage that costs that binary
//! the most and buys the least. `automod` declares one module per `.rs` file beside it and the
//! tooling that emptied this one cannot remove a file; the next change that can delete a path
//! should remove it.
