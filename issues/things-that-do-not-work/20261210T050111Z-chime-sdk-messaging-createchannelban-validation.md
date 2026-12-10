Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: 6ccad8e0890020b42801fb20b7766ef8fb64a83b

# CreateChannelBan records a ban for an ARN that names no app-instance identity, skipping the registration check the membership writers apply

_Filed: 2026-12-10T05:01:11Z_
_Operation: CreateChannelBan | Class: validation_

> _Note: this issue was identified against the code base at commit `6ccad8e0890020b42801fb20b7766ef8fb64a83b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`CreateChannelBan` checks only that `MemberArn` satisfies the app-instance-identity GRAMMAR (`input_arn_refusal` → `names_app_instance_identity`) and then pushes a `ChannelBanRecord` onto the channel. It never reads the family's shared identity directory, so an ARN inside the grammar that names no `AppInstanceUser`/`AppInstanceBot` this emulator holds is persisted as a ban of the channel.

The crate already owns that check — `crate::state::unregistered_member_refusal` — and its two membership writers apply it before writing, on the stated grounds that an ARN the directory holds no entry for "names no identity at all, and there is nothing to make a member of a channel: it is refused rather than written into the roster, where every later read ... would be computed against a member that does not exist." A ban is read back exactly that way: `ListChannelBans` and `DescribeChannelBan` project the stored ARN through `identity_of` into an `Identity`, and the ban is also an input to the per-channel read and send gates (`ChannelRecord::read_refusal`, `own_membership_refusal`, `SendChannelMessage`'s `is_banned`). The emulator therefore reports and acts on a ban of a principal it holds no identity for, and the same ARN that `CreateChannelMembership` refuses with 403 is accepted here with 201.

## Evidence

The crate's rule and helper — `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/state.rs:2249-2271`:
```
/// The refusal a member that names no identity this emulator holds owes, and `None` for a
/// member the family's identity directory resolves.
/// ... it is refused rather than written into the roster, where every later read — the membership listing, the per-member
/// reads, the membership counts and the send and privacy rules — would be computed against a
/// member that does not exist.
pub fn unregistered_member_refusal(
```
The writers that call it — `src/ops/create_channel_membership.rs:276-282` and `src/ops/batch_create_channel_membership.rs:309-313`.

The handler that skips it — `src/ops/create_channel_ban.rs:215-237`; nothing between the grammar check at lines 195-201 and the write reads the directory, although the handler holds a handle to it (lines 181-186, used only to project the response `Member`):
```
        // The ban is a SET: banning a member the channel already bans answers with
        // the ban it already holds rather than recording a second one.
        if channel.ban(&input.member_arn).is_none() {
            ...
            channel.bans.push(crate::state::ChannelBanRecord {
                member_arn: input.member_arn.clone(),
```
The check it does run is grammar-only — `src/state.rs:1113-1114`: `ArnMember::Identity(arn) => (!names_app_instance_identity(arn)).then(..)`.

Test coverage: `tests/all/unregistered_channel_members.rs:3-12` scopes its rule to "A channel admits only members that ARE app instance identities" and exercises only the single-member and batch membership adds; the ban lifecycle suite `tests/all/channel_membership.rs:809-933` bans only identities the harness registered with `publish_identity`, so no test pins the current behaviour.

## Steps to Reproduce

1. chime-sdk-identity: CreateAppInstance, CreateAppInstanceUser for alice.
2. chime-sdk-messaging: CreateChannel as alice.
3. POST /channels/{ChannelArn}/bans as alice with {"MemberArn": "<app-instance-arn>/user/ghost"} — grammatically an identity ARN, but one CreateAppInstanceUser never minted.
4. Observe HTTP 201. GET /channels/{ChannelArn}/bans lists the ghost and GET /channels/{ChannelArn}/bans/{ghost} returns 200 with a ChannelBan for it.
5. Compare POST /channels/{ChannelArn}/memberships with the same ghost ARN: 403 Forbidden 'An invalid app instance user ARN was supplied for the input parameter.' — the crate refuses the identical ARN on the membership write and persists it as a ban here.
