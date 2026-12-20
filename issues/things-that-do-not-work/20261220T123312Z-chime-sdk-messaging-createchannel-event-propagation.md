Issue-Severity: MEDIUM
Issue-Gap-Class: event-propagation
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: efb1430543c6beccd2195e0c9c2302f1547ae3f7

# Creates never publish channel/channel-flow ARNs as live in the shared tag directory, though the deletes release them

_Filed: 2026-12-20T12:33:12Z_
_Operation: CreateChannel | Class: event-propagation_

> _Note: this issue was identified against the code base at commit `efb1430543c6beccd2195e0c9c2302f1547ae3f7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The Amazon Chime SDK family's three generic tagging routes (`GET /tags?arn=`, `POST /tags?operation=tag-resource`, `POST /tags?operation=untag-resource`) are bound by five of the six Chime services, and a request that names no endpoint is served by whichever member claims it — a member that cannot read this service's store. The shared `ChimeTagDirectory` provides exactly two halves of one mechanism for that: `publish_live_resource`, called from an owner's CREATE, and `release_live_resource`, called from its DELETE (which `withdraw` performs for it).

This crate wires only the delete half. `DeleteChannel`, `DeleteChannelFlow` and the expiry sweep all call `ChimeTagDirectory::withdraw`, whose documented contract includes releasing the ARN from the published live set. `CreateChannel` and `CreateChannelFlow` never call `publish_live_resource`; `CreateChannel` calls only `readmit`, which is the side effect `publish_live_resource` would have performed anyway. A repo-wide grep shows `publish_live_resource` appears nowhere in this crate, while the counterpart it is paired with is reached on every delete.

Two consequences follow, both of them exactly what publishing the kind exists to prevent. (1) A tagging call naming a channel or channel-flow ARN this service NEVER minted is taken at its word by a serving sibling and answered as a live, untagged resource instead of refused — this crate's own `taggable()` gate only fires when this crate serves the call. (2) `withdrawn` is a bounded record; once a deleted channel's withdrawal is evicted, its ARN reads as live again to a sibling, because the publication that was supposed to keep answering for it was never made.

## Evidence

The shared directory documents the two halves as a pair, and names a Chime SDK Messaging channel as the example of a kind only its own minter may publish —
services/common/src/chime_tags.rs:276-280:

    /// because members of this family SHARE a resource type: a Chime SDK Messaging channel hangs
    /// off a Chime SDK Identity app instance as `app-instance/<id>/channel/<id>`, so a publication
    /// keyed by `app-instance` would have the identity member's live set answer for a channel its
    /// own owner holds and report a live resource as an absent one. A KIND belongs to one member,
    /// and only the member that mints a kind publishes it.

services/common/src/chime_tags.rs:476-482 (publish_live_resource):

    /// What the member OWNING a resource kind calls from its create, the counterpart of
    /// [`Self::release_live_resource`] on its delete. The family's three generic tagging
    /// routes are served by whichever member a request reached, and that member cannot read a
    /// sibling's store, so without this it takes every ARN of a sibling's kind at its word and
    /// reports a resource nothing holds as a live, untagged one. Publishing the kind is what
    /// turns that silence into the owner's own refusal

services/common/src/chime_tags.rs:422-426 (withdraw), naming the eviction case:

    /// A withdrawal also RELEASES the ARN from the live set published for its kind
    /// ([`Self::release_live_resource`]), the counterpart of the readmission a publication
    /// makes: the owner has stopped holding the resource, so once this bounded record is
    /// forgotten the publication of its kind is what goes on answering that the ARN names
    /// nothing.

THIS crate calls the delete half —
src/ops/delete_channel.rs:257-260:

        tag_directory.lock().withdraw(
            &input.channel_arn,
            crate::state::withdrawal_for(&input.channel_arn),
        );

src/ops/delete_channel_flow.rs:249-252 and src/state/channel_expiry.rs:130-132 do the same.

...and the create half calls only `readmit` —
src/ops/create_channel.rs:515-525:

        let mut tag_directory = tag_directory.lock();
        if !tags.is_empty() {
            tag_directory.tag(&arn, tags);
        }
        ...
        tag_directory.readmit(&arn);

`grep -r publish_live_resource services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice` returns no matches, while three sibling owners in the workspace do call it from their creates.

Test coverage: tests/all/deleted_resource_withdrawal.rs pins only the withdrawal direction
(`a_delete_publishes_this_services_own_refusal_for_the_arn_it_releases`:257,
`a_recreated_channel_releases_the_record_its_earlier_delete_published`:401); nothing covers
an ARN this service never minted, and tests/all/resource_tagging.rs:449-454 exercises that
case only through THIS service's own `taggable()` gate.

## Steps to Reproduce

1. Mount this service together with another Chime SDK member that binds the shared `/tags` routes.
2. Do NOT create any channel. Pick a well-formed channel ARN of this service's kind, e.g. `arn:aws:chime:us-east-1:111122223333:app-instance/ai1/channel/never-made`.
3. Send `GET /tags?arn=<that ARN>` without an endpoint prefix, so the request is claimed by the sibling rather than by this service.
4. Observe the sibling finds no publication for the kind `app-instance/channel` (because this crate never calls `publish_live_resource`) and answers 200 with an empty `Tags` list — reporting a channel nothing holds as a live, untagged resource — rather than the owner's `NotFound` refusal.
5. Variant for the eviction case: create and delete a channel, then withdraw more than `MAX_WITHDRAWN_RESOURCES` other ARNs so the channel's withdrawal is evicted, and repeat the sibling-served tagging call for the deleted channel's ARN.
