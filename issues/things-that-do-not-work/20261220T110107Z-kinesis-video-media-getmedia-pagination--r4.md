Issue-Severity: MEDIUM
Issue-Gap-Class: pagination
Issue-Finder-Service: com.amazonaws.kinesisvideomedia#AWSAcuityInletService
Issue-Commit: e4a74189e85fc491e71f56e9214a391e6bd102cc

# A served GetMedia can hand back a continuation token minted by an earlier call, so a token the client just received can be seconds from expiry

_Filed: 2026-12-20T11:01:07Z_
_Operation: GetMedia | Class: pagination_

> _Note: this issue was identified against the code base at commit `e4a74189e85fc491e71f56e9214a391e6bd102cc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`GetMedia` mints one continuation token per emitted chunk through `ComAmazonawsKinesisvideomediaAwsacuityinletserviceState::record_continuation`, which delegates to `MediaStream::cursor_at(index, now)`. That function does NOT mint a token at `now` when a cursor already names the same log position and is still inside its own window: it returns the text of the cursor minted by the EARLIER call. Because a continuation token's window runs from the instant it states it was minted (`MintedCursor::is_live_at`), the token the second call hands back can have almost none of `CONTINUATION_TOKEN_LIFETIME` left — up to the whole lifetime minus one millisecond has already elapsed.

The handler states the opposite rule about the clock it reads: the comment over `let now = SystemTime::now()` says `now` "is the instant every token this session hands out is minted at". For a read that resolves to a position an earlier read already minted a cursor at, that is false — the token handed out states the EARLIER instant, and nothing in the response tells the client how much of the window is left.

The store module itself names the concern this breaks: `cursor_at`'s own doc says an expired cursor is re-minted rather than handed out again because "the client would otherwise be given a resumption credential it could not present". The reuse branch stops one millisecond short of that: it hands out a credential the client can present for one more millisecond.

Consequence: a client that reads the same position twice (two EARLIEST reads of a quiet stream, or any re-read that resolves to the same cursor) receives a 200 whose `AWS_KINESISVIDEO_CONTINUATION_TOKEN` is already stale, and its very next resume is refused `NotAuthorizedException` (401, "…or the token has expired") even though the token was handed to it by a successful call moments earlier. A client that had only made the second call would have had the full window.

## Evidence

The rule the handler states about the clock it reads — services/service-com-amazonaws-kinesisvideomedia-awsacuityinletservice/src/ops/get_media.rs:1239-1243:
```
        // The instant this call is answered at, read ONCE: the window of a continuation token
        // the request presented is measured against it, and it is the instant every token
        // this session hands out is minted at — so one call reads one clock and cannot admit
        // a credential it would then mint as already expired.
        let now = ::std::time::SystemTime::now();
```
and the call that hands that `now` on, get_media.rs:1535-1545:
```
        let tokens: Vec<String> = resume_positions
            .iter()
            .map(|resume_at| {
                store.record_continuation(
                    &stream_arn,
                    stream_id,
                    start.saturating_add(*resume_at),
                    now,
                )
            })
```

The code that breaks it — services/service-com-amazonaws-kinesisvideomedia-awsacuityinletservice/src/state.rs:275-286:
```
    fn cursor_at(&mut self, index: usize, now: SystemTime) -> String {
        let position = self.position_of(index.min(self.fragments.len()));
        // The newest cursor already naming this position whose window is still open: ids are
        // minted upwards, so the walk back from the newest finds it first.
        if let Some(held) = self
            .cursors
            .values()
            .rev()
            .find(|held| held.position == position && held.minted.is_live_at(now))
        {
            return held.minted.text(self.id, &self.token_key);
        }
```
`held.minted` is the `MintedCursor` of the EARLIER call, so `text(...)` re-states that call's mint instant, not `now`.

The concern this contradicts, stated one paragraph above that code — state.rs:266-270:
```
    /// A token is only ever handed to a client inside its own window
    /// ([`MintedCursor::is_live_at`]), so an expired cursor is re-minted rather than handed out
    /// again: the client would otherwise be given a resumption credential it could not
    /// present.
```

The window the reused text carries — services/service-com-amazonaws-kinesisvideomedia-awsacuityinletservice/src/state/continuation_token.rs:135-138:
```
    pub fn is_live_at(&self, now: SystemTime) -> bool {
        let lifetime = u64::try_from(CONTINUATION_TOKEN_LIFETIME.as_millis()).unwrap_or(u64::MAX);
        token_millis(now) < self.minted_at_millis.saturating_add(lifetime)
    }
```
so a token reused at `minted_at + lifetime - 1ms` is handed out with one millisecond of window left.

Test coverage: tests/all/get_media_continuation_token_expiry.rs:7-15 states the suite's rule — "A token whose window has closed is never handed out again either: a later read of the same position mints a fresh one" — which is exactly the CLOSED-window half; no row re-reads the same position after part of the window has elapsed, so the reuse-of-an-aged-cursor path is unpinned. The suite already carries the deterministic way to reach an aged cursor without sleeping: tests/all/get_media_continuation_token_expiry.rs:111-119 (`aged_continuation_cursor`).

## Steps to Reproduce

1. Create a stream through the Kinesis Video control plane (POST /createStream {"StreamName":"probe"}) and produce one fragment to it on this service's ingest plane, so its media log holds one chunk.
2. POST /getMedia {"StreamName":"probe","StartSelector":{"StartSelectorType":"EARLIEST"}} and read the chunk's AWS_KINESISVIDEO_CONTINUATION_TOKEN tag. Call it token A; the log now holds cursor 1 at the end-of-log position, minted at T.
3. Reach the state a client that paused for most of the window would have found, without sleeping, exactly as tests/all/get_media_continuation_token_expiry.rs does: lock the media store and call `aged_continuation_cursor(token_A, arn, Duration::from_secs(299))`, which rewrites cursor 1's stated mint instant to T-299s (CONTINUATION_TOKEN_LIFETIME is 300s).
4. POST /getMedia again with the identical EARLIEST selector. It is served 200 and the chunk's AWS_KINESISVIDEO_CONTINUATION_TOKEN is the AGED text, not a token minted now: `MediaStream::cursor_at` found cursor 1 at the same position and still live (299s < 300s) and returned its text.
5. Age that returned token by two more seconds (or wait two seconds) and present it: POST /getMedia {"StreamName":"probe","StartSelector":{"StartSelectorType":"CONTINUATION_TOKEN","ContinuationToken":"<the token step 4 returned>"}}.
6. Actual: 401 NotAuthorizedException, "The caller is not authorized to perform an operation on the given stream, or the token has expired." — for a token a successful read handed the client seconds earlier. Expected per get_media.rs:1239-1242, which says `now` "is the instant every token this session hands out is minted at": the token handed back by step 4 should carry step 4's mint instant and still be presentable for the whole lifetime.
