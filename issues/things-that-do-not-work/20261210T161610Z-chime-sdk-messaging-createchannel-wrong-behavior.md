Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: c0f14851eb1d0a18f53d5d8197415c46cdfa6abc

# A replayed CreateChannel token carrying a different ElasticChannelConfiguration, ExpirationSettings, MemberArns, ModeratorArns or Tags is answered with the first channel instead of the token conflict the handler's own comment states

_Filed: 2026-12-10T16:16:10Z_
_Operation: CreateChannel | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `c0f14851eb1d0a18f53d5d8197415c46cdfa6abc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`CreateChannel` implements the crate's idempotency-token rule ("the same token carrying a DIFFERENT request is a CONFLICT") with a `same_request` comparison that covers only `Name`, `Mode`, `Privacy`, `Metadata` and `ChannelId`. Five further members a create can carry are never compared: `ElasticChannelConfiguration`, `ExpirationSettings`, `MemberArns`, `ModeratorArns` and `Tags`.

So a replay of a remembered `(AppInstanceArn, ClientRequestToken)` that asks for a materially different channel — an ELASTIC one instead of a standard one, a channel that expires, a channel seeded with members or moderators, a channel with tags — is answered 201 with the FIRST channel's ARN. The caller is told its request succeeded; nothing it asked for exists, no elastic channel was created, no member was seeded, no tag was written, and the conflict the handler's own comment promises is never raised. That is an error turned into a success, and it silently diverges the caller's model of the channel from the stored one: a client that then calls `ListSubChannels` or sends with a `SubChannelId` gets refusals for a channel it believes is elastic.

The handler already has the conflict path and the shared sentence (`crate::state::TOKEN_CONFLICT_MESSAGE`); the defect is that the comparison that reaches it is incomplete, not that the machinery is missing.

## Evidence

The rule the handler states about itself, and the incomplete comparison under it — `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/create_channel.rs:283-310`:
```
        // A replayed @idempotencyToken answers with the result the first request
        // produced, rather than minting a second channel — and the same token carrying a
        // DIFFERENT request is a CONFLICT rather than either of those, which is the same
        // rule `SendChannelMessage` applies to its own token. ...
        if let Some(first) = store.remembered_channel(&idempotency_key).cloned() {
            if let Some(existing) = store.channels.get(&first) {
                let same_request = existing.name == input.name
                    && existing.mode == mode
                    && existing.privacy == privacy
                    && existing.metadata == input.metadata
                    && input
                        .channel_id
                        .as_ref()
                        .is_none_or(|channel_id| *channel_id == existing.channel_id);
                if !same_request {
                    return Err(CreateChannelErrorModeled::ConflictException(ConflictException {
                        code: Some("Conflict".to_string()),
                        message: Some(crate::state::TOKEN_CONFLICT_MESSAGE.to_string()),
                    })
                    .into());
                }
            }
            return Ok(CreateChannelOutput {
                channel_arn: Some(first),
            });
        }
```
The members it never compares are all stored on the record this very handler builds a few lines later — `create_channel.rs:432-433` (`elastic_channel_configuration: input.elastic_channel_configuration,` / `expiration_settings: input.expiration_settings,`), `:379-417` (the `MemberArns` / `ModeratorArns` seeding loops) and `:469-477` (the `Tags` write into the shared directory) — so each of them demonstrably changes what the request would have produced.

The crate's single statement of the rule — `src/state.rs` (`TOKEN_CONFLICT_MESSAGE`): "One token stands for one request: replaying it answers with the resource the first request produced, and reusing it for another request is a conflict rather than a second resource."

Test coverage: `grep -rn 'ClientRequestToken' tests/all/` exercises replays of identical requests only; no test carries a second `CreateChannel` with the same token and a different `ElasticChannelConfiguration`, `ExpirationSettings`, `MemberArns`, `ModeratorArns` or `Tags`, so nothing pins the silent 201.

## Steps to Reproduce

1. CreateAppInstance ai1; create AppInstanceUser alice.
2. As alice, POST /channels with {"AppInstanceArn": ai1, "Name": "team", "ClientRequestToken": "tok-1"} — 201 with ChannelArn C (a standard channel, no members beyond alice, no tags).
3. As alice, POST /channels again with the SAME "ClientRequestToken": "tok-1" and the same Name/Mode/Privacy/Metadata, but adding {"ElasticChannelConfiguration": {"MaximumSubChannels": 2, "TargetMembershipsPerSubChannel": 2, "MinimumMembershipPercentage": 50}, "MemberArns": [bob], "Tags": [{"Key":"k","Value":"v"}]}.
4. Observe 201 with ChannelArn C and no error.
5. GET /channels/C — no ElasticChannelConfiguration; GET /channels/C/memberships — bob is absent; GET /tags?arn=C — empty. GET /channels/C/subchannels is refused, because the channel the caller was told it created is not elastic.
6. Expected per the handler's own rule: 409 ConflictException with 'The provided ClientRequestToken is already associated with an existing resource.', as it already answers for a replay that changes Name/Mode/Privacy/Metadata/ChannelId.
