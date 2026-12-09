Issue-Severity: LOW
Issue-Gap-Class: validation
Issue-Commit: dc88739b64736e2bdccc32f4085b65cdca4fb9de

# SendChannelMessage stores a Target that names an identity which is not a member of the channel

_Filed: 2026-12-09T15:45:07Z_
_Operation: SendChannelMessage | Class: validation_

> _Note: this issue was identified against the code base at commit `dc88739b64736e2bdccc32f4085b65cdca4fb9de`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The model states that a message's `Target` "Must be a member of the channel". The handler never checks it: `Target` is read only to charge its bytes against the retention budget and then moved onto the stored record. The `MemberArn` inside it is not even passed through the crate's own input-ARN admission (`crate::state::input_arn_refusal`), which the handler does run over `ChannelArn` and `ChimeBearer` in the same function, so a `Target` naming a non-member — or an ARN of an entirely different resource kind that merely satisfies the `ChimeArn` pattern — is accepted and persisted, and every later `GetChannelMessage` / `ListChannelMessages` reports a target that the channel does not hold.

The crate already refuses an identity member that names no app instance identity on this very operation's siblings (`CreateChannelMembership`, `DescribeChannelBan`, `CreateChannelModerator`, … all pass `ArnMember::Identity(..)` to `input_arn_refusal`), and it already weighs channel membership in this handler (`channel.is_member(&input.chime_bearer)`), so the two pieces the check needs are both present in the file.

## Evidence

Smithy, `smithy_query(query="doc", shape="SendChannelMessageRequest", member="Target")`:
> "The target of a message. **Must be a member of the channel**, such as another user, a bot, or the sender. Only the target and the sender can view targeted messages. …"

The handler's input-ARN admission omits the target, `services/.../src/ops/send_channel_message.rs:280-285`:
```
280        if let Some(refusal) = crate::state::input_arn_refusal(&[
281            crate::state::ArnMember::Channel(&input.channel_arn),
282            crate::state::ArnMember::Bearer(Some(&input.chime_bearer)),
283        ]) {
284            return Err(input_arn_refused(refusal));
285        }
```
and the member is stored unchecked, `services/.../src/ops/send_channel_message.rs:344-359`:
```
344        let message = crate::state::ChannelMessageRecord {
...
358            message_attributes: input.message_attributes,
359            target: input.target,
```
Its only other appearance in the handler is the byte count, `:260-266` (`input.target.as_deref()` into `crate::state::message_bytes`). The membership predicate the check would use is already called three lines above the store, `:311`: `if !channel.is_member(&input.chime_bearer) && !channel.is_moderator(&input.chime_bearer) {`.

Test coverage: `grep -rn 'Target' tests/all/` → the member is never sent by any test, so no test states a reason for admitting a non-member target.

## Steps to Reproduce

1. CreateAppInstance; create AppInstanceUsers `sender` and `stranger`.
2. As `sender`, CreateChannel; `stranger` is never added as a member.
3. As `sender`, POST /channels/{ChannelArn}/messages with `{Content: "hi", Type: "STANDARD", Persistence: "PERSISTENT", ClientRequestToken: "t1", Target: [{MemberArn: <stranger's ARN>}]}`.
4. Observe HTTP 201; `GET /channels/{ChannelArn}/messages/{MessageId}` reports `Target` naming an identity the channel holds no membership for.
5. Repeat with `Target: [{MemberArn: "arn:aws:chime:us-east-1:111122223333:app-instance/abc/channel/xyz"}]` (a channel ARN, not an identity) — also accepted and stored.
6. Expected: the modelled BadRequestException, as the crate already raises for an identity member that cannot name an app instance identity. Regression check: a Target naming an actual member of the channel (including the sender) must keep being accepted.
