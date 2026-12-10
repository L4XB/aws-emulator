Issue-Severity: HIGH
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: c0f14851eb1d0a18f53d5d8197415c46cdfa6abc

# A ban leaves the banned identity's moderator record in place, and the crate's moderator gate never consults the ban — so a banned moderator keeps every moderator capability and can lift its own ban

_Filed: 2026-12-10T16:16:10Z_
_Operation: CreateChannelBan | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `c0f14851eb1d0a18f53d5d8197415c46cdfa6abc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`CreateChannelBan` applies only HALF of the rule the crate states about a ban: it removes the banned identity's MEMBERSHIP (`channel.remove_membership(&input.member_arn)`) but leaves its `ChannelModeratorRecord` on the channel, and every moderator-gated WRITE in this crate decides access with `channel.is_moderator(bearer)` alone, without ever asking `channel.is_banned(bearer)`.

Consequences, all reachable with ordinary calls:

1. The ban is self-reversible. A banned identity that still moderates the channel passes `DeleteChannelBan`'s only gate and deletes its OWN ban (`delete_channel_ban.rs:205-214`), although the model says the ban is permanent and that undoing it is `DeleteChannelBan` followed by `CreateChannelMembership` — i.e. a moderator action taken against the banned party, not by it.
2. A banned identity can still rewrite the channel it is not even allowed to READ: `UpdateChannel`, `PutChannelExpirationSettings`, `CreateChannelBan`, `CreateChannelModerator`, `DeleteChannelModerator`, `AssociateChannelFlow` and `DisassociateChannelFlow` all gate on `is_moderator` only, while `DescribeChannel`/`ListChannelMemberships`/`GetChannelMessage` refuse the same caller 403 with the ban's own sentence (`read_refusal`), and `SendChannelMessage` refuses it by checking `is_banned` FIRST.

So the crate holds two incompatible answers to "is a banned identity inside the channel?": the read paths, the own-membership writes and the send path say no; every moderator-gated write says yes. `CreateChannelBan` is where the rule is half-applied (membership dropped, moderation kept), so that is where the state diverges.

## Evidence

The model's sentence — `smithy_query(query="doc", shape="CreateChannelBan")`:
> "Permanently bans a member from a channel. Moderators can't add banned members to a channel. To undo a ban, you first have to `DeleteChannelBan`, and then `CreateChannelMembership`. ... If you ban a user who is already part of a channel, that user is automatically kicked from the channel."

The half-applied write — `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/create_channel_ban.rs:236-237`:
```
        // A banned member is out of the channel, as the model documents.
        channel.remove_membership(&input.member_arn);
```
(nothing touches `channel.moderators`, whose record is written by `create_channel_moderator.rs:230-237` and removed only by `delete_channel_moderator.rs:207-210`).

The crate's own statement of what a ban means — `src/state.rs:1645-1657`:
```
    /// One function, so every reporting operation on a channel refuses for the same two
    /// reasons and words each one the same way: a member BANNED from the channel is out
    /// of it altogether, whatever the channel's privacy, and a caller that is not a member
    /// cannot read a PRIVATE one.
    pub fn read_refusal(&self, caller: &str) -> Option<&'static str> {
        if self.is_banned(caller) {
            return Some(BANNED_MESSAGE);
        }
```
and again for writes of a caller's own membership, `src/state.rs:1662-1672`: "a caller BANNED from the channel — out of it altogether, whatever the channel's privacy ... `pub fn own_membership_refusal` { if self.is_banned(caller) { return Some(BANNED_MESSAGE); }".

The one write path that DOES apply it — `src/ops/send_channel_message.rs:306-313`:
```
        if channel.is_banned(&input.chime_bearer) {
            // A banned member is out of the channel, so it cannot send to it either, and
            // the refusal names the ban.
            return Err(forbidden(crate::state::BANNED_MESSAGE));
        }
        if !channel.is_member(&input.chime_bearer) && !channel.is_moderator(&input.chime_bearer) {
```

The sibling writes that skip it — `src/ops/delete_channel_ban.rs:205-207`:
```
        if !channel.is_moderator(&input.chime_bearer) {
            return Err(forbidden(crate::state::INSUFFICIENT_ACCESS_MESSAGE));
        }
```
identically in `src/ops/update_channel.rs:198-200`, `src/ops/put_channel_expiration_settings.rs:201-203`, `src/ops/create_channel_ban.rs:211-213`, `src/ops/create_channel_moderator.rs:209-211`, `src/ops/delete_channel_moderator.rs:204-206`, and `administers || is_moderator` in `src/ops/associate_channel_flow.rs:236-238` / `src/ops/disassociate_channel_flow.rs:223-225` — none of which calls `is_banned`.

Test coverage: the ban suite states the rule the code breaks — `tests/all/channel_membership.rs:807-810`: "RULE: a ban is a moderator's action; it removes the banned identity's membership, keeps it out of the channel — it can neither be added back nor send nor read — and `DeleteChannelBan` is what lets it back in." Its table bans only a plain member (`emulator.ban(CREATOR, &channel, MEMBER)`, line 839) and exercises only `SendChannelMessage`, `ListChannelMessages` and `CreateChannelMembership` (lines 894-917). No test bans a MODERATOR, and no test states a reason for a banned moderator keeping its powers.

## Steps to Reproduce

1. CreateAppInstance; create AppInstanceUsers alice and bob.
2. As alice, CreateChannel C (UNRESTRICTED/PUBLIC) — alice is its member and moderator.
3. As alice, POST /channels/C/moderators with {"ChannelModeratorArn": bob} — 201, bob now moderates C.
4. As alice, POST /channels/C/bans with {"MemberArn": bob} — 201, bob is banned.
5. As bob (x-amz-chime-bearer = bob), GET /channels/C — 403 ForbiddenException, Message 'App instance user is banned from Channel.' (bob is out of the channel).
6. As bob, DELETE /channels/C/bans/{bob} — 204: the banned identity deletes its own permanent ban. GET /channels/C/bans then lists none.
7. Re-ban bob, then as bob call PUT /channels/C with {"Name":"renamed"} and POST /channels/C/bans with {"MemberArn": alice} — both succeed, so a caller that cannot read the channel rewrites it and bans its moderator.
