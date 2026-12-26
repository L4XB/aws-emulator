Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.marketplacecatalog#AWSMPSeymour
Issue-Commit: 24794e806ad556cc7a2d270b80f8bf190cab5562

# state::service_arn re-splits an ARN into its six fields although service_common::arn declares itself "The ONE parse"

_Filed: 2026-12-25T10:44:45Z_
_Operation: DeleteResourcePolicy | Class: maintainability_

> _Note: this issue was identified against the code base at commit `24794e806ad556cc7a2d270b80f8bf190cab5562`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every surface of this crate that is addressed by an ARN (the three resource-policy operations, the three tagging operations, and `DescribeAssessment`) funnels through `crate::state::check_resource_arn` / `assessment_id_of`, which both ask `crate::state::service_arn` whether a value is an ARN of this service's namespace. `service_arn` hand-rolls that parse: it does its own `value.splitn(6, ':')` walk, requires the first field to be literally `arn`, and hands back the partition / region / account / resource fields with the resource keeping every colon it carries.

That is character-for-character the walk `service_common::arn::parse` already performs, and `service_common::arn::parse_of(value, expected_vendor)` is the exact shape this crate needs — "`value`'s fields when it is a well-formed resource ARN whose vendor is `expected`, the form a service reads its OWN resource ARNs with". `service-common` is already a dependency of this crate (`Cargo.toml:11`) and this crate already calls into it elsewhere (`service_common::claims_request` in `src/service.rs:104`, `service_common::iam_policy::resource_policy_defect` in `src/ops/put_resource_policy.rs:170`).

So the same rule — "what counts as an ARN at all, and which of its fields is which" — is written twice: once in the shared crate that declares itself the single place for it, and once again here. The two copies can drift, which is precisely the drift `service_common::arn::parse`'s own doc says it exists to prevent.

The swap is answer-preserving. `service_common::arn::parse` adds two conditions `service_arn` leaves to its callers (partition non-empty, resource non-empty), and each of the three call sites already imposes both: `is_resource_arn` refuses an empty partition (`arns.rs:357`) and refuses an empty resource because `"".split('/')` yields one empty segment (`arns.rs:366-369`); `assessment_id_of` refuses an empty partition (`arns.rs:160`) and requires the resource to carry the `<catalog>/Assessment/` prefix (`arns.rs:169-171`); and `parse_resource_arn` is only ever reached from `check_resource_arn` after `is_resource_arn` has already passed (`arns.rs:496-503`), and itself requires the resource to be exactly three `/`-separated segments (`arns.rs:410-421`). `grep` confirms those are the only three callers of `service_arn` and the only caller of `parse_resource_arn`, all inside `arns.rs`.

## Evidence

Both copies of the same six-field walk, with the shared one declaring itself the single place for it:

`services/common/src/arn.rs:82-108`:
```
/// `value`'s six fields, or `None` when `value` is not a well-formed resource ARN.
///
/// Well formed here means all six fields are present, the first is literally `arn`,
/// and the partition, the vendor and the resource are non-empty. The ONE parse: a
/// service that needs more than the vendor (the region an ARN names, the resource type
/// it addresses) reads it from here rather than splitting the value again, so no two
/// services can disagree about what an ARN is.
pub fn parse(value: &str) -> Option<Arn<'_>> {
    // `splitn(6, …)` leaves the whole resource — colons included — as the last field.
    let mut fields = value.splitn(6, ':');
    if fields.next()? != "arn" {
        return None;
    }
```
and `services/common/src/arn.rs:350-353`:
```
/// `value`'s fields when it is a well-formed resource ARN whose vendor is `expected`,
/// the form a service reads its OWN resource ARNs with.
pub fn parse_of<'a>(value: &'a str, expected: &str) -> Option<Arn<'a>> {
```

`services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/state/arns.rs:86-125` — the second copy, which states that it, rather than the shared parse, is where the question is settled:
```
/// This is the one place this service decides what an ARN of its own namespace
/// is, so every surface addressed by one ([`assessment_id_of`],
/// [`is_resource_arn`], [`parse_resource_arn`]) agrees on the question and adds
/// only its OWN further conditions on the fields it gets back
...
pub fn service_arn(value: &str) -> Option<ServiceArn<'_>> {
    let mut fields = value.splitn(6, ':');
    let (
        Some("arn"),
        Some(partition),
        Some(ARN_NAMESPACE),
        Some(region),
        Some(account),
        Some(resource),
    ) = (
```

The dependency is already present and already used:
- `services/service-com-amazonaws-marketplacecatalog-awsmpseymour/Cargo.toml:11`: `service-common = { path = "../common" }`
- `src/ops/put_resource_policy.rs:170`: `if let Some(defect) = ::service_common::iam_policy::resource_policy_defect(&input.policy) {`

Test coverage that must stay green and unchanged (it is written for exactly this rule):
- `tests/all/shared_service_arn_fields.rs:3-17` — "The ONE question every surface of this service addressed by an ARN asks first … a value is an ARN of this service only when it is the literal `arn` followed by five `:`-separated fields whose second names this service's `arnNamespace` … The three surfaces here are the three that read an ARN: the resource-policy surface (`GetResourcePolicy`), the tagging surface (`ListTagsForResource`) and the assessment read (`DescribeAssessment`). Each one used to spell the shared question out for itself, so this suite is what keeps them from drifting apart on it."
- `tests/all/resource_arn_shared_check.rs`, `tests/all/assessment_identifier_arn_fields.rs`, `tests/all/minted_arn_regions.rs`, `tests/all/resource_policy_validation.rs`.

## Steps to Reproduce

1. Open `services/common/src/arn.rs` and read lines 82-108: `parse` splits a value with `value.splitn(6, ':')`, requires the first field to be literally `arn`, and documents itself as "The ONE parse: a service that needs more than the vendor … reads it from here rather than splitting the value again, so no two services can disagree about what an ARN is." Read lines 350-353 for `parse_of(value, expected)`, the vendor-pinned form.
2. Open `services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/state/arns.rs` and read lines 99-125: `service_arn` performs the identical `value.splitn(6, ':')` walk with the identical `Some("arn")` first-field check, pinning field 2 to `ARN_NAMESPACE`.
3. Confirm the shared crate is already a dependency and already used: `grep -n service-common services/service-com-amazonaws-marketplacecatalog-awsmpseymour/Cargo.toml` (line 11) and `grep -rn 'service_common::' services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src` (`src/service.rs:104`, `src/ops/put_resource_policy.rs:170`).
4. Confirm the swap is answer-preserving: `grep -rn 'parse_resource_arn\|service_arn(' services/service-com-amazonaws-marketplacecatalog-awsmpseymour` shows `service_arn` has exactly three callers (`arns.rs:153`, `arns.rs:354`, `arns.rs:406`), all inside `arns.rs`, and `parse_resource_arn` is reached only from `check_resource_arn` (`arns.rs:501`) after `is_resource_arn` (`arns.rs:496`) has already required a non-empty partition and a non-empty resource.
5. Re-point `service_arn`'s body at `::service_common::arn::parse_of(value, ARN_NAMESPACE)` (mapping `Arn` onto the local `ServiceArn` fields) and run the crate's test suite — `tests/all/shared_service_arn_fields.rs`, `tests/all/resource_arn_shared_check.rs`, `tests/all/assessment_identifier_arn_fields.rs`, `tests/all/minted_arn_regions.rs` and `tests/all/resource_policy_validation.rs` must all pass with no response changed.
