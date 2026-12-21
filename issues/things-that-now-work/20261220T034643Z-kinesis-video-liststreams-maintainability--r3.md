Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.kinesisvideo#KinesisVideo_20170930
Issue-Commit: 4a80b3fafa882fd2c63e7bbf6380efe4e0ec224b

# The page-bound computation is written out three times across this crate's listings instead of once beside the shared page-token codec

_Filed: 2026-12-20T03:46:43Z_
_Operation: ListStreams | Class: maintainability_

> _Note: this issue was identified against the code base at commit `4a80b3fafa882fd2c63e7bbf6380efe4e0ec224b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Three of this crate's listings each spell out the same page-bound rule — "take `MaxResults`, or this listing's documented default, as a `usize`, floored at 1" — in identical code, differing only in the constant. The crate already states the opposite principle for the other half of a listing's pagination: the `NextToken` codec is ONE shared type parameterised by the only thing that differs per listing. The page bound was not given the same treatment, so the three copies can drift (e.g. one gaining a clamp the others do not, as `DescribeMappedResourceConfiguration` already uses a different form). Extracting one helper taking `(max_results, default)` leaves every response and every existing test unchanged.

## Evidence

Copy 1 — `services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/src/ops/list_streams.rs:158-161`:
```rust
        // `MaxResults` is the page bound; absent, the documented default applies.
        let page_size = usize::try_from(input.max_results.unwrap_or(DEFAULT_PAGE_SIZE))
            .unwrap_or(1)
            .max(1);
```
Copy 2 — `src/ops/list_signaling_channels.rs:166-169`:
```rust
        // `MaxResults` is the page bound; absent, the documented default applies.
        let page_size = usize::try_from(input.max_results.unwrap_or(DEFAULT_PAGE_SIZE))
            .unwrap_or(1)
            .max(1);
```
Copy 3 — `src/ops/list_edge_agent_configurations.rs:167-170`:
```rust
        // `MaxResults` is the page bound; absent, the documented default applies.
        let page_size = usize::try_from(input.max_results.unwrap_or(DEFAULT_PAGE_SIZE))
            .unwrap_or(1)
            .max(1);
```
A fourth, already-divergent form — `src/ops/describe_mapped_resource_configuration.rs:172-176`:
```rust
        let page_size = input
            .max_results
            .and_then(|limit| usize::try_from(limit).ok())
            .unwrap_or(MAX_PAGE_SIZE)
            .clamp(1, MAX_PAGE_SIZE);
```
The principle the crate states for the other half of the same pagination — `src/state/page_token.rs:12-16`:
```text
//! The marker is what makes a token verifiable: … and the marker is DISTINCT per listing, so a token one
//! listing minted is not a resume point for another. That distinction is the only thing
//! that differs between the listings, so it is this type's one parameter rather than a
//! reason for each listing to spell the codec out again.
```

Tests that pin the behaviour a shared helper must preserve: `tests/all/stream_lifecycle.rs:643` ("`MaxResults` is a real page bound: draining the pages yields every stream exactly…") and `tests/all/stream_lifecycle.rs:733` (a `MaxResults` outside the modeled range is refused rather than clamped); `tests/all/signaling_channel_lifecycle.rs:3685` ("a listing bounds a request that names no `MaxResults` by the default documented on THAT operation's own `MaxResults` member"); `tests/all/stream_configuration.rs:3532`-`3554` (the edge-agent listing's documented default of 5).

## Steps to Reproduce

1. Open src/ops/list_streams.rs, src/ops/list_signaling_channels.rs and src/ops/list_edge_agent_configurations.rs
2. Compare the `page_size` binding and its comment in each: the three spans are character-identical apart from the per-listing DEFAULT_PAGE_SIZE constant
3. Compare with src/state/page_token.rs, where the per-listing difference in the token codec is carried as one parameter of one shared type
