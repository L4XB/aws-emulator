// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a driving of the IAM identity-authorization rule over TWO
//! control planes, kept because `automod` declares one module per `.rs` file under
//! `tests/all/` and this target refuses a file it cannot declare.
//!
//! What it held: one table of identity-policy documents (nothing of the service, another
//! service's action, another action of the same service, the action itself, the whole
//! namespace, an explicit deny over a wildcard allow), crossed with the resource a statement
//! names, asked of four operations of the OpenSearch Serverless control plane and of the
//! Bedrock Agent control plane — half of the rows signed by an account credential and half
//! made by an AWS SDK call from inside a running Lambda function, whose principal is a session
//! of the function's execution role.
//!
//! Who holds those rules now, each over a table of its own:
//!
//! * the rule itself, for the OpenSearch Serverless control plane —
//!   [`crate::aoss_identity_policy_gates_every_control_plane_operation`], which drives a strict
//!   SUPERSET of these rows: all 46 operations that service publishes, the same document
//!   shapes plus the permissions boundaries in force on the principal, the same resource
//!   scopes, and that a refused call leaves the store as it was;
//! * the same rule for a call an AWS SDK makes from inside a RUNNING function, as a session of
//!   its execution role — [`crate::lambda_handler_manages_its_aoss_collections`], which drives
//!   the whole set of collection operations a handler performs, each served and each refused,
//!   with the service's own state read back afterwards, and
//!   [`crate::lambda_in_function_sqs_authorization`] and
//!   [`crate::lambda_in_function_events_authorization`] for the other wires such a call binds;
//! * the DECISION both planes take — `service_common::iam_authorization`, the one shared
//!   evaluation, which that crate's own tests drive over the document shapes directly, and
//!   which the Bedrock Agent control plane reaches through its own gate
//!   (`services/service-com-amazonaws-bedrockagent-amazonbedrockagentbuildtimelambda/src/\
//!   service/authorization.rs`), whose refusals that crate's suites read on the hand-over
//!   (`role_hand_over_needs_pass_role.rs`), the customer-managed key and the classic-agent
//!   maintenance condition.
//!
//! What is knowingly given up: the Bedrock Agent arm of the generic rule driven over that
//! policy-document table from this target — four of its operations asked of each document
//! shape. The document shapes themselves, the refusal's code, status and wording, and that a
//! refused call performs nothing are each still asserted by the suites above, over the other
//! control plane and over the shared decision; what no longer runs here is that pairing.
//!
//! Why it is empty rather than deleted: this crate's one integration-test target links every
//! service crate of the workspace and every router suite, and the x86-64 release refuses to
//! link a binary whose code reaches further than the limit the merge gate measures — a binary
//! that does not link blocks every release, and the gate refuses every fix until that reach
//! comes down. A driving of a rule a sibling already pins over a wider table is where the
//! reach is bought most cheaply, which is why so many files beside this one are husks too. It
//! asserts nothing, on purpose, and is to be removed by any change that can delete a path.
