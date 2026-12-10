Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: 85dd49f98d2adbce1b7b01cb82b09fdf967c2561

# A reused ClientRequestToken carrying a DIFFERENT CreateChannelFlow request answers with the first flow instead of the modelled conflict

_Filed: 2026-12-10T03:41:02Z_
_Operation: CreateChannelFlow | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `85dd49f98d2adbce1b7b01cb82b09fdf967c2561`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

CreateChannelFlow treats any replay of a remembered `ClientRequestToken` as the same request: it returns the first flow's ARN without comparing anything the second request carried. A caller that reuses a token with a different `Name` or a different `Processors` list therefore gets 200 and the ARN of a flow whose name and processors are not the ones it asked for, and no flow is created for the request it actually made. The crate states the opposite rule in one place and both other idempotency-token writers (`CreateChannel`, `SendChannelMessage`) implement it with the shared sentence; `ConflictException` is one of this operation's modelled errors, so the refusal class exists.

## Evidence

The rule, stated once in the crate — `src/state.rs:2367-2375`: "The `Message` a request whose `@idempotencyToken` was already used for a DIFFERENT request is refused with, beside the modelled `ConflictException`. / One token stands for one request: replaying it answers with the resource the first request produced, and reusing it for another request is a conflict rather than a second resource." → `pub const TOKEN_CONFLICT_MESSAGE`.

The siblings that apply it: `src/ops/create_channel.rs:283-305` — "the same token carrying a DIFFERENT request is a CONFLICT rather than either of those, which is the same rule `SendChannelMessage` applies to its own token" followed by the `same_request` comparison and `ConflictException { message: Some(crate::state::TOKEN_CONFLICT_MESSAGE.to_string()) }`; `src/ops/send_channel_message.rs:326-335` — "An idempotency token stands for ONE request. The same token carrying different content is a DIFFERENT request, which cannot be answered with the first message and must not append a second: it is a conflict."

The path that skips it — `src/ops/create_channel_flow.rs:218-226`:
```
if let Some(first) = state.lock().remembered_channel_flow(&idempotency_key).cloned() {
    return Ok(CreateChannelFlowOutput { channel_flow_arn: Some(first) });
}
```
and again under the write lock at `create_channel_flow.rs:245-249`. Neither compares `input.name` or `input.processors` with the stored `ChannelFlowRecord`, and `CreateChannelFlowErrorModeled::ConflictException` is declared at `create_channel_flow.rs` error enum (OPERATIONS.md: CreateChannelFlow errors include `ConflictException (HTTP 409)`).

## Steps to Reproduce

1. POST /channel-flows with `{"AppInstanceArn": ".../app-instance/ai1", "Name": "first", "ClientRequestToken": "tok-1", "Processors": [<processor A>]}` → 201 with ChannelFlowArn F1.
2. POST /channel-flows again with the SAME `ClientRequestToken` "tok-1" but `"Name": "second"` and a different `Processors` list.
3. Observe 201/200 and ChannelFlowArn F1; GET /channel-flows/F1 still reports Name "first" and processor A — the second request produced nothing and was not refused.
4. Contrast CreateChannel: the same experiment there returns 409 `Conflict` with "The provided ClientRequestToken is already associated with an existing resource." (create_channel.rs:299-305).
