// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: every half of the rule it read is pinned by a sibling
//! that owns it, over the table that rule generalises over.
//!
//! What it held: the FIRST invocation a `RotateSecret` makes — held back by no span of its own —
//! and the function log group that first run creates, over rows spanning whether the call asks
//! to rotate now or to test the configuration, the managed runtime, the log destination and the
//! form the rotation rules take.
//!
//! Where each half is read now:
//!
//! * a call that asks NOT to rotate now reaching the function exactly once with the `testSecret`
//!   step, and leaving the secret where it was — the sibling
//!   [`crate::secretsmanager_rotation_function_is_tested_and_validated`], which owns that rule
//!   ("if you set RotateImmediately to false, Secrets Manager tests the rotation configuration by
//!   running the testSecret step", `RotateSecretRequest$RotateImmediately`) over its own table of
//!   how the deferred call states its schedule, whether it names a `ClientRequestToken` and how
//!   it names the secret;
//! * a call that asks to rotate reaching the function with the first of the four steps, and the
//!   steps that ran being readable in that function's own log group — the sibling
//!   [`crate::secretsmanager_rotation_stops_at_the_step_its_function_raises_in`], across the
//!   table of WHICH step the function stops at, including the row whose function completes them
//!   all;
//! * where a function's run is delivered — the default group `/aws/lambda/<function name>` and
//!   one a `LoggingConfig` names — the suite whose harness this one borrowed,
//!   [`crate::cloudformation_lambda_function_log_destination`], which owns that rule.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate enforces: a second driving of rules its siblings already own is what goes first.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a file
//! but not remove one. `automod` declares it as an empty module, which runs no test; the next
//! change able to delete a file should delete it.
