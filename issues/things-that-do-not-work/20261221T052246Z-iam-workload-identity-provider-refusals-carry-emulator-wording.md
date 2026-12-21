Issue-Source: trace-sweep-divergence
Issue-Trace: iam-workload-identity-provider-none-scheme-domain-rules
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iam-workload-identity-provider-none-scheme-domain-rules iam-workload-identity-provider-spiffe-lifecycle iam-workload-identity-provider-tags-signers-deletion
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam|CreateWorkloadIdentityProvider|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: iam|CreateWorkloadIdentityProvider|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: iam|DeleteWorkloadIdentityProvider|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: iam|GetWorkloadIdentityProviderDeletionStatus|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 69d9db06ae0575dfe5327f57bce73d250b912407

# iam workload identity provider refusals carry emulator wording and the wrong error code

> _Note: this issue was identified against the code base at commit `69d9db06ae0575dfe5327f57bce73d250b912407`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateWorkloadIdentityProvider

## Description
Four net-new causes in the iam emulator's workload-identity-provider refusal surface. Every one replays with the right HTTP status; what diverges is the error CODE and/or the error MESSAGE, both of which are requirements of the error class. All four must be closed.

Cause 1 of 4: CreateWorkloadIdentityProvider refuses Scheme=NONE + WorkloadIdentityDomain with the wrong error code AND the wrong sentence.
AWS: Smithy (services/service-com-amazonaws-iam-awsidentitymanagementv20100508/smithy-model/com-amazonaws-iam-awsidentitymanagementv20100508.json) — CreateWorkloadIdentityProvider input carries Scheme (workloadIdentityProviderSchemeType, required, enum NONE|SPIFFE) and the optional WorkloadIdentityDomain (WorkloadIdentityDomainType, @length 1..64); the scheme enum documents NONE as "Renders the path alone, with neither the spiffe:// prefix nor the domain", so a NONE-scheme provider has no trust domain to carry. The modeled client errors are InvalidInputException (InvalidInput/400), EntityAlreadyExistsException (EntityAlreadyExists/409), ConcurrentModificationException, LimitExceededException. The code and message this combination actually gets back are recorded behavior only: HTTP 400 with Error.Code 'ValidationError' and Error.Message 'Domain must be omitted when Scheme is NONE.' — the whole sentence is fixed text for this error class, with no variable part taken from the request. Note that the code AWS returns here ('ValidationError') is the generic query-protocol validation code and is NOT the modeled InvalidInput: it is attested by the recording, and the recording is what a client sees.
Emulator: status 400 is right, but Error.Code is 'InvalidInput' and Error.Message is the emulator's own sentence 'WorkloadIdentityDomain must not be specified when Scheme is NONE.' — a different code and different fixed text (it names the request member rather than wording the rule as AWS does).
Why: a client branches on Error.Code first. Code handling input-validation refusals on 'ValidationError' sees an unknown 'InvalidInput' code and takes a retry/propagate path instead of surfacing a bad-request to the caller; message-matching test suites and runbooks do not recognise the refusal at all.
Fix: the CreateWorkloadIdentityProvider request-validation path and its error serializer in the IAM service crate (services/service-com-amazonaws-iam-awsidentitymanagementv20100508/src/ops/) — emit the ValidationError code and AWS's fixed sentence for the NONE-scheme-with-domain rule.
Traces: iam-workload-identity-provider-none-scheme-domain-rules#task#1 (verdict mismatch, 400 on both sides), same cluster also iam-workload-identity-provider-none-scheme-domain-rules#task#2.

