Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__elasticbeanstalk.eb-update-environment-of-an-unknown-environment-rejected-and-recorded-with-its-error
Issue-Key: cloudtrail__elasticbeanstalk.eb-update-environment-of-an-unknown-environment-rejected-and-recorded-with-its-error|run#22|AssertionError|assert rec.get("errorCode") == "InvalidParameterValueException", f"errorCode was {rec.get('errorCode')!r}: {detail}"
Issue-Finder-Service: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Commit: 17e52263d2cd977a1ef396718a8ec776320a3040

# cloudtrail__elasticbeanstalk: a refused Elastic Beanstalk write is recorded with the query-protocol error code 'InvalidParameterValue' instead of the exception name 'InvalidParameterValueException'

> _Note: this issue was identified against the code base at commit `17e52263d2cd977a1ef396718a8ec776320a3040`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateEnvironment

## Description
ONE net-new root cause in the cloudtrail__elasticbeanstalk pairing, grounded in a failing behavioral check the suite report marked neither ALREADY FILED nor OWNED (the open issue 20261229T164716Z-cloudtrail-elasticbeanstalk-no-elastic-beanstalk-api-call-is.md carries this check id, but its cause is 'no record at all' and its replay key is a different assertion; records are now served, and the record's contents are what diverge, so this is filed separately and that issue is named here so the two are not fixed twice).

Cause 1 of 1: the CloudTrail record of a REFUSED Elastic Beanstalk write names the error by the query-protocol error code the caller received rather than by the modelled exception name. Failing check id: cloudtrail__elasticbeanstalk.eb-update-environment-of-an-unknown-environment-rejected-and-recorded-with-its-error

AWS: Smithy (services/service-com-amazonaws-elasticbeanstalk-awselasticbeanstalkservice) — UpdateEnvironment takes ApplicationName (@length 1..100), EnvironmentName (@length 4..40), Description (@length 0..200) and models only InsufficientPrivilegesException (client, httpError 403, awsQueryError InsufficientPrivilegesException) and TooManyBucketsException (client, 400); the refusal for an environment the application does not have is NOT modelled, so it is served through the service's query-protocol validation surface. Recorded behavior: the caller sees HTTP 400 with Error.Code 'InvalidParameterValue' and Error.Message "No Environment found for EnvironmentName = '<EnvironmentName>'." — the sentence text ("No Environment found for EnvironmentName = ", the quoted name, the trailing period) is fixed and the name inside the quotes is taken verbatim from the request. The CloudTrail record of that same call, however, names the error by its EXCEPTION SHAPE, not by the wire code the caller saw: detail/record `errorCode` is 'InvalidParameterValueException' and `errorMessage` is the fixed generic sentence 'An unknown error occurred' (no variable parts), with `readOnly` false, `responseElements` absent, `requestParameters` carrying the submitted environmentName and description, and recipientAccountId the caller's account. That translation (wire code -> '<Code>Exception', caller message -> the generic sentence) is the requirement; the environment name and account id in any one run only fill the template.

Emulator: the record is produced, but it copies the caller-facing wire code straight into the audit record. LookupEvents returns the UpdateEnvironment record with `errorCode` 'InvalidParameterValue' where AWS records 'InvalidParameterValueException', so the check stops at `assert rec.get("errorCode") == "InvalidParameterValueException"` with `errorCode was 'InvalidParameterValue'`. (The assertions that follow — errorMessage == 'An unknown error occurred', readOnly is False, responseElements is None, requestParameters naming the environment — were never reached, so they are unverified; the errorCode mapping is the graded divergence.)

Why: CloudTrail-driven controls select on errorCode. A detection, compliance rule or EventBridge pattern written against real AWS matches 'InvalidParameterValueException' and never fires against the emulator, while anything matching the emulator's 'InvalidParameterValue' never fires against AWS. The audit record also leaks the caller-facing message surface into a field AWS keeps generic.

Fix: the CloudTrail record-authoring path where an Elastic Beanstalk refusal is turned into an AwsApiCall record — the mapping from the served error to the record's errorCode (the exception name, i.e. the wire code suffixed 'Exception' for this service's query-protocol validation refusals) and to the generic errorMessage, not the Elastic Beanstalk UpdateEnvironment handler, whose own refusal (400 / InvalidParameterValue / "No Environment found for EnvironmentName = '<name>'.") the check accepted.

Traces: cloudtrail__elasticbeanstalk.eb-update-environment-of-an-unknown-environment-rejected-and-recorded-with-its-error

## Evidence
Suite report (Total: 220/251 passed, 87.6%; Mismatched: 30 | Errored: 1), per-service line '  cloudtrail__elasticbeanstalk 2/3 (67%) 1 failed':

#### [mismatch] cloudtrail__elasticbeanstalk.eb-update-environment-of-an-unknown-environment-rejected-and-recorded-with-its-error
  File "check_cloudtrail__elasticbeanstalk_eb_update_environment_of_an_unknown_environment_rejected_and_recorded_with_its_error.py", line 125, in run
    assert rec.get("errorCode") == "InvalidParameterValueException", f"errorCode was {rec.get('errorCode')!r}: {detail}"
  AssertionError: errorCode was 'InvalidParameterValue': {"eventVersion": "1.09", "eventTime": "...", "eventSource": "elasticbeanstalk.amazonaws.com", "eventName": "UpdateEnvironment", "awsRegion": "us-west-2", ...}

Expected (AWS): the caller receives 400 / 'InvalidParameterValue' / "No Environment found for EnvironmentName = '<the requested name>'." (the emulator served exactly this — the check's refusal assertion passed), and CloudTrail records that call with errorCode 'InvalidParameterValueException' and errorMessage 'An unknown error occurred'.
Actual (emulator): the record's errorCode is 'InvalidParameterValue' — the wire code, not the exception name.

The record was otherwise found and carried eventSource 'elasticbeanstalk.amazonaws.com' and eventName 'UpdateEnvironment' (those assertions passed). The eventTime, userAgent, region, account and the generated environment name in the quoted record are per-run values and are not requirements.

## Steps to Reproduce
Boot the emulator and point botocore clients (elasticbeanstalk, cloudtrail) at it.

1. eb.create_application(ApplicationName=<run-unique app>) and eb.update_application(ApplicationName=<app>, Description=<text>) as a served positive control.
2. eb.update_environment(ApplicationName=<app>, EnvironmentName=<a name never created>, Description='never applied') — expect ClientError 400 InvalidParameterValue, message "No Environment found for EnvironmentName = '<that name>'." (this matches today).
3. Poll cloudtrail.lookup_events(LookupAttributes=[{'AttributeKey':'EventName','AttributeValue':'UpdateEnvironment'}], StartTime=<a few minutes back>) until a record whose requestParameters mention that environment name appears.
4. Parse CloudTrailEvent: AWS reports errorCode 'InvalidParameterValueException' and errorMessage 'An unknown error occurred'; the emulator reports errorCode 'InvalidParameterValue'.

Then re-replay the check id in trace_ids.
