Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Commit: 9b2a9553bd7953ab0d5bb0d7686e7479f12ef45a

# The approval-portal URL reads the IdcInstanceArn partition by splitting on colons, the one reading this crate states such an ARN cannot be read by

_Filed: 2026-12-07T15:10:53Z_
_Operation: GetIdentitySource | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `9b2a9553bd7953ab0d5bb0d7686e7479f12ef45a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`IamIdentityCenter$InstanceArn` targets `IdcInstanceArn`, whose modelled pattern puts the ANY-CHARACTER class `.+` in the partition position, so a conforming instance ARN may carry colons inside its partition field. This crate states that rule three times and implements it correctly in the grammar (`is_idc_instance_arn` locates the resource from the LAST occurrence of the `:sso:::instance/` infix, and `idc_instance_id` uses `rsplit_once('/')`), so `CreateIdentitySource` accepts and stores such an ARN.

The one place that then derives a value FROM that partition does the opposite: `partition_dns_suffix` reads the partition as the second colon-delimited field of the ARN (`arn.split(':').nth(1)`). It is called only from `approval_portal_url`, which `IdentitySource::activate` runs when the clock materialises a source's activation, and the URL it computes is recorded on the stored record and reported verbatim by `GetIdentitySource` (`IamIdentityCenterForGet$ApprovalPortalUrl`) and by `ListIdentitySources`.

So for an `InstanceArn` whose partition carries a colon — a value the member's own `@pattern` admits and this crate's own grammar accepts — the reported portal's DNS suffix is decided by a fragment of the partition rather than by the partition:

* `arn:x:aws-cn:sso:::instance/ssoins-0123456789abcdef` has partition `x:aws-cn` and is reported under `amazonaws.com`;
* `arn:aws-cn:x:sso:::instance/ssoins-0123456789abcdef` has partition `aws-cn:x` — not the China partition — and is reported under `amazonaws.com.cn`.

This is the same defect class as the already-FIXED `mpa-getpolicyversion-validation` finding ("The policy-ARN grammar refuses a partition the member's own @pattern admits"), but on the derivation side rather than the grammar side: the grammar was taught to read the class, the consumer of the same field was not.

## Evidence

The crate's own rule for this exact ARN form, stated three times:

services/service-com-amazonaws-mpa-awsfluffycoreservice/src/state.rs:2892-2898 (inside `is_policy_arn`):
```
    // The `.{1,63}` the pattern puts in the partition position matches ANY character,
    // colons included, so the partition is not a colon-delimited field and this ARN cannot
    // be read by splitting on colons: the resource is located from the LAST occurrence of
    // the literal that follows the partition ([`POLICY_ARN_INFIX`]), ...
    // The same reading
    // [`addressed_arn::is_idc_instance_arn`] gives its own `.+` partition.
```

services/service-com-amazonaws-mpa-awsfluffycoreservice/src/state.rs:4400-4403 (`is_any_character_partition`):
```
/// Whether `partition` fits an ANY-CHARACTER partition field of at most `max` characters —
/// the `.{1,63}` both policy ARN patterns declare and the `.+` `IdcInstanceArn`'s declares —
/// read as that expression is written: `.` matches any character but a line terminator,
/// colons included, and a repetition bound counts CHARACTERS, not bytes.
```

services/service-com-amazonaws-mpa-awsfluffycoreservice/src/state/addressed_arn.rs:208-211 (`is_idc_instance_arn`):
```
/// The partition field is `.+` — any non-empty text a line terminator aside, colons
/// included ([`is_any_character_partition`]) — so the resource is located from the LAST
/// occurrence of the `sso` instance infix, which is what that greedy expression matches.
```

The code that breaks it, services/service-com-amazonaws-mpa-awsfluffycoreservice/src/state.rs:2728-2735:
```
/// The DNS suffix hostnames take in the partition an ARN names: `amazonaws.com`, except
/// in the China partition, where every AWS hostname ends in `amazonaws.com.cn`.
fn partition_dns_suffix(arn: &str) -> &'static str {
    match arn.split(':').nth(1) {
        Some("aws-cn") => "amazonaws.com.cn",
        _ => "amazonaws.com",
    }
}
```
reached only from services/service-com-amazonaws-mpa-awsfluffycoreservice/src/state.rs:2772-2776:
```
    format!(
        "https://{}.mpa.{region}{}",
        instance_host_label(instance_arn),
        partition_dns_suffix(instance_arn)
    )
```
and recorded on the stored source at services/service-com-amazonaws-mpa-awsfluffycoreservice/src/state.rs:2034-2035 (`IdentitySource::activate`), which `GetIdentitySource` reports at services/service-com-amazonaws-mpa-awsfluffycoreservice/src/ops/get_identity_source.rs:275 (`approval_portal_url: source.approval_portal_url.clone()`).

The model side, from `smithy_query(query="shape",shape="IdcInstanceArn")`:
```
"pattern": "^arn:.+:sso:::instance/(?:sso)?ins-[a-zA-Z0-9-.]{16}$"
```

Test coverage: services/service-com-amazonaws-mpa-awsfluffycoreservice/tests/all/identity_source_approval_portal.rs:49-51 says its table "rows differ along the partition", and quotes the same `^arn:.+:...` pattern at line 40, but every row's partition is a single colon-free segment (`aws`, `aws-us-gov`, `aws-cn` at lines 56-96) — the colon-bearing partition the class admits is covered for policy ARNs (tests/all/policy_version_detail.rs:787-795, "a colon-bearing partition") and for nothing on this path, so no test pins the current reading.

## Steps to Reproduce

1. Call `CreateIdentitySource` with `IdentitySourceParameters.IamIdentityCenter.InstanceArn = "arn:x:aws-cn:sso:::instance/ssoins-0123456789abcdef"` and `Region = "cn-north-1"` — the value satisfies `IdcInstanceArn`'s `@pattern` (partition `x:aws-cn`) and `crate::state::addressed_arn::is_idc_instance_arn` accepts it, so the source is stored.
2. Wait past `crate::state::IDENTITY_SOURCE_ACTIVATION_DELAY` and call `GetIdentitySource` on the minted ARN so `materialize_due` runs `IdentitySource::activate`.
3. Read `IdentitySourceParameters.IamIdentityCenter.ApprovalPortalUrl`: the host ends in `amazonaws.com`, because `partition_dns_suffix` read `x` as the partition instead of `x:aws-cn`.
4. Repeat with `InstanceArn = "arn:aws-cn:x:sso:::instance/ssoins-0123456789abcdef"` (partition `aws-cn:x`, which is not the China partition): the portal is reported under `amazonaws.com.cn`.
5. Compare with `crate::state::is_policy_arn`'s own comment at state.rs:2892, which states that an ARN whose partition is this class "cannot be read by splitting on colons".
