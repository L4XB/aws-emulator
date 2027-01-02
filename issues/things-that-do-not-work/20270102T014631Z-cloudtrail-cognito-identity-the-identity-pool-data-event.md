Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__cognito-identity.identity-pool-data-events-are-delivered-only-once-a-selector-names-them
Issue-Key: cloudtrail__cognito-identity.identity-pool-data-events-are-delivered-only-once-a-selector-names-them|run#65|Timeout|time.sleep(_DELIVERY_POLL_S)
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.cognitoidentity#AWSCognitoIdentityService
Issue-Commit: 653839e724ae5f40e3ed1395dc4cf40f03f81638

# cloudtrail__cognito-identity: the identity-pool data-event selector scenario reaches no verdict — a logging trail delivers no S3 log file, so the check is killed at its 60 s budget in the delivery poll

> _Note: this issue was identified against the code base at commit `653839e724ae5f40e3ed1395dc4cf40f03f81638`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutEventSelectors

## Description
Cause 1 of 1: the CloudTrail→S3 delivery pipeline produces nothing for a trail that reports IsLogging=true, so the check that proves identity-pool data events are logged only once an advanced event selector names them never reaches any assertion — it is killed in its delivery poll loop.

AWS: recorded behavior only for the timing; the documented contract the check encodes is: PutEventSelectors accepts an AdvancedEventSelectors set naming eventCategory=Data and resources.type=AWS::Cognito::IdentityPool and GetEventSelectors reads it back unchanged (and drops any basic EventSelectors); a trail that IsLogging delivers log-file objects under AWSLogs/<account>/CloudTrail/<region>/ at an average of about 5 minutes; cognito-identity:TagResource is recorded as a Management event (eventCategory 'Management', managementEvent true) and appears in event history; GetId/GetOpenIdToken against a pool covered by the data selector are recorded as Data events (eventCategory 'Data', managementEvent false) with resources carrying type AWS::Cognito::IdentityPool and the pool's ARN, with requestParameters.logins kept as a MAP whose values are obscured (HIDDEN_DUE_TO_SECURITY_REASONS) and the raw ID token nowhere in the bytes; and GetTrailStatus reports LatestDeliveryTime with no LatestDeliveryError.

Emulator: the check is stopped by the runner after 60.0 s with no assertion verdict. The only unbounded wait in the body is the delivery loop that polls the trail's S3 prefix for the management marker (a cognito-identity:TagResource carrying a per-round token) and for pool B's data events; every other step is a bounded control-plane call. Hypothesis (consistent with the two open issues named below, which report the same pipeline): the trail reports IsLogging=true but writes no log-file object at all, so the loop polls to its budget and the runner kills the check.

Why: every assertion in this scenario — the data/management partition, the resources[].type the selector matched on, the redaction of the federated token, the absence of data events before the selector was applied, and the event-history partition — is unverifiable against this emulator. A customer cannot observe, audit or cost-control identity-pool data events at all, and nothing downstream of CloudTrail delivery (Athena, log analysis, security tooling) can be exercised.

The closest open issues are 20261206T125406Z-cloudtrail-cognito-identity-a-trail-reporting-islogging-true--r2.md and 20261207T235805Z-cloudtrail-cognito-identity-a-trail-reporting-islogging-true-883f7c.md, which report the same missing S3 delivery for this service pair. The replay report does NOT mark this check as owned by either, so it is filed here with them named; if one fix closes all three, each must still be re-replayed.

Fix: the CloudTrail trail delivery path in the cloudtrail service crate — the component that, for a trail with IsLogging=true, batches recorded events into gzipped log-file objects under the configured bucket's AWSLogs/<account>/CloudTrail/<region>/ prefix and advances GetTrailStatus.LatestDeliveryTime; and, behind it, the selector-evaluation step that decides which cognito-identity calls are emitted as Data records.

Traces: cloudtrail__cognito-identity.identity-pool-data-events-are-delivered-only-once-a-selector-names-them.

## Evidence
Failing check cloudtrail__cognito-identity.identity-pool-data-events-are-delivered-only-once-a-selector-names-them [mismatch]:

  Error: Check timed out after 60.0s

No assertion was reported, so the check did not get past its delivery poll. The body's own diagnostics (never printed, because the kill is external) would have named: the trail name, the bucket, the marker token, the number of polls, the number of objects read under AWSLogs/<account>/CloudTrail/<region>/, and GetTrailStatus's IsLogging / LatestDeliveryTime / LatestDeliveryError.

What the check requires, in order, once delivery works:
  - PutEventSelectors echoes the submitted AdvancedEventSelectors and GetEventSelectors returns them unchanged, with no basic EventSelectors left;
  - a cognito-identity:TagResource marker record is delivered in an S3 log file with eventCategory 'Management' and managementEvent true;
  - GetId and GetOpenIdToken against the selector-covered pool are delivered with eventSource 'cognito-identity.amazonaws.com', eventCategory 'Data', managementEvent false, resources[].type 'AWS::Cognito::IdentityPool' and that pool's ARN and accountId;
  - requestParameters is non-null and keeps the `logins` MAP with its values replaced by the redaction literal, and the presented ID token appears nowhere in the record;
  - no data-event record for the pool exercised BEFORE the selector was applied is ever delivered;
  - GetTrailStatus reports LatestDeliveryTime at/after the marker and no LatestDeliveryError;
  - LookupEvents returns the management marker but no identity-pool data events.

None of these is observable today.

## Steps to Reproduce
1. git_clone(); run_behavioral_suite() and observe cloudtrail__cognito-identity.identity-pool-data-events-are-delivered-only-once-a-selector-names-them time out at 60 s.
2. Or directly: create an S3 bucket with a CloudTrail-write bucket policy, CreateTrail + StartLogging against it, confirm GetTrailStatus reports IsLogging=true, then make any management call (e.g. cognito-identity TagResource on an identity pool).
3. List the bucket under AWSLogs/<account>/CloudTrail/<region>/ repeatedly: no log-file object appears, and GetTrailStatus never reports a LatestDeliveryTime. That is the blocked step.
4. Once log files are delivered, apply AdvancedEventSelectors naming eventCategory=Data and resources.type=AWS::Cognito::IdentityPool for one pool, call GetId/GetOpenIdToken against a covered pool and an uncovered pool, and re-replay the check to verify the Data/Management partition, the resources entries, the logins redaction and the event-history partition.
