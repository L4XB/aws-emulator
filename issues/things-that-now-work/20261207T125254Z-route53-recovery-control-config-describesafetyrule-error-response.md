Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Commit: 674317b97fc776176c916759a2ea6cd07dbd6b4a

# The safety-rule operations skip the account-authorization gate every other ARN-taking operation of the crate runs

_Filed: 2026-12-07T12:52:54Z_
_Operation: DescribeSafetyRule | Class: error-response_

> _Note: this issue was identified against the code base at commit `674317b97fc776176c916759a2ea6cd07dbd6b4a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::authorize_resource_arn` is documented in this crate as the gate EVERY operation taking a caller-supplied ARN of this service's resources passes before resolving it, so another account's ARN is refused 403 and the answer never reveals whether a resource is stored there. Nine operations run it (through `read_resource_arn` / `read_resource_arn_naming`), and five of those — GetResourcePolicy, ListAssociatedRoute53HealthChecks, ListTagsForResource, TagResource, UntagResource — whose modelled `errors` list does NOT declare `AccessDeniedException` deliberately widen the shape in through `extra_errors` so that, as their own comment says, "an ARN of another account is refused with the same 403 the rest of this service answers it with rather than with another status".

The four safety-rule operations do neither. `DescribeSafetyRule` (and identically `DeleteSafetyRule`, `UpdateSafetyRule`, and `CreateSafetyRule` for the `ControlPanelArn`/control ARNs it references) calls only `read_arn_naming` / `read_arn_format`, which read the ARN's FORM and KIND and nothing about whose account it names. So a foreign-account safety-rule ARN falls straight through to the store lookup and is answered `ResourceNotFoundException` (404) — or, for CreateSafetyRule, `ValidationException` (400) "Safety Rule ... does not exist." — telling the caller what another account's store does or does not hold, which is the precise outcome the gate exists to prevent and which the rest of the service answers 403 for. The crate's own test fixture states the invariant that is broken: "The account the ARNs are built for: the caller's own, which is the only account whose ARNs reach a lookup at all."

No comment or doc in these four handlers states a reason for the divergence; the only note about the shapes they do not model concerns the store-unavailable case.

## Evidence

The crate's stated rule — services/.../src/state.rs:1437-1452 on `authorize_resource_arn`: "Whether the caller may act on a resource is decided from the REQUEST alone ... so it is decided before the ARN is resolved: a caller who may not act on another account's resource never learns from the answer whether one is stored under it. Every operation that takes a caller-supplied ARN of this service's resources asks here first, through [`read_resource_arn`], with its own modelled name as `action`, and lifts the payload into its own `AccessDeniedException` (403)."

The sibling precedent for an operation whose model omits the shape — services/.../src/ops/get_resource_policy.rs:88-94: "// `AccessDeniedException` — a shape this SERVICE models, and one every operation that // resolves a caller-supplied ARN declares, though this operation's own `errors` list omits // it — is widened in through `extra_errors`, so an ARN of another account is refused with // the same 403 the rest of this service answers it with rather than with another status." and :95-98 `#[smithy_macros::operation_error("...#GetResourcePolicy", extra_errors = ["AccessDeniedException", "ValidationException"])]`. The same widening appears at list_associated_route53_health_checks.rs:105, list_tags_for_resource.rs:97, tag_resource.rs:98, untag_resource.rs:93.

The skipping side — services/.../src/ops/describe_safety_rule.rs:141-151: "// The ARN this read ADDRESSES is read for its FORM and for the KIND of resource it // names before anything resolves it" / `crate::state::read_arn_naming(&input.safety_rule_arn, &[crate::state::ResourceKind::SafetyRule])`, then the unconditional lookup at :167 `let Some(record) = guard.safety_rules.get(&input.safety_rule_arn)`. `read_arn_naming` (state.rs:1367-1373) is `read_arn_format` + kind check only — unlike `read_resource_arn_naming` (state.rs:1428-1435) which appends `authorize_resource_arn`. Same omission at delete_safety_rule.rs:140-146, update_safety_rule.rs:190-196 and create_safety_rule.rs:227-230 (`crate::state::read_arn_format(&panel_arn).map_err(invalid)?;`), and a crate grep for `extra_errors` lists no safety-rule file.

The invariant restated by the tests — tests/all/not_found_message.rs:66-68: "/// The account the ARNs are built for: the caller's own, which is the only account whose /// ARNs reach a lookup at all." `const ACCOUNT: &str = "000000000000";`, while tests/all/cross_account_authorization.rs:5-16 states "every operation that takes a caller-supplied ARN for one of this service's resources decides authorization from the REQUEST alone ... The tables span ... every implemented operation that carries such an ARN" — yet `cases_for` (:94-228) contains no safety-rule row, so the four handlers are the untested hole, not a pinned exception.

## Steps to Reproduce

1. GET /safetyrule/<url-encoded arn:aws:route53-recovery-control::123456789012:controlpanel/00000000-0000-0000-0000-000000000000/safetyrule/00000000-0000-0000-0000-000000000000> (a foreign account id; the caller signs as account 000000000000).
2. Observed: 404 ResourceNotFoundException `No record corresponding to safety rule Arn(...)` — the answer reports what the foreign account's store holds.
3. Expected, per state.rs:1437-1452 and the five siblings that widen the shape in: 403 AccessDeniedException naming principal, action and ARN, as DescribeControlPanel answers for the same account swap (tests/all/cross_account_authorization.rs:233 `an_arn_of_another_account_is_refused_with_access_denied`).
4. Repeat with DELETE /safetyrule/<same foreign arn> and PUT /safetyrule {"AssertionRuleUpdate":{"SafetyRuleArn":"<same foreign arn>","Name":"x","WaitPeriodMs":5000}} -> both 404 instead of 403.
5. Repeat with POST /safetyrule {"AssertionRule":{"AssertedControls":["<foreign control arn>"],"ControlPanelArn":"arn:aws:route53-recovery-control::123456789012:controlpanel/p","Name":"x","RuleConfig":{"Inverted":false,"Threshold":1,"Type":"ATLEAST"},"WaitPeriodMs":5000}} -> 400 ValidationException `Control Panel ... does not exist.` instead of the 403 CreateControlPanel/CreateRoutingControl answer for a foreign parent ARN.
