// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a probe, kept because `automod` declares one module per `.rs`
//! file under `tests/all/` and this target refuses a file it cannot declare.
//!
//! It probed the `Task`-`Credentials` rule on the STARTED binary. That rule — a `Task` state
//! carrying `Credentials` makes its integration call under the role `RoleArn` names, and the
//! assume presents the external id the state declares or the state machine's own ARN — is
//! stated and spanned by [`crate::sfn_task_credentials_assume_decides_the_invocation`], so what
//! this file held was a second driving of it through the heaviest harness in this target.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. The probes of this
//! directory are where that reach is bought most cheaply. It asserts nothing, on purpose.
