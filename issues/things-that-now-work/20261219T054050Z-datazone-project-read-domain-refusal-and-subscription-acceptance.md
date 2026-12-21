Issue-Source: trace-sweep-divergence
Issue-Trace: datazone-asset-attribute-metadata-put-then-batch-get
Issue-Step: setup#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: datazone-asset-attribute-metadata-put-then-batch-get datazone-domain-lifecycle datazone-subscription-approved-then-revoked
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone|GetProject|2xx->2xx|$.projectType
Issue-Key: datazone|UpdateDomain|4xx->4xx|$
Issue-Key: datazone|AcceptSubscriptionRequest|2xx->4xx|$.createdAt
Issue-Key: datazone|AcceptSubscriptionRequest|2xx->4xx|$.createdBy
Issue-Key: datazone|AcceptSubscriptionRequest|2xx->4xx|$.domainId
Issue-Key: datazone|AcceptSubscriptionRequest|2xx->4xx|$.id
Issue-Key: datazone|AcceptSubscriptionRequest|2xx->4xx|$.requestReason
Issue-Key: datazone|AcceptSubscriptionRequest|2xx->4xx|$.status
Issue-Key: datazone|AcceptSubscriptionRequest|2xx->4xx|$.subscribedListings
Issue-Key: datazone|AcceptSubscriptionRequest|2xx->4xx|$.subscribedPrincipals
Issue-Key: datazone|AcceptSubscriptionRequest|2xx->4xx|$.updatedAt
Issue-Key: datazone|AcceptSubscriptionRequest|2xx->4xx|status
Issue-Related: 20261216T000653Z-datazone-project-create-and-read-responses-omit-domainunitid.md
Issue-Finder-Service: com.amazonaws.datazone#DataZone
Issue-Trace-Services: com.amazonaws.datazone#DataZone
Issue-Commit: 2384fcc4c9e5bd89ef8a103d0b5a4301de8009be

# datazone project read, domain refusal and subscription acceptance serve wrong bodies

> _Note: this issue was identified against the code base at commit `2384fcc4c9e5bd89ef8a103d0b5a4301de8009be`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetProject

## Description
This bundle carries 3 net-new causes in which a datazone response body is wrong: a project read omits the deployment state a client waits on, an authorization refusal carries no body at all, and a subscription approval refuses outright. None of these three replay keys is carried by an open issue.

Cause 1 of 3: GetProject never reports environmentDeploymentDetails, and reports the wrong project type.
AWS: Smithy datazone GetProject — GET /v2/domains/{domainIdentifier}/projects/{identifier}, 200; output member environmentDeploymentDetails (target EnvironmentDeploymentDetails). For a project created from a project profile, the read reports environmentDeploymentDetails with overallDeploymentStatus progressing to SUCCESSFUL and an empty environmentFailureReasons map; the recording polls overallDeploymentStatus until it is SUCCESSFUL. The recording also shows the project's type reported as CLOSED where the emulator reports V2 — the model's GetProject output carries projectCategory and no projectType member, so for that field this is recorded behavior only.
Emulator: omits environmentDeploymentDetails entirely (null), so the poll on $.environmentDeploymentDetails.overallDeploymentStatus never leaves None and exhausts all 60 attempts; and serves the project type as 'V2' where the recording has 'CLOSED'.
Why: any client that creates a project from a profile and waits for its environments to deploy blocks forever — there is no status member to observe — and a client branching on project type takes the wrong branch. Open issues 20261215T201428Z-datazone-getproject-createproject-never-report-environmentdeploymentdetails-so-a.md, 20261216T000653Z-datazone-project-create-and-read-responses-omit-domainunitid.md and 20261216T214714Z-datazone-iam-getproject-never-reports-environmentdeploymentdetails-so-every.md describe the same family of GetProject gaps but do not carry this fixture step's replay key.
Fix: GetProject's handler plus the project state behind it — environments provisioned from the project profile must record deployment state, and the serializer must project it (with environmentFailureReasons as an empty map when there are none).
Traces: datazone-asset-attribute-metadata-put-then-batch-get#setup#7.

