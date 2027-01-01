// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a THIRD driving of the Fargate log-delivery rule its sibling
//! carries.
//!
//! What it held: a table over HOW a grant is in force on a Fargate profile's Pod execution role
//! (an inline policy of the role, a customer-managed policy attached to it), WHICH resource that
//! grant names (every resource, the destination log group, another log group) and whether a
//! document denies one of the router's calls outright — each row with a role, a profile, a
//! namespace and a destination of its own on one cluster, asserting that the pod reports
//! `Running` with its containers started and that a delivery no document permits leaves no group,
//! no stream and no event behind.
//!
//! Where that rule is asserted now: [`crate::eks_fargate_pod_logs_reach_cloudwatch_logs`] drives
//! the same wiring — Amazon EKS placing each pod and running its containers, CloudWatch Logs
//! holding the group, the streams and the events, IAM holding the documents in force on the Pod
//! execution role — and carries the delivery-versus-no-delivery faces of it (a role granted the
//! router's calls, one granted the two creations but not the put, one withheld them, and one
//! withheld then granted). The pod's own run on Fargate capacity stays pinned by the owning
//! crate's
//! `services/service-com-amazonaws-eks-awswesleyfrontend/tests/all/kubernetes_fargate_pod_run.rs`,
//! and the router's configuration by `fargate_log_router_configuration.rs` beside it.
//!
//! What is GIVEN UP with the rows, stated plainly rather than claimed to live elsewhere: no suite
//! now drives, over a Pod execution role's CloudWatch Logs calls, the FORM a grant takes (an
//! inline policy of the role against a customer-managed policy attached to it), a grant scoped to
//! ANOTHER log group, or an explicit DENY of one of the router's calls. That a document in force
//! decides a call made as the role — whichever form it takes, and a deny over an allow — is the
//! authorization decision IAM evaluates for every service, driven over its own forms by that
//! crate's suites and over this emulator's services by the `identity_authorization` suites of
//! this directory; what is no longer driven is that decision ON THIS PATH. The next change with
//! link budget to spend should bring these rows back as further roles of the sibling's own table,
//! where they cost one more row rather than one more suite.
//!
//! Why it holds no item rather than keeping its rows: this crate's one integration-test target
//! links every service crate of the workspace, and the x86-64 release refuses to link a binary
//! whose code reaches further than the limit the merge gate measures — a binary that does not
//! link blocks every release. A further driving of a rule a sibling already carries, whose
//! distinctive half another crate owns, is where that reach is bought most cheaply: the same
//! trade the hundreds of husks beside this file record. It asserts nothing, on purpose.
//!
//! The file stays because `automod` declares one module per `.rs` file beside it and the tooling
//! that emptied this one cannot remove a file; the next change to touch this directory should
//! delete it.
