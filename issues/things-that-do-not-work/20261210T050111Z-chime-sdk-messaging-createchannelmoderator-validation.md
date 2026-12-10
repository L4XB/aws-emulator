Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: 6ccad8e0890020b42801fb20b7766ef8fb64a83b

# CreateChannelModerator writes a moderator record for an ARN that names no app-instance identity, skipping the registration check the membership writers apply

_Filed: 2026-12-10T05:01:11Z_
_Operation: CreateChannelModerator | Class: validation_

> _Note: this issue was identified against the code base at commit `6ccad8e0890020b42801fb20b7766ef8fb64a83b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`CreateChannelModerator` validates only the GRAMMAR of `ChannelModeratorArn` (via `input_arn_refusal`, which checks `names_app_instance_identity` and nothing more) and then pushes a `ChannelModeratorRecord` straight onto the channel. It never consults the family's shared identity directory, so an ARN inside the identity grammar that names no `AppInstanceUser`/`AppInstanceBot` this emulator holds — one never created, or one the identity service deleted — becomes a moderator of the channel.

The crate already owns that check, `crate::state::unregistered_member_refusal`, and the state module states exactly why a record must not be written without it: such an ARN "names no identity at all ... it is refused rather than written into the roster, where every later read — the membership listing, the per-member reads, the membership counts and the send and privacy rules — would be computed against a member that does not exist." A ghost moderator is worse than a ghost member: `is_moderator` is the authorization gate for `UpdateChannel`, `CreateChannelBan`, `CreateChannelModerator`, `DeleteChannelModerator`, `PutChannelExpirationSettings`, `AssociateChannelFlow`, `ListSubChannels` and `RedactChannelMessage`, so the write grants channel-moderator powers to an ARN no identity backs — and `ListChannelModerators`/`DescribeChannelModerator` then project it through `identity_of`, reporting an `Identity` for a principal that does not exist.

## Evidence

The crate's own rule and helper — `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/state.rs:2249-2271`:
```
/// The refusal a member that names no identity this emulator holds owes, and `None` for a
/// member the family's identity directory resolves.
///
/// ... So a `MemberArn` inside the identity grammar
/// ([`names_app_instance_identity`]) that the directory holds no entry for names no identity
/// at all, and there is nothing to make a member of a channel: it is refused rather than
/// written into the roster, where every later read ... would be computed against a
/// member that does not exist.
pub fn unregistered_member_refusal(
    names: &IdentityNameDirectory,
    member_arn: &str,
) -> Option<MembershipRefusal> {
```

The sibling that calls it — `src/ops/create_channel_membership.rs:276-282`:
```
        // A member that names no registered app instance identity is refused before the
        // membership write: there is no identity to make a member of the channel, so
        // nothing is written into the roster every later read of the channel pages.
        if let Some(refusal) = crate::state::unregistered_member_refusal(&names, &input.member_arn)
        {
            return Err(membership_refused(refusal));
        }
```
(and `src/ops/batch_create_channel_membership.rs:309-313` for the batch).

The handler that skips it — `src/ops/create_channel_moderator.rs:213-237` writes the record with no directory read between the grammar check at lines 193-199 and the push:
```
        // Moderation is a SET: adding a moderator the channel already has answers with
        // the record it already holds rather than writing a second one.
        if channel.moderator(&input.channel_moderator_arn).is_none() {
            ...
            channel
                .moderators
                .push(crate::state::ChannelModeratorRecord {
                    moderator_arn: input.channel_moderator_arn.clone(),
```
The grammar-only nature of the check it does run — `src/state.rs:1113-1114`: `ArnMember::Identity(arn) => (!names_app_instance_identity(arn)).then(|| InputArnRefusal::BadRequest(unadmitted_arn(*member, arn)))`.

Test coverage: `tests/all/unregistered_channel_members.rs:3-12` states the rule under test as "A channel admits only members that ARE app instance identities" and drives it only through the single-member and batch membership adds; no case there or in `tests/all/moderated_channels_for_app_instance_user.rs` adds an unregistered moderator, so nothing pins the current behaviour.

## Steps to Reproduce

1. chime-sdk-identity: CreateAppInstance, CreateAppInstanceUser for alice.
2. chime-sdk-messaging: CreateChannel as alice (alice is the channel's first moderator).
3. POST /channels/{ChannelArn}/moderators as alice with {"ChannelModeratorArn": "<app-instance-arn>/user/ghost"} — an ARN inside the identity grammar that CreateAppInstanceUser never minted.
4. Observe HTTP 201 and a ChannelModerator body. GET /channels/{ChannelArn}/moderators now lists the ghost, and GET /channels/{ChannelArn}/moderators/{ghost} reports it as a moderator.
5. Compare POST /channels/{ChannelArn}/memberships with the same ghost ARN: 403 Forbidden, 'An invalid app instance user ARN was supplied for the input parameter.' — the crate refuses the identical ARN on the membership write and accepts it on the moderator write.
6. Call PUT /channels/{ChannelArn} as the ghost bearer: the is_moderator gate now passes for a principal no identity backs.
