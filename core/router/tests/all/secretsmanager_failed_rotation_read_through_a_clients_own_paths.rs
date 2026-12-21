// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: every half of the rule it read is pinned, over a wider
//! table, by a sibling here or by the crate that owns the operation.
//!
//! What it held: a rotation whose function could not complete a step, read back through the two
//! paths a client watches it through — the function's own log group, selected with each form a
//! `filterPattern` can take and paged to the end, and `GetSecretValue` with no version named,
//! which keeps serving the version the secret served before the rotation.
//!
//! Where each half is read now:
//!
//! * the rotation stopping at the step its function did not complete, with the steps that RAN in
//!   that function's own log group and none after it, and exactly one version keeping
//!   `AWSCURRENT` on the version the secret was created with — the sibling
//!   [`crate::secretsmanager_rotation_stops_at_the_step_its_function_raises_in`], across the
//!   WIDER table of WHICH of the four steps the function stops at, plus the row whose function
//!   completes them all and promotes the candidate;
//! * the `filterPattern` forms a client may write that selection in, and the paging of that read
//!   — the crate that owns the operation: its `filter_log_events`,
//!   `filter_log_events_search_reporting`, `json_filter_pattern_element_selectors` and
//!   `json_filter_pattern_value_types` suites drive `FilterLogEvents` over every pattern form the
//!   filter-and-pattern syntax defines and walk a whole scan with `nextToken`, covering each
//!   event once;
//! * the value the secret goes on serving while a rotation is outstanding, and the staging map it
//!   leaves — the Secrets Manager crate's own `secret_rotation`, `secret_rotation_driver` and
//!   `secret_rotation_staging_ladder` suites.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate enforces: a second reading of a rule its siblings already pin over wider tables is
//! what goes first.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a file
//! but not remove one. `automod` declares it as an empty module, which runs no test; the next
//! change able to delete a file should delete it.
