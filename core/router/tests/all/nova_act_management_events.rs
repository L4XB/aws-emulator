// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only services the OWNING crate's own test
//! target can mount.
//!
//! What it held: a Nova Act call read back through CloudTrail's `LookupEvents` — the record of
//! a served create, of a served read and of a read the handler refused, each joined to its
//! response by the request id that response named, with the `@sensitive` member withheld, and
//! the session create on a run recorded as the DATA event it is and so absent from event
//! history. It needed Nova Act (which writes the record) and CloudTrail (which reads it back)
//! on one engine, and nothing else, so it now lives beside the service that writes the record:
//! `services/service-com-amazonaws-novaact-amazonnovaagentsdataplane/tests/all/cloudtrail_event_history.rs`,
//! which mounts both services on one engine exactly as `core/router/src/lib.rs` mounts them and
//! drives every case it drove.
//!
//! It moved rather than stayed because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! x86-64 release links under. A suite whose services one crate's own target can mount costs
//! that binary for nothing.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change able to delete a file should delete it.
