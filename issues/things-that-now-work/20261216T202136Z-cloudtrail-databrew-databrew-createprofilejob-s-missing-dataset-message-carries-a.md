Issue-Severity: LOW
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__databrew.create-profile-job-for-missing-dataset-rejected-and-history-echoes-the-request
Issue-Key: cloudtrail__databrew.create-profile-job-for-missing-dataset-rejected-and-history-echoes-the-request|run#30|AssertionError|assert (code, named, missing in message) == ("ResourceNotFoundException", True, True), (
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.databrew#AWSGlueDataBrew
Issue-Commit: db62a63a29ba7078a650bae01b9dc7103edd4af0

# DataBrew CreateProfileJob's missing-dataset message carries a trailing period AWS does not use

> _Note: this issue was identified against the code base at commit `db62a63a29ba7078a650bae01b9dc7103edd4af0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateProfileJob

## Description
Cause 1 of 1: the ResourceNotFoundException text for a profile job created against a non-existent dataset ends with a '.' that AWS's CreateProfileJob message does not have.

AWS: CreateProfileJob naming a dataset that does not exist is refused with ResourceNotFoundException (Smithy: databrew CreateProfileJob models ResourceNotFoundException, client error) and the message "Dataset <DatasetName> wasn't found" — fixed text with the dataset name taken from the request, and NO terminal period. (The neighbouring DescribeJob not-found message in the same check does end with a period: "Job <Name> wasn't found." — that one matches, so the divergence is specific to this message.)

Emulator: ResourceNotFoundException with "Dataset sim2real-xsvc-brew-<id>-never-made wasn't found." — correct code and correct variable part, wrong fixed text (an extra '.').

Why: a client that matches the message exactly (or asserts on its ending, as this check does) treats a correctly-classified refusal as an unknown one.

Fix: the CreateProfileJob handler's not-found message text.

Traces: cloudtrail__databrew.create-profile-job-for-missing-dataset-rejected-and-history-echoes-the-request.

## Evidence
Expected: ('ResourceNotFoundException', "Dataset <name> wasn't found") — message ends with "wasn't found".
Actual: ('ResourceNotFoundException', "Dataset sim2real-xsvc-brew-4e88f14eb2b9-never-made wasn't found.").

## Steps to Reproduce
1. Create a DataBrew dataset and a profile job on it (succeeds).
2. Call CreateProfileJob with DatasetName set to a name that does not exist.
3. Compare the Error.Message to "Dataset <name> wasn't found".
