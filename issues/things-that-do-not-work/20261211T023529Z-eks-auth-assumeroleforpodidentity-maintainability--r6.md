Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.eksauth#EKSAuthFrontend
Issue-Commit: 200b5eea9d663e9ed9bd6ddba41bca7e4153265e

# Read the signed Region through service-common's one Region-label grammar instead of this crate's hand-rolled predicate

_Filed: 2026-12-11T02:35:29Z_
_Operation: AssumeRoleForPodIdentity | Class: maintainability_

> _Note: this issue was identified against the code base at commit `200b5eea9d663e9ed9bd6ddba41bca7e4153265e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The IAM gate in front of `AssumeRoleForPodIdentity` has to read the Region out of the caller's SigV4 credential scope before interpolating it into the cluster ARN the authorization decision is taken against. It does that with a private predicate, `identity_authorization::is_region_shaped`, which hand-rolls the Region-LABEL grammar character by character: non-empty, only `[a-z0-9-]`, and a length bound.

That grammar is already published by `service-common`, the crate this service crate depends on *for exactly this reason* (its Cargo.toml names it as "the ONE reading of an ARN"): `::service_common::arn::region_label` reads a caller-supplied value as a Region label with the same three rules, for the same stated purpose — a Region that is about to be interpolated into an ARN/authority must not carry `/`, `@`, `:`, `?` or `#`. That module even exports its length bound as a public constant (`MAX_REGION_LENGTH`) expressly "so a suite asserting the boundary of [`region_label`]'s grammar states that bound once, here, rather than restating the figure and drifting from it" — and this crate has restated it, as a different figure (32 instead of 20).

The defect is the duplicated rule, not the figure: the two copies can drift (they already have on the bound), and every other service in the tree reads this grammar through `region_label` — including the sibling EKS control-plane crate (`service-com-amazonaws-eks-awswesleyfrontend/src/state/peers.rs:17-24`). `role_session.rs` in this very crate already calls into `::service_common::arn`, so the seam is one import away.

Responses and tests: every row the crate's own suite pins behaves identically under `region_label` (see Evidence), so the refactor leaves the pinned answers untouched. The only values whose treatment differs at all are 21-32 character `[a-z0-9-]` strings, which `service-common` states is "not a Region any AWS endpoint has" — no test row, and no AWS Region name, falls in that span.

## Evidence

The hand-rolled copy — `services/service-com-amazonaws-eksauth-eksauthfrontend/src/service/identity_authorization.rs:142-150`:
```
/// Whether `region` is shaped like an AWS Region name: lower-case letters, digits and hyphens
/// only, and short enough that an ARN carrying it stays a readable ARN.
fn is_region_shaped(region: &str) -> bool {
    !region.is_empty()
        && region.len() <= 32
        && region
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}
```
its only caller, `identity_authorization.rs:135-140`:
```
pub fn request_region(parts: &::http::request::Parts) -> String {
    ::emulator_server::sigv4_credential_scope(&parts.headers)
        .map(|scope| scope.region)
        .filter(|region| is_region_shaped(region))
        .unwrap_or_else(|| crate::state::DEFAULT_REGION.to_string())
}
```

The shared function it duplicates — `services/common/src/arn.rs:328-345`:
```
/// `value` when it is a well-formed AWS Region LABEL, and `None` otherwise.
///
/// For a service that has to put a caller-supplied Region into an endpoint URL's
/// AUTHORITY, which is the one place a Region is not just data: a value carrying `/`,
/// `@`, `:`, `?` or `#` would re-point or truncate that authority ...
pub fn region_label(value: &str) -> Option<&str> {
    let well_formed = !value.is_empty()
        && value.len() <= MAX_REGION_LENGTH
        && value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-');
    well_formed.then_some(value)
}
```
and the reason that module owns the figure — `services/common/src/arn.rs:321-326`:
```
/// Every `*Arn` pattern in the AWS models bounds the Region field at `[a-z0-9-]{1,20}`,
/// so a longer label is not a Region any AWS endpoint has.
///
/// Public so a suite asserting the boundary of [`region_label`]'s grammar states that
/// bound once, here, rather than restating the figure and drifting from it.
pub const MAX_REGION_LENGTH: usize = 20;
```

This crate already depends on that module for that purpose — `services/service-com-amazonaws-eksauth-eksauthfrontend/Cargo.toml:10-16`:
```
# The shared reading of a URI path label and of a caller-supplied IAM principal ARN, plus
# `iam_authorization` ... — and the ONE reading of an ARN, which is where
# the account and partition a session of the association's role is named in come from
# (`src/state/role_session.rs`).
service-common = { path = "../common" }
```
and `src/state/role_session.rs:387` already calls it: `let parsed = ::service_common::arn::parse(role_arn)?;`

Test coverage that must stay green, and does: `src/service/identity_authorization.rs:571-600` `the_region_of_the_judged_arn_comes_from_the_credential_scope` pins seven rows — `("a Region name", Some("us-west-2"), "us-west-2")`, `("another Region name", Some("ap-southeast-4"), "ap-southeast-4")`, `("one carrying a colon", Some("us-east-2:evil"), "us-east-1")`, `("one carrying a slash", Some("us-east-2/evil"), "us-east-1")`, `("one in another case", Some("US-WEST-2"), "us-east-1")`, `("the empty field", Some(""), "us-east-1")`, `("no credential scope at all", None, "us-east-1")` — each of which `region_label` answers identically; and the wire suite `tests/all/identity_authorization.rs:258-263` drives the same path through `credential_scope`.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-eksauth-eksauthfrontend/src/service/identity_authorization.rs:142-150` and read `is_region_shaped`: non-empty, `[a-z0-9-]` only, length bounded.
2. Open `services/common/src/arn.rs:328-345` and read `region_label`: the same three rules, for the same stated purpose (a caller-supplied Region that is about to be interpolated into an ARN), bounded by the public `MAX_REGION_LENGTH` at `arn.rs:326`.
3. Confirm the crate already links that module: `Cargo.toml:16` depends on `service-common` "for ... the ONE reading of an ARN", and `src/state/role_session.rs:387` calls `::service_common::arn::parse`.
4. Confirm the duplication has already drifted on the one figure the shared constant exists to hold: this crate writes `region.len() <= 32`, `service-common` writes `value.len() <= MAX_REGION_LENGTH` (20) and explains at `arn.rs:321-322` that a longer label "is not a Region any AWS endpoint has".
5. Replace the body of `is_region_shaped` (or `request_region`'s `.filter(..)`) with `::service_common::arn::region_label`, and re-run `the_region_of_the_judged_arn_comes_from_the_credential_scope` (`src/service/identity_authorization.rs:571`) plus `tests/all/identity_authorization.rs`: every pinned row answers the same value.
