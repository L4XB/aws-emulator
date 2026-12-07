Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__events__s3.put-events-is-logged-as-a-data-event-only-for-the-bus-a-selector-names
Issue-Key: cloudtrail__events__s3.put-events-is-logged-as-a-data-event-only-for-the-bus-a-selector-names|poll#49|AssertionError|raise AssertionError(
Issue-Commit: 674317b97fc776176c916759a2ea6cd07dbd6b4a

# cloudtrail__events__s3: REOPENS — a widened PutEventSelectors still never takes effect, so PutEvents to a newly named event bus is not logged as a data event

> _Note: this issue was identified against the code base at commit `674317b97fc776176c916759a2ea6cd07dbd6b4a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutEventSelectors

## Description
REOPENS 20261206T170307Z-cloudtrail-events-s3-a-widened-puteventselectors-never-takes.md (and before it 20261202T125404Z-cloudtrail-events-s3-a-widened-advanced-event-selector.md): both were marked fixed, and the same check still fails on the same leg — the fix left the widened selector unapplied. This is not a new defect.

This issue carries ONE root cause.

Cause 1 of 1: an AdvancedEventSelectors update applied to an already-logging trail is stored and read back, but is not consulted when classifying subsequent calls, so a resource named only by the NEW selector is never logged. Failing check: cloudtrail__events__s3.put-events-is-logged-as-a-data-event-only-for-the-bus-a-selector-names.

AWS: Smithy com.amazonaws.cloudtrail#PutEventSelectors takes TrailName (required) and AdvancedEventSelectors and echoes the stored selectors; its documentation states that applying AdvancedEventSelectors overwrites any existing EventSelectors. The selector in force for a call is the one configured at the time of that call. After a PutEventSelectors whose entry has FieldSelectors eventCategory Equals [Data], resources.type Equals [AWS::Events::EventBus] and resources.ARN Equals [<bus-A-arn>, <bus-B-arn>], an events:PutEvents to bus B is written to the trail's S3 destination as a data event with eventSource "events.amazonaws.com", eventCategory "Data", managementEvent false, a resources entry of type "AWS::Events::EventBus" whose ARN is the bus ARN, and recipientAccountId equal to the calling account; PutEvents to a bus no selector names is not logged. The fixed parts of that record are the member/field names and the literals "events.amazonaws.com", "Data" and "AWS::Events::EventBus"; the variable parts (bus ARNs, account id, region, trail name, eventTime, log-file key) come from the request and state. Delivery latency is recorded behavior only.

Emulator: with the selector naming bus A only, the emulator behaves correctly and promptly — the bus-A PutEvents data event is present in the trail bucket on the first read after the send and satisfies every field assertion (eventSource, eventCategory, managementEvent, resource type, recipientAccountId). PutEventSelectors is then called again with resources.ARN Equals [A, B]; GetEventSelectors echoes both ARNs (that assertion PASSES), so the update is stored. A subsequent PutEvents to bus B produces no record at all: the trail bucket still holds exactly 1 PutEvents record, the bus-A one, and none naming bus B. The classification path keeps using the selector set captured when logging started rather than re-reading the trail's current selectors.

Why: a client that narrows data-event logging and widens it later — the normal incident pattern — gets GetEventSelectors confirming the change while the trail silently logs nothing for the newly selected resource. There is no error and no empty-result signal, only missing audit evidence, so the gap is undetectable from the client side.

Fix: CloudTrail's data-event classification/delivery path must consult the trail's live selector set per event instead of a snapshot — the PutEventSelectors handler must publish the updated AdvancedEventSelectors to the running trail, and StartLogging must not pin them, so the matcher that scores events.amazonaws.com PutEvents against resources.type/resources.ARN sees the current set.

Traces: cloudtrail__events__s3.put-events-is-logged-as-a-data-event-only-for-the-bus-a-selector-names (replay report, service heading cloudtrail__events__s3).

## Evidence
Failing check (verdict: mismatch): cloudtrail__events__s3.put-events-is-logged-as-a-data-event-only-for-the-bus-a-selector-names
Replay output:
  File "check_cloudtrail__events__s3_put_events_is_logged_as_a_data_event_only_for_the_bus_a_selector_names.py", line 272, in run -> records = poll(...)
  File "...", line 226, in poll -> raise AssertionError(
  AssertionError: no PutEvents data event for the bus once the selector names it reached the trail bucket within -60s; 1 PutEvents record(s) seen

Expected per AWS: after PutEventSelectors widens the trail's AdvancedEventSelectors to resources.ARN Equals [<bus-A-arn>, <bus-B-arn>] (confirmed by GetEventSelectors — that assertion passed), a PutEvents to bus B reaches the trail's S3 bucket as a data event naming <bus-B-arn> under a resources entry of type AWS::Events::EventBus, with eventSource events.amazonaws.com, eventCategory Data and managementEvent false.
Actual from the emulator: no record naming bus B is ever written; the bucket holds the single bus-A PutEvents record.

Asymmetry that grounds the finding: the FIRST leg passed in full on a single send-then-read iteration — the emulator delivers a data event for a selector that was in force at StartLogging time essentially immediately. The identical single send-then-read iteration after the widening found nothing for bus B. (The harness budget for the second leg was already exhausted, shown as "within -60s", so there was no retry window; the comparison against the prompt first-leg delivery, not the elapsed time, is the evidence.)

## Steps to Reproduce
Boot the emulator and replay cloudtrail__events__s3.put-events-is-logged-as-a-data-event-only-for-the-bus-a-selector-names from suite simparity-behavioral-aws-v1, or by hand:
1. s3:CreateBucket, then PutBucketPolicy allowing cloudtrail.amazonaws.com s3:GetBucketAcl on the bucket and s3:PutObject under AWSLogs/<account>/*, both conditioned on aws:SourceArn = the trail ARN.
2. events:CreateEventBus twice -> bus A and bus B; keep both EventBusArn values.
3. cloudtrail:CreateTrail (S3BucketName = that bucket, IsMultiRegionTrail=false, IncludeGlobalServiceEvents=false).
4. cloudtrail:PutEventSelectors with one AdvancedEventSelectors entry: FieldSelectors eventCategory Equals [Data], resources.type Equals [AWS::Events::EventBus], resources.ARN Equals [<bus-A-arn>]. Then StartLogging; GetTrailStatus reports IsLogging true.
5. events:PutEvents one entry to bus A and one to bus B; read the trail's log files from the bucket -> a PutEvents data event naming bus A appears, none for bus B (emulator is correct here).
6. cloudtrail:PutEventSelectors again with resources.ARN Equals [<bus-A-arn>, <bus-B-arn>]; GetEventSelectors echoes both ARNs.
7. events:PutEvents to bus B, then read new log files from the bucket. AWS: a PutEvents data event naming <bus-B-arn> under resources type AWS::Events::EventBus. Emulator: no such record is ever written, while sends to bus A continue to be logged.
