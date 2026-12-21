Issue-Source: trace-sweep-divergence
Issue-Trace: rds-create-db-instance-dbname-forms-before-storage-check
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rds-create-db-instance-dbname-forms-before-storage-check rds-create-db-instance-empty-engine-version-storage-check rds-describe-db-instances-unsigned-request-refused rds-export-task-db-snapshot-source-not-found
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds|CreateDBInstance|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: rds|CreateDBInstance|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: rds|DescribeDBInstances|4xx->5xx|$.ErrorResponse
Issue-Key: rds|DescribeDBInstances|4xx->5xx|$headers.content-type
Issue-Key: rds|DescribeDBInstances|4xx->5xx|status
Issue-Key: rds|StartExportTask|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: 3724f34bf9b53752bedffa9a38f8cf36322ca85e

# rds: refusals carry the wrong error code, the wrong message and the wrong envelope

> _Note: this issue was identified against the code base at commit `3724f34bf9b53752bedffa9a38f8cf36322ca85e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDBInstance

## Description
4 causes with one shared fault: when the emulator refuses a request it does not reproduce AWS's refusal — the error code, the message text, or in one case the whole error envelope and its content type are wrong.

Cause 1 of 4: CreateDBInstance refuses on DBName form before it reaches the storage check.
AWS: Smithy: CreateDBInstance models 25 errors, none of which is InvalidParameterValue or InvalidParameterCombination, so both are undeclared common refusals — their shape is recorded behavior only. The recording shows that for a request that names both an invalid-form DBName and an out-of-range AllocatedStorage, AWS refuses with HTTP 400, Error.Code 'InvalidParameterCombination' and the message 'Invalid storage size for engine name <Engine> and storage type <StorageType>: <AllocatedStorage>'. The fixed text is 'Invalid storage size for engine name ' / ' and storage type ' / ': '; the engine name, storage type and size are the request's values. The requirement this trace pins is the evaluation ORDER: the storage-size check is answered first, so the DBName form never decides the response.
Emulator: answers 400 with Error.Code 'InvalidParameterValue' and the message 'DBName must begin with a letter and contain only alphanumeric characters.' — the DBName check short-circuits first.
Why: a client that fixes the fault the emulator reported still gets a refusal on the next attempt (and vice versa against AWS), so error-driven remediation loops diverge and never terminate in the same place.
Fix: the CreateDBInstance handler's validation ordering — the storage-size check must precede the DBName-form check.
Traces: rds-create-db-instance-dbname-forms-before-storage-check#task#2.

Cause 2 of 4: the same refusal class is coded InvalidParameterValue instead of InvalidParameterCombination.
AWS: recorded behavior only — HTTP 400 with Error.Code 'InvalidParameterCombination' for a storage size that is illegal for the requested engine/storage-type pair (the code says the fault is the combination of parameters, not one parameter's value).
Emulator: answers the same 400 with Error.Code 'InvalidParameterValue'.
Why: clients and SDK retry/classification logic branch on Error.Code; a combination fault reported as a single-value fault is routed to the wrong handler and attributed to the wrong request member.
Fix: the CreateDBInstance validation error construction for the engine/storage-type/size rule.
Traces: rds-create-db-instance-dbname-forms-before-storage-check#task#3 (cluster also covers rds-create-db-instance-empty-engine-version-storage-check#task#1 and #task#2).

Cause 3 of 4: an unsigned request is answered with a 500 in the wrong protocol envelope.
AWS: recorded behavior only (auth refusals are not modeled per-operation). A request carrying no SigV4 Authorization header is refused with HTTP 403, Content-Type 'text/xml', and an ErrorResponse document whose Error.Type is 'Sender', Error.Code is 'MissingAuthenticationToken' and Error.Message is 'Request is missing Authentication Token', alongside ResponseMetadata/RequestId. That status, code and message are fixed text; only the request id varies.
Emulator: answers HTTP 500 with Content-Type 'application/x-amz-json-1.1' and no ErrorResponse document at all.
Why: the refusal is indistinguishable from an emulator crash — a client sees a retryable server fault instead of a terminal credential error, so it retries an unsignable request indefinitely instead of failing fast; and because the body is JSON, an awsQuery client cannot deserialize the error at all.
Fix: the request-authentication rejection path must emit the service's awsQuery/XML ErrorResponse envelope with status 403, not fall through to the generic JSON 500.
Traces: rds-describe-db-instances-unsigned-request-refused#task#2.

Cause 4 of 4: StartExportTask's missing-snapshot message is worded the emulator's way.
AWS: Smithy: StartExportTask models DBSnapshotNotFoundFault (awsQueryError code 'DBSnapshotNotFound', HTTP 404) — the status and code match; only the message diverges. The recorded message's fixed text is 'Could not find snapshot with name ', followed by the snapshot identifier taken from the request's SourceArn.
Emulator: answers 404 with 'DBSnapshot <identifier> not found.'.
Why: the message is part of the refusal contract; a client that surfaces or matches on it reports text AWS never produces, and the sentence form differs from every sibling not-found message recorded for this service.
Fix: the StartExportTask handler's DBSnapshotNotFoundFault message construction.
Traces: rds-export-task-db-snapshot-source-not-found#task#5.

## Evidence
rds-create-db-instance-dbname-forms-before-storage-check#task#2 (cluster also: #task#5, #task#8) CreateDBInstance 400/400 — $.ErrorResponse.Error.Code expected 'InvalidParameterCombination', got 'InvalidParameterValue'; $.ErrorResponse.Error.Message expected 'Invalid storage size for engine name mariadb and storage type gp2: 1', got 'DBName must begin with a letter and contain only alphanumeric characters.'.

#task#3 (cluster also: #task#6, #task#9, rds-create-db-instance-empty-engine-version-storage-check#task#1, #task#2) CreateDBInstance 400/400 — $.ErrorResponse.Error.Code expected 'InvalidParameterCombination', got 'InvalidParameterValue'.

rds-describe-db-instances-unsigned-request-refused#task#2 DescribeDBInstances — expected status 403, got 500; $.ErrorResponse expected {'Error': {'Type': 'Sender', 'Code': 'MissingAuthenticationToken', 'Message': 'Request is missing Authentication Token'}, 'RequestId': ...}, got None; $headers.content-type expected 'text/xml', got 'application/x-amz-json-1.1'.

rds-export-task-db-snapshot-source-not-found#task#5 StartExportTask 404/404 — $.ErrorResponse.Error.Message expected 'Could not find snapshot with name <snapshot-id>', got 'DBSnapshot <snapshot-id> not found.'.

## Steps to Reproduce
1. Replay fixture rds-create-db-instance-dbname-forms-before-storage-check. task#2: CreateDBInstance naming both an invalid-form DBName and AllocatedStorage=1 for engine mariadb / storage type gp2 — observe the DBName message under code InvalidParameterValue instead of the storage-size message under InvalidParameterCombination. task#3: the same request with a valid DBName — observe code InvalidParameterValue instead of InvalidParameterCombination.
2. Replay fixture rds-describe-db-instances-unsigned-request-refused, task#2: send DescribeDBInstances with no Authorization header — observe HTTP 500 with Content-Type application/x-amz-json-1.1 instead of HTTP 403 text/xml carrying ErrorResponse/Error/Code MissingAuthenticationToken.
3. Replay fixture rds-export-task-db-snapshot-source-not-found, task#5: StartExportTask whose SourceArn names a nonexistent DB snapshot — observe the message 'DBSnapshot <id> not found.' instead of 'Could not find snapshot with name <id>'.
