Issue-Severity: HIGH
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: f9ad0adae5352f127acf1110513b3cbdf9e6eb56

# An AppInstanceAdmin cannot add a member to any channel, although the model's Mode rule names administrators first

_Filed: 2026-12-10T11:23:14Z_
_Operation: CreateChannelMembership | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `f9ad0adae5352f127acf1110513b3cbdf9e6eb56`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The model states who may add a member on `CreateChannelRequest$Mode`, and it names THREE roles: administrators, moderators and channel members for an UNRESTRICTED channel, and administrators and moderators for a RESTRICTED one. The handler weighs only two of them — `channel.is_moderator` and `channel.is_member` — and never consults the app-instance ADMIN directory, so an identity the Chime SDK Identity service promoted over the channel's app instance is refused the modelled 403 both on an UNRESTRICTED channel (it is neither a member nor a moderator) and on a RESTRICTED one (the branch admits moderators only).

The crate's own module header restates the model rule with the administrators silently dropped, which is the reading the code implements. This is not a new feature: the crate already reads the shared admin directory through `crate::state::app_instance_admins(..)` + `.administers(app_instance_arn, bearer)` in three sibling handlers of this same crate (`AssociateChannelFlow`, `DisassociateChannelFlow`, `ListSubChannels`, and `DeleteChannelMessage`), so the gate the handler needs already exists one call away and is resolved from the engine exactly the same way.

The same copy of the two-role gate sits in `BatchCreateChannelMembership`, which cites the same model sentence, so an administrator cannot batch-add members either; both copies need the administrator branch for the rule to hold whichever call shape is used.

## Evidence

Smithy, the rule the handler cites — `smithy_query(query="doc", shape="CreateChannelRequest", member="Mode")`:
"The channel mode: UNRESTRICTED or RESTRICTED. Administrators, moderators, and channel members can add themselves and other members to unrestricted channels. Only administrators and moderators can add members to restricted channels."

The code that implements it, `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/create_channel_membership.rs:258-270` — no administrator is ever weighed:
```
258        // Who may add a member: a moderator always, a plain member only on an
259        // UNRESTRICTED channel.
260        let caller_moderates = channel.is_moderator(&input.chime_bearer);
261        if !caller_moderates {
262            if channel.mode == "RESTRICTED" {
263                // Only administrators and moderators add members to a RESTRICTED channel.
264                return Err(forbidden());
265            }
266            if !channel.is_member(&input.chime_bearer) {
267                // On an UNRESTRICTED channel the caller still has to belong to it.
268                return Err(forbidden());
269            }
270        }
```
Note line 263's own comment says "Only administrators and moderators add members to a RESTRICTED channel" while the branch under it refuses every caller that is not a moderator.

The module header drops the role, `.../src/ops/create_channel_membership.rs:11-14`:
"Who may add a member is the rule the model states on `CreateChannelRequest`'s `Mode`: moderators and channel members add members to an UNRESTRICTED channel, and only moderators to a RESTRICTED one."

The gate the crate already has, `.../src/ops/list_sub_channels.rs:228-235`:
```
228        // Only a moderator of the channel or an administrator of its app instance lists
...
230        let administers = directory
231            .lock()
232            .administers(&channel.app_instance_arn, &input.chime_bearer);
233        if !administers && !channel.is_moderator(&input.chime_bearer) {
234            return Err(forbidden(crate::state::INSUFFICIENT_ACCESS_MESSAGE));
235        }
```
and the same pair in `.../src/ops/associate_channel_flow.rs:233-238` and `.../src/ops/delete_channel_message.rs:229-234` (`// Only an administrator of the channel's app instance deletes a message`).

The duplicated copy, `.../src/ops/batch_create_channel_membership.rs:275-288`:
```
275        // Who may add members: a moderator always, a plain member only on an UNRESTRICTED
276        // channel — the rule the model states on `CreateChannelRequest`'s `Mode`, and a
277        // property of the CALLER, so it fails the whole request rather than one member.
278        let caller_moderates = channel.is_moderator(&input.chime_bearer);
279        if !caller_moderates {
280            if channel.mode == "RESTRICTED" {
...
284            if !channel.is_member(&input.chime_bearer) {
```

Test coverage: `tests/all/channel_membership.rs:664-671` states the rule it pins — "RULE: who may add a member is the channel's `Mode`: moderators and channel members add members to an UNRESTRICTED channel, and only moderators to a RESTRICTED one" — and its table spans only "moderator (the creator), plain member, outsider"; no case promotes the caller in the shared `AppInstanceAdmin` directory, so adding the administrator branch leaves every existing case passing.

## Steps to Reproduce

1. Create an app instance and two identities: `creator` and `admin`.
2. Promote `admin` over that app instance the way Chime SDK Identity does (the shared `AppInstanceAdmin` directory this crate reads in `ListSubChannels`/`AssociateChannelFlow`).
3. As `creator`, CreateChannel with Mode=RESTRICTED (creator becomes its only member and moderator).
4. As `admin` (x-amz-chime-bearer = admin's ARN), POST /channels/{ChannelArn}/memberships with MemberArn=<some registered identity>, Type=DEFAULT.
5. Observe the modelled 403 ForbiddenException, although the model's Mode documentation says "Only administrators and moderators can add members to restricted channels".
6. Repeat on an UNRESTRICTED channel and with POST /channels/{ChannelArn}/memberships?operation=batch-create: both are refused 403 for the administrator too.
7. Regression check: adds by the channel's moderator and (on UNRESTRICTED) by a plain member must keep answering 201, and an outsider that administers nothing must keep being refused 403.
