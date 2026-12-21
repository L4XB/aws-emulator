Issue-Source: trace-sweep-divergence
Issue-Trace: kinesisvideoarchivedmedia-get-dash-streaming-session-url-live-and-ondemand
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kinesisvideoarchivedmedia-get-dash-streaming-session-url-live-and-ondemand
Issue-Shape-Id: com.amazonaws.kinesisvideoarchivedmedia#AWSAcuityReader
Issue-Key: kinesis-video-archived-media|GetDASHStreamingSessionURL|4xx->4xx|$.Message
Issue-Key: kinesis-video-archived-media|GetDASHStreamingSessionURL|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: kinesis-video-archived-media|GetDASHStreamingSessionURL|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.kinesisvideoarchivedmedia#AWSAcuityReader
Issue-Trace-Services: com.amazonaws.kinesisvideoarchivedmedia#AWSAcuityReader
Issue-Commit: b42b3ac38245559fd10d5a4b08f01309ea505d9d

# GetDASHStreamingSessionURL answers an empty fragment range with 400 InvalidArgumentException retention prose instead of 404 ResourceNotFoundException no-fragments

> _Note: this issue was identified against the code base at commit `b42b3ac38245559fd10d5a4b08f01309ea505d9d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDASHStreamingSessionURL

## Description
Cause 1 of 1: a GetDASHStreamingSessionURL request whose DASHFragmentSelector timestamp range resolves to no fragments for the stream is refused as an unusable parameter (HTTP 400, error class InvalidArgumentException, retention-period prose) instead of being answered as the documented empty-fragment-set outcome (HTTP 404 ResourceNotFoundException, "No fragments found in the stream for the streaming request."). Fixture kinesisvideoarchivedmedia-get-dash-streaming-session-url-live-and-ondemand, step task#6.

AWS: Smithy model com-amazonaws-kinesisvideoarchivedmedia-awsacuityreader, GetDASHStreamingSessionURL (POST /getDASHStreamingSessionURL) declares both InvalidArgumentException (client, httpError 400) and ResourceNotFoundException (client, httpError 404). ResourceNotFoundException's own documentation assigns the empty-result case to 404 explicitly: "GetHLSStreamingSessionURL and GetDASHStreamingSessionURL throw this error if a session with a PlaybackMode of ON_DEMAND or LIVE_REPLAY is requested for a stream that has no fragments within the requested time range, or if a session with a PlaybackMode of LIVE is requested for a stream that has no fragments within the last 30 seconds." DASHTimestampRange$EndTimestamp documents only the request-validity rules that make a range malformed (within 24 hours of StartTimestamp, later than StartTimestamp, in the past for SERVER_TIMESTAMP, required for ON_DEMAND) - a well-formed range that simply selects nothing is NOT a parameter fault. The recorded AWS response for this step is HTTP 404 with body $.Message "No fragments found in the stream for the streaming request." and x-amzn-errortype naming ResourceNotFoundException (the recording carries it shape-qualified as "ResourceNotFoundException:https://kinesisvideo.amazonaws.com/doc/2017-09-30/"; the requirement asserted here is the error class ResourceNotFoundException, not that one locator suffix, which an earlier issue in this crate already addressed separately). The whole message "No fragments found in the stream for the streaming request." is fixed text of this error class: it has no variable parts.

Emulator: the same request is answered HTTP 400 with x-amzn-errortype: InvalidArgumentException and $.Message "End timestamp 1797583917000 is outside of the stream retention period." (replay detail: status: expected 404, got 400; $.Message value_mismatch; $headers.x-amzn-errortype shape_mismatch). In that emulator message the frame "End timestamp <EndTimestamp> is outside of the stream retention period." is the fixed text of the retention refusal class and 1797583917000 is just this run's requested DASHFragmentSelector.TimestampRange.EndTimestamp in epoch milliseconds - i.e. the emulator is serving the RETENTION refusal where AWS serves the NO-FRAGMENTS result. It collapses two distinct conditions onto one branch, in the opposite direction from the open issue 20261216T145801Z-kinesis-video-archived-media-gethlsstreamingsessionurl-answers-an-out-of-retention-end-timestamp, which reports GetHLSStreamingSessionURL answering a genuinely out-of-retention EndTimestamp with the no-fragments 404; that issue is filed against a different operation and does not cover this step. Two resolved issues covered the same mapping on this path before (20261215T210537Z GetDASHStreamingSessionURL empty time range answered 400, and 20261204T063925Z streaming-session URL operations answering the 400 retention refusal instead of the 404 no-fragments), so this is a recurrence of that classification bug on the DASH path; a resolved issue does not cover a failing step. Hypothesis: the shared fragment-selector/retention helper now evaluates the retention-window comparison BEFORE (or instead of) the fragment lookup, so any range whose end falls past the newest retained data - including a well-formed in-retention range that merely selects nothing - exits through the InvalidArgumentException retention branch.

Why: a client relying on AWS's behavior branches on status and error class. HTTP 404 ResourceNotFoundException with "No fragments found in the stream for the streaming request." is the documented, recoverable "nothing in that window (yet)" signal: a player widens the window, retries, or falls back to LIVE. The emulator's HTTP 400 InvalidArgumentException instead reports the request itself as unusable, which SDK error handling classifies as a non-retryable client fault - so a player that would legitimately poll for fragments aborts the session, and retry/backoff policies keyed on 404-vs-400 take the wrong branch. The substituted message also asserts a retention violation that did not occur, pointing an operator at the stream's retention configuration instead of at an empty time range. Tests and runbooks asserting the documented 404 and its fixed message fail against the emulator.

Fix: in the kinesis-video-archived-media (kinesisvideoarchivedmedia / awsacuityreader) crate, in the GetDASHStreamingSessionURL handler's DASHFragmentSelector time-range handling, where the retention-window comparison and the fragment lookup meet. Order and scope the two outcomes so they stay distinct: a range that is well formed and lies within what the stream retains but resolves to no fragments (or, under PlaybackMode LIVE, no fragments in the last 30 seconds) must answer HTTP 404 ResourceNotFoundException with the fixed message "No fragments found in the stream for the streaming request."; the 400 retention refusal with the frame "End timestamp <requested EndTimestamp in epoch ms> is outside of the stream retention period." must be reserved for a range the stream can genuinely never serve. Whatever helper serves both the HLS and DASH session-URL paths must keep the per-operation outcomes separate rather than mapping both conditions onto one error.

Traces: kinesisvideoarchivedmedia-get-dash-streaming-session-url-live-and-ondemand#task#6.

## Evidence
Replay step kinesisvideoarchivedmedia-get-dash-streaming-session-url-live-and-ondemand#task#6, verdict mismatch, divergence_key service=kinesis-video-archived-media|GetDASHStreamingSessionURL|status=404->400|keys=$.Message,$headers.x-amzn-errortype,status

Expected (recorded AWS response):
  HTTP 404
  x-amzn-errortype: ResourceNotFoundException (recorded shape-qualified as 'ResourceNotFoundException:https://kinesisvideo.amazonaws.com/doc/2017-09-30/')
  $.Message: "No fragments found in the stream for the streaming request."  (entirely fixed text; no variable parts)

Actual (emulator):
  HTTP 400
  x-amzn-errortype: InvalidArgumentException
  $.Message: "End timestamp 1797583917000 is outside of the stream retention period."  (frame "End timestamp <EndTimestamp> is outside of the stream retention period."; 1797583917000 is this run's requested EndTimestamp in epoch ms, not part of any requirement)

Replay detail verbatim:
  status: expected 404, got 400
  $.Message: value_mismatch (expected 'No fragments found in the stream for the streaming request.', got 'End timestamp 1797583917000 is outside of the stream retention period.')
  $headers.x-amzn-errortype: shape_mismatch (expected 'ResourceNotFoundException:https://kinesisvideo.amazonaws.com/doc/2017-09-30/', got 'InvalidArgumentException')

Model citation: Smithy GetDASHStreamingSessionURL errors include InvalidArgumentException (client, httpError 400), NoDataRetentionException (client, httpError 400) and ResourceNotFoundException (client, httpError 404); ResourceNotFoundException's documentation assigns the "no fragments within the requested time range" (ON_DEMAND / LIVE_REPLAY) and "no fragments within the last 30 seconds" (LIVE) cases to this operation's 404. DASHTimestampRange$EndTimestamp documents only well-formedness rules (within 24 hours of StartTimestamp, later than StartTimestamp, in the past for SERVER_TIMESTAMP, required for ON_DEMAND).

Affected cluster members (1): kinesisvideoarchivedmedia-get-dash-streaming-session-url-live-and-ondemand#task#6

## Steps to Reproduce
1. git_clone() the repo and boot the emulator built from it.
2. Replay the wire corpus (replay_wire_corpus) for trace set simparity-wire-aws-v1.
3. Fixture kinesisvideoarchivedmedia-get-dash-streaming-session-url-live-and-ondemand exercises GetDASHStreamingSessionURL in LIVE and ON_DEMAND playback modes; step task#6 requests a session whose DASHFragmentSelector timestamp range resolves to no fragments for the stream.
4. Observe the emulator answers HTTP 400 with x-amzn-errortype: InvalidArgumentException and Message "End timestamp <requested EndTimestamp in epoch ms> is outside of the stream retention period.".
5. AWS answers HTTP 404 with error class ResourceNotFoundException and Message "No fragments found in the stream for the streaming request.".
6. Re-replay kinesisvideoarchivedmedia-get-dash-streaming-session-url-live-and-ondemand#task#6 to confirm a fix.
