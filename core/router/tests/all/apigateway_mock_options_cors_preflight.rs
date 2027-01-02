// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: both halves of the CORS contract it drove are pinned by
//! the crate that owns the records they come out of, over wider tables, in a test target that
//! links that crate rather than every service crate of the workspace.
//!
//! It asked what a deployed resource answers a browser's `OPTIONS` preflight and the real
//! cross-origin request that follows it. Where each half now reads, in
//! `services/service-com-amazonaws-apigateway-backplanecontrolservice`:
//!
//! * that API Gateway answers the preflight ITSELF from the resource's own records — the `MOCK`
//!   integration's request template selecting the integration response, whose
//!   `method.response.header.<Name>` mappings are served as response headers carrying the static
//!   literal with its surrounding single quotes STRIPPED — is `tests/all/stage_cors_preflight.rs`,
//!   whose rows span the value shapes such a mapping carries (an origin, a verb list, a header
//!   list), and `tests/all/stage_cross_origin_invoke.rs`, which answers the preflight across the
//!   origins a page is loaded from, a wildcard and a named declaration, a resource that declares
//!   nothing, and a client that sets no browser header at all;
//! * that the REAL request which follows is answered by its own method's integration, performed
//!   as it is for any other caller with `Origin` forwarded like every other header, is that same
//!   `tests/all/stage_cross_origin_invoke.rs`: its backend is a real `AWS_PROXY` Lambda whose
//!   handler reads the event and writes its own `Access-Control-*` headers, reached over the
//!   verbs the declaration lists and one it does not.
//!
//! What this suite added beyond them was the PACKAGING of that handler — CloudFormation
//! archiving an inline body into the deployment package — which is no part of the CORS rule and
//! is driven for its own sake by the CloudFormation suites of this target; the owning crate
//! writes the package itself.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate and every router suite of the workspace, and its compiled code has to stay
//! inside the size ceiling the x86-64 release links under: a binary that does not link blocks
//! every release, and a second driving of rules the owning crate already pins is where that
//! reach is bought most cheaply. `automod` declares one module per `.rs` file under
//! `tests/all/`, so the path is kept and declares an empty module, which runs no test; the next
//! change able to delete a path should delete it.
