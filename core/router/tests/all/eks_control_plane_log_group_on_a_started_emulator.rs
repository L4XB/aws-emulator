// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a rule its named
//! in-process sibling already pins over a wider table.
//!
//! What it held: ONE walk of the Amazon EKS control-plane logging rule — every log type
//! disabled at create, so the derived group `/aws/eks/<cluster name>/cluster` does not exist,
//! then `api` enabled through `UpdateClusterConfig` until that update reaches `Successful`, so
//! CloudWatch Logs itself serves that group — driven against the built binary over TLS with
//! request authentication on.
//!
//! Where that rule is asserted now: [`crate::eks_disabled_logging_then_enabled_reaches_cloudwatch_logs`]
//! pins it over the assembled router in process and over a TABLE of configurations, which is the
//! walk this suite's one row generalises. That the built binary boots, serves over TLS with
//! verified signatures, and makes the nested in-process callbacks an export travels over stays
//! pinned by the started-binary suites beside this one (`cfn_deployed_pipeline_on_a_started_emulator`,
//! which owns the harness they share, and the CloudTrail, SNS and EventBridge legs among them).
//!
//! Why it holds no item rather than keeping its row: this crate's one integration-test target
//! links every service crate of this workspace, and the x86-64 release refuses to link a binary
//! whose code reaches further than the limit the merge gate measures — a binary that does not
//! link blocks every release. A second driving of a rule a sibling already pins over a wider
//! table is where that reach is bought most cheaply. The file stays because `automod` declares
//! one module per `.rs` file beside it and the tooling that emptied this one cannot remove a
//! file; the next change to touch this directory should delete it.
