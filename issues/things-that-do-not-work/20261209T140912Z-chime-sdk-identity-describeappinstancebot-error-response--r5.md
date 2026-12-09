Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Commit: 24a4d662d4924748a117391123b6fdcac5eeb66f

# DescribeAppInstanceBot never reports the modelled NotFoundException, contradicting the crate's own unresolved-ARN rule and its two sibling bot handlers

_Filed: 2026-12-09T14:09:12Z_
_Operation: DescribeAppInstanceBot | Class: error-response_

> _Note: this issue was identified against the code base at commit `24a4d662d4924748a117391123b6fdcac5eeb66f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`DescribeAppInstanceBot` is the ONLY operation in this model that declares `NotFoundException` (HTTP 404, doc: "One or more of the resources in the request does not exist in the system."). The crate generates the variant for it (`DescribeAppInstanceBotErrorModeled::NotFoundException`) but the handler can never construct it: every `AppInstanceBotArn` it resolves no bot under — including an id a LIVE parent instance simply never minted — is answered with `ForbiddenException` (403). The modelled 404 shape is dead.

That would be a defensible local choice except that the crate states the opposite in three places:

1. The crate's single unresolved-ARN rule says an absence is reported "through the modelled `NotFoundException` (HTTP 404) where it declares one, else the modelled `BadRequestException` (HTTP 400)", and exports `unresolved_arn_decision` specifically as "the entry point for a handler whose OWN model declares a more specific shape". No handler in the crate calls `unresolved_arn_decision`; it exists only for the operation that declares the 404 and that operation declines it, so the entry point is unreachable.
2. `DeleteAppInstanceBot` justifies its own 400 by asserting that `describe_app_instance_bot` reports the absence "through the 404 shape its own model declares" — which it does not.
3. `UpdateAppInstanceBot` repeats the identical, equally false assertion.

The stated rationale for the 403 — that the read must disclose nothing about a bot the caller is not holding — is also not achieved by the crate as a whole: `UpdateAppInstanceBot` and `DeleteAppInstanceBot`, addressed by the SAME `AppInstanceBotArn`, disclose exactly that absence with `Code` `NotFound` and the sentence `AppInstanceBot <arn> does not exist`, and `ListAppInstanceBots` enumerates every bot of the parent instance. So the information the read withholds is freely available from its siblings, while the one modelled shape for it is never emitted.

The defect to resolve is the contradiction: either `DescribeAppInstanceBot` reports the absence class through the `NotFoundException` its model declares (what the rule module and both write handlers say happens), or the three statements that say it does are wrong. As written the crate asserts a rule it does not implement and leaves a declared error shape unreachable.

## Evidence

Smithy declares the 404 only on this operation, with its trigger documented:
- `smithy_query(query="digest")`: `"DescribeAppInstanceBot": { ... "errors": ["NotFoundException"], "http": {"method": "GET", "uri": "/app-instance-bots/{AppInstanceBotArn}"} ...}` — no other operation in the service lists it.
- `smithy_query(query="shape",shape="NotFoundException")`: `"httpError": 404, "doc": "<p>One or more of the resources in the request does not exist in the system.</p>"`

The crate's single rule says the 404 is how the absence is reported where an operation declares one:
- services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/state/unresolved_arn.rs:158-161 — "/// Nothing this service holds ever carried the ARN: an ABSENCE, reported through the most\n/// specific absence shape the serving operation's model declares — the modelled\n/// `NotFoundException` (HTTP 404) where it declares one, else the modelled\n/// `BadRequestException` (HTTP 400)."
- services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/state/unresolved_arn.rs:38-41 — "the operations that REPORT an absence read the two-shape [`UnresolvedRefusal`] ... and a handler whose\n//! model declares a more specific absence shape may read the decision itself\n//! ([`unresolved_arn_decision`]) and report that class through its own shape."
- `unresolved_arn_decision` has no handler caller anywhere in the crate (grep for `unresolved_arn_decision` in this service matches only its own definition at src/state/unresolved_arn.rs:253, the internal call at :239, the re-export at src/state.rs:74, and the doc mention at src/ops/describe_app_instance_bot.rs:168).

Both sibling bot handlers assert the describe uses that 404:
- src/ops/delete_app_instance_bot.rs:207-210 — "// ([`crate::state::unresolved_arn_refusal`]); all this handler adds is the\n// variant of its OWN error enum for each class, this operation modelling no 404\n// shape for the absence `crate::ops::describe_app_instance_bot` reports through\n// the 404 shape its own model declares."
- src/ops/update_app_instance_bot.rs:179-181 — "// of its OWN error enum for each class, this operation modelling no 404 shape for\n// the absence `crate::ops::describe_app_instance_bot` reports through the 404 shape\n// its own model declares."

The describe handler says and does the opposite:
- src/ops/describe_app_instance_bot.rs:168-171 — "// The crate's unresolved-ARN rule ([`crate::state::unresolved_arn_decision`]) is\n// what the operations that do REPORT an absence read; this read reports none, so\n// the `NotFoundException` its model declares beside the refusal is never the answer\n// to an unresolvable ARN."
- src/ops/describe_app_instance_bot.rs:172-180 — `let Some(record) = state.bot(&input.app_instance_bot_arn) else { return Err(DescribeAppInstanceBotErrorModeled::ForbiddenException( ForbiddenException { code: Some(crate::state::FORBIDDEN_CODE.to_string()), message: Some(crate::state::FORBIDDEN_REQUEST_MESSAGE.to_string()), }, ) .into()); };` — the generated `NotFoundException(NotFoundException)` variant at src/ops/describe_app_instance_bot.rs:88 is never constructed.

The non-disclosure rationale is contradicted by the siblings in the same crate:
- src/ops/describe_app_instance_bot.rs:164-166 — "// A caller that may not read the bot therefore cannot learn from this read whether\n// a bot exists under an `AppInstance`, which is what it would learn from an\n// absence reported for one ARN and a success for another."
- src/state/unresolved_arn.rs:223-225 — `fn absent_resource_message(addressed: AddressedResource, arn: &str) -> String { format!("{} {arn} does not exist", addressed.shape_name()) }` — the sentence `UpdateAppInstanceBot`/`DeleteAppInstanceBot` hand back for the very same ARN.

Test coverage: tests/all/app_instance_bot_description.rs:1962-1967 pins today's split ("the most specific absence\n/// shape its model declares (400 `BadRequestException` for both). The READ beside them\n/// reports no absence at all") and tests/all/app_instance_bot_description.rs:16-18 states the reason ("The\n//! `NotFoundException` (404) its model declares beside that refusal is therefore never the\n//! answer to an unresolvable ARN"). That reason is a privacy argument the model does not make, while the model's own 404 doc names the trigger, and the crate's three statements above say the 404 IS used.

## Steps to Reproduce

1. CreateAppInstance, then CreateAppInstanceBot under it to get a live parent instance ARN
2. Call GET /app-instance-bots/<parent-instance-arn>/bot/00000000-0000-4000-8000-000000000000 (a bot id the LIVE parent never minted)
3. Observe 403 ForbiddenException, Code `Forbidden` — not the NotFoundException (404) the operation's model declares and the crate's rule module says is used "where it declares one"
4. Call PUT /app-instance-bots/<same arn> with {"Name":"x","Metadata":""} and DELETE /app-instance-bots/<same arn>
5. Observe both return 400 BadRequestException, Code `NotFound`, Message "AppInstanceBot <arn> does not exist" — the absence the read claims it must not disclose
6. grep the crate for `unresolved_arn_decision` and confirm no handler calls it, so the rule module's "more specific absence shape" path is unreachable
