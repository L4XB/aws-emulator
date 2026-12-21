Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: e180db0f6c983ad3cb56e8817ee578318d3c838a

# A replayed SendChannelMessage token is answered only after the channel gates, so an honest retry by a since-banned sender (or with a since-removed Target) is refused instead of answering with the message the first send appended

_Filed: 2026-12-21T04:51:12Z_
_Operation: SendChannelMessage | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `e180db0f6c983ad3cb56e8817ee578318d3c838a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`SendChannelMessage` reads its `@idempotencyToken` ledger LAST — after the channel-write gate, after the sub-channel scope resolution and after the `Target`-membership check — so the answer a replay gets depends on the channel AS IT STANDS NOW rather than on the request the token was first carried on.

Consequences, all on a token the store already holds a message for:

* a sender since BANNED from the channel (or whose membership was removed) is refused 403 by `channel.message_write_refusal(...)` at line 398, although the message its first send appended is still in the channel and `GetChannelMessage` still reports it;
* a send whose `Target` member has since left the channel (removed, or banned out by `ChannelRecord::ban_out`) is refused 400 "Target must be a member of the channel." by `channel.message_target_refusal(...)` at line 407;
* on an ELASTIC channel, a sender whose membership was removed is refused by `message_sub_channel(...)` at line 389 with the sub-channel-required refusal, even though the remembered record already carries the sub-channel the first send placed the message in (the replay branch reads it back at line 442).

Every other token-bearing operation in this same crate answers the replay FIRST, and two of them say in so many words that the replay must not depend on a fact that may have changed since. `SendChannelMessage` is the outlier, and its own comment at line 411 states the rule it then cannot keep.

The fix is an ORDERING one: read `channel.message_idempotency` immediately after `resolve_channel_mut` and before the three gates. Nothing else changes — a FIRST send still passes every gate, and a token carrying a DIFFERENT request is still the fingerprint conflict, so neither the `Target`-must-be-a-member rule nor the reused-token conflict rule is weakened.

## Evidence

THIS handler, gates before the ledger — `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/send_channel_message.rs:389-413`:
```
        let sub_channel_id = channel
            .message_sub_channel(input.sub_channel_id.as_deref(), &input.chime_bearer)
            .map_err(|refusal| message_scope_refused(refusal, Self::NAME))?;
...
        if let Some(refusal) = channel.message_write_refusal(&input.chime_bearer) {
            return Err(forbidden(refusal));
        }
...
        if let Some(refusal) = channel.message_target_refusal(input.target.as_deref()) {
            return Err(bad_request(refusal.to_string()));
        }

        // A replayed @idempotencyToken answers with the message the first send appended,
        // rather than appending a second copy of it.
        if let Some(remembered) = channel.message_idempotency.get(&input.client_request_token) {
```
The refusal those gates raise, from this crate's own state module — `src/state.rs:2256-2262`:
```
    pub fn message_write_refusal(&self, caller: &str) -> Option<&'static str> {
        if self.is_banned(caller) {
            return Some(BANNED_MESSAGE);
        }
```
and `src/state.rs:2228-2239` (`message_target_refusal`, which measures `self.is_member(member_arn)` — "the same set its readers report, and one a BAN takes the banned identity out of").

SIBLING 1 — `src/ops/create_channel_flow.rs:237-252`, which states the ordering rule and obeys it:
```
        // A replayed `@idempotencyToken` answers with the result the first request
        // produced, and the same token carrying a DIFFERENT request is a CONFLICT rather
        // than either of those — the rule `CreateChannel` and `SendChannelMessage` apply to
        // their own tokens. Both are answered BEFORE any processor is resolved: what the
        // token stands for is a fact this store already holds, so the answer must not depend
        // on a processor's Lambda still being resolvable (nor pay a round trip per processor
        // to say what was already decided).
...
        if let Some(remembered) = state.lock().remembered_channel_flow(&idempotency_key) {
```

SIBLING 2 — `src/ops/create_channel.rs:338-345`:
```
        // A replayed @idempotencyToken answers with the result the first request
        // produced, rather than minting a second channel ... The
        // comparison is against the REQUEST the token was first carried on, not against
        // the channel as it stands now: a token whose channel was since deleted or updated
        // is still answered with the ARN it first returned.
        if let Some(remembered) = store.remembered_channel(&idempotency_key) {
```

SIBLING 3 — `src/ops/channel_flow_callback.rs:266-279` reads its `CallbackId` ledger BEFORE the channel is even resolved:
```
        let ledger_key = (input.channel_arn.clone(), input.callback_id.clone());
        if let Some(remembered) = store.remembered_channel_flow_callback(&ledger_key) {
...
        let channel = store
            .resolve_channel_mut(&input.channel_arn)
```

The crate's own TEST states the rule as a cross-handler one — `tests/all/idempotency_token_requests.rs:1101-1108`:
```
/// RULE: a token stands for the REQUEST it was first carried on, not for the resource as it
/// stands now — so what a later presentation of a remembered `CreateChannelFlow` token is
/// answered with does not depend on the stored flow's present content: a replay of that
/// request still answers with the ARN it first returned ...
/// The rows span what can happen to the flow in between: nothing, an update that moves the
/// stored flow onto the OTHER request's `Name` and `Processors`, and a delete that removes it.
```
Test coverage today: `tests/all/idempotency_token_requests.rs::a_send_channel_message_token_carrying_a_different_message_conflicts` (line 658) and `::a_send_channel_message_token_reads_a_map_by_value_and_a_list_by_order` (line 881) exercise the send token only while the sender's standing and the target's membership are unchanged, so no existing test pins the refusals above; `::a_channel_flow_token_answers_from_the_first_request_whatever_becomes_of_the_flow` (line 1114) pins the opposite ordering for `CreateChannelFlow`.

## Steps to Reproduce

1. CreateChannel under a served AppInstanceArn as CREATOR (Mode UNRESTRICTED, Privacy PUBLIC).
2. CreateChannelMembership adding a registered identity M (Type DEFAULT).
3. SendChannelMessage as M with ClientRequestToken "t1", Content "hi", Type STANDARD, Persistence PERSISTENT -> 201, note the returned MessageId m1.
4. CreateChannelBan on M as CREATOR (or DeleteChannelMembership of M) -> 201/204.
5. GetChannelMessage m1 as CREATOR -> 200: the message the first send appended is still in the channel.
6. Replay the byte-identical SendChannelMessage from step 3 as M, same ClientRequestToken "t1".
7. Observed: 403 ForbiddenException, Message "App instance user is banned from Channel." (src/state.rs:2257-2259, reached from send_channel_message.rs:398) — the remembered record at send_channel_message.rs:413 is never consulted.
8. Expected, per the crate's own token rule (create_channel.rs:341-344, create_channel_flow.rs:240-244, idempotency_token_requests.rs:1101-1105): the replay is answered with MessageId m1 and its stored Status/SubChannelId, and still appends nothing.
9. Target variant: with members A and B, SendChannelMessage as A with Target [{"MemberArn": B}] and token "t2" -> 201 m2; DeleteChannelMembership of B; replay the identical send with token "t2" -> observed 400 BadRequestException "Target must be a member of the channel." (send_channel_message.rs:407-409) instead of the remembered m2.
