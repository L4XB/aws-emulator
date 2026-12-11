Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.mediapackagev2#mediapackagev2
Issue-Commit: 398fa42ad6cfa02175606dc7e05ecaed9752a3d2

# tag_fingerprint flattens the tag map into one unescaped field, so two different tag maps share a create fingerprint (and an ETag)

_Filed: 2026-12-11T06:58:40Z_
_Operation: CreateChannelGroup | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `398fa42ad6cfa02175606dc7e05ecaed9752a3d2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::tag_fingerprint` renders a whole `TagMap` into a SINGLE string field by joining `"{key}={value}"` pairs with U+001F, and that single field is then fed to `field_digest` as one element. `TagKey` and `TagValue` are unconstrained strings in this model (no `@pattern`, no `@length`), so both `=` and U+001F are characters a request may legitimately carry in a key or a value — and the crate's own tag-bounds rule only limits LENGTH, never the character set. The rendering is therefore ambiguous: distinct tag maps collapse onto the same digest input.

Two concrete collisions:

1. `{"a": "b=c"}` and `{"a=b": "c"}` both render to `a=b=c`.
2. `{"a": "b\u{1f}c=d"}` (one entry) and `{"a": "b", "c": "d"}` (two entries) both render to `a=b\u{1f}c=d`.

This field is exactly what makes the digest meaningful, and the crate says so: `field_digest`'s own comment is "Length-prefixed, so [\"a\", \"bc\"] and [\"ab\", \"c\"] cannot hash alike" and its doc says "The length prefix is what makes two different field sequences unable to collide". Flattening the map into one field defeats that guarantee for the only member of this model whose characters are unconstrained — every OTHER flattening in the crate is over values the model's own `@pattern` keeps the separator out of (`origin_endpoint_etag`'s `manifest_names` joins `ManifestName`, `^[a-zA-Z0-9-]+$`, with U+001F; `list_harvest_jobs::page_key` joins `ResourceName`, `^[a-zA-Z0-9_-]+$`).

Two observable consequences:

* **Idempotency**: all four creates build their `ClientToken` fingerprint through `tag_fingerprint` (`create_channel_group.rs:251`, `create_channel.rs:438`, `create_origin_endpoint.rs:567`, `create_harvest_job.rs:485`). A repeat under a token already spent, differing ONLY in the tags in one of the ways above, hashes to the same fingerprint, so `match_client_token` answers `TokenMatch::Replay` and the handler returns 200 with the FIRST request's tags instead of the modelled `ConflictException` / `IDEMPOTENT_PARAMETER_MISMATCH`. The caller is told its create succeeded with tags it never asked for.
* **ETag / ModifiedAt**: `scrubbed_fingerprint` (state.rs:1114) is the record's `configuration_fingerprint`, and it prefixes the record's `Debug` with `tag_fingerprint(tags)`. A `TagResource` that genuinely changes a resource's tags from case 2's one-entry map to its two-entry map leaves the fingerprint byte-identical, so `commit_if_changed` commits nothing: the version does not bump, the entity tag is not rotated and `ModifiedAt` does not move, although `ListTagsForResource` now reports different tags. A conditional writer holding the old ETag is then not told the resource moved under it.

## Evidence

The ambiguous rendering — `crate/src/state.rs:3282-3288`:
```rust
pub fn tag_fingerprint(tags: &HashMap<String, String>) -> String {
    tag_entries_in_canonical_order(tags)
        .iter()
        .map(|(key, value)| format!("{key}={value}"))
        .collect::<Vec<_>>()
        .join("\u{1f}")
}
```

The guarantee it defeats — `services/service-com-amazonaws-mediapackagev2-mediapackagev2/src/state.rs:3247-3255`:
```
/// [`request_fingerprint`] a create's idempotency fingerprint. The length prefix is what
/// makes two different field sequences unable to collide, so what the digest means is
/// decided entirely by which fields the caller passes.
fn field_digest(fields: &[String]) -> [u8; 32] {
    ...
        // Length-prefixed, so ["a", "bc"] and ["ab", "c"] cannot hash alike.
```
and `state.rs:3340-3342`:
```
/// Two requests share a fingerprint exactly when they ask for the same resource with the
/// same configuration, which is what distinguishes an SDK's retry of one create from a
/// second, different create sent under the same token.
```

The characters are unconstrained by the model — `smithy_query(query="shape", shape="TagKey,TagValue")`:
```json
"TagKey": {"shape_id": "com.amazonaws.mediapackagev2#TagKey", "type": "string"},
"TagValue": {"shape_id": "com.amazonaws.mediapackagev2#TagValue", "type": "string"}
```
and the crate's only tag-content rules are the two LENGTH bounds plus the `aws:` prefix (`state.rs:538-567` `over_long_tag_key_rejection` / `over_long_tag_value_rejection`, `state.rs:638` `is_reserved_tag_key`) — nothing excludes `=` or U+001F.

The create that consumes it — `src/ops/create_channel_group.rs:248-252`:
```rust
        let fingerprint = crate::state::request_fingerprint(&[
            input.channel_group_name.clone(),
            format!("{:?}", input.description),
            crate::state::tag_fingerprint(&tags),
        ]);
```
and the decision it drives, `create_channel_group.rs:273-284`:
```rust
            crate::state::TokenMatch::Replay(name) => { ... return Ok(group_output(replayed)); }
            crate::state::TokenMatch::Mismatch => {
                return Err(CreateChannelGroupErrorModeled::ConflictException(
                    crate::state::idempotent_parameter_mismatch(),
```

The commit path — `state.rs:1110-1115`:
```rust
fn scrubbed_fingerprint(
    scrubbed: &impl ::std::fmt::Debug,
    tags: &HashMap<String, String>,
) -> String {
    format!("{}\u{1f}{scrubbed:?}", tag_fingerprint(tags))
}
```
read by `commit_if_changed` (`state.rs:1096-1100`), which `with_tags_mut` calls for every tag write (`state.rs:878-880`, `887-889`, `902-904`, `921-923`).

Contrast with the crate's own separator-safe joins: `state.rs:4318` `let manifest_names = |names: Vec<&str>| names.join("\u{1f}");` over `ManifestName` (`^[a-zA-Z0-9-]+$`), and `src/ops/list_harvest_jobs.rs:309-318` whose comment states the reason — "The unit separator cannot appear in any of the three (`ResourceName` is `^[a-zA-Z0-9_-]+$`), so the joined key orders exactly as the triple does." No such argument holds for `TagKey`/`TagValue`.

Test coverage: no test in the crate exercises a tag key or value containing `=` or U+001F — `grep -n 'u\{1f\}|tag_fingerprint'` over `src/state/tests.rs` and `tests/all/*` (including `resource_tags.rs`, `resource_tagging.rs`, `reserved_tag_keys.rs`, `tag_key_character_bound.rs`, `create_idempotency_optional_members.rs`, `no_op_write_commits_nothing.rs`) returns no match, so nothing pins the current rendering.

## Steps to Reproduce

1. `CreateChannelGroup` with `ChannelGroupName="g"`, header `x-amzn-client-token: T`, body `{"tags": {"a": "b=c"}}` — the group is created; its stored fingerprint digests the field `a=b=c`.
2. Repeat `CreateChannelGroup` with `ChannelGroupName="g"`, the SAME `x-amzn-client-token: T`, but body `{"tags": {"a=b": "c"}}` — a different tag map.
3. Observe HTTP 200 replaying the first group (Tags `{"a": "b=c"}`) instead of the modelled 409 `ConflictException` / `IDEMPOTENT_PARAMETER_MISMATCH`, because `tag_fingerprint` rendered both maps as the single field `a=b=c` (state.rs:3285).
4. For the ETag symptom: create a channel group with `{"tags": {"a": "b\u{1f}c=d"}}`, read its `ETag` and `ModifiedAt` with `GetChannelGroup`.
5. `TagResource` on that group's ARN with `{"tags": {"a": "b", "c": "d"}}`.
6. `ListTagsForResource` shows the new two-entry map, but `GetChannelGroup` reports the SAME `ETag` and `ModifiedAt` as in step 4 — `commit_if_changed` saw an unchanged `configuration_fingerprint` because both maps render to `a=b\u{1f}c=d`.
