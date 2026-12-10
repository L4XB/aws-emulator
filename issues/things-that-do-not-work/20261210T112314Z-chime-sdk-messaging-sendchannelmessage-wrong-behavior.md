Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: f9ad0adae5352f127acf1110513b3cbdf9e6eb56

# A replayed SendChannelMessage token carrying different Metadata, Type or Persistence is answered with the first message instead of the token conflict

_Filed: 2026-12-10T11:23:14Z_
_Operation: SendChannelMessage | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `f9ad0adae5352f127acf1110513b3cbdf9e6eb56`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`SendChannelMessage`'s idempotency replay decides "same request or conflict" by comparing ONE member of the request: `Content`. Every other caller-supplied member the record stores — `Metadata`, `ContentType`, `Type`, `Persistence`, `MessageAttributes`, `Target` — is ignored, so a second request that reuses the `ClientRequestToken` while asking for something materially different (a CONTROL message instead of a STANDARD one, a different `Metadata`, NON_PERSISTENT instead of PERSISTENT, different `MessageAttributes` or a different `Target`) is answered 201 with the FIRST message's `MessageId` and `Status`. Nothing tells the caller that what it asked for was never stored: the stored message keeps the first request's metadata, type and attributes, and the response claims success.

The handler's own comment states the rule it is applying — a token stands for ONE request, and a different request on the same token is a conflict — and the crate's other idempotent create implements exactly that reading over EVERY describing member it stored (`CreateChannel` compares `Name`, `Mode`, `Privacy`, `Metadata` and `ChannelId`). The two sides of one rule therefore disagree in the same crate, and the integration test states the rule as holding "on `CreateChannel` as much as on `SendChannelMessage`" while only exercising `Content` variations on the send.

## Evidence

The send's comparison, `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/send_channel_message.rs:315-342`:
```
315        // A replayed @idempotencyToken answers with the message the first send appended,
316        // rather than appending a second copy of it.
317        if let Some(message_id) = channel.message_idempotency.get(&input.client_request_token) {
...
326            // An idempotency token stands for ONE request. The same token carrying
327            // different content is a DIFFERENT request, which cannot be answered with the
328            // first message and must not append a second: it is a conflict.
329            if existing.redacted || existing.content != input.content {
330                return Err(SendChannelMessageErrorModeled::ConflictException(ConflictException {
...
336            return Ok(SendChannelMessageOutput {
337                channel_arn: Some(input.channel_arn.clone()),
338                message_id: Some(existing.message_id.clone()),
```

The sibling reading of the same rule, `.../src/ops/create_channel.rs:283-306`:
```
283        // A replayed @idempotencyToken answers with the result the first request
284        // produced, and the same token carrying a DIFFERENT request is a CONFLICT rather
...
286        // rule `SendChannelMessage` applies to its own token.
...
291                let same_request = existing.name == input.name
292                    && existing.mode == mode
293                    && existing.privacy == privacy
294                    && existing.metadata == input.metadata
295                    && input
296                        .channel_id
297                        .as_ref()
298                        .is_none_or(|channel_id| *channel_id == existing.channel_id);
299                if !same_request {
300                    return Err(CreateChannelErrorModeled::ConflictException(ConflictException {
```
Note create_channel.rs:286 asserts this is "the same rule `SendChannelMessage` applies to its own token", which it is not: the send compares `Content` alone, while the create compares `Metadata` among others.

Test coverage: `tests/all/channel_membership.rs:1468-1471` — "RULE: one `@idempotencyToken` stands for ONE request: replaying it answers with the resource the first request produced, and reusing it for a DIFFERENT request is the modelled 409 rather than a second resource — on `CreateChannel` as much as on `SendChannelMessage`." Its `CreateChannel` table (lines 1495-1500) spans `Name`, `Mode`, `Privacy`, `Metadata`; its `SendChannelMessage` table (lines 1542-1546) spans only content variations ("different content", "content that differs only in case", "empty-ish content"), so widening the send's comparison leaves every existing case passing.

## Steps to Reproduce

1. Create a channel and, as a member, SendChannelMessage with Content="once", Type=STANDARD, Persistence=PERSISTENT, Metadata="first", ClientRequestToken="msg-token". Observe 201 and a MessageId.
2. Send again with the SAME ClientRequestToken="msg-token" and Content="once" but Metadata="second" (or Type=CONTROL, or Persistence=NON_PERSISTENT, or a different MessageAttributes/Target).
3. Observe HTTP 201 carrying the FIRST message's MessageId, not the modelled 409 ConflictException the crate answers when only `Content` differs.
4. GetChannelMessage for that MessageId: Metadata is still "first" and Type still STANDARD — the second request was silently discarded while being reported as a success.
5. Compare with CreateChannel: replaying its token with only `Metadata` changed answers 409 ConflictException (`tests/all/channel_membership.rs:1495-1500`).
6. Regression check: a replay that repeats the whole request must still answer with the first MessageId, and a replay with different Content must still answer 409.
