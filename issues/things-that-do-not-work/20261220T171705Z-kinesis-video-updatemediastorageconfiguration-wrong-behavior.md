Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.kinesisvideo#KinesisVideo_20170930
Issue-Commit: d97c545d0560bab5e1195e4e9486afa5adda4ba2

# UpdateMediaStorageConfiguration re-mints the channel Version even when the call wrote nothing

_Filed: 2026-12-20T17:17:05Z_
_Operation: UpdateMediaStorageConfiguration | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `d97c545d0560bab5e1195e4e9486afa5adda4ba2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`remint_channel_version` is documented as the channel twin of `remint_stream_version` — "the channel record's `Version` carries the same rule" — and that rule is that a call which asked for the state the record already held wrote nothing and does not ask for a re-mint, each writer deciding whether it wrote. `UpdateMediaStorageConfiguration` writes the submitted status and mapped ARN over the stored ones and then re-mints unconditionally. A request whose `MediaStorageConfiguration.Status` is `DISABLED` against a channel whose configuration is already `DISABLED` (the state every freshly created channel is in — "a create associates no stream with it") writes `DISABLED` over `DISABLED` and `None` over `None`: nothing in the record changes, and unlike `UpdateSignalingChannel` this handler moves no status either. The channel's `Version` is re-minted anyway, so a `CurrentVersion` the caller read before that no-op call is refused `VersionMismatchException` by the next `UpdateSignalingChannel` or `DeleteSignalingChannel`.

## Evidence

The rule and its channel twin — services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/src/state.rs:1260-1263 and 1277-1279:
```
/// A call that wrote NOTHING — one asking for the state the record already held — is
/// not such a write and does not ask for a re-mint: it would otherwise invalidate a
/// caller's `CurrentVersion` over a call that changed nothing, so each writer decides
/// whether it wrote before calling here ([`merge_tags`], [`remove_tags`]).
```
```
/// [`Self::remint_stream_version`] for the signaling-channel index: the channel
/// record's `Version` carries the same rule, and is what `CurrentVersion` on the
/// channel mutations is compared against.
```
The handler — src/ops/update_media_storage_configuration.rs:339-344:
```
        channel.media_storage_status = input.media_storage_configuration.status;
        channel.media_storage_stream_arn = mapped_stream_arn;

        // The record changed, so its optimistic-concurrency token is re-minted: a
        // `CurrentVersion` read before this write is a stale read from here on.
        store.remint_channel_version(&region, &channel_name);
```
The sibling channel writer that DOES decide (through the shared tag helpers) — src/ops/tag_resource.rs:211-223:
```
        let wrote = crate::state::merge_tags(
            stored,
            input.tags.into_iter().map(|tag| (tag.key, tag.value)),
        );
        ...
        if wrote {
            store.remint_resource_version(&region, input.resource_arn.as_str());
        }
```
Coverage of the rule on the channel record for tagging writers: tests/all/tag_write_no_op_version.rs:64-71 (Kind::Channel rows, "guarded by `UpdateSignalingChannel`"). Nothing pins it for this writer.

## Steps to Reproduce

1. CreateSignalingChannel and wait for the channel to reach ACTIVE; its media storage is DISABLED with no StreamARN.
2. DescribeSignalingChannel and record ChannelInfo.Version as V1.
3. Call UpdateMediaStorageConfiguration with MediaStorageConfiguration.Status = DISABLED (no StreamARN) — the state the channel is already in.
4. DescribeSignalingChannel: Version is a fresh token, not V1.
5. Call UpdateSignalingChannel with CurrentVersion = V1: refused VersionMismatchException after a call that changed nothing.
