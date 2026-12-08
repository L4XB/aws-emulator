Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Commit: 387fb7fe1e496600e7a56818c2f43cce731b0670

# A rule minted from a credential-scope region the ARN-form check rejects is stranded (403 forever, name claimed forever)

_Filed: 2026-12-08T00:35:04Z_
_Operation: CreateNotificationRule | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `387fb7fe1e496600e7a56818c2f43cce731b0670`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`CreateNotificationRule` builds the rule's ARN by interpolating the region taken verbatim from the request's SigV4 credential scope. `crate::state::request_region` accepts ANY non-empty region string, while the crate's own `crate::state::is_notification_rule_arn` — the resource-authorization check every rule-addressing handler runs FIRST — requires the ARN's region field to contain no whitespace (and, because it splits on ':', no colon either).

The two helpers therefore disagree about what a region may be. A create signed for a scope region containing whitespace (or a colon) returns HTTP 200 with an ARN such as `arn:aws:codestar-notifications:us east 1:000000000000:notificationrule/<id>` — a value that does not satisfy the modelled `NotificationRuleArn` pattern the output member declares — and the rule is then permanently unreachable: `DescribeNotificationRule`, `DeleteNotificationRule`, `UpdateNotificationRule`, `Subscribe`, `Unsubscribe`, `TagResource`, `UntagResource` and `ListTagsForResource` all answer 403 `AccessDeniedException` for that ARN before they ever look it up, so the rule can never be read, updated or deleted. Its `Name` stays claimed in the account-wide name index forever (`claim_rule_name` with no path left to `release_rule_name` it), so every later create of that name is refused 409, and the rule permanently occupies a slot of `MAX_RULES_PER_REGION`/`MAX_RULES_TOTAL`. The handler turns a request it cannot serve coherently into a success that strands stored state.

## Evidence

The region is accepted unchecked except for emptiness — `services/.../src/state.rs:573-578`:
```
pub fn request_region(parts: &::http::request::Parts) -> String {
    ::emulator_server::sigv4_credential_scope(&parts.headers)
        .map(|scope| scope.region)
        .filter(|region| !region.is_empty())
        .unwrap_or_else(|| "us-east-1".to_string())
}
```
and interpolated verbatim into the ARN — `services/.../src/state.rs:591-597` (`::engine::emulator_arn` is `format!("arn:aws:{service}:{region}:{EMULATOR_ACCOUNT_ID}:{resource}")`, `vendor/server/src/lib.rs:170-172`), reached from `services/.../src/ops/create_notification_rule.rs:218` (`let region = st::request_region(ctx.parts());`) and `:346` (`let arn = st::notification_rule_arn(&region, &id);`).

The same crate's ARN-form check refuses exactly such a region — `services/.../src/state.rs:644-653`:
```
let unbroken = |field: &str| !field.is_empty() && !field.contains(char::is_whitespace);
...
if !unbroken(region) {
    return false;
}
```
and every rule-addressing handler answers 403 on that check before any lookup, e.g. `services/.../src/ops/describe_notification_rule.rs:170-172`:
```
if !st::is_notification_rule_arn(&input.arn) {
    return Err(not_authorized(&input.arn));
}
```
The model's own pattern for the member the handler returns (OPERATIONS.md:30, `Arn` ... pattern `^arn:aws[^:\s]*:codestar-notifications:[^:\s]+:\d{12}:notificationrule\/(.*\S)?$`) forbids whitespace and colons in the region field, so the minted value is outside the shape it is returned as.

The credential-scope parser performs no region validation beyond emptiness (`vendor/server/src/lib.rs:1985`: `if access_key_id.is_empty() || date.is_empty() || region.is_empty() || service.is_empty()`), so such a scope reaches the handler.

Test coverage: `tests/all/rule_id_identity.rs:1180-1203` pins `fields[3] == region` only for well-formed regions (`us-east-1`, `eu-west-1`, `ap-southeast-2`, `us-west-2`); `tests/all/rule_arn_authorization.rs:95-98` pins 403 for an ARN with an empty region. No test covers a scope region the ARN-form check rejects, so nothing pins the current outcome.

## Steps to Reproduce

1. POST /createNotificationRule with a valid body (Name `stranded`, Resource `arn:aws:codecommit:us-east-1:123456789012:MyRepo`, DetailType BASIC, one catalogued EventTypeId, Targets []) and header `Authorization: AWS4-HMAC-SHA256 Credential=AKIAEXAMPLE/20240101/us east 1/codestar-notifications/aws4_request, SignedHeaders=host, Signature=x`
2. Observe HTTP 200 with `Arn` = `arn:aws:codestar-notifications:us east 1:000000000000:notificationrule/<id>` — a value outside `NotificationRuleArn`'s modelled pattern (region is `[^:\s]+`)
3. POST /describeNotificationRule with that `Arn`, signed for the same scope => 403 AccessDeniedException (is_notification_rule_arn rejects the whitespace region), so the created rule cannot be read
4. POST /deleteNotificationRule and /updateNotificationRule with that `Arn` => 403 as well: the rule can never be removed
5. POST /createNotificationRule again with Name `stranded`, signed for `us-east-1` => 409 ResourceAlreadyExistsException, because the stranded rule still holds the account-wide name
