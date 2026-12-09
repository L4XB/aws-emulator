Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Commit: dc88739b64736e2bdccc32f4085b65cdca4fb9de

# A targeted channel message is served to every reader of the channel, not only to its target and sender

_Filed: 2026-12-09T15:45:07Z_
_Operation: GetChannelMessage | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `dc88739b64736e2bdccc32f4085b65cdca4fb9de`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`Target` is accepted by `SendChannelMessage`, stored on the message record and projected back onto the wire by both read paths — but the visibility rule the model states for it is never applied. The model says plainly that only the target and the sender can view a targeted message; the handlers gate reads on the channel only (`readable_channel`: the channel resolves, the channel is not PRIVATE-and-unjoined, the caller is not banned) and then hand back the message to whoever asked.

So on a PUBLIC channel, or on a PRIVATE channel the caller belongs to, an identity that is neither the target nor the sender reads the full `Content`, `Metadata` and `MessageAttributes` of a message that was addressed to someone else — through `GetChannelMessage`, and equally through `ListChannelMessages`, whose page is built from the same unfiltered `channel.messages` and whose `ChannelMessageSummary` carries `Target` too (`src/ops/types/list_channel_messages_types.rs:51`). `grep -n target src/ops/*.rs src/state.rs` shows the member is only ever stored, byte-counted and cloned onto the wire; no read path ever compares it against the bearer.

The crate already owns a message-visibility notion in the same code (`visible_content` / `visible_attributes` withhold a redacted message's payload, `state.rs:1773-1785`), so withholding a targeted message from a third party is a rule the existing gate skips rather than machinery the crate lacks.

## Evidence

Smithy, `smithy_query(query="doc", shape="ChannelMessage", member="Target")`:
> "The target of a message, a sender, a user, or a bot. **Only the target and the sender can view targeted messages.** Only users who can see targeted messages can take actions on them. However, administrators can delete targeted messages that they can't see."
The same sentence is on the input member, `smithy_query(query="doc", shape="SendChannelMessageRequest", member="Target")`.

The read, `services/.../src/ops/get_channel_message.rs:193-214` — the gate is the channel, then the message is returned unconditionally:
```
193        let channel = store
194            .readable_channel(&input.channel_arn, &input.chime_bearer)
195            .map_err(forbidden)?;
...
201        let message = channel.message(&input.message_id).ok_or_else(|| {
...
212        Ok(GetChannelMessageOutput {
213            channel_message: Some(message.to_channel_message(&channel.arn, &names)),
214        })
```
and `readable_channel` weighs nothing about the message, `services/.../src/state.rs:790-808`:
```
793    /// One function for the whole gate a read passes, because the three ways it can fail
794    /// are one refusal: a channel this service cannot resolve ([`Self::resolve_channel`]),
795    /// a PRIVATE channel the caller is not in, and a caller BANNED from it
```
The listing has the same hole, `services/.../src/ops/list_channel_messages.rs:248-253` (filters only on the `not-before`/`not-after` timestamps) and `:291` `channel_messages: Some(page.iter().map(|m| m.to_summary(&names)).collect())`, where `to_summary` copies the stored target out (`state.rs:1769` `target: self.target.clone(),`).

Test coverage: `grep -rn 'Target' tests/all/` → the member is never exercised, so no test states a reason for the rule being absent.

## Steps to Reproduce

1. CreateAppInstance; create AppInstanceUsers `sender`, `target`, `bystander`.
2. As `sender`, CreateChannel (PUBLIC, UNRESTRICTED) and add both `target` and `bystander` with CreateChannelMembership.
3. As `sender`, SendChannelMessage with `Persistence: PERSISTENT`, `Type: STANDARD`, `Content: "for your eyes only"` and `Target: [{MemberArn: <target's ARN>}]`; note the returned MessageId.
4. As `bystander` (x-amz-chime-bearer = bystander's ARN, neither sender nor target) call `GET /channels/{ChannelArn}/messages/{MessageId}`.
5. Observe HTTP 200 carrying the full `Content`, `Metadata` and `Target` of the targeted message; `GET /channels/{ChannelArn}/messages` likewise lists it.
6. Expected per the modelled sentence: only `target` and `sender` can view it. Regression check: reads by `sender` and by `target` must keep returning the message, and untargeted messages must stay visible to every reader of the channel.
