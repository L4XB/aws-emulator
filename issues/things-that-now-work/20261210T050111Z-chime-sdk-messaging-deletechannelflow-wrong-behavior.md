Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: 6ccad8e0890020b42801fb20b7766ef8fb64a83b

# The channel and channel-flow deletes only forget tags, never recording the withdrawal their own tagging handlers read, so the withdrawn-refusal path is dead for this service's resources

_Filed: 2026-12-10T05:01:11Z_
_Operation: DeleteChannelFlow | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `6ccad8e0890020b42801fb20b7766ef8fb64a83b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`DeleteChannelFlow` and `DeleteChannel` drop the deleted resource's tags with `ChimeTagDirectory::forget`, which removes the entries and records nothing. The crate's three tagging handlers then read `withdrawn_refusal(..)` on every call and carry the OWNER's refusal through — a branch that can never fire for a channel or channel flow this service deleted, because this crate never calls `withdraw`.

This contradicts what those same handlers say about themselves: their comment states that "the fact that the resource is gone is read from the shared directory its owner recorded it in", and for this service's resources this service IS the owner, which records nothing. The shared directory's API draws the distinction explicitly — `forget` is "Drop every tag of `resource_arn`", `withdraw` is "Drop every tag of `resource_arn` AND record that the member owning the resource has deleted it, so a later tagging call naming that ARN is refused instead of served ... The owning member calls this from its own delete".

The consequence is the failure mode `withdraw`'s own documentation names: the family's three generic tagging routes are bound by five Chime services, and "the member serving the call cannot read a sibling's store, so without this it would report a deleted resource as a live, untagged one". A `ListTagsForResource`/`TagResource`/`UntagResource` for a deleted channel ARN that reaches a sibling Chime service is served as a live resource with no tags instead of being refused. This service's own three handlers are shielded only because their earlier `state.lock().taggable(..)` check short-circuits first — which is also why the fix changes no response this crate serves and no existing test.

## Evidence

The two deletes record nothing — `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/delete_channel_flow.rs:192-194,243`:
```
        // A deleted channel flow leaves no tags behind: its tags live in the family's
        // shared ARN-keyed directory, so they are dropped there rather than with the
        // record.
...
        tag_directory.lock().forget(&input.channel_flow_arn);
```
and `src/ops/delete_channel.rs:182-183,218`: `tag_directory.lock().forget(&input.channel_arn);`

The same crate's tagging handlers expect a withdrawal to have been recorded — `src/ops/list_tags_for_resource.rs:168-174` (identically `src/ops/tag_resource.rs:196-202` and `src/ops/untag_resource.rs:189-195`):
```
        // An ARN whose OWNING member has deleted the resource it named is refused with that
        // member's own refusal: the family's shared tagging routes are served by whichever
        // member the request reached, which cannot read a sibling's store, so the fact that
        // the resource is gone is read from the shared directory its owner recorded it in.
        ...
        let withdrawn = directory.lock().withdrawn_refusal(&input.resource_arn).cloned();
```

The directory API the deletes pick the wrong half of — `services/common/src/chime_tags.rs:240-246` vs `248-259`:
```
    /// Drop every tag of `resource_arn` — what the service that owns the resource calls
    /// when the resource itself is deleted, so a deleted resource leaves no tags behind.
    pub fn forget(&mut self, resource_arn: &str) -> bool {
...
    /// Drop every tag of `resource_arn` AND record that the member owning the resource has
    /// deleted it, so a later tagging call naming that ARN is refused instead of served.
    ///
    /// The owning member calls this from its own delete; ... The record has to live here rather than in that member's own store because
    /// the family's three generic tagging routes are served by ONE member for every member's
    /// resource ...: the member serving the call cannot read a
    /// sibling's store, so without this it would report a deleted resource as a live,
    /// untagged one.
    pub fn withdraw(&mut self, resource_arn: &str, refusal: Withdrawal) {
```

Test coverage: `tests/all/resource_tagging.rs:427-441` pins only this service's own answer after a delete (`(400, Some("NotFound"))`), which is produced by the earlier `taggable` check at `src/ops/list_tags_for_resource.rs:157-167` and is unaffected by recording a withdrawal.

## Steps to Reproduce

1. CreateAppInstance; CreateChannelFlow with Tags, and CreateChannel with Tags.
2. DELETE /channel-flows/{ChannelFlowArn} (204) and DELETE /channels/{ChannelArn} (204).
3. Inspect the shared ChimeTagDirectory: `withdrawn_refusal(<channel-flow-arn>)` and `withdrawn_refusal(<channel-arn>)` are both None, because both deletes called `forget` rather than `withdraw`.
4. Send ListTagsForResource for the deleted channel ARN to a SIBLING Chime service that binds the same generic tagging route (its own store holds no channel, so its `taggable` half cannot refuse, and the withdrawn record it reads is absent): the deleted channel reads as a live resource carrying no tags instead of being refused.
5. Compare the siblings' own deletes, which do record it: services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/ops/delete_app_instance_user.rs:238 and services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/src/ops/delete_meeting.rs:232.
