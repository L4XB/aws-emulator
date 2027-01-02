// SPDX-License-Identifier: CC0-1.0

//! SUPERSEDED — the rule this suite read is pinned by the crate that OWNS the `@connections`
//! endpoint, over a WIDER table and in the same stores, so its rows live there and this module
//! holds none.
//!
//! What it held: the three `@connections` operations published on the owning api's own
//! `execute-api` invoke endpoint and authorized against the calling principal's identity-based
//! policies — served only where a readable document allows `execute-api:ManageConnections` on
//! `arn:aws:execute-api:{region}:{account}:{api-id}/{stage}/{method}/@connections/{connectionId}`,
//! every other call refused `403` `AccessDeniedException` with the sentence IAM words an
//! authorization failure in, taken before the connection store is consulted.
//!
//! Who holds it now:
//! `services/service-com-amazonaws-apigatewaymanagementapi-apigatewaymanagementapi/tests/all/`
//! `manage_connections_authorization.rs`, which states the same rule and spans every row this
//! suite held — all three operations, a caller with no document, the action on every resource,
//! on this very route, on another stage of the same api, another action of the same service, an
//! explicit deny beside a grant of everything, an assumed-role session and the account's own
//! published credential — plus rows this suite did not hold: the action granted on the stage's
//! connections by wildcard, a well-formed `ConnectionId` nothing holds, and the malformed-shape
//! refusal taken AHEAD of the decision. The role, its policies and the session live in the IAM
//! and STS stores of the same shared engine there, so the document under test is still the one
//! `iam:PutRolePolicy` stored and the principal a refusal blames is still the one the session was
//! minted for; the envelope of each refusal is that crate's `connections_error_layer.rs` and
//! `connection_error_envelope.rs`, and the resolution of the addressing against real apis, stages
//! and deployments is driven end to end by
//! [`crate::apigatewayv2_websocket_deploy_then_connections`], which stays.
//!
//! Why this module is empty rather than absent: the `core/router/tests/all` binary links every
//! service crate and every router suite, and it stands at the size ceiling the x86-64 release
//! links under — a binary that does not link blocks every release, and the merge gate refuses
//! every fix while it is over. A second driving of a rule the owning crate pins over a wider
//! table, through the heaviest harness in this workspace (every service mounted), is the coverage
//! that costs that binary the most and buys the least. `automod` declares one module per `.rs`
//! file beside it and the tooling that emptied this one cannot remove a file; the next change
//! that can delete a path should remove it.
