Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Commit: 34fd9755901ebf45336af7db1c7c683c2f814003

# GetChannelMessage answers 403 for a message a resolved channel does not hold, although it is the one message operation that models NotFoundException

_Filed: 2026-12-09T20:20:59Z_
_Operation: GetChannelMessage | Class: error-response_

> _Note: this issue was identified against the code base at commit `34fd9755901ebf45336af7db1c7c683c2f814003`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`GetChannelMessage` is the only message operation whose model declares `NotFoundException` (HTTP 404, documented "One or more of the resources in the request does not exist in the system"). The handler never constructs it: when the channel resolves and the caller may read it, but the channel holds no message with the requested `MessageId`, it answers the modelled `ForbiddenException` instead, justified by a comment whose premise is contradicted by the same file — "it is the ONLY one the model gives the message operations, since RedactChannelMessage, UpdateChannelMessage and DeleteChannelMessage declare no NotFoundException at all" — which reasons about the SIBLING operations' error lists and overlooks this operation's own. The generated `NotFoundException` variant in this module is therefore dead.

The crate already words this exact situation the other way for the two other sub-resources a resolved, readable channel can lack: `DescribeChannelBan` and `DescribeChannelModerator` — both of which model `NotFoundException` — answer the modelled 404 with their own fixed sentence. A message absent from a readable channel is the same shape of fact and is the only one reported as an access refusal.

## Evidence

The operation models the 404 — `smithy_query(query="operation", operation="GetChannelMessage")` lists `{"shape": "NotFoundException", "errorKind": "client", "httpError": 404}`, documented "One or more of the resources in the request does not exist in the system", and the handler file repeats it at `services/.../src/ops/get_channel_message.rs:73-74` and generates the variant at line 100 (`NotFoundException(NotFoundException),`).
The handler's refusal and its self-contradicting justification — `services/.../src/ops/get_channel_message.rs:201-209`:
```
        let message = channel.message(&input.message_id).ok_or_else(|| {
            // A message the channel does not hold ... is not readable, and the modelled
            // message-level refusal is `ForbiddenException`: it is the ONLY one the
            // model gives the message operations, since `RedactChannelMessage`,
            // `UpdateChannelMessage` and `DeleteChannelMessage` declare no
            // `NotFoundException` at all.
            forbidden(crate::state::INSUFFICIENT_ACCESS_MESSAGE)
        })?;
```
The crate's own sibling reads answer 404 for the absent sub-resource of a readable channel — `services/.../src/ops/describe_channel_ban.rs:196-201`:
```
        let ban = channel.ban(&input.member_arn).ok_or_else(|| {
            // A ban a RESOLVED channel does not hold is reported absent to a reader that
            // may read the channel, ...
            not_found(crate::state::NOT_BANNED_MESSAGE)
        })?;
```
and `services/.../src/ops/describe_channel_moderator.rs:199-204` (`.ok_or_else(|| not_found(crate::state::NOT_A_MODERATOR_MESSAGE))?`).
The crate itself records that exactly one channel operation declares the 404 — `services/.../src/state.rs:768-770`: "That is also the only terminal client error most of the operations that resolve a channel model: all but one of them declare no `NotFoundException` at all" — and the refusal suite says the same while still pinning 403 for this case: `tests/all/channel_resource_refusals.rs:11-14` ("all but one of the operations below declare no `NotFoundException` at all, and the two that report a channel ATTRIBUTE a resolved channel does not hold to a permitted reader (a ban, a moderator) answer the modelled 404") versus its row at `tests/all/channel_resource_refusals.rs:503-517` (`label: "GetChannelMessage, a message the channel does not hold" ... status: 403`) and `tests/all/channel_messaging.rs:1545-1561`.

## Steps to Reproduce

1. Create a PUBLIC channel as alice and send one PERSISTENT message to it.
2. `GET /channels/{ChannelArn}/messages/no-such-message` as alice (a `MessageId` inside the modelled pattern that the channel never held).
3. The emulator answers 403 `ForbiddenException` with the insufficient-access sentence; the operation models `NotFoundException` (404) for "one or more of the resources in the request does not exist", and the sibling reads of an absent ban/moderator on the same resolved channel answer that 404.
4. Compare `GET /channels/{ChannelArn}/bans/{MemberArn}` for a member that is not banned: 404 `NotFoundException` "App instance user is not banned from the specified Channel."
