Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.kinesisvideo#KinesisVideo_20170930
Issue-Commit: d97c545d0560bab5e1195e4e9486afa5adda4ba2

# UpdateNotificationConfiguration re-mints the stream Version even when the call wrote nothing

_Filed: 2026-12-20T17:17:05Z_
_Operation: UpdateNotificationConfiguration | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `d97c545d0560bab5e1195e4e9486afa5adda4ba2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::ComAmazonawsKinesisvideoKinesisvideo20170930State::remint_stream_version` states the crate's rule for the optimistic-concurrency token: a call that asked for the state the record already held wrote nothing and must NOT ask for a re-mint, because that would invalidate a caller's `CurrentVersion` over a call that changed nothing — "each writer decides whether it wrote before calling here". Two writers in this crate do decide (`TagStream`/`UntagStream`/`TagResource`/`UntagResource` on `wrote`, and `DeleteEdgeConfiguration` on `started`, which is not a tagging writer at all). `UpdateNotificationConfiguration` does not: it assigns the submitted structure over the stored one and then re-mints unconditionally, under a comment asserting "The record changed" — which is false for the two no-op forms this operation admits: a request carrying NO `NotificationConfiguration` against a stream that carries none (`None` written over `None`), and a request restating the identical structure the stream already holds. The stream's `Version` is re-minted anyway, so a `CurrentVersion` the caller read before that no-op call is answered `VersionMismatchException` by the next `UpdateStream` / `UpdateDataRetention` / `DeleteStream`. Unlike `UpdateStream` and `UpdateStreamStorageConfiguration`, this operation moves no status either, so the record really is byte-for-byte unchanged.

## Evidence

The rule, in this crate's own state module — services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/src/state.rs:1260-1263:
```
/// A call that wrote NOTHING — one asking for the state the record already held — is
/// not such a write and does not ask for a re-mint: it would otherwise invalidate a
/// caller's `CurrentVersion` over a call that changed nothing, so each writer decides
/// whether it wrote before calling here ([`merge_tags`], [`remove_tags`]).
```
The handler that skips it — src/ops/update_notification_configuration.rs:219-224:
```
        let stream_name = stream.stream_name.clone();
        stream.notification_configuration = input.notification_configuration;

        // The record changed, so its optimistic-concurrency token is re-minted: a
        // `CurrentVersion` read before this write is a stale read from here on.
        store.remint_stream_version(&region, &stream_name);
```
Siblings in the same crate that DO decide — src/ops/tag_stream.rs:214-222:
```
        let wrote = crate::state::merge_tags(&mut stream.tags, input.tags);
        ...
        if wrote {
            store.remint_stream_version(&region, &stream_name);
        }
```
and src/ops/delete_edge_configuration.rs:221-226:
```
        // The record changed, so its optimistic-concurrency token is re-minted: a
        // `CurrentVersion` read before this write is a stale read from here on. A repeated
        // delete wrote nothing, so it leaves the token as it was.
        if started {
            store.remint_stream_version(&region, &stream_name);
        }
```
Test coverage of the rule for the writers that apply it: tests/all/tag_write_no_op_version.rs:6-10 — "RULE: a record's `Version` is re-minted only by a call that CHANGED the stored record … writes nothing and leaves the token exactly as it was, and the token a caller read before that call still satisfies every `CurrentVersion`-guarded mutation of the record." No test covers the configuration writers on that boundary.

## Steps to Reproduce

1. CreateStream a stream with DataRetentionInHours > 0 and wait for it to reach ACTIVE.
2. DescribeStream and record StreamInfo.Version as V1.
3. Call UpdateNotificationConfiguration naming only the stream (no NotificationConfiguration member) — the stream carries none, so nothing in the record changes.
4. DescribeStream again: Version is a fresh token, not V1.
5. Call UpdateStream with CurrentVersion = V1: it is refused VersionMismatchException, although the only intervening call wrote nothing — the outcome state.rs:1260-1263 says must not happen.
