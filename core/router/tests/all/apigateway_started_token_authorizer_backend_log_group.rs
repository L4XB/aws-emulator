// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a rule its
//! in-process twin pins.
//!
//! What it held — a deployed REST stage gated by a `TOKEN` Lambda authorizer answering each
//! request by the policy that authorizer's function returned, with the backing function's own
//! CloudWatch Logs group holding no run of a refused request and exactly one run of the
//! admitted one, and one access-log record per answer — is read row for row by
//! [`crate::apigateway_token_authorizer_deny_and_access_log`] over the router this test process
//! assembles: the same explicit-deny and allow policies, the same evidence read from the
//! backend's group and the same access-log record. What only the started process adds is the
//! front door's own request authentication and the TLS listener, which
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
