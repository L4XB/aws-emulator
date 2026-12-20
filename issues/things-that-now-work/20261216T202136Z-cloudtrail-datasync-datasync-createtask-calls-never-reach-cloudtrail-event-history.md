Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__datasync.create-task-with-missing-location-rejected-and-history-carries-the-task-arn
Issue-Key: cloudtrail__datasync.create-task-with-missing-location-rejected-and-history-carries-the-task-arn|run#32|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.datasync#FmrsService
Issue-Commit: db62a63a29ba7078a650bae01b9dc7103edd4af0

# DataSync CreateTask calls never reach CloudTrail event history

> _Note: this issue was identified against the code base at commit `db62a63a29ba7078a650bae01b9dc7103edd4af0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
LookupEvents

## Description
Cause 1 of 1: neither the accepted nor the refused DataSync CreateTask is recorded in CloudTrail event history.

AWS: DataSync is CloudTrail-supported; CreateTask appears in event history with eventSource datasync.amazonaws.com, requestParameters echoing the members sent (including the task name and the location ARNs), responseElements carrying the created task ARN, and errorCode/errorMessage when the call is refused for a location that does not exist. Recorded behavior only.

Emulator: a LookupEvents poll finds CreateTask records for 0 of the 2 task names, and the set of request members seen is empty ([]).

Why: a client cannot audit transfer-task creation or the refusal that names a missing location, and a poll waiting for either record never completes.

Fix: the CloudTrail event-history recorder/state — DataSync operations must emit management events (served and refused) with their requestParameters and the created task ARN.

Traces: cloudtrail__datasync.create-task-with-missing-location-rejected-and-history-carries-the-task-arn.

## Evidence
Expected: event history holds a CreateTask record for each of the 2 task names, the refused one carrying its errorCode and the accepted one the task ARN.
Actual: AssertionError "event history held CreateTask records for 0 of the 2 task names before the wait ran out; request member sets seen: []".

## Steps to Reproduce
1. Create DataSync locations and call CreateTask once validly and once naming a location ARN that does not exist.
2. Poll cloudtrail LookupEvents for EventName=CreateTask.
3. Observe no records.
