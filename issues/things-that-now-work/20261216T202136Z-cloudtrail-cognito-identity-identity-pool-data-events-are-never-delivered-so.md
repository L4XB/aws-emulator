Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__cognito-identity.identity-pool-data-events-are-delivered-only-once-a-selector-names-them
Issue-Key: cloudtrail__cognito-identity.identity-pool-data-events-are-delivered-only-once-a-selector-names-them|run#65|Timeout|time.sleep(_DELIVERY_POLL_S)
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.cognitoidentity#AWSCognitoIdentityService
Issue-Commit: db62a63a29ba7078a650bae01b9dc7103edd4af0

# Identity-pool data events are never delivered, so the selector-widening check never reaches a verdict

> _Note: this issue was identified against the code base at commit `db62a63a29ba7078a650bae01b9dc7103edd4af0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCredentialsForIdentity

## Description
Cause 1 of 1: a logging trail whose advanced event selectors name Cognito identity-pool data events delivers no log file carrying them, so the check that proves such events appear only once a selector names them never terminates.

AWS: with a trail logging and an advanced event selector naming resources.type AWS::CognitoIdentity::IdentityPool, identity-pool data-plane calls are written to the trail's S3 bucket as gzipped log files within minutes; before the selector names them, the same calls produce no data event. Recorded behavior only (the Smithy model describes no delivery semantics).

Emulator: the check is killed at 60s ("Check timed out after 60.0s") while polling the trail bucket — no log file carrying the identity-pool data events ever appears, so neither the negative state nor the positive state can be observed.

Why: a client cannot verify data-event coverage for identity pools; a poll for the delivered object hangs instead of failing, and selector changes are unobservable.

Fix: the trail's log-file delivery path and the data-event matcher for AWS::CognitoIdentity::IdentityPool. Open issues 20261206T125406Z-cloudtrail-cognito-identity-a-trail-reporting-islogging-true--r2.md and 20261207T235805Z-cloudtrail-cognito-identity-a-trail-reporting-islogging-true-883f7c.md report the same family (no S3 log file at all from a trail reporting IsLogging=true); this check is not carried by either and is not marked owned.

Traces: cloudtrail__cognito-identity.identity-pool-data-events-are-delivered-only-once-a-selector-names-them.

## Evidence
Expected: after widening the trail's AdvancedEventSelectors to name the identity pool, a gzipped log object containing the identity-pool data events appears in the trail bucket (and none before).
Actual: "Check timed out after 60.0s" — no log object observed.

## Steps to Reproduce
1. Create a logging trail on a bucket it may write to; confirm IsLogging=true.
2. Exercise identity-pool data-plane calls with no data selector, then PutEventSelectors naming resources.type AWS::CognitoIdentity::IdentityPool and repeat them.
3. Poll the trail bucket for the delivered log files; observe none arrive.
