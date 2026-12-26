// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It drove the code interpreter's `executeCommand` shell — the standard text utilities a
//! sandbox's coreutils provide, and the diagnostic a shell reports for a command name nothing
//! resolves — over the sessions of the code interpreter the SERVICE ITSELF provides, which no
//! control-plane create stands behind. So it needed that one service and nothing else, and it
//! now lives in that service's own crate, which links it alone, at
//! `services/service-com-amazonaws-bedrockagentcore-amazonbedrockagentcore/tests/all/code_interpreter_shell_text_utilities.rs`.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget: a suite that needs a
//! single service costs that budget nothing where it belongs.
