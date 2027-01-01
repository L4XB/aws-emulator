// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite that MOVED, assertion for assertion, into the crate
//! that owns the domain whose dead-letter queue it drove.
//!
//! What it held — a Customer Profiles domain's dead-letter queue observed where a client
//! observes it: that a call configuring a domain's `DeadLetterQueueUrl` publishes to that
//! queue as part of the call and is refused `BadRequestException` (400), changing nothing,
//! when the publish does not land (a policy that states no `sqs:SendMessage` grant for this
//! service, scopes one to another domain or denies it, a FIFO queue that takes no message
//! carrying no `MessageGroupId`, and a queue the account does not hold), that an object an
//! ACCEPTED ingest could tie to no profile is reported on that queue under the attributes
//! naming the domain, the object type and the class of rejection, and that an object the
//! service REFUSES is answered the refusal and reported nowhere — needs Amazon Connect
//! Customer Profiles and Amazon SQS and nothing else. That crate's own test target mounts
//! both on one engine already (Amazon SQS is one of its dev-dependencies, for
//! `tests/all/appflow_flow_run_ingestion.rs`), so every row moved, unchanged, into
//! `services/service-com-amazonaws-customerprofiles-customerprofiles-20200815/tests/all/dead_letter_queue.rs`,
//! where the two services are mounted on one shared engine exactly as
//! `core/router/src/lib.rs` mounts them — so nothing this file asserted is unasserted now.
//!
//! Why the file is empty rather than absent: this crate's one integration-test target links
//! every service crate of the workspace and every suite of this directory, and the x86-64
//! release refuses to link a binary whose code reaches further than the limit the merge gate
//! measures — a binary that does not link blocks every release. A suite whose services are
//! all linked by ONE service crate's own test target belongs in that crate's test binary. The
//! fixer tool set that wrote this can write a file but not remove one; `automod` declares it
//! as an empty module, which runs no test, and the next change able to delete a path should
//! delete it.
