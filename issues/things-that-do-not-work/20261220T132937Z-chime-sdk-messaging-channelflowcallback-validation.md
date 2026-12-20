Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: 473cddbdb026785a735e5cdca914b9b955e89891

# ChannelFlowCallback skips the crate's one message-scope rule: on an elastic channel it accepts a callback naming no SubChannelId and rewrites — or DELETES — a message of a sub-channel it never addressed

_Filed: 2026-12-20T13:29:37Z_
_Operation: ChannelFlowCallback | Class: validation_

> _Note: this issue was identified against the code base at commit `473cddbdb026785a735e5cdca914b9b955e89891`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every other operation over a channel's messages in this crate resolves WHICH messages the request is about through `ChannelRecord::message_sub_channel(sub_channel_id, caller)` and then touches only that scope through `message_in` / `message_mut_in` / `remove_message_in`. On an ELASTIC channel, a request that names no `SubChannelId` and whose caller the channel placed in no sub-channel is refused there with the modelled `BadRequestException` carrying `ELASTIC_SUB_CHANNEL_REQUIRED_MESSAGE` ("Elastic channel must specify SubChannelId.").

`ChannelFlowCallback` is the one message operation that does NOT take that path. It calls only the weaker `channel.sub_channel_admission(...)` — which returns `Ok(())` for ANY request that names no sub-channel, elastic channel or not — and then resolves the message with the channel-wide `channel.message(...)` / `channel.message_mut(...)`, and on the deny path removes it with the channel-wide `channel.remove_message(...)`.

The combination is reachable: `SendChannelMessage` stores a PERSISTENT message of an elastic channel with `sub_channel_id = Some(s)` (send_channel_message.rs:389-391, :464) and attaches `flow_processing` whenever the channel carries an associated channel flow (:373-377). A processor's `ChannelFlowCallback` for that `MessageId`, carrying no `SubChannelId`, is then accepted and:

* with `DeleteResource: false`, overwrites `Content`, `Metadata`, `ContentType` and `MessageAttributes` of a message that belongs to a sub-channel the request never addressed; and
* with `DeleteResource: true`, DESTROYS that message (and the `SendChannelMessage` idempotency record naming it) through `remove_message`, the channel-wide removal `remove_message_in` exists precisely to avoid — stored state a later `GetChannelMessage` / `ListChannelMessages` can no longer report.

The same handler answers HTTP 501 when the callback DOES name the sub-channel the message is in (`sub_channel_admission` → `SubChannelsUnserved` → `sub_channels_unserved`), so the explicit, correctly-scoped callback is refused as unimplemented while the unscoped one is accepted and writes across the scope.

The crate already has the check this path skips — `message_sub_channel` plus the `_in` accessors — and six sibling message handlers call it.

## Evidence

Side 1 — the rule the crate states once, and the refusal it owes.

services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/state.rs:1766-1782
```
    /// One function, so every operation over a channel's messages — the send that appends
    /// one, the readers that report them and the writes that edit, redact or delete one —
    /// decides from the same place which messages its request is about.
    pub fn message_sub_channel(
        &self,
        sub_channel_id: Option<&str>,
        caller: &str,
    ) -> Result<Option<String>, MessageScopeRefusal> {
        self.sub_channel_admission(sub_channel_id)
            .map_err(MessageScopeRefusal::from)?;
        if !self.is_elastic() {
            return Ok(None);
        }
        self.member_sub_channel(caller)
            .map(|placed_in| Some(placed_in.to_string()))
            .ok_or(MessageScopeRefusal::SubChannelRequired)
    }
```

services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/state.rs:2963-2966
```
    /// The channel IS elastic and the request names no `SubChannelId`, while the caller's own
    /// membership was placed in no sub-channel: the modelled `BadRequestException` with
    /// [`ELASTIC_SUB_CHANNEL_REQUIRED_MESSAGE`].
    SubChannelRequired,
```

services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/state.rs:1941-1954
```
    /// The message with `message_id`, if the SUB-CHANNEL `sub_channel_id` addresses holds it
    /// ([`Self::message_sub_channel`] resolves what a request addresses).
    ///
    /// A message of another sub-channel is `None` exactly as a message the channel does not
    /// hold is, so an operation addressed to one sub-channel can neither report nor write a
    /// message of another.
    pub fn message_in(
```

services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/state.rs:2029-2034
```
    /// [`Self::remove_message`] for a request addressed to ONE sub-channel
    /// ([`Self::message_sub_channel`] resolves which): a message of any other sub-channel is
    /// not this request's to remove, so the channel is left exactly as it was and the answer
    /// is the one a message the channel does not hold earns.
    pub fn remove_message_in(&mut self, sub_channel_id: Option<&str>, message_id: &str) -> bool {
```

The three sibling WRITES that do take it:

services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/delete_channel_message.rs:226-228, :244
```
        let sub_channel_id = channel
            .message_sub_channel(input.sub_channel_id.as_deref(), &input.chime_bearer)
            .map_err(|refusal| message_scope_refused(refusal, Self::NAME))?;
...
        if !channel.remove_message_in(sub_channel_id.as_deref(), &input.message_id) {
```

