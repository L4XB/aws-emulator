Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__elasticbeanstalk.eb-update-environment-of-an-unknown-environment-rejected-and-recorded-with-its-error
Issue-Key: cloudtrail__elasticbeanstalk.eb-update-environment-of-an-unknown-environment-rejected-and-recorded-with-its-error|run#14|AssertionError|assert got == ("InvalidParameterValue", expected_msg), (
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Commit: 653839e724ae5f40e3ed1395dc4cf40f03f81638

# cloudtrail__elasticbeanstalk: UpdateEnvironment of an unknown environment is refused with the wrong InvalidParameterValue message ('Environment not found with Name: … in account …' instead of "No Environment found for EnvironmentName = '<name>'.")

> _Note: this issue was identified against the code base at commit `653839e724ae5f40e3ed1395dc4cf40f03f81638`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateEnvironment

## Description
Cause 1 of 1: the not-found refusal message for UpdateEnvironment diverges from AWS's wording, so the check stops at the refusal and never reaches the CloudTrail assertions behind it.

AWS: Smithy (services/service-com-amazonaws-elasticbeanstalk-awselasticbeanstalkservice/smithy-model/com-amazonaws-elasticbeanstalk-awselasticbeanstalkservice.json): UpdateEnvironment input ApplicationName @length 1..100, EnvironmentName @length 4..40, Description @length 0..200; the only modelled errors are InsufficientPrivilegesException (403) and TooManyBucketsException (400) — a missing environment is NOT a modelled error shape, so this is recorded behavior only. The recording shows HTTP 400 with the query-protocol error code 'InvalidParameterValue' and Error.Message "No Environment found for EnvironmentName = '<EnvironmentName>'." Fixed text: "No Environment found for EnvironmentName = '" and the closing "'." Variable part: <EnvironmentName> is the EnvironmentName taken verbatim from the request — no account id appears anywhere in this message. Behind the refusal the recording also requires the CloudTrail record of the refused write (eventSource elasticbeanstalk.amazonaws.com, errorCode 'InvalidParameterValueException' — the exception shape, not the query code the caller sees — errorMessage "An unknown error occurred", readOnly false, no responseElements, requestParameters carrying environmentName and description); those assertions were never reached because the message check fails first.

Emulator: HTTP 400 with the right code 'InvalidParameterValue' and Error.Message "Environment not found with Name: <EnvironmentName> in account '<accountId>'" — a different sentence, different punctuation, and an extra account-id clause AWS does not emit for this operation.

Why: the error code is shared across every Beanstalk InvalidParameterValue refusal, so the message text is the only discriminator a caller has for 'the environment does not exist'. A client or CLI user matching AWS's sentence does not match, and any retry/branching keyed on it misfires.

Note for the fixer: this is the EXACT INVERSE of the still-open wire issue 20270101T012133Z-elasticbeanstalk-3-causes-environment-not-found-and-option.md, which asserts the opposite template ('Environment not found with Name: … in account …') as AWS's wording for UpdateEnvironment/TerminateEnvironment, and of the resolved 20261217T001832Z-elasticbeanstalk-environment-not-found-is-reported-with-the-wrong.md. The behavioral recording replayed here shows AWS answering "No Environment found for EnvironmentName = '<name>'." for UpdateEnvironment naming an environment its application does not have. The two corpora disagree and the fixer must reconcile them rather than flipping the string back and forth; this issue is grounded in the behavioral recording.

Fix: the shared environment-lookup not-found refusal in the elasticbeanstalk service crate — the formatter the environment-mutation handlers raise when EnvironmentName/EnvironmentId resolves to nothing, which must interpolate only the requested EnvironmentName into AWS's sentence.

Traces: cloudtrail__elasticbeanstalk.eb-update-environment-of-an-unknown-environment-rejected-and-recorded-with-its-error.

## Evidence
Failing check cloudtrail__elasticbeanstalk.eb-update-environment-of-an-unknown-environment-rejected-and-recorded-with-its-error [mismatch]:

  File "check_cloudtrail__elasticbeanstalk_eb_update_environment_of_an_unknown_environment_rejected_and_recorded_with_its_error.py", line 111, in run
    assert got == ("InvalidParameterValue", expected_msg)
  AssertionError: UpdateEnvironment of an unknown environment answered ('InvalidParameterValue', "Environment not found with Name: s2r-nx-e509959dc2e7 in account '000000000000'")

Expected (from the check, which encodes the recorded AWS response):
  code:    InvalidParameterValue
  message: "No Environment found for EnvironmentName = '<missing-env-name>'."
Actual:
  code:    InvalidParameterValue
  message: "Environment not found with Name: <missing-env-name> in account '<account-id>'"

The name 's2r-nx-e509959dc2e7' and the account id in the actual text are this run's generated values, not part of the requirement: the template's only variable part is the EnvironmentName echoed from the request.

Because the call is refused with the wrong text, the check aborts before its CloudTrail assertions (errorCode 'InvalidParameterValueException', errorMessage 'An unknown error occurred', readOnly=false, responseElements absent, requestParameters.environmentName/description, recipientAccountId) are exercised; those remain unverified.

## Steps to Reproduce
1. git_clone(); run_behavioral_suite().
2. Or directly: create an Elastic Beanstalk application (CreateApplication), then call UpdateEnvironment with that ApplicationName and an EnvironmentName that was never created (4..40 chars) and any Description.
3. The call answers HTTP 400. Read Error.Code and Error.Message from the query-protocol ErrorResponse body: the code must be 'InvalidParameterValue' and the message must be exactly "No Environment found for EnvironmentName = '<the EnvironmentName sent>'." — with no account-id clause.
4. After fixing the message, re-replay the check so the CloudTrail half of it (errorCode 'InvalidParameterValueException', errorMessage 'An unknown error occurred', readOnly=false, no responseElements) is exercised for the first time; it may reveal further divergences behind this one.
