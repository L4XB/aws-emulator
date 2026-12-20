// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of the pipe-delivery
//! rule, kept because `automod` declares one module per `.rs` file under `tests/all/` and this
//! target refuses a file it cannot declare.
//!
//! What it held: the CloudFormation-declared `AWS::Pipes::Pipe` chain of
//! [`crate::cfn_declared_pipe_delivers_to_a_long_polling_consumer`] driven against the binary a
//! client starts, with the consumer's long poll already in flight, beside the permission
//! differential of [`crate::cfn_pipes_missing_role_differential`] over a role written through
//! IAM's own calls.
//!
//! The rule — a declared pipe polls the source its declaration named, invokes the declared target
//! with the records it admitted, and a role granting only a source call that does not take the
//! records invokes nothing while leaving its record available — is spanned, row for row, by those
//! two in-process suites, and the STARTED-binary channel for a declared pipe is pinned beside them
//! by [`crate::pipes_declared_filter_delivery_to_a_polling_client_on_a_started_emulator`].
//!
//! Why the file is empty rather than absent: this crate's one integration-test target links every
//! service crate and every router suite, and it had reached the size ceiling the x86-64 release
//! links under — a second driving of a rule its siblings already pin is the coverage that costs
//! that binary the most and buys the least, and a suite that STARTS the binary carries the
//! largest body of all. It is to be removed by any change that can delete a path.
