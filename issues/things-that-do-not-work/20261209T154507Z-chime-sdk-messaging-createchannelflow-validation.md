Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Commit: dc88739b64736e2bdccc32f4085b65cdca4fb9de

# CreateChannelFlow answers a replayed ClientRequestToken that carries a DIFFERENT request with the first flow instead of the token conflict its siblings raise

_Filed: 2026-12-09T15:45:07Z_
_Operation: CreateChannelFlow | Class: validation_

> _Note: this issue was identified against the code base at commit `dc88739b64736e2bdccc32f4085b65cdca4fb9de`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate implements one rule for a replayed `@idempotencyToken` in two places and a different rule in a third. `CreateChannel` and `SendChannelMessage` both compare the replay against what the first request stored and raise the modelled `ConflictException` with `crate::state::TOKEN_CONFLICT_MESSAGE` when the token is reused for a different request; `CreateChannelFlow` does no comparison at all — it looks the token up in its ledger and returns the first flow's ARN whatever the new request body says.

So `CreateChannelFlow(ClientRequestToken: "t", Name: "a", Processors: [p1])` followed by `CreateChannelFlow(ClientRequestToken: "t", Name: "totally-different", Processors: [p2, p3])` answers HTTP 201 with the FIRST flow's ARN. The caller is told its channel flow was created, and a subsequent `DescribeChannelFlow` reports the first flow's name and processors — the second request's `Name` and `Processors` were silently dropped and nothing ever says so. `CreateChannelFlow` declares `ConflictException (HTTP 409)` (it is already constructed in this same handler at line 262 for an ARN collision), so the refusal its siblings raise is an error this operation can raise.

## Evidence

The handler, `services/.../src/ops/create_channel_flow.rs:212-226` — the ledger hit returns with no comparison of the replayed request:
```
212        // A replayed `@idempotencyToken` answers with the result the first request
213        // produced, and it is answered BEFORE any processor is resolved: ...
218        if let Some(first) = state
219            .lock()
220            .remembered_channel_flow(&idempotency_key)
221            .cloned()
222        {
223            return Ok(CreateChannelFlowOutput {
224                channel_flow_arn: Some(first),
225            });
226        }
```
(and the same unconditional return again under the write lock, `:245-249`).

The rule the two siblings apply, `services/.../src/ops/create_channel.rs:283-305`:
```
283        // A replayed @idempotencyToken answers with the result the first request
284        // produced, rather than minting a second channel — and the same token carrying a
285        // DIFFERENT request is a CONFLICT rather than either of those, which is the same
286        // rule `SendChannelMessage` applies to its own token.
...
291                let same_request = existing.name == input.name
292                    && existing.mode == mode
...
299                if !same_request {
300                    return Err(CreateChannelErrorModeled::ConflictException(ConflictException {
301                        code: Some("Conflict".to_string()),
302                        message: Some(crate::state::TOKEN_CONFLICT_MESSAGE.to_string()),
303                    })
304                    .into());
305                }
```
and `services/.../src/ops/send_channel_message.rs:326-335`:
```
326            // An idempotency token stands for ONE request. The same token carrying
327            // different content is a DIFFERENT request, which cannot be answered with the
328            // first message and must not append a second: it is a conflict.
329            if existing.redacted || existing.content != input.content {
330                return Err(SendChannelMessageErrorModeled::ConflictException(ConflictException {
331                    code: Some("Conflict".to_string()),
332                    message: Some(crate::state::TOKEN_CONFLICT_MESSAGE.to_string()),
333                })
```

Test coverage: `tests/all/channel_flows.rs:811-845` (`a_replayed_client_request_token_answers_with_the_first_channel_flow`) replays the SAME request body and then uses a different token, so it pins neither direction of the mismatched-body case and keeps passing once the comparison is added.

## Steps to Reproduce

1. CreateAppInstance, and have a resolvable processor Lambda available.
2. POST /channel-flows with `{AppInstanceArn, Name: "first", ClientRequestToken: "tok", Processors: [<processor A>]}` → 201, note ChannelFlowArn.
3. POST /channel-flows again with the SAME `ClientRequestToken: "tok"` but `Name: "second"` and a different `Processors` list.
4. Observe HTTP 201 returning the FIRST flow's ChannelFlowArn; `GET /channel-flows/{arn}` still reports Name "first" and processor A — the second request's members were dropped with no error.
5. Expected, by the rule CreateChannel and SendChannelMessage apply in this crate: the modelled ConflictException (HTTP 409) carrying `TOKEN_CONFLICT_MESSAGE`. Regression check: replaying the IDENTICAL request must still answer 201 with the first flow's ARN, and a different token must still mint a second flow.
