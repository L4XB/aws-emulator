// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of the DEVELOPER-authenticated leg of a Cognito-vended session,
//! kept because `automod` declares one module per `.rs` file under `tests/all/` and this
//! target refuses a file it cannot declare.
//!
//! What it held: `GetOpenIdTokenForDeveloperIdentity` minting a token for a developer user
//! identifier, `GetCredentialsForIdentity` redeeming it for a session of the role the pool
//! resolves for an authenticated exchange, the values no issuance resolves refused with the
//! fixed `Invalid login token. Not a Cognito token.` sentence, and that session reading an
//! SSE-KMS object under the role's identity policy, the key's policy, and both together.
//!
//! Where each half stays pinned, as this suite's own header stated before it was retired: the
//! `cognito-identity` crate's own `developer_only_pool_vend` tables the exchange over the pool
//! shapes, the token windows of the modelled `@range 1..86400` and the identifier forms it
//! generalises over, and holds the reserved refusal sentence, on a target that links that
//! crate alone; that a session an identity pool vends is a principal OTHER services decide
//! against is pinned over the assembled router by
//! [`crate::cognito_vended_session_bucket_policy`] (the union of the role's and the bucket's
//! documents, and the principal each refusal names),
//! [`crate::cognito_vended_session_reads_sse_kms_object`] (the same read of an SSE-KMS object,
//! over the encryption forms a write may name) and
//! [`crate::cognito_vended_session_is_bounded_by_its_role_policy`]. What is NOT retained,
//! stated plainly: the JOIN of the developer mint with that read — the exchange and the
//! authority combinations driven in one estate.
//!
//! Why the file is empty rather than absent: this crate's one integration-test target links
//! every service crate of the workspace and every suite of this directory, and the x86-64
//! release refuses to link a binary whose code reaches further than the limit the merge gate
//! measures — a binary that does not link blocks every release. A second vend flow driven
//! into a read its siblings already drive is where that reach is bought most cheaply. The
//! fixer tool set that wrote this can write a file but not remove one; the next change able
//! to delete a path should delete it.
