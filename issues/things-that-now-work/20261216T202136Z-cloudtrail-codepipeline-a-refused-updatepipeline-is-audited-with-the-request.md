Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__codepipeline.refused-update-pipeline-is-audited-with-its-error-and-consumes-no-version-rejected
Issue-Key: cloudtrail__codepipeline.refused-update-pipeline-is-audited-with-its-error-and-consumes-no-version-rejected|run#53|AssertionError|assert audits == want, f"UpdatePipeline records {audits!r}, expected {want!r}"
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Commit: db62a63a29ba7078a650bae01b9dc7103edd4af0

# A refused UpdatePipeline is audited with the request body AWS omits from the record

> _Note: this issue was identified against the code base at commit `db62a63a29ba7078a650bae01b9dc7103edd4af0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdatePipeline

## Description
Cause 1 of 1: the CloudTrail record for a refused CodePipeline UpdatePipeline echoes requestParameters.pipeline, which AWS leaves out of a refused call's record.

AWS: an UpdatePipeline refused with InvalidActionDeclarationException ("Action <action name> declares <n> input artifacts which is more than the maximum count (0)" — fixed text with the action name and count from the request) is recorded with eventSource codepipeline.amazonaws.com, errorCode and errorMessage, and with NEITHER requestParameters.pipeline NOR responseElements.pipeline. The accepted calls around it do carry requestParameters.pipeline (name, version, stage data) and responseElements.pipeline.version. Recorded behavior only.

Emulator: the refused record carries errorCode/errorMessage correctly, but also requestParameters.pipeline — ('<pipeline name>', 2, 'refused revision') — where AWS records nothing. responseElements is correctly absent.

Why: an audit consumer that distinguishes applied from rejected changes by the presence of the request body sees a rejected edit as if its declaration had been submitted for change, and reads a pipeline version that was never consumed.

Fix: the CloudTrail record serializer for codepipeline UpdatePipeline — omit requestParameters on a refused call.

Traces: cloudtrail__codepipeline.refused-update-pipeline-is-audited-with-its-error-and-consumes-no-version-rejected.

## Evidence
Expected refused record tuple: ('codepipeline.amazonaws.com', 'InvalidActionDeclarationException', 'Action Hold declares 1 input artifacts which is more than the maximum count (0)', None, None).
Actual: ('codepipeline.amazonaws.com', 'InvalidActionDeclarationException', 'Action Hold declares 1 input artifacts which is more than the maximum count (0)', ('<pipeline>', 2, 'refused revision'), None).

## Steps to Reproduce
1. Create a pipeline and update it once successfully (version 2).
2. Call UpdatePipeline with a manual-approval action that declares an input artifact — refused with InvalidActionDeclarationException.
3. Find the three UpdatePipeline records by RequestId in cloudtrail LookupEvents and inspect requestParameters/responseElements of the refused one.
