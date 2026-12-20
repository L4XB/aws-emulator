Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.kinesisvideo#KinesisVideo_20170930
Issue-Commit: d97c545d0560bab5e1195e4e9486afa5adda4ba2

# UpdateImageGenerationConfiguration re-mints the stream Version even when the call wrote nothing

_Filed: 2026-12-20T17:17:05Z_
_Operation: UpdateImageGenerationConfiguration | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `d97c545d0560bab5e1195e4e9486afa5adda4ba2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Same skip as on the notification writer, in this handler's own code. `remint_stream_version`'s documented rule is that a call asking for the state the record already held wrote nothing and does not ask for a re-mint, "so each writer decides whether it wrote before calling here"; `TagStream`/`UntagStream` gate on `wrote` and `DeleteEdgeConfiguration` gates on `started`. `UpdateImageGenerationConfiguration` assigns the mapped structure over the stored one and then re-mints unconditionally, under a comment asserting "The record changed". For a request carrying NO `ImageGenerationConfiguration` against a stream that carries none, `None` is written over `None` and nothing in the record changes — the operation moves no status either — yet the stream's `Version` is re-minted, so a `CurrentVersion` read before the call is answered `VersionMismatchException` by the next `CurrentVersion`-guarded mutation.

## Evidence

The rule — services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/src/state.rs:1260-1263:
```
/// A call that wrote NOTHING — one asking for the state the record already held — is
/// not such a write and does not ask for a re-mint: it would otherwise invalidate a
/// caller's `CurrentVersion` over a call that changed nothing, so each writer decides
/// whether it wrote before calling here ([`merge_tags`], [`remove_tags`]).
```
The handler — src/ops/update_image_generation_configuration.rs:223-230:
```
        let stream_name = stream.stream_name.clone();
        stream.image_generation_configuration = input
            .image_generation_configuration
            .map(crate::state::stored_image_generation_configuration);

        // The record changed, so its optimistic-concurrency token is re-minted: a
        // `CurrentVersion` read before this write is a stale read from here on.
        store.remint_stream_version(&region, &stream_name);
```
The sibling that decides — src/ops/untag_stream.rs:186-197:
```
        let wrote = crate::state::remove_tags(
            &mut stream.tags,
            input.tag_key_list.iter().map(String::as_str),
        );
        ...
        if wrote {
            store.remint_stream_version(&region, &stream_name);
        }
```
Coverage of the rule for the writers that apply it: tests/all/tag_write_no_op_version.rs:6-10. Nothing pins it for this writer.

## Steps to Reproduce

1. CreateStream a stream with DataRetentionInHours > 0 and wait for ACTIVE.
2. DescribeStream and record StreamInfo.Version as V1.
3. Call UpdateImageGenerationConfiguration naming only the stream, with no ImageGenerationConfiguration member, on a stream that has none configured.
4. DescribeStream: Version is a fresh token, not V1.
5. Call UpdateStream (or UpdateDataRetention) with CurrentVersion = V1: refused VersionMismatchException after a call that changed nothing.
