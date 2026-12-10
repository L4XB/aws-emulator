Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: 6ccad8e0890020b42801fb20b7766ef8fb64a83b

# CreateChannelMembership bypasses the crate's one channel-resolution gate and answers 404 with the request's ARN interpolated, where every sibling answers 403 with a fixed sentence

_Filed: 2026-12-10T05:01:11Z_
_Operation: CreateChannelMembership | Class: error-response_

> _Note: this issue was identified against the code base at commit `6ccad8e0890020b42801fb20b7766ef8fb64a83b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`CreateChannelMembership` (and `BatchCreateChannelMembership`) resolve the request's `ChannelArn` with a raw `store.channels.get_mut(..)` lookup instead of the crate's single channel-resolution gate, `ComAmazonawsChimesdkmessagingChimemessagingserviceState::resolve_channel_mut`. Two consequences, both contradicting rules the crate states about itself:

1. Status/class. The state module declares that resolving a channel ARN is an ACCESS decision answered with `ForbiddenException` (403) carrying `INSUFFICIENT_ACCESS_MESSAGE` — "not a lookup that reports absence". Every other channel-addressed write in the crate goes through that gate: `DeleteChannelMembership`, on the very same `/channels/{ChannelArn}/memberships/..` resource, answers 403 for a channel the store does not hold, while a `POST` to `/channels/{ChannelArn}/memberships` for the same deleted channel answers 404 `NotFoundException`. A caller that deletes a channel and then re-adds a member sees two different refusal classes for one and the same missing channel.

2. Message. The crate's refusal sentences are fixed text that names no value from the request (the refusal suite states this as the rule under test). These two handlers instead build `format!("channel {} not found", input.channel_arn)`, interpolating the caller's ARN into the `Message`.

The raw lookup also drops the distinction the gate owns: `resolve_channel`/`resolve_channel_mut` is the one place the crate words that refusal, "so the refusal cannot drift" (DeleteChannel's own comment), and these two handlers are where it has drifted.

## Evidence

The crate's stated rule — `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/state.rs:761-777`:
```
    /// The channel `channel_arn` names, or the `Message` the refusal owes when this
    /// service holds no channel for it.
    ///
    /// Resolving a channel ARN for the caller is an ACCESS decision, not a lookup that
    /// reports absence: an ARN this service holds no channel for names a channel scope it
    /// cannot resolve, so the REQUIREMENT is the modelled `ForbiddenException` — HTTP 403
    /// with `Code` `Forbidden` — carrying [`INSUFFICIENT_ACCESS_MESSAGE`].
    pub fn resolve_channel(&self, channel_arn: &str) -> Result<&ChannelRecord, &'static str> {
```
and `state.rs:781-788` for the writing half (`resolve_channel_mut`, `.ok_or(INSUFFICIENT_ACCESS_MESSAGE)`).

The handler that skips it — `src/ops/create_channel_membership.rs:246-251`:
```
        let channel = store.channels.get_mut(&input.channel_arn).ok_or_else(|| {
            CreateChannelMembershipErrorModeled::NotFoundException(NotFoundException {
                code: Some("NotFound".to_string()),
                message: Some(format!("channel {} not found", input.channel_arn)),
            })
        })?;
```
and identically in `src/ops/batch_create_channel_membership.rs:263-268`.

The sibling on the same resource — `src/ops/delete_channel_membership.rs:204-209`:
```
        // A channel ARN this service cannot resolve names a channel scope the caller
        // cannot reach, which is the modelled `ForbiddenException` — the only terminal
        // client error this operation declares for a resource it will not act on.
        let channel = store
            .resolve_channel_mut(&input.channel_arn)
            .map_err(forbidden)?;
```
and `src/ops/delete_channel.rs:204-210`: "The gate is the crate's one channel-resolution call, so the refusal cannot drift."

The fixed-sentence rule — `tests/all/channel_resource_refusals.rs:6-10`: "resolving a channel resource for the bearer is an ACCESS decision, so an ARN this service holds no channel for ... are all the modelled `ForbiddenException` — HTTP 403, `Code` `Forbidden`, `x-amzn-errortype` `ForbiddenException` — carrying the fixed sentence the service words it with, which names no value from the request."

Test coverage: that suite's table (`tests/all/channel_resource_refusals.rs:252-414`) pins 403 for `DeleteChannelMembership`, `DeleteChannelModerator`, `DeleteChannelBan`, `SendChannelMessage`, `CreateChannelBan`, `CreateChannelModerator`, `ListChannelMemberships`, `DeleteChannel` etc. on a deleted/never-created channel — but carries NO row for `CreateChannelMembership` or `BatchCreateChannelMembership` on an unresolvable channel, so nothing pins the 404 these two serve (`CreateChannelMembership` appears only in the `SubChannelId` table at line 1303-1308).

## Steps to Reproduce

1. Create an app instance user alice and a channel as alice; note its ChannelArn.
2. DELETE /channels/{ChannelArn} as alice (204).
3. DELETE /channels/{ChannelArn}/memberships/{bob} as alice — 403 ForbiddenException, Code 'Forbidden', Message 'You do not have sufficient access to perform this action.'
4. POST /channels/{ChannelArn}/memberships as alice with {"MemberArn": bob, "Type": "DEFAULT"} — 404 NotFoundException, Code 'NotFound', Message 'channel arn:aws:chime:...:app-instance/../channel/.. not found'.
5. Compare: one missing channel, two refusal classes, and the second Message quotes the request's ARN although the crate's refusal sentences are fixed text. The same split appears for POST /channels/{ChannelArn}/memberships?operation=batch-create.