services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/redact_channel_message.rs:221-223, :250-251
```
        let sub_channel_id = channel
            .message_sub_channel(input.sub_channel_id.as_deref(), &input.chime_bearer)
            .map_err(|refusal| message_scope_refused(refusal, Self::NAME))?;
...
        let message = channel
            .message_mut_in(sub_channel_id.as_deref(), &input.message_id)
```

services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/update_channel_message.rs:208-210, :222-223
```
        let sub_channel_id = channel
            .message_sub_channel(input.sub_channel_id.as_deref(), &input.chime_bearer)
            .map_err(|refusal| message_scope_refused(refusal, Self::NAME))?;
...
        let message = channel
            .message_mut_in(sub_channel_id.as_deref(), &input.message_id)
```

Side 2 — the callback path, which never resolves a message scope at all:

services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/channel_flow_callback.rs:280-291
```
        // `SubChannelId` addresses a sub-channel of the resolved channel, which only an
        // elastic one has.
        if let Err(refusal) = channel.sub_channel_admission(callback.sub_channel_id.as_deref()) {
            return Err(sub_channel_refused(refusal, Self::NAME));
        }
        let message = channel.message(&callback.message_id).ok_or_else(|| {
```

services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/channel_flow_callback.rs:345-352
```
        if input.delete_resource {
            // The processor DENIED the message, and the service stores a denied message no
            // longer, so the record and the idempotency entry that named it both go.
            channel.remove_message(&callback.message_id);
        } else {
            let message = channel
                .message_mut(&callback.message_id)
                .ok_or_else(|| forbidden(crate::state::ABSENT_MESSAGE_REFUSAL))?;
```

And `sub_channel_admission` admits every request that names no sub-channel, whatever the channel — services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/state.rs:1734-1739:
```
        match (sub_channel_id, self.is_elastic()) {
            // The request names no sub-channel, so it addresses the channel the ARN names.
            (None, _) => Ok(()),
            (Some(_), false) => Err(SubChannelRefusal::NonElasticChannel),
            (Some(_), true) => Err(SubChannelRefusal::SubChannelsUnserved),
        }
```

The reachability of an elastic message under flow processing — services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/send_channel_message.rs:373-377 and :389-391, :464:
```
        let flow_processing = if input.persistence == "PERSISTENT" {
            store.flow_processing_for_channel(&input.channel_arn, now)
        } else {
            None
        };
...
        let sub_channel_id = channel
            .message_sub_channel(input.sub_channel_id.as_deref(), &input.chime_bearer)
            .map_err(|refusal| message_scope_refused(refusal, Self::NAME))?;
...
            sub_channel_id: sub_channel_id.clone(),
```

Test coverage: the rule IS pinned for the other seven operations and explicitly claims to enumerate them all — tests/all/elastic_channel_messages.rs:329-331 ("Every request this slice serves over a channel's messages that names no `SubChannelId`") lists only SendChannelMessage, ListChannelMessages, GetChannelMessage, GetChannelMessageStatus, UpdateChannelMessage, RedactChannelMessage and DeleteChannelMessage (:337-404), and tests/all/elastic_channel_messages.rs:408-414 pins that such a request "is refused with the modelled `BadRequestException` ... and changes nothing: it is never answered with channel-level message state." `ChannelFlowCallback` is absent from that list, and tests/all/channel_flow_processing.rs contains no elastic case at all (grep for `Elastic|SubChannel|sub_channel` in that file: no matches).

## Steps to Reproduce

1. Create an elastic channel: CreateChannel with ElasticChannelConfiguration { MaximumSubChannels: 2, TargetMembershipsPerSubChannel: 2, MinimumMembershipPercentage: 40 }.
2. CreateChannelFlow with one processor and AssociateChannelFlow it with that channel, so every PERSISTENT message to it enters flow processing.
3. CreateChannelMembership for a plain member (not the creator, which moderates and is placed in no sub-channel). Note the SubChannelId the add reports — call it S.
4. As that member, SendChannelMessage a PERSISTENT STANDARD message. The reply carries SubChannelId = S and Status.Value = PENDING.
5. Confirm the crate's scope rule on the same message with a sibling write: DeleteChannelMessage / RedactChannelMessage / UpdateChannelMessage on the same ChannelArn+MessageId made by the CREATOR (placed in no sub-channel, naming no SubChannelId) answers 400 BadRequest "Elastic channel must specify SubChannelId." — and naming SubChannelId=S answers 501 NotImplemented.
6. Now call ChannelFlowCallback with that ChannelArn, a fresh CallbackId, ChannelMessage { MessageId } and NO SubChannelId, DeleteResource: false, Content: "rewritten" — it answers 200 and channel_flow_callback.rs:350-360 rewrites the message that lives in sub-channel S, although the request addressed no sub-channel.
7. Repeat with DeleteResource: true and a fresh CallbackId — it answers 200 and channel_flow_callback.rs:348 removes that message from sub-channel S through the channel-wide remove_message, together with the SendChannelMessage idempotency record naming it. A later GetChannelMessage/ListChannelMessages by the placed member can no longer report it.
8. Call the same ChannelFlowCallback with SubChannelId = S (the sub-channel the message is actually in) — it answers 501 NotImplemented, so the correctly scoped callback is refused while the unscoped one mutated and deleted state.
