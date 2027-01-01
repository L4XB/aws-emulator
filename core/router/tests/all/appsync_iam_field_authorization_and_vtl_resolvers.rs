// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty — the same move the sibling
//! `apigateway_sns_service_integration` made, and for the same reason.
//!
//! It read an AppSync GraphQL API served at its published address, resolved by VTL mapping
//! templates, with `AWS_IAM` deciding each field a call selects. Each half of that is pinned by
//! the OWNING crate, over more rows and on a router it builds itself:
//!
//! * the VTL mapping-template language a resolver is defined by — the references, the `#set` /
//!   `#if` / `#foreach` directives, the stash, the `$util` helpers, `$util.error` and a
//!   `PIPELINE` resolver whose function is a template pair — in
//!   `services/service-com-amazonaws-appsync-awsdeepdishcontrolplaneservice/tests/all/graphql_api_mapping_template_resolvers.rs`,
//!   which is the crate's own table of that language and the harness its sibling suites there
//!   resolve through;
//! * the `AWS_IAM` data plane and what `$context.identity` reports of the caller, in that
//!   crate's `graphql_api_temporary_credential_session_token.rs` (a role assumed through the
//!   token service, signing a call whose resolver echoes `$context.identity`) and
//!   `graphql_api_user_pool_authorization.rs` / `graphql_api_open_id_connect_authorization.rs`
//!   (what the identity a call signed as carries, per authorization mode);
//! * that a field is authorized for `appsync:GraphQL` on the API's own
//!   `…/types/<type>/fields/<field>` before any resolver runs, in that crate's
//!   `merged_api_endpoint_execution.rs`, whose grants are written at exactly that field path,
//!   and the refusal a field no mode may reach is reported with, in its
//!   `graphql_api_field_authorization.rs`.
//!
//! What no suite pins now is the one thing that needed the assembled router: the members
//! `$context.identity` carries for a call signed with credentials an IDENTITY POOL vended — the
//! pool, the identity and the authentication type of that exchange. It belongs in the owning
//! crate beside the rows above, which needs Amazon Cognito Identity mounted there; it is named
//! here so a later change can restore it in that crate rather than in this target.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate and every suite of this directory, and the x86-64 release refuses to link a
//! binary whose code reaches further than the limit the merge gate measures — a binary that
//! does not link blocks every release. `automod` declares this as an empty module, which runs
//! no test and compiles to nothing; the next change able to delete a path should delete it.
