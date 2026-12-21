Issue-Source: trace-sweep-divergence
Issue-Trace: rum-page-view-event-is-returned-by-get-app-monitor-data
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rum-page-view-event-is-returned-by-get-app-monitor-data
Issue-Shape-Id: com.amazonaws.rum#RUM
Issue-Key: rum|GetAppMonitorData|2xx->2xx|$.Events[*]
Issue-Finder-Service: com.amazonaws.rum#RUM
Issue-Trace-Services: com.amazonaws.rum#RUM
Issue-Commit: d873b0503ba9ed9f667c2ff567bf5e336bf7cef6

# rum GetAppMonitorData overwrites the client-supplied RUM event timestamp with the ingest clock

> _Note: this issue was identified against the code base at commit `d873b0503ba9ed9f667c2ff567bf5e336bf7cef6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAppMonitorData

## Description
Cause 1 of 1: the `event_timestamp` field of the event document GetAppMonitorData returns is generated from the emulator's own ingest clock instead of the `timestamp` the client sent for that event in PutRumEvents.

AWS: Smithy (services/service-com-amazonaws-rum-rum/smithy-model/com-amazonaws-rum-rum.json) models PutRumEventsRequest.RumEvents as a list of RumEvent, whose member `timestamp` (target Timestamp, @required) is documented as "The exact time that this event occurred" and whose `id` (@required, 36-char UUID pattern) identifies the event. GetAppMonitorData returns Events as a list of EventData (a string), i.e. the serialized RUM event document, and the operation is @readonly and @paginated with a @required TimeRange input, so the returned document is a faithful rendering of what was ingested, not a re-stamped copy. In the recorded response the document's `event_timestamp` is the millisecond epoch of the client-supplied RumEvent.timestamp for the page-view event, which is older than, and independent of, the `log_stream` ingest instant that sits beside it in the same document. HTTP status is 200 in both the recording and the replay; no error is involved.

Emulator: replay of GetAppMonitorData returns 200 with the event document but with `event_timestamp` set to the ingest time rather than the event time: expected `"event_timestamp":1793914958000`, actual `"event_timestamp":1797826868000` - the actual value is exactly the `log_stream.seconds` of the ingest record multiplied by 1000, so the handler is stamping the event with "now" at PutRumEvents/query time and discarding RumEvent.timestamp. Every other identifying field of the document that is derived from the request (userId, sessionId, application_id, application_name, application_version, event_id, event_type, event_version, metadata, metadata_keys, metadata_values, event_details, user_details) matches the recording, which isolates the timestamp as the diverging field rather than a wholesale shape difference.

Why: a client relying on AWS's behavior reads the event time out of the returned document to order a session's events, to correlate a page view with the request that produced it, and to check that an event it just submitted landed with the time it recorded on the browser. With the ingest clock substituted, every event in a batch collapses onto (approximately) the same moment, events submitted late for an earlier interaction appear to have happened at upload time, and the TimeRange filter GetAppMonitorData requires selects by the wrong instant - so a query for the window in which the user interaction actually occurred returns no events while a query for the upload window returns all of them.

Fix: belongs in the rum PutRumEvents ingest path and the event state it writes - persist each RumEvent's client-supplied `timestamp` on the stored event and have the GetAppMonitorData serializer render that stored value as `event_timestamp` (and filter the TimeRange against it), instead of generating the field from the server clock. The ingest instant belongs only in `log_stream`.

Note on fields that are NOT part of this finding: `log_stream.seconds` and `batch_id` also differ between the recording and the replay, but those are per-run ingest-time and per-run identifier values and are not being filed as requirements.

Not covered by the one open rum issue, 20261219T004734Z-rum-getappmonitor-reports-a-datastorage-cwlog-cwloggroup-that.md, which is about GetAppMonitor's DataStorage.CwLog.CwLogGroup and carries a different replay key.

Traces: fixture rum-page-view-event-is-returned-by-get-app-monitor-data, step task#3 ($.Events[0] value_mismatch).

## Evidence
Fixture rum-page-view-event-is-returned-by-get-app-monitor-data, step task#3, operation GetAppMonitorData, verdict mismatch, expected_status 200 / actual_status 200, diverging key $.Events[0].

Expected (recorded AWS) event document, timestamp field:
  "event_id":"9873b9fc-f53a-ffa8-68f4-bdcaa7c83407", "event_timestamp":1793914958000, "event_type":"com.amazon.rum.page_view_event", "log_stream":{"seconds":1797826868,"nanos":0}

Actual (emulator) event document, same fields:
  "event_id":"9873b9fc-f53a-ffa8-68f4-bdcaa7c83407", "event_timestamp":1797826868000, "event_type":"com.amazon.rum.page_view_event", "log_stream":{"seconds":1797826873,"nanos":0}

The emulator's event_timestamp (1797826868000) equals the recorded ingest second (log_stream.seconds 1797826868) x 1000, i.e. the event time has been replaced by an ingest time. The client-supplied event time (1793914958000 in this recording) is lost. event_id and all request-derived metadata/details fields match, so only the time stamping diverges.

Model grounding: RumEvent.timestamp - target Timestamp, @required, doc "The exact time that this event occurred."; GetAppMonitorData output Events: EventDataList, @readonly, @paginated, @required TimeRange input.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay the wire corpus (replay_wire_corpus) and look at fixture rum-page-view-event-is-returned-by-get-app-monitor-data, step task#3.
3. Equivalently by hand: CreateAppMonitor for an app monitor, then POST PutRumEvents to /appmonitors/{Id}/ with a RumEvents entry of type com.amazon.rum.page_view_event whose `timestamp` is set to an instant clearly in the past relative to the call (e.g. several hours earlier), and a distinct `id`.
4. POST GetAppMonitorData to /appmonitor/{Name}/data with a TimeRange that spans that past instant.
5. Parse Events[0] as JSON and read `event_timestamp`. Expected: the millisecond epoch of the `timestamp` submitted in step 3. Actual: the emulator's ingest-time epoch (equal to log_stream.seconds x 1000), and a TimeRange covering only the submitted event time returns no events at all.
