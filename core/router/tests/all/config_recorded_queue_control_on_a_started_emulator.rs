// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a rule its named
//! in-process sibling already pins over a wider table.
//!
//! What it held: the documented AWS Config bring-up driven against the built binary over TLS
//! with request authentication on — the recorder's role, the delivery bucket and its policy,
//! the recorder and its delivery channel, every leg answering on its first attempt — and then,
//! under the recorder it left recording, what Config answers about a queue it RECORDED (a
//! configuration item carrying the ARN Amazon SQS minted, through `GetResourceConfigHistory`
//! and `BatchGetResourceConfig`) against what it answers for a well-formed resource key the
//! account recorded nothing for (`ResourceNotDiscoveredException` from the history read, and
//! omission from the batch read and from `SelectResourceConfig`), with the control read again
//! afterwards.
//!
//! Where each of its readings is asserted now:
//!
//! * the read contract itself, and the control it is read against —
//!   `all/config_recorded_queue_is_the_control_for_an_unrecorded_refusal` pins it IN PROCESS,
//!   spanning the forms a queue is configured in and the forms of a key the account recorded
//!   nothing for;
//! * the BRING-UP — the same sibling provisions the account the way AWS documents it (the
//!   role and its trust policy, the delivery bucket and its policy, the recorder and its
//!   delivery channel) and asserts the started recorder reports that it is recording, so a leg
//!   that answered a refusal a client would have to retry past fails there;
//! * the recorder's own cycle on the STARTED binary, and a configuration item read back by the
//!   url the owning service reports for the resource — `config_recorder_restart_on_a_started_emulator`
//!   stops the recorder on that binary, starts it again and reads what it then recorded, so
//!   clearing and re-provisioning that singleton on the started emulator stays exercised.
//!
//! That the built binary boots, serves over TLS with verified signatures, and records what its
//! own nested in-process calls observe stays pinned by the started-binary suites beside this
//! one, `cfn_deployed_pipeline_on_a_started_emulator` (which owns the harness they share)
//! among them.
//!
//! Why it holds no item rather than keeping its rows: this crate's one integration-test target
//! links every service crate of this workspace, and the x86-64 release refuses to link a binary
//! whose code reaches further than the limit the merge gate measures — a binary that does not
//! link blocks every release. A second driving of a rule a sibling already pins over a wider
//! table is where that reach is bought most cheaply, and this one also spent two binary starts
//! on it. The file stays because `automod` declares one module per `.rs` file beside it and the
//! tooling that emptied this one cannot remove a file; the next change to touch this directory
//! should delete it.
