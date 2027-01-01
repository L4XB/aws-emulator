// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of the REMOVAL-path driving of a multi-party approval session's
//! nondisclosure, kept because `automod` declares one module per `.rs` file under
//! `tests/all/` and this target refuses a file it cannot declare.
//!
//! What it held: a session of an approval team the store no longer holds, read through both
//! operations the model addresses by a `SessionArn` (`GetSession`, `CancelSession`), over the
//! two paths that remove a team — the pending window an approved
//! `StartActiveApprovalTeamDeletion` ends in, and `DeleteInactiveApprovalTeamVersion` — with
//! the read addressed by the TEAM ARN keeping its `ResourceNotFoundException` (404).
//!
//! Where the rule stays pinned, as this suite's own header stated before it was retired: the
//! mpa crate's own `tests/all/session_arn_nondisclosure.rs` pins the SAME rule — an operation
//! addressed by a `SessionArn` that resolves to no session the caller can see is refused
//! `AccessDeniedException` (403) with the one bare access-denied sentence, because the service
//! does not disclose whether such a session exists — over the shapes `SessionArn`'s pattern
//! admits, on a target that links that crate alone. What is NOT retained, stated plainly: the
//! two paths by which a session the store DID hold stops resolving, and the team read's own
//! 404 beside them.
//!
//! Why the file is empty rather than absent: this crate's one integration-test target links
//! every service crate of the workspace and every suite of this directory, and the x86-64
//! release refuses to link a binary whose code reaches further than the limit the merge gate
//! measures — a binary that does not link blocks every release. A second set of paths into a
//! refusal the owning crate already pins is where that reach is bought most cheaply. The
//! fixer tool set that wrote this can write a file but not remove one; the next change able
//! to delete a path should delete it.
