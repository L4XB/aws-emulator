Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appflow__customer-profiles__sqs.s3-file-row-missing-unique-key-dead-lettered-and-reprocessable
Issue-Key: appflow__customer-profiles__sqs|PutIntegration|NotImplemented
Issue-Commit: 03ba8a2a1f753cf6e99d34f0b3e26a50eaa3ff34

# customer-profiles PutIntegration answers 501 NotImplemented, so no S3-to-Customer-Profiles ingestion integration can be created

> _Note: this issue was identified against the code base at commit `03ba8a2a1f753cf6e99d34f0b3e26a50eaa3ff34`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutIntegration

## Description
1 cause.

Cause 1 of 1: the customer-profiles `PutIntegration` operation is still an unimplemented scaffold stub: it answers HTTP 501 with error code `NotImplemented` and message "operation PutIntegration is scaffolded but not implemented in this emulator", so an ingestion integration can never be attached to a Customer Profiles domain.

AWS: Smithy customerprofiles PutIntegration — HTTP PUT /domains/{DomainName}/integrations, success code 200. Input: DomainName (httpLabel, required, @length 1..64, @pattern ^[a-zA-Z0-9_-]+$), Uri (@length 1..255), ObjectTypeName (@length 1..255, @pattern ^[a-zA-Z_][a-zA-Z_0-9-]*$), ObjectTypeNames (map), Tags (@length 1..50), FlowDefinition (@sensitive), RoleArn (@length 0..512, @pattern ^arn:aws:iam:.*:[0-9]+:), EventTriggerNames (@length 1..1), Scope (enum). Output (200) carries DomainName (required), Uri (required), CreatedAt (required), LastUpdatedAt (required), and optionally ObjectTypeName, ObjectTypeNames, Tags, WorkflowId, IsUnstructured, RoleArn, EventTriggerNames, Scope. Modeled errors are only AccessDeniedException (403), BadRequestException (400), InternalServerException (500), ResourceNotFoundException (404) and ThrottlingException (429) — `NotImplemented` is not among them and 501 is not a status this operation can produce. The FlowDefinition member is documented as "The configurations that control how Customer Profiles retrieves data from the source, Amazon AppFlow. Customer Profiles uses this information to create an AppFlow flow on behalf of customers", so a successful PutIntegration carrying a FlowDefinition also materializes the named AppFlow flow in the account.

Emulator: HTTP 501, Code `NotImplemented`, Message "operation PutIntegration is scaffolded but not implemented in this emulator" (fixed text apart from the operation name). The handler file still carries the scaffold marker and returns the stub error unconditionally.

Why: Customer Profiles' whole S3/AppFlow ingestion path is unusable. A client that creates a domain, a dead-letter queue and an object type and then wires an S3 source through PutIntegration gets an unmodeled 501 its SDK cannot classify (it is neither retryable throttling nor a client validation error), and nothing downstream of the integration can be exercised: no profile object is ingested from the S3 file, no row missing the unique key is dead-lettered to the configured SQS queue, and no reprocessing after fixing the file is possible.

Fix: implement the customer-profiles PutIntegration handler — validate the input against the modeled constraints, record the integration on the named domain in the service state (Uri, ObjectTypeName/ObjectTypeNames, RoleArn, Tags, EventTriggerNames, Scope, CreatedAt/LastUpdatedAt), refuse an unknown DomainName with ResourceNotFoundException (404) and a malformed request with BadRequestException (400), and return 200 with the modeled output. Where a FlowDefinition is supplied, the handler must also create the corresponding AppFlow flow in the shared appflow state.

Related but not covering this: the open issue "AppFlow DescribeFlow cannot see the flow created by Customer Profiles PutIntegration" (20261209T104327Z-appflow-describeflow-cannot-see-the-flow-created-by) is about DescribeFlow answering 404 *after* a PutIntegration that succeeded; here PutIntegration itself is refused 501, so the integration never exists at all.

Traces: appflow__customer-profiles__sqs.s3-file-row-missing-unique-key-dead-lettered-and-reprocessable; stub handler at services/service-com-amazonaws-customerprofiles-customerprofiles-20200815/src/ops/put_integration.rs (lines 3-12 carry the "SCAFFOLDED, NOT IMPLEMENTED" marker).

## Evidence
Check appflow__customer-profiles__sqs.s3-file-row-missing-unique-key-dead-lettered-and-reprocessable errors on PutIntegration:

  botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the PutIntegration operation: operation PutIntegration is scaffolded but not implemented in this emulator

Expected: HTTP 200 with the modeled PutIntegrationResponse (DomainName, Uri, CreatedAt, LastUpdatedAt required; ObjectTypeName/ObjectTypeNames/Tags/WorkflowId/IsUnstructured/RoleArn/EventTriggerNames/Scope as applicable).
Actual: HTTP 501, Code="NotImplemented", Message="operation PutIntegration is scaffolded but not implemented in this emulator" — an error code and status that the operation does not model.

The check reaches PutIntegration only after every prerequisite succeeds: kms CreateKey with a profile.amazonaws.com key policy, sqs CreateQueue + SetQueueAttributes granting profile.amazonaws.com sqs:SendMessage, s3 CreateBucket + PutBucketPolicy granting appflow.amazonaws.com s3:ListBucket/s3:GetObject, and customer-profiles CreateDomain with DefaultEncryptionKey and DeadLetterQueueUrl — so the 501 is the first and only divergence.

Model basis: Smithy customerprofiles PutIntegration, http PUT /domains/{DomainName}/integrations code 200; errors AccessDeniedException(403), BadRequestException(400), InternalServerException(500), ResourceNotFoundException(404), ThrottlingException(429); FlowDefinition member documentation ("Customer Profiles uses this information to create an AppFlow flow on behalf of customers").

Handler: services/service-com-amazonaws-customerprofiles-customerprofiles-20200815/src/ops/put_integration.rs still declares "//! SCAFFOLDED, NOT IMPLEMENTED: this operation answers HTTP 501 NotImplemented".

## Steps to Reproduce
1. Boot the emulator.
2. kms CreateKey; sqs CreateQueue and SetQueueAttributes with a policy allowing profile.amazonaws.com sqs:SendMessage; s3 CreateBucket and PutBucketPolicy allowing appflow.amazonaws.com s3:ListBucket/s3:GetObject.
3. customer-profiles CreateDomain with DefaultExpirationDays, DefaultEncryptionKey=<key arn>, DeadLetterQueueUrl=<queue url>.
4. Call customer-profiles PutIntegration (PUT /domains/<domain>/integrations) for that domain with a FlowDefinition describing the S3 source and the CustomerProfiles destination.
5. Observe HTTP 501 NotImplemented instead of 200 with the integration.
6. Replay check appflow__customer-profiles__sqs.s3-file-row-missing-unique-key-dead-lettered-and-reprocessable to confirm the fix.
