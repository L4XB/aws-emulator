Issue-Severity: HIGH
Issue-Gap-Class: validation
Issue-Commit: 1d4f9ba57ecbfc5d286555d4e9b8f1a1bad89943

# CreateChannel writes MemberArns into the channel roster without the identity-registration check both sibling membership writers apply

_Filed: 2026-12-09T17:51:09Z_
_Operation: CreateChannel | Class: validation_

> _Note: this issue was identified against the code base at commit `1d4f9ba57ecbfc5d286555d4e9b8f1a1bad89943`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`CreateChannel`'s `MemberArns` seeding is a THIRD writer of `ChannelRecord::memberships` that bypasses both the crate's one membership write (`ChannelRecord::add_membership`) and the registration gate (`crate::state::unregistered_member_refusal`) that the two other writers — `CreateChannelMembership` and `BatchCreateChannelMembership` — apply before admitting a member.

The handler constructs `ChannelMembershipRecord` values directly from the request's `MemberArns` (after only the ARN-grammar check `input_arn_refusal`, which merely asserts the value looks like `…/user/<id>` or `…/bot/<id>`) and pushes them into `channel.memberships`. So a `MemberArn` inside the identity grammar that names no `AppInstanceUser`/`AppInstanceBot` the family's shared identity directory holds becomes a permanent member of the channel: `ListChannelMemberships` pages it, `DescribeChannelMembership` resolves it, `SearchChannels`' `is_member`/`EQUALS` comparison counts it, and the elastic sub-channel placement (`assign_sub_channel`) consumes capacity for it — exactly the outcome the state module says the gate exists to prevent.

The same input through `CreateChannelMembership` is refused 403 and through `BatchCreateChannelMembership` is diverted into `Errors`; only the create path admits it. This is the same roster-pollution defect that was already fixed for the batch path (issue 20261204T071905Z-chime-sdk-messaging-2-net-new-causes-batchcreatechannelmembership), on the one membership-writing path that fix did not touch.

## Evidence

The gate and the reason it exists — services/.../src/state.rs:2255-2266:
```
/// So a `MemberArn` inside the identity grammar
/// ([`names_app_instance_identity`]) that the directory holds no entry for names no identity
/// at all, and there is nothing to make a member of a channel: it is refused rather than
/// written into the roster, where every later read — the membership listing, the per-member
/// reads, the membership counts and the send and privacy rules — would be computed against a
/// member that does not exist.
///
/// One function, so both writers of the membership set decide it the same way: the
/// single-member add FAILS the request with the modelled error this refusal's class owes,
/// while a BATCH add reports the member in its own `Errors` list beside the members it did
/// add ([`MembershipRefusal`]).
```
(the doc claims "both writers of the membership set"; `CreateChannel` is a third one.)

Sibling that applies it — services/.../src/ops/create_channel_membership.rs:276-288:
```
        // A member that names no registered app instance identity is refused before the
        // membership write: there is no identity to make a member of the channel, so
        // nothing is written into the roster every later read of the channel pages.
        if let Some(refusal) = crate::state::unregistered_member_refusal(&names, &input.member_arn)
        {
            return Err(membership_refused(refusal));
        }
        // Membership is a SET: ... That rule, the ban that keeps a member out and the sub-channel a new membership is placed in are
        // the ONE membership write this service has
        // ([`crate::state::ChannelRecord::add_membership`]), which a batch add reaches too
```

Sibling that applies it — services/.../src/ops/batch_create_channel_membership.rs:309-312:
```
            // A member that names no registered app instance identity is refused before the
            // membership write, so it reaches neither this response's `Members` nor the
            // roster every later read of the channel pages.
            let outcome = match crate::state::unregistered_member_refusal(&names, member_arn) {
```

The path that skips both — services/.../src/ops/create_channel.rs:379-400 (no `unregistered_member_refusal`, no `add_membership`):
```
        for member_arn in input.member_arns.into_iter().flatten() {
            if memberships.iter().any(|m| m.member_arn == member_arn) {
                continue;
            }
            ...
            memberships.push(crate::state::ChannelMembershipRecord {
                member_arn,
                r#type: "DEFAULT".to_string(),
```
and services/.../src/ops/create_channel.rs:455-461, which places each of those records in a sub-channel and pushes it onto the stored channel:
```
        for mut membership in memberships {
            let minted_sub_channel_id = store.mint_resource_id(&arn);
            membership.sub_channel_id = channel
                .assign_sub_channel(&membership.member_arn, minted_sub_channel_id)
                ...
            channel.memberships.push(membership);
```

Test coverage: services/.../tests/all/unregistered_channel_members.rs:5-12 states the rule ("a `MemberArn` inside the app-instance identity grammar that names no `AppInstanceUser` or `AppInstanceBot` this emulator holds is NOT made a member of a channel") and drives it only through `CreateChannelMembership` (line 282, `add_member`) and `BatchCreateChannelMembership` (line 410, `batch`); no row drives `CreateChannel`'s `MemberArns`, so the gap is unpinned.

## Steps to Reproduce

1. Register one identity in the family's shared identity directory the way Chime SDK Identity does (CreateAppInstanceUser), and form a second ARN `<app-instance>/user/ghost-1` for an identity nothing ever created.
2. Call CreateChannel with AppInstanceArn = the app instance, ChimeBearer = the registered identity, and MemberArns = ["<app-instance>/user/ghost-1"].
3. Observe HTTP 201 and a ChannelArn.
4. Call ListChannelMemberships on that channel (type=DEFAULT) and observe the ghost ARN in ChannelMemberships, and DescribeChannelMembership for it answering 200.
5. Contrast: CreateChannelMembership with MemberArn = the same ghost ARN on the same channel answers 403 Forbidden, "An invalid app instance user ARN was supplied for the input parameter.", and BatchCreateChannelMembership reports it in Errors — so the same member is admitted by one writer and refused by the other two.
