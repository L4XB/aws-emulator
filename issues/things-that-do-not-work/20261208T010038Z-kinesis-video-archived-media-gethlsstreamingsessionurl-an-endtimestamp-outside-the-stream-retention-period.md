Issue-Source: trace-sweep-divergence
Issue-Trace: kinesisvideoarchivedmedia-hls-session-url-fragment-selector-rules
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kinesisvideoarchivedmedia-hls-session-url-fragment-selector-rules
Issue-Shape-Id: com.amazonaws.kinesisvideoarchivedmedia#AWSAcuityReader
Issue-Key: kinesis-video-archived-media|GetHLSStreamingSessionURL|4xx->4xx|$.Message
Issue-Key: kinesis-video-archived-media|GetHLSStreamingSessionURL|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: kinesis-video-archived-media|GetHLSStreamingSessionURL|4xx->4xx|status
Issue-Commit: b0ff2bf7b7c45a7e4c4526955b0df581489ab492

# GetHLSStreamingSessionURL: an EndTimestamp outside the stream retention period is answered as no-fragments 404 instead of the 400 retention refusal

> _Note: this issue was identified against the code base at commit `b0ff2bf7b7c45a7e4c4526955b0df581489ab492`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetHLSStreamingSessionURL

## Description
Cause 1 of 1: GetHLSStreamingSessionURL does not range-check the requested HLSFragmentSelector.TimestampRange against the stream's retention window, so a window whose EndTimestamp falls outside that window is funnelled into the generic "no fragments in the archive" absence path and answered 404 ResourceNotFoundException instead of the 400 argument refusal AWS gives for an out-of-retention end timestamp.

AWS: GetHLSStreamingSessionURL models ClientLimitExceededException, InvalidArgumentException, InvalidCodecPrivateDataException, MissingCodecPrivateDataException, NoDataRetentionException and UnsupportedStreamMediaTypeException at HTTP 400, NotAuthorizedException at 401 and ResourceNotFoundException at 404 (Smithy: GetHLSStreamingSessionURL errors). ResourceNotFoundException's own documentation scopes the 404 narrowly: "GetHLSStreamingSessionURL and GetDASHStreamingSessionURL throw this error if a session with a PlaybackMode of ON_DEMAND or LIVE_REPLAY is requested for a stream that has no fragments within the requested time range, or if a session with a PlaybackMode of LIVE is requested for a stream that has no fragments within the last 30 seconds" — i.e. an admissible window the archive happens to be empty in. The model additionally constrains the range itself: HLSTimestampRange.EndTimestamp "must be within 24 hours of the specified StartTimestamp, and it must be later than the StartTimestamp value", and "If FragmentSelectorType for the request is SERVER_TIMESTAMP, this value must be in the past" (Smithy: doc HLSTimestampRange$EndTimestamp). The recorded response shows AWS applying a further bound on WHERE the window may sit relative to the stream's retention, and refusing a request that breaks it as a parameter error, not as an absence: HTTP 400 with Message "End timestamp <endTimestampEpochMillis> is outside of the stream retention period." In that message the only variable part is the end timestamp rendered as epoch milliseconds, taken from the request's HLSFragmentSelector.TimestampRange.EndTimestamp; the rest — "End timestamp " and " is outside of the stream retention period." — is fixed text. In the recording that value is 1796691229000, which is the run's own request value and is NOT part of the requirement. Hypothesis: of the operation's modelled 400 errors, the one whose documentation covers this ("A specified parameter exceeds its restrictions, is not supported, or can't be used") is InvalidArgumentException; the fixture asserted the status and Message but did not assert x-amzn-errortype, so the exact code is not pinned by the recording.

Emulator: the replayed step gets HTTP 404 with x-amzn-errortype: ResourceNotFoundException and Message "No fragments found in the stream for the streaming request." The handler states the omission in its own comments — "the only bounds this operation puts on a range are the ones its two timestamps carry", so "an admitted window the stream holds no fragment in — however far back it reaches — is the ABSENCE reported here rather than an argument error" — and so no retention bound is evaluated at all: after resolving the stream and checking only DataRetentionInHours > 0, it selects the minted playlist and, on an empty selection, returns the shared no-fragments 404.

