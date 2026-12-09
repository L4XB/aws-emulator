Issue-Severity: MEDIUM
Issue-Gap-Class: pagination
Issue-Commit: e398a91d317ea4d138f7f645368c4015ed2b69b5

# A CONTINUATION_TOKEN resume skips a fragment the stream numbered later but captured earlier, while the FRAGMENT_NUMBER cursor of the same handler is required never to skip it

_Filed: 2026-12-09T03:48:37Z_
_Operation: GetMedia | Class: pagination_

> _Note: this issue was identified against the code base at commit `e398a91d317ea4d138f7f645368c4015ed2b69b5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

GetMedia offers two ways to say "continue after the chunk I last read": `StartSelectorType=FRAGMENT_NUMBER` with the number the client read, and `StartSelectorType=CONTINUATION_TOKEN` with the token that chunk's framing carried. This handler resolves the two by DIFFERENT rules, and only one of them obeys the rule this crate states for a resumption cursor.

The FRAGMENT_NUMBER arm resolves through `cursor_after_fragment_number` -> `cursor_delivering`, i.e. the LOWEST log index among the fragments the stream numbered after the named one — so a fragment that was numbered later but CAPTURED earlier (the reconnecting-producer insert this crate's ingest deliberately performs, `MediaLogWrite::Produced`) is still delivered, at the cost of re-delivering the chunks between.

The CONTINUATION_TOKEN arm instead resolves to one exact log POSITION (`store.continuation(token, &stream.arn)` -> `MediaStream::cursor_index`), and `MediaStream::insert_fragment` renumbers every cursor whose position is past the insert (`renumber_cursors_past(index, |p| p + 1)`). So when a reconnecting session's fragment is taken into the log BEHIND a cursor the client already holds, that cursor is pushed past the new fragment: the resumed session never delivers it, and because the cursor only ever moves forward, no read on that cursor chain ever will. Concretely, with a log of one chunk (fragment 1) and a reconnecting session producing fragment 2 at an earlier capture instant, a read resuming on fragment 1's continuation token answers an EMPTY payload for ever, while a read of the same intent expressed as `AfterFragmentNumber: "1"` answers fragment 2. The client that follows the token channel — the only channel the model gives it, since the token is the value the payload hands back — permanently loses that media.

That is the outcome this crate's own `cursor_delivering` documentation says must not happen, and it claims the continuation tokens follow its reading; it is also what the `insert_fragment` doc claims cannot happen for "a reader whose cursor sits at the end of the log".

## Evidence

The rule this crate states for every resumption cursor, including the explicit claim about continuation tokens — services/service-com-amazonaws-kinesisvideomedia-awsacuityinletservice/src/ops/get_media.rs:534-540:
```
/// deliver can sit behind another it also has to deliver, and starting at the one named
/// instead would leave that other fragment undelivered by every read of that kind. Taking
/// the lowest index leaves none of them behind, at the cost of also re-delivering the
/// chunks that sit between them in the log — which is the safe side, since a repeated chunk
/// is media the client already has while a skipped one is media no read would ever hand it
/// (the same reading the continuation tokens a session hands out follow). Where the log IS
```

The path that DOES follow it — src/ops/get_media.rs:591-595:
```
fn cursor_after_fragment_number(fragments: &[crate::state::Fragment], after: &str) -> usize {
    cursor_delivering(fragments, |fragment| {
        fragment_number_order(&fragment.fragment_number, after) == ::std::cmp::Ordering::Greater
    })
}
```

The path that does not — src/ops/get_media.rs:1271-1274:
```
                "CONTINUATION_TOKEN" => {
                    let token = selector.continuation_token.as_deref().unwrap_or_default();
                    match store.continuation(token, &stream.arn) {
                        Some(index) => SessionStart::At(index),
```
resolved as one exact position — src/state.rs:249-257:
```
    fn cursor_index(&self, token: &str) -> Option<usize> {
        let position = self
            .cursors
            .iter()
            .find(|(_, held)| held.as_str() == token)
            .map(|(position, _)| *position)?;
        let index = usize::try_from(position.saturating_sub(self.dropped)).unwrap_or(usize::MAX);
        (index <= self.fragments.len()).then_some(index)
    }
```
and pushed past the arriving fragment — src/state.rs:159-166:
```
    /// cursor named follows it — so the session it resumes delivers both and repeats
    /// neither. That is also what hands a newly produced fragment to a reader whose cursor
    /// sits at the end of the log, where a session that delivered everything stops.
    fn insert_fragment(&mut self, index: usize, fragment: Fragment) {
        self.fragments.insert(index, fragment);
        self.renumber_cursors_past(index, |position| position.saturating_add(1));
    }
```
(for an insert at index 0 with a cursor at the log's end position, `renumber_cursors_past` moves that cursor from `len` to `len + 1`, i.e. past the fragment just stored — so the quoted claim holds only for an append.)

The two sibling test suites pin the contradiction, over the SAME ingest row ("one chunk held, the reconnecting session captured earlier"):
* tests/all/get_media_fragment_number_cursor_across_an_out_of_order_ingest.rs:296-299: "RULE (the same one, as the client that resumes sees it): a reader that read the log and resumes with the highest fragment number it was handed is given the fragments the stream numbered after that one, so a fragment a reconnecting producer's session had taken into the log at an earlier capture instant still reaches it." (and its per-row invariant at :255-265 — "no fragment the stream numbered after the named one is left out, wherever the log holds it").
* tests/all/get_media_cursor_across_an_out_of_order_ingest.rs:283-293 pins the opposite for the token: "the session it resumes delivers the chunks that follow that one IN THE LOG — the run a cursor names — and nothing else", computing `expected` from `in_the_log[resumes_after + 1..]`; and :406-412 states the consequence outright — "the last one — which resumes at the end of the log, where nothing is left to send: the fragment that arrived was captured before it, so it sits behind that cursor and not after it" with `(ceiling - 1, Vec::new())`.

The model text the token exists for — `smithy_query(query="doc", shape="GetMediaOutput", member="Payload")`: "AWS_KINESISVIDEO_CONTINUATION_TOKEN (UTF-8 string) - In the event your GetMedia call terminates, you can use this continuation token in your next request to get the next chunk where the last request terminated." and `smithy_query(query="doc", shape="GetMedia")`: "Kinesis Video Streams then returns a stream of chunks in order by fragment number." — in that documented order the next chunk after fragment 1 is fragment 2, which the token channel never hands over.

## Steps to Reproduce

1. CreateStream "probe" on the Kinesis Video control plane, then GetDataEndpoint(StreamName=probe, APIName=PUT_MEDIA) and GetDataEndpoint(StreamName=probe, APIName=GET_MEDIA).
2. POST /putMedia at the ingest address (x-amzn-stream-name: probe, x-amzn-fragment-timecode-type: ABSOLUTE, a declared x-amz-content-sha256) with one Cluster whose Timestamp is 1761000010000 (epoch ms). Observe PERSISTED for fragment 1.
3. POST /getMedia with {"StreamName":"probe","StartSelector":{"StartSelectorType":"EARLIEST"}}; read the delivered chunk's AWS_KINESISVIDEO_FRAGMENT_NUMBER ("1") and keep its AWS_KINESISVIDEO_CONTINUATION_TOKEN as T.
4. POST /putMedia again with one Cluster whose Timestamp is 1761000000000 — ten seconds EARLIER than the fragment already held. Observe PERSISTED for fragment 2; `MediaLogWrite::Produced` inserts it at index 0, so the log is [fragment 2, fragment 1], and `insert_fragment` renumbers T from the end position to the new end position.
5. POST /getMedia with {"StreamName":"probe","StartSelector":{"StartSelectorType":"CONTINUATION_TOKEN","ContinuationToken":"<T>"}}: 200 with an EMPTY payload, and repeating it with every token any later response hands back never yields fragment 2.
6. POST /getMedia with {"StreamName":"probe","StartSelector":{"StartSelectorType":"FRAGMENT_NUMBER","AfterFragmentNumber":"1"}} — the same intent through the sibling cursor — and observe fragment 2 IS delivered (with fragment 1 re-delivered ahead of it), proving the two resumption readings of one handler disagree.
