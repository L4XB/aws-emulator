Issue-Severity: LOW
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__events__s3.put-events-is-logged-as-a-data-event-only-for-the-bus-a-selector-names
Issue-Key: cloudtrail__events__s3.put-events-is-logged-as-a-data-event-only-for-the-bus-a-selector-names|poll#49|AssertionError|raise AssertionError(
Issue-Commit: 2e7e466d433060585e16a01326de041d1f31e661

# cloudtrail__events__s3: the data-event trail setup consumes the whole check budget, so the widened-selector leg of the PutEvents data-event check is never exercised

> _Note: this issue was identified against the code base at commit `2e7e466d433060585e16a01326de041d1f31e661`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutEventSelectors

## Description
One net-new root cause (Cause 1 of 1). Failing check: cloudtrail__events__s3.put-events-is-logged-as-a-data-event-only-for-the-bus-a-selector-names.

Cause 1 of 1: the trail/bus/bucket setup and the first data-event delivery leg take so long against the emulator that the check's own delivery budget is already negative when it reaches the second leg, so the behavior under test — PutEvents to a bus becoming a logged data event once PutEventSelectors is widened to name that bus — is never graded.

AWS:      recorded behavior only for delivery timing (the wire operations are CloudTrail PutEventSelectors / GetEventSelectors / StartLogging and EventBridge PutEvents; the assertion is on the CloudTrail record read out of the trail's S3 bucket). On AWS the whole trajectory fits in the same budget: with an AdvancedEventSelectors selector of eventCategory=Data, resources.type=AWS::Events::EventBus and resources.ARN=[<logged bus arn>], PutEvents to the named bus is delivered to the trail bucket as a record with eventName 'PutEvents', eventSource 'events.amazonaws.com', eventCategory 'Data', managementEvent false and a resources entry of type AWS::Events::EventBus; PutEvents to the unnamed bus is not logged; and after the selector is widened to name both buses, later PutEvents calls to the second bus are logged too while no earlier call to it appears.
Emulator: the check's budget (min(delivery budget, time_left - 120 s)) had already gone negative by the time the first delivery poll started — the replay reports 'no PutEvents data event for the bus once the selector names it reached the trail bucket within -60s; 1 PutEvents record(s) seen'. One record for the first bus was in fact delivered, so the first leg worked; the second leg was abandoned for lack of time rather than on an observed wrong value.
Why:      a client cannot tell from this run whether widening an advanced event selector takes effect at all; and the setup+delivery path being this slow means any consumer polling a trail bucket for data events waits far longer against the emulator than against AWS.
Fix:      the CloudTrail trail delivery path (how promptly a started trail writes its log files to the destination bucket after PutEvents) and the EventBridge/CloudTrail setup operations this check performs before it (CreateTrail, PutEventSelectors, StartLogging, bus creation) — whichever of them dominates the elapsed time.
Note:     this issue is grounded in budget exhaustion, not in an observed wrong value: no CloudTrail record was examined and found wrong. It is filed rather than dropped so the non-convergence is not lost; a fixer should treat 'the trajectory completes inside the check's budget' as the requirement.
Traces:   cloudtrail__events__s3.put-events-is-logged-as-a-data-event-only-for-the-bus-a-selector-names.

## Evidence
Check cloudtrail__events__s3.put-events-is-logged-as-a-data-event-only-for-the-bus-a-selector-names, verdict mismatch, from the replay of simparity-behavioral-aws-v1 against the emulator built from this checkout (3065/3434 passed, 89.3%; bootstrap_signal false — CloudTrail, EventBridge and S3 all answered).

Actual (emulator):
  File "check_cloudtrail__events__s3_put_events_is_logged_as_a_data_event_only_for_the_bus_a_selector_names.py", line 272, in run
    records = poll(...)
  File "...", line 226, in poll
    raise AssertionError(...)
  AssertionError: no PutEvents data event for the bus once the selector names it reached the trail bucket within -60s; 1 PutEvents record(s) seen
(The printed budget is negative because the check computes it as min(delivery budget, ctx.time_left() - 120 s) and only ~60 s of the check's time remained once the trail, the two buses, the bucket policy and the first delivery leg were done; the second poll therefore failed on its first iteration.)

Expected (AWS): after PutEventSelectors widens the AdvancedEventSelectors resources.ARN list to [<logged bus arn>, <quiet bus arn>] and GetEventSelectors reflects both, a subsequent PutEvents to the second bus is delivered to the trail bucket as a data-event record naming that bus, with no record for that bus timestamped from before the selector was widened and no record naming an unselected bus. Bus names, trail name, bucket name and account id are per-run values.

## Steps to Reproduce
1. Clone the repo, boot the emulator built from that checkout, and replay simparity-behavioral-aws-v1.
2. Create two EventBridge buses, an S3 bucket with the trail's delivery policy, and a single-region trail; PutEventSelectors with AdvancedEventSelectors [{eventCategory=Data, resources.type=AWS::Events::EventBus, resources.ARN=[<bus A arn>]}] and StartLogging.
3. PutEvents to both buses once per minute and read the trail bucket until a PutEvents data event naming bus A appears — note how much of the check's wall-clock budget this consumes.
4. PutEventSelectors again naming both buses, then PutEvents to bus B and poll the bucket for a data event naming bus B.
5. Observe the check aborts before polling because its remaining budget is negative ('within -60s'), with only the single bus-A record seen.
6. Expected: the whole trajectory completes inside the check's budget and the bus-B data event is delivered only for calls made after the selector was widened.
7. Re-replay cloudtrail__events__s3.put-events-is-logged-as-a-data-event-only-for-the-bus-a-selector-names to confirm the fix.