Why: a client cannot distinguish a bad request from an empty archive. 404/ResourceNotFoundException is a terminal "nothing there" that SDK consumers and players treat as "stream has no media yet" — commonly retried or surfaced as a transient gap — whereas AWS's 400 tells the caller its requested window is unusable and must be moved inside the retention period. Any code path that keys off the error shape (retry on 404, surface-and-fix on 400) takes the wrong branch, and the operator never learns that the window was out of retention, since the emulator's message names no timestamp.

Fix: in the GetHLSStreamingSessionURL handler's request validation (services/service-com-amazonaws-kinesisvideoarchivedmedia-awsacuityreader/src/ops/get_hls_streaming_session_url.rs, the window/selector validation that runs before the fragment selection at the `minted_session_fragment_numbers` call and its `NO_FRAGMENTS_MESSAGE` 404), bound the requested TimestampRange against the resolved stream's retention window (derived from its DataRetentionInHours and the current time) and refuse an out-of-window EndTimestamp as the 400 argument error with the retention message above, interpolating the request's own end timestamp in epoch milliseconds. The no-fragments 404 must remain only for a window that IS inside retention but holds no fragment. The retention message text belongs next to the other refusal messages in the crate's state module (NO_DATA_RETENTION_MESSAGE / NO_FRAGMENTS_MESSAGE).

Traces: kinesisvideoarchivedmedia-hls-session-url-fragment-selector-rules#task#5 (expected 400 / "End timestamp ... is outside of the stream retention period.", got 404 ResourceNotFoundException / "No fragments found in the stream for the streaming request."). No open issue covers this: the only other open kinesis-video-archived-media issue is the GetImages Image$TimeStamp millisecond-truncation issue (20261129T042222Z-kinesis-video-archived-media-getimages-echoes-every-image-timestamp-one-millisecond-early), a different operation and a different fault.

## Evidence
Fixture kinesisvideoarchivedmedia-hls-session-url-fragment-selector-rules, step task#5, operation GetHLSStreamingSessionURL (service kinesis-video-archived-media), verdict mismatch.

Expected (recorded AWS response):
  HTTP 400
  $.Message = "End timestamp 1796691229000 is outside of the stream retention period."
           (fixed text "End timestamp " + <request EndTimestamp in epoch millis> + " is outside of the stream retention period.")
  $headers.x-amzn-errortype = <shaped-not-asserted> (a 400-class modelled error; InvalidArgumentException per the model's doc)

Actual (emulator):
  HTTP 404
  $.Message = "No fragments found in the stream for the streaming request."
  $headers.x-amzn-errortype = ResourceNotFoundException

Divergence detail: "status: expected 400, got 404 / $.Message: value_mismatch / $headers.x-amzn-errortype: shape_mismatch".
Divergence key: service=kinesis-video-archived-media|GetHLSStreamingSessionURL|status=400->404|keys=$.Message,$headers.x-amzn-errortype,status

Model evidence: Smithy GetHLSStreamingSessionURL errors (InvalidArgumentException httpError 400; ResourceNotFoundException httpError 404); doc ResourceNotFoundException (404 is for "a stream that has no fragments within the requested time range"); doc HLSTimestampRange$EndTimestamp (within 24h of StartTimestamp, later than StartTimestamp, and in the past for SERVER_TIMESTAMP).

Code evidence: src/ops/get_hls_streaming_session_url.rs returns the shared no-fragments 404 (`not_found(NO_FRAGMENTS_MESSAGE)`) whenever the minted selection is empty, and its module doc asserts that a window outside retention is deliberately treated as that absence rather than as an argument error — no retention bound is computed anywhere in the handler.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay fixture kinesisvideoarchivedmedia-hls-session-url-fragment-selector-rules; the divergence is at step task#5.
3. Equivalently, by hand: create a Kinesis Video stream with a non-zero DataRetentionInHours and ingest fragments, then call GetHLSStreamingSessionURL on it with PlaybackMode ON_DEMAND (or LIVE_REPLAY) and an HLSFragmentSelector.TimestampRange whose EndTimestamp lies outside the stream's retention window (e.g. ahead of the current clock, with StartTimestamp within 24 hours of it).
4. Observe HTTP 404 with x-amzn-errortype ResourceNotFoundException and Message "No fragments found in the stream for the streaming request."
5. AWS answers HTTP 400 with Message "End timestamp <EndTimestamp in epoch millis> is outside of the stream retention period."
