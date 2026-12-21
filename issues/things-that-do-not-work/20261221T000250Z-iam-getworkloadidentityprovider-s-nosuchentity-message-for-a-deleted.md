Issue-Severity: LOW
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam.workload-identity-provider-name-reused-after-deletion-gets-new-id
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam.workload-identity-provider-name-reused-after-deletion-gets-new-id|run#18|AssertionError|assert (code, message) == (
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 3e4021e1fa60a5d386f5b1fe3c7bbc56e197e42e

# iam: GetWorkloadIdentityProvider's NoSuchEntity message for a deleted provider names the ARN instead of AWS's "The Workload Identity Provider with name <name> cannot be found."

> _Note: this issue was identified against the code base at commit `3e4021e1fa60a5d386f5b1fe3c7bbc56e197e42e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetWorkloadIdentityProvider

## Description
Cause 1 of 1: the NoSuchEntity message IAM returns when a workload identity provider has been deleted is not AWS's wording.

AWS: Smithy — GetWorkloadIdentityProvider declares NoSuchEntityException (awsQueryError code NoSuchEntity, httpError 404) alongside InvalidInputException and ServiceFailureException. Once DeleteWorkloadIdentityProvider's deletion task reports SUCCEEDED, reading the provider by its ARN is refused 404 NoSuchEntity with message `The Workload Identity Provider with name <name> cannot be found.` — fixed text "The Workload Identity Provider with name " + " cannot be found.", whose single variable part is the provider NAME (the ProviderName the create named, not the ARN); this follows IAM's house wording for a missing entity (cf. "The role with name <name> cannot be found.").
Emulator: the status code and code are right, but the message is `Workload identity provider not found for arn arn:aws:iam::<account>:workload-identity-provider/<name>` — different fixed text and an ARN where AWS puts the bare name.
Why: a client that matches IAM's missing-entity wording (error-message assertions, operators reading the text, SDK-level retry/branch logic keyed on it) does not recognise the refusal, and the message exposes an ARN where every other IAM entity reports a name.
Fix: the message produced by the GetWorkloadIdentityProvider handler's not-found path (and the lookup helper it shares), so the NoSuchEntity refusal carries the entity NAME in IAM's standard sentence.
Note: 20261220T162013Z-iam-createworkloadidentityprovider-duplicate-trust-domain-refusal-says-provider.md owns the CreateWorkloadIdentityProvider duplicate-trust-domain refusal wording; it does not name this read-path message, which is why this is filed separately.
Failing check: iam.workload-identity-provider-name-reused-after-deletion-gets-new-id

## Evidence
Expected ('NoSuchEntity', 'The Workload Identity Provider with name <provider name> cannot be found.').
Got ('NoSuchEntity', 'Workload identity provider not found for arn arn:aws:iam::<account>:workload-identity-provider/<provider name>').
Everything before it passes: CreateWorkloadIdentityProvider returns the expected ARN, an AWPA-prefixed ProviderId and an https OidcIssuerUri, DeleteWorkloadIdentityProvider returns a DeletionTaskId and GetWorkloadIdentityProviderDeletionStatus reaches SUCCEEDED naming the ARN — only the read-after-delete message diverges, so the name-reuse legs after it were never reached.

## Steps to Reproduce
1. CreateWorkloadIdentityProvider(ProviderName=<name>, Scheme=SPIFFE, WorkloadIdentityDomain=<domain>, ResourceScope=ACCOUNT).
2. DeleteWorkloadIdentityProvider(WorkloadIdentityProviderArn=arn:aws:iam::<account>:workload-identity-provider/<name>) and poll GetWorkloadIdentityProviderDeletionStatus until Status=SUCCEEDED.
3. GetWorkloadIdentityProvider(WorkloadIdentityProviderArn=<that arn>) and compare the refusal: expect 404 NoSuchEntity 'The Workload Identity Provider with name <name> cannot be found.'; observed the ARN-naming message above.