Cause 2 of 3: UpdateDomain's 403 refusal has an empty body.
AWS: Smithy datazone UpdateDomain — PUT /v2/domains/{identifier}, 200 on success; AccessDeniedException modeled at httpError 403. When the caller is not permitted, the refusal carries a body with a message member. Recorded response: HTTP 403 with {"message": "User is not permitted to perform operation: UpdateDomain"} — the fixed text is 'User is not permitted to perform operation: ' and the variable part is the operation name taken from the request being refused.
Emulator: answers 403 with an empty JSON body ({}), so there is no $.message at all.
Why: the status is right but the client gets no error message and no modelled error payload. An SDK that builds its exception from the body surfaces an AccessDeniedException with an empty message, so neither a human nor a retry/branching policy can tell what was refused.
Fix: UpdateDomain's error serializer — the AccessDeniedException path must emit the modeled error body, not a bare status.
Traces: datazone-domain-lifecycle#task#4.

Cause 3 of 3: AcceptSubscriptionRequest refuses a valid approval with 400.
AWS: Smithy datazone AcceptSubscriptionRequest — PUT /v2/domains/{domainIdentifier}/subscription-requests/{identifier}/accept, success code 200; required output members id, createdBy, domainId, status, createdAt, updatedAt, requestReason, subscribedPrincipals and subscribedListings. Accepting a pending subscription request returns 200 with status ACCEPTED, the request's own requestReason echoed back, the subscribed principal (the requesting project) and the subscribed listing (entityId/entityRevision/entityType/forms/glossaryTerms, name, ownerProjectId, revision).
Emulator: answers HTTP 400 and emits none of those members — every required output member comes back absent.
Why: the whole approval half of the subscription workflow is unreachable. A client cannot approve a subscription request at all, so nothing downstream of approval (grant, revoke, cancel) can be exercised, and a client that treats 400 as its own malformed input retries or aborts instead of succeeding.
Fix: AcceptSubscriptionRequest's handler and its input validation — the accept path must admit a pending request created by CreateSubscriptionRequest and transition it to ACCEPTED rather than rejecting the call.
Traces: datazone-subscription-approved-then-revoked#task#14.

## Evidence
Replay results, service datazone, all three clusters verdict=mismatch with owned_by empty:

1) fixture datazone-asset-attribute-metadata-put-then-batch-get step setup#7, GetProject, status 200->200:
   - $.environmentDeploymentDetails: missing (expected {'environmentFailureReasons': {}, 'overallDeploymentStatus': 'SUCCESSFUL'}, got None)
   - $.projectType: value_mismatch (expected 'CLOSED', got 'V2')
   - $.environmentDeploymentDetails.overallDeploymentStatus: poll: not in ['SUCCESSFUL'] after 60 attempt(s) (expected 'SUCCESSFUL', got None)

2) fixture datazone-domain-lifecycle step task#4, UpdateDomain, status 403->403:
   - $: empty_body (expected {'message': 'User is not permitted to perform operation: UpdateDomain'}, got {})

3) fixture datazone-subscription-approved-then-revoked step task#14, AcceptSubscriptionRequest: status: expected 200, got 400; and every output member missing — $.id, $.createdBy, $.domainId, $.status (expected 'ACCEPTED'), $.createdAt, $.updatedAt, $.requestReason, $.subscribedPrincipals, $.subscribedListings all 'missing ... got None'.

Smithy citations: GetProject output member environmentDeploymentDetails -> EnvironmentDeploymentDetails, http GET /v2/domains/{domainIdentifier}/projects/{identifier} code 200 (no projectType member is modeled — that field is recorded behavior only); UpdateDomain http PUT /v2/domains/{identifier} code 200, errors include AccessDeniedException/403; AcceptSubscriptionRequest http PUT /v2/domains/{domainIdentifier}/subscription-requests/{identifier}/accept code 200, required outputs id/createdBy/domainId/status/createdAt/updatedAt/requestReason/subscribedPrincipals/subscribedListings, errors include ValidationException/400.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay wire fixture datazone-asset-attribute-metadata-put-then-batch-get. Step setup#7 calls GetProject on a project created from a project profile and polls environmentDeploymentDetails.overallDeploymentStatus: observe the member is absent for all 60 attempts and the project type reads 'V2' where the recording has 'CLOSED'.
3. Replay wire fixture datazone-domain-lifecycle. Step task#4 calls UpdateDomain with an identity that is not permitted: observe 403 with an empty JSON body instead of {"message": "User is not permitted to perform operation: UpdateDomain"}.
4. Replay wire fixture datazone-subscription-approved-then-revoked. Step task#14 calls AcceptSubscriptionRequest on the pending subscription request created earlier in the fixture: observe HTTP 400 with no output members instead of 200 with status ACCEPTED and the subscribed principal/listing.
