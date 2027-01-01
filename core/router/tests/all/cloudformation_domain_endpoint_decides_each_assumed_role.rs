// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty — the way the other empty suite files of this directory
//! are: `automod` declares it as a module of this target with nothing in it.
//!
//! It deployed two IAM roles beside an `AWS::OpenSearchService::Domain` and dialled the address
//! the stack published as each role's session, before and after a change set that swapped the
//! two `Effect`s. Every part of that rule is pinned, without a second estate in the binary this
//! crate's one integration-test target links — whose compiled code has to stay inside the link
//! budget the merge gate may link:
//!
//! * that the address a stack hands its consumers is the one Amazon OpenSearch Service
//!   publishes for the domain, and is an address a client of this emulator OPENS A CONNECTION
//!   to rather than a name nothing on the client's machine resolves, by
//!   `cloudformation_domain_endpoint_is_dialled_by_consumers` and
//!   `cloudformation_domain_access_policy_revision`, which hold every published endpoint they
//!   read to `dialable_address`;
//! * that the domain's own access policy decides each principal at that address, and that
//!   swapping the effects in place reverses the verdicts while the domain keeps its id, its ARN
//!   and its address, by `cloudformation_domain_access_policy_revision` at the stack level and
//!   by `opensearch_access_policy_deny_overrides_an_identity_grant` and the owning crate's own
//!   `data_plane_iam_authorization` for the role sessions a `Deny` refuses `403` with AWS's own
//!   sentence.
