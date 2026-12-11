Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Commit: b89589ffac6946f7db8c95b3d6656938370cc28c

# The "channel reference first" rule only covers the modelled @pattern, so a non-channel `arn:` value loses its InvalidChannelARN answer whenever any other constraint is violated

_Filed: 2026-12-07T20:39:57Z_
_Operation: PutAuditEvents | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `b89589ffac6946f7db8c95b3d6656938370cc28c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The crate states, in three places, that the fault class a caller meets for a value that is not a channel reference must NOT depend on which spelling of that fault the request carried, and that a channel-reference fault is reported even when the same request carries other violations. The code only honours that for ONE of the two spellings.

The pre-handler layer's channel-first check applies the member's modelled `@pattern ^arn:.*$` and nothing else (`channel_arn_violation` -> `modelled_pattern_admits`). The DEEPER reading of the reference — `crate::state::parse_channel_ref`, which is what decides whether an `arn:`-prefixed value names a channel at all — lives only in the handler, and the handler is reached only when the collecting walk found NO violations (`validation.rs:198-201` returns early otherwise).

Consequence, for the same logical fault ("channelArn names no channel") with an unrelated constraint violation in the same request:
* `channelArn=not-an-arn` (+ e.g. `externalId=x`, 1 char, violating `@length 2..1224`) -> the pattern check fires FIRST, answer is 400 `InvalidChannelARN`.
* `channelArn=arn:aws:s3:::a-bucket-name` (+ the same `externalId=x`) -> the pattern admits it, the walk reports the externalId length violation, and the request is answered 400 `ValidationException` about `externalId`; the fact that the channel reference names no channel is never stated, and the handler never runs.
* Remove the `externalId` from the second request and the very same `channelArn` is answered 400 `InvalidChannelARN` (pinned by an existing test). So the error class a caller meets for a non-channel ARN flips on the presence of an unrelated violation, and differs between the two spellings of the fault — exactly what the crate says must not happen.

Any violation the walk can report reproduces it (a 101-element `auditEvents` batch, an out-of-pattern `externalId`, an absent `auditEvents`, an `AuditEvent$id` outside `^[-_A-Za-z0-9]+$`). This is not a new feature: the crate already owns the deeper check (`parse_channel_ref`) and already owns a channel-first precedence rule; the pre-handler path simply uses the weaker of the two readings.

## Evidence

The rule, stated in the crate (all paths quoted with file:line):

services/service-com-amazonaws-cloudtraildata-cloudtraildataservice/src/service/authorization.rs:24-27:
```
//! service states, and the error class a caller meets does not depend on which of a fault's
//! spellings its request used: a value that is not a channel reference is answered the same
//! way whether the model's `@pattern` rejects it at the boundary or this service finds it
//! names no channel
```

services/service-com-amazonaws-cloudtraildata-cloudtraildataservice/src/service.rs:86-88:
```
/// A refusal that ALSO carries other violations is still answered as the channel-ARN
/// fault: the channel reference is what this service resolves the call against before it
/// reads anything else, so that is the fault it reports.
```

services/service-com-amazonaws-cloudtraildata-cloudtraildataservice/src/ops/put_audit_events.rs:651-656:
```
        // `channelArn` is "The ARN or ID (the ARN suffix) of a channel"; a value that
        // names neither is not a channel ARN. A value that does not even start with
        // `arn:` fails the member's modelled `@pattern` at the boundary and is answered
        // as this same refusal there (see `crate::service`'s refusal override), so the
        // two spellings of "not a channel ARN" reach the caller as one error
```

The code that breaks it — the pre-handler check is pattern-only, services/service-com-amazonaws-cloudtraildata-cloudtraildataservice/src/service/validation.rs:253-257:
```
fn channel_arn_violation(req: &aws_smithy_runtime_api::http::Request) -> Option<Violation> {
    let bound = super::authorization::channel_reference_bound(req.uri())?;
    if ::service_common::unapplied_patterns::modelled_pattern_admits(CHANNEL_ARN_PATTERN, &bound) {
        return None;
    }
```
(no call to `crate::state::parse_channel_ref` anywhere in `validation.rs`), and the deeper reading is gated behind "no violations at all", services/service-com-amazonaws-cloudtraildata-cloudtraildataservice/src/service/validation.rs:198-201:
```
            if let Some(refusal) = refusal_of(&collected) {
                return answered(svc, req, ctx, collected, refusal);
            }
            self.operation.run(svc, req, ctx).await
```
with the only `parse_channel_ref`-based refusal living in the handler behind that gate, services/service-com-amazonaws-cloudtraildata-cloudtraildataservice/src/ops/put_audit_events.rs:659-669:
```
        let Some(channel_ref) = crate::state::parse_channel_ref(&input.channel_arn) else {
            record_access(ctx, &input.channel_arn, INVALID_CHANNEL_ARN_CODE, "channelArn names no channel");
            return Err(PutAuditEventsErrorModeled::InvalidChannelARN(InvalidChannelARN {
                message: Some(INVALID_CHANNEL_ARN_MESSAGE.to_string()),
            })
            .into());
        };
```

Test coverage: the single-fault behaviour of both spellings is pinned — services/service-com-amazonaws-cloudtraildata-cloudtraildataservice/tests/all/channel_arn_refusals.rs:787-794 pins `channel: "arn:aws:s3:::a-bucket-name"` with ONE good event to `code: "InvalidChannelARN"`, and channel_arn_refusals.rs:255 `a_channel_reference_outside_the_modelled_pattern_is_the_services_own_refusal` pins the pattern spelling. Every row of every channel-reference table carries a VALID batch and no `externalId`, so no test covers a request that carries a non-channel `arn:` value together with another constraint violation — the case where the two spellings diverge.

## Steps to Reproduce

1. Register a channel the way `cloudtrail:CreateChannel` does (e.g. `Channel::from_arn(&channel_arn("<uuid>"), "Custom")`), as tests/all/channel_arn_refusals.rs does.
2. Call `POST /PutAuditEvents?channelArn=not-an-arn&externalId=x` with one valid audit event. Observe 400 `InvalidChannelARN` with "The specified channel ARN is not a valid channel ARN." — the channel-reference fault is reported even though `externalId=x` also violates `@length 2..1224`.
3. Call `POST /PutAuditEvents?channelArn=arn:aws:s3:::a-bucket-name&externalId=x` with the same one valid audit event. Observe 400 `ValidationException` whose message is about `externalId`; `InvalidChannelARN` is never stated, although this `channelArn` names no channel either.
4. Call `POST /PutAuditEvents?channelArn=arn:aws:s3:::a-bucket-name` (no `externalId`) with the same event. Observe 400 `InvalidChannelARN` — the same `channelArn` now takes the modelled channel-reference refusal, proving the class flips on the presence of the unrelated violation.
5. Repeat step 3 with a valid `externalId` but 101 entries in `auditEvents` (violating `@length 1..100`): again 400 `ValidationException` about the batch, with the non-channel ARN unreported.
