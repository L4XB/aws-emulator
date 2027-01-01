// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of the UNIVERSAL target driven at Lambda's own `Invoke`, kept
//! because `automod` declares one module per `.rs` file under `tests/all/` and this target
//! refuses a file it cannot declare.
//!
//! What it held: a schedule whose `Target.Arn` named
//! `arn:<partition>:scheduler:::aws-sdk:lambda:Invoke`, each occurrence putting `Target.Input`
//! on the wire as that operation's own request, a handler actually running for an admitted
//! call, and the delivery failing under the status, code and message Lambda answered for a
//! request it refuses — which is what reaches the schedule's dead-letter queue.
//!
//! Where the rule stays pinned, as this suite's own header stated before it was retired:
//! [`crate::scheduler_universal_target_invalidates_its_distribution`] reads the SAME rule — a
//! `Target.Arn` of the `aws-sdk` form naming a CALL rather than a resource, made as
//! `Target.RoleArn` with `Target.Input` as the operation's request, whose admission is the
//! invoked operation's own question — for a REST-XML service, and is the suite for the
//! execution role's own permissions deciding whether the call is made at all; it also owns
//! the wire plumbing this file read. What is NOT retained, stated plainly: an operation whose
//! request binds one member to the PATH and another to the body, and a handler running behind
//! the universal target.
//!
//! Why the file is empty rather than absent: this crate's one integration-test target links
//! every service crate of the workspace and every suite of this directory, and the x86-64
//! release refuses to link a binary whose code reaches further than the limit the merge gate
//! measures — a binary that does not link blocks every release. A second driving of a rule a
//! sibling already reads is where that reach is bought most cheaply. The fixer tool set that
//! wrote this can write a file but not remove one; the next change able to delete a path
//! should delete it.