Cause 2 of 4: DeleteWorkloadIdentityProvider's NoSuchEntity refusal is emulator-worded.
AWS: Smithy DeleteWorkloadIdentityProvider errors include NoSuchEntityException (errorKind client, httpError 404, awsQueryError NoSuchEntity/404); its only input is the required WorkloadIdentityProviderArn (arnType). The model carries no message text, so the sentence is recorded behavior only: IAM words it as the fixed text 'The Workload Identity Provider with name ' + <ProviderName> + ' cannot be found.' The ONLY variable part is the provider NAME — the trailing name component parsed out of the requested ARN — and the entity is spelled 'Workload Identity Provider' in title case with a trailing period. The same template for this entity is independently attested by open issues 20261220T162013Z-iam-createworkloadidentityprovider-duplicate-trust-domain-refusal-says-provider.md and 20261221T000250Z-iam-getworkloadidentityprovider-s-nosuchentity-message-for-a-deleted.md (both for OTHER operations; neither carries this step's replay key, which replay reports with owned_by empty).
Emulator: status 404 and Error.Code are right, but Error.Message is 'Workload identity provider not found for arn <full arn>' — different fixed text, the entity lower-cased, no trailing period, and the entire ARN interpolated where AWS names only the provider name.
Why: the message is a requirement of the error class. Idempotent-delete logic and lifecycle tests that confirm a provider is gone by matching IAM's per-entity NoSuchEntity sentence fail against the emulator while passing against AWS.
Fix: the DeleteWorkloadIdentityProvider handler's not-found path in services/service-com-amazonaws-iam-awsidentitymanagementv20100508/src/ops/ — format the NoSuchEntity message from AWS's template with the provider name parsed out of the requested ARN.
Traces: iam-workload-identity-provider-none-scheme-domain-rules#task#12 (verdict mismatch, 404 on both sides).

Cause 3 of 4: CreateWorkloadIdentityProvider's duplicate-NAME conflict is emulator-worded.
AWS: Smithy CreateWorkloadIdentityProvider errors include EntityAlreadyExistsException (client, httpError 409, awsQueryError EntityAlreadyExists/409); ProviderName is required (workloadIdentityProviderNameType, @length 1..128, pattern ^[A-Za-z0-9_.-]+$). Message text is recorded behavior only: IAM words the name collision as the fixed text 'Workload Identity Provider with name ' + <ProviderName> + ' already exists.' — the entity is named in full and in title case; the only variable part is the provider name taken from the request.
Emulator: status 409 and the code are right, but Error.Message drops the entity qualifier entirely: 'Provider with name <ProviderName> already exists.'
Why: the sentence is the requirement; a create-if-absent client that distinguishes IAM's per-entity already-exists sentences (provider name vs. trust domain, see open issue 20261220T162013Z-...) cannot tell which uniqueness rule it violated from this wording.
Fix: the CreateWorkloadIdentityProvider handler's duplicate-name path in services/service-com-amazonaws-iam-awsidentitymanagementv20100508/src/ops/ — restore AWS's fixed text around the request's ProviderName.
Traces: iam-workload-identity-provider-spiffe-lifecycle#task#4 (verdict mismatch, 409 on both sides).

Cause 4 of 4: GetWorkloadIdentityProviderDeletionStatus's NoSuchEntity refusal for an unknown/expired deletion task is emulator-worded.
AWS: Smithy GetWorkloadIdentityProviderDeletionStatus takes the required DeletionTaskId (DeletionTaskIdType, @length 1..1000) and declares NoSuchEntityException (client, httpError 404, awsQueryError NoSuchEntity/404). Message text is recorded behavior only: IAM words it as the fixed sentence 'The DeletionTaskId does not identify a deletion task, or the task has expired.' — the entire sentence is fixed text, with NO value interpolated from the request (it deliberately does not echo the task id), and it states both of the conditions that produce the refusal.
Emulator: status 404 and code are right, but Error.Message is 'Cannot find deletion status for given id.' — different fixed text that also drops the 'or the task has expired' half of the rule.
Why: a poller that treats an expired task differently from an unknown id relies on that sentence; with the emulator's wording it cannot distinguish them, and message assertions do not match.
Fix: the GetWorkloadIdentityProviderDeletionStatus handler's not-found path in services/service-com-amazonaws-iam-awsidentitymanagementv20100508/src/ops/ — emit AWS's fixed sentence verbatim.
Traces: iam-workload-identity-provider-tags-signers-deletion#task#12 (verdict mismatch, 404 on both sides).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up true, 375 fixtures replayed, 3019 steps, 2737 passed, 242 mismatched, score 90.7%, 37 divergence clusters. All four clusters below are reported with stub_path empty and owned_by empty (no open issue carries their replay key).

Cause 1 — fixture iam-workload-identity-provider-none-scheme-domain-rules, step task#1, service iam, operation CreateWorkloadIdentityProvider, expected status 400, actual status 400 (cluster also covers task#2):
  $.ErrorResponse.Error.Code: value_mismatch (expected 'ValidationError', got 'InvalidInput')
  $.ErrorResponse.Error.Message: value_mismatch (expected 'Domain must be omitted when Scheme is NONE.', got 'WorkloadIdentityDomain must not be specified when Scheme is NONE.')
  Fixed text (requirement): the entire sentence 'Domain must be omitted when Scheme is NONE.'; no variable part.

Cause 2 — fixture iam-workload-identity-provider-none-scheme-domain-rules, step task#12, service iam, operation DeleteWorkloadIdentityProvider, expected status 404, actual status 404:
  $.ErrorResponse.Error.Message: value_mismatch
    expected 'The Workload Identity Provider with name sim2real-probe-iam-wipn-0bbbbe8f cannot be found.'
    got      'Workload identity provider not found for arn arn:aws:iam::000000000000:workload-identity-provider/sim2real-probe-iam-wipn-0bbbbe8f'
  Fixed text (requirement): 'The Workload Identity Provider with name ' ... ' cannot be found.'; variable part: the provider name from the requested ARN (here the per-run generated name sim2real-probe-iam-wipn-0bbbbe8f, and the 000000000000 account id, neither of which is part of the requirement).

Cause 3 — fixture iam-workload-identity-provider-spiffe-lifecycle, step task#4, service iam, operation CreateWorkloadIdentityProvider, expected status 409, actual status 409:
  $.ErrorResponse.Error.Message: value_mismatch
    expected 'Workload Identity Provider with name sim2real-probe-iam-wip-e1ed40a1 already exists.'
    got      'Provider with name sim2real-probe-iam-wip-e1ed40a1 already exists.'
  Fixed text (requirement): 'Workload Identity Provider with name ' ... ' already exists.'; variable part: the ProviderName from the request (the shown name is one run's generated value).

Cause 4 — fixture iam-workload-identity-provider-tags-signers-deletion, step task#12, service iam, operation GetWorkloadIdentityProviderDeletionStatus, expected status 404, actual status 404:
  $.ErrorResponse.Error.Message: value_mismatch
    expected 'The DeletionTaskId does not identify a deletion task, or the task has expired.'
    got      'Cannot find deletion status for given id.'
  Fixed text (requirement): the entire sentence; no variable part (the task id is deliberately not echoed).

Model grounding: smithy_query query=operation for CreateWorkloadIdentityProvider / DeleteWorkloadIdentityProvider / GetWorkloadIdentityProviderDeletionStatus and query=shape for workloadIdentityProviderSchemeType and DeleteConflictException on services/service-com-amazonaws-iam-awsidentitymanagementv20100508/smithy-model/com-amazonaws-iam-awsidentitymanagementv20100508.json.

## Steps to Reproduce
1. git clone the repo and build/boot the emulator from this checkout.
2. Replay the wire corpus (trace set simparity-wire-aws-v1).
3. Cause 1: replay fixture iam-workload-identity-provider-none-scheme-domain-rules, step task#1 — iam.create_workload_identity_provider(ProviderName=<name>, Scheme='NONE', WorkloadIdentityDomain=<domain>). Status 400 is right; compare Error.Code against 'ValidationError' and Error.Message against 'Domain must be omitted when Scheme is NONE.'
4. Cause 2: same fixture, step task#12 — iam.delete_workload_identity_provider(WorkloadIdentityProviderArn=<arn of an already-deleted/absent provider>). Compare Error.Message against 'The Workload Identity Provider with name <ProviderName> cannot be found.'
5. Cause 3: fixture iam-workload-identity-provider-spiffe-lifecycle, step task#4 — create a SPIFFE provider, then call create_workload_identity_provider again with the SAME ProviderName. Compare Error.Message against 'Workload Identity Provider with name <ProviderName> already exists.'
6. Cause 4: fixture iam-workload-identity-provider-tags-signers-deletion, step task#12 — iam.get_workload_identity_provider_deletion_status(DeletionTaskId=<an id that identifies no task>). Compare Error.Message against 'The DeletionTaskId does not identify a deletion task, or the task has expired.'
