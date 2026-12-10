Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.kinesisvideo#KinesisVideo_20170930
Issue-Commit: 14d53a23dd3aaa299b7178fd5a699f804b4b37d3

# TagStream writes the stored record but skips the Version re-mint every other write of that record applies

_Filed: 2026-12-10T12:07:07Z_
_Operation: TagStream | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `14d53a23dd3aaa299b7178fd5a699f804b4b37d3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate's rule for a record's `Version` token is stated twice in its own code and once in its own test suite: an operation that WRITES a stored record re-mints that record's `Version`, so a token read before the write no longer satisfies a later `CurrentVersion` guard. The five stream-record writers that carry no `CurrentVersion` input at all — `UpdateNotificationConfiguration`, `UpdateImageGenerationConfiguration`, `StartEdgeConfigurationUpdate`, plus the channel-side `UpdateMediaStorageConfiguration` — all call the shared helper (`state::remint_stream_version` / `state::remint_channel_version`) right after the write, under the comment "The record changed, so its optimistic-concurrency token is re-minted".

`TagStream` writes the same stored record (it inserts into `stream.tags`, a field of `state::Stream`) and then deliberately skips the helper. The reason its comment gives — that tags are not part of the `CurrentVersion` metadata exchange — does not distinguish it from the three sibling stream writers above, none of which models `CurrentVersion` either and all of which re-mint. The result is that a caller who tags a stream and then calls `UpdateStream`/`UpdateDataRetention`/`UpdateStreamStorageConfiguration` quoting the version it read BEFORE the tag write is served, while the identical sequence through any sibling configuration write is refused `VersionMismatchException`. One mutation class of the same record therefore answers the optimistic-concurrency guard differently from every other.

The same skipped re-mint is in the three sibling tagging writers of this crate (`UntagStream` at untag_stream.rs:184-186, `TagResource` at tag_resource.rs:209, `UntagResource` at untag_resource.rs:180-182), so the fix belongs on all four tag-map writers, not on `TagStream` alone.

## Evidence

The crate's rule, stated by its own test:
- tests/all/stream_configuration.rs:2226 — "/// RULE: an operation that WRITES a stored record re-mints that record's `Version`, the opaque optimistic-concurrency token every `CurrentVersion`-guarded mutation is compared against (\"When you update a stream, Kinesis Video Streams assigns a new version number\"), so the token a caller read before the write no longer satisfies that guard."

Sibling writers that carry no `CurrentVersion` input and still re-mint:
- src/ops/update_notification_configuration.rs:222-224 — "// The record changed, so its optimistic-concurrency token is re-minted: a // `CurrentVersion` read before this write is a stale read from here on." followed by `store.remint_stream_version(&region, &stream_name);`
- src/ops/update_image_generation_configuration.rs:228-230 — same comment and `store.remint_stream_version(&region, &stream_name);`
- src/ops/start_edge_configuration_update.rs:307-309 — "// The record changed, so its optimistic-concurrency token is re-minted: a // `CurrentVersion` read before this write is a stale read from here on." + `store.remint_stream_version(&region, &stream_name);`
- src/ops/update_media_storage_configuration.rs:342-344 — same comment + `store.remint_channel_version(&region, &channel_name);`

The handler that skips it, after writing the same record:
- src/ops/tag_stream.rs:216-224 —
  "        for (key, value) in input.tags {\n            stream.tags.insert(key, value);\n        }\n\n        // `Version` is the stream's optimistic-concurrency token for the metadata\n        // `UpdateStream`/`UpdateDataRetention` exchange, which is what the model ties\n        // it to (`CurrentVersion`); tags are not part of that metadata, so tagging\n        // leaves the version alone.\n        Ok(TagStreamOutput {})"

The helper both sides could call is already in this crate:
- src/state.rs:1151-1156 — `pub fn remint_stream_version(&mut self, region: &str, stream_name: &str)`, documented "Stated once, so every writer of a stream's stored configuration re-mints the one way."

Test coverage: tests/all/stream_configuration.rs:2237 `a_configuration_write_remints_the_stream_record_s_version` pins the re-mint for the configuration writers; tests/all/stream_tags.rs contains no assertion about `Version` at all (grep for `Version` in that file returns no matches), so no existing test pins the tagging surface's current behaviour.

## Steps to Reproduce

1. CreateStream `demo` and poll DescribeStream until Status is ACTIVE; note the projected `Version` as V1.
2. POST /tagStream with {"StreamName":"demo","Tags":{"owner":"team"}} — 200, and ListTagsForStream shows the tag was stored.
3. DescribeStream again: `Version` is still V1 (the stored record changed but the token did not).
4. POST /updateStream with {"StreamName":"demo","CurrentVersion":"V1","DeviceName":"cam"} — served 200, although the record was written after V1 was read.
5. Contrast: repeat from step 1 with a fresh stream, but instead of /tagStream call /updateNotificationConfiguration (a sibling write that also models no CurrentVersion). DescribeStream now reports a re-minted token, and /updateStream quoting V1 is refused 400 VersionMismatchException.
