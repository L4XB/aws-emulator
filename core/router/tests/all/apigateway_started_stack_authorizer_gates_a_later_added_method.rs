// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a rule its
//! in-process twin pins.
//!
//! What it held — a `TOKEN` Lambda authorizer a CloudFormation stack created, gating a method
//! attached to the api after that stack settled and reached through a redeploy of the stack's
//! own stage — is read row for row by
//! [`crate::apigateway_stack_authorizer_gates_a_later_added_method`] over the router this test
//! process assembles: the same HTTP methods, path parts, stages, tokens and integration
//! content, each driving the three calls the deployed stage answers and the three
//! `TestInvokeMethod` simulates. What only the started process adds is the front door's own
//! request authentication and the TLS listener, which
//! [`crate::apigateway_iam_authenticated_invoke`] and the other started-binary suites of this
//! directory still drive. So the GATE itself stays asserted.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate enforces for the x86-64 release: the binary was over that budget, and a second
//! driving of one rule is what gives way first — exactly as the sibling
//! [`crate::apigateway_started_token_authorizer_gate`] of this same family already did.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change to touch this directory should delete it.
