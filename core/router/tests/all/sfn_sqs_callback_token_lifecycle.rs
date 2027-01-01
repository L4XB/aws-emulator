// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the ASSEMBLED emulator, of token-lifecycle
//! rules the OWNING crate pins over wider tables, kept because `automod` declares one module per
//! `.rs` file under `tests/all/` and this target refuses a file it cannot declare.
//!
//! What it held: the lifecycle of the task token a `Task` state hands out for the callback
//! pattern over a queue send — the state parking while the token is outstanding, a
//! `SendTaskSuccess` carrying the execution on with the `output` it supplied, a
//! `SendTaskHeartbeat` only reporting progress, the state's own bound failing it
//! `States.Timeout`, every later `SendTask*` quoting a closed token refused `TaskTimedOut`, and a
//! token the service never minted refused `InvalidToken` while resolving nothing.
//!
//! Who holds those rules now, each in the crate that owns the token:
//! `services/service-com-amazonaws-sfn-awsstepfunctions/tests/all/callback_token_answers_once.rs`
//! (a closed token answering nothing afterwards),
//! `tests/all/callback_service_integration.rs` (the token handed to the integration call's own
//! work, over the integrations that hand one out, Amazon SQS included),
//! `tests/all/callback_execution_window.rs` and `tests/all/callback_timeout_error_handling.rs`
//! (the bound, the error name it raises and which handler answers for it), and
//! `tests/all/arn_validation.rs` / `tests/all/control_plane_input_rules.rs` for the refusal a
//! token outside the service's own minting is answered with.
//!
//! What is knowingly given up: the three directions a caller takes a token in, driven in one
//! suite over the router `aws_emulator_router::build_router` assembles. Each direction is pinned
//! above against the same interpreter and the same store.
//!
//! Why it is empty: this crate's one integration-test target links every service crate of the
//! workspace and every suite of this directory, and the x86-64 release refuses to link a binary
//! whose code reaches further than the limit the merge gate measures — a binary that does not
//! link blocks every release. A second driving of rules the owning crate already pins over wider
//! tables is where that reach is bought most cheaply. It asserts nothing, on purpose; the next
//! change able to delete a path should remove this file.
