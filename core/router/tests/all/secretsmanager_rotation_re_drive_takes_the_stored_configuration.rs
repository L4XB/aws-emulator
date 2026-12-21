// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: every half of the rule it read is pinned, over a wider
//! table, by a sibling here or by the crate that owns the operation.
//!
//! What it held: a rotation that ended unfinished and was RE-DRIVEN by a call carrying its
//! candidate's `ClientRequestToken` and nothing else — no `RotationLambdaARN`, no
//! `RotationRules` — with the function repaired in place, plus the two shapes of token that are
//! not that candidate's.
//!
//! Where each half is read now:
//!
//! * the token deciding the re-drive — the token naming the outstanding candidate IS that
//!   rotation driven again, reporting that candidate's own version id and minting nothing for
//!   the token, while every other token is refused 400 `InvalidRequestException` with "A
//!   previous rotation isn't complete. That rotation will be reattempted." — the sibling
//!   [`crate::secretsmanager_rotation_is_re_driven_by_its_own_token`], over rows spanning WHICH
//!   step the earlier rotation stopped at and both ways of naming the secret, with the same
//!   boundary asserted; and, in process, the Secrets Manager crate's own
//!   `secret_rotation_token_reattempt`, over rows spanning WHICH stored version the token names
//!   and the token length at both published bounds;
//! * a re-drive carrying no configuration of its own running the STORED one and leaving it as it
//!   was — "if you don't include the configuration parameters, the operation starts a rotation
//!   with the values already stored in the secret" (`RotateSecret`) — the Secrets Manager
//!   crate's `secret_rotation_cancel`, which turns rotation back on from the values already
//!   stored while naming none of them, and `secret_rotation_rules_one_schedule`;
//! * the other way out of an unfinished rotation — the sibling
//!   [`crate::secretsmanager_rotation_resumes_a_cancelled_candidate`].
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate enforces: a second driving of a rule its siblings already pin over wider tables is
//! what goes first.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a file
//! but not remove one. `automod` declares it as an empty module, which runs no test; the next
//! change able to delete a file should delete it.
