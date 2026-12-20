Issue-Source: trace-sweep-divergence
Issue-Trace: cfdeep-invalidation-pagination-walk
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cfdeep-invalidation-pagination-walk cloudfront-distribution-create-invalidate-monitor-webacl cloudfront-icc-caller-reference-retry-and-conflict cloudfront-icc-distribution-identifier-mistakes cloudfront-icc-path-format-mistakes cloudfront-icc-per-object-batch-too-large cloudfront-icc-readback-identifier-and-paging-mistakes cloudfront-icc-reference-invalidation-settles-completed cloudfront-icc-sdk-batch-construction-mistakes cloudfront-invalidation-create-get-list cloudfront-invalidation-lifecycle cloudfront-connection-function-publish-lifecycle cloudfront-distribution-tenant-create-and-invalidate cloudfront-distribution-tenant-lifecycle
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront|CreateInvalidation|2xx->2xx|$headers.location
Issue-Key: cloudfront|CreateConnectionFunction|2xx->2xx|$headers.location
Issue-Key: cloudfront|CreateInvalidationForDistributionTenant|2xx->2xx|$headers.location
Issue-Key: cloudfront|ListDistributionTenants|2xx->2xx|$.ListDistributionTenantsResult.DistributionTenantList.DistributionTenantSummary.ETag
Issue-Key: cloudfront|GetDistribution|2xx->2xx|$.Distribution.InProgressInvalidationBatches
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Commit: 0467b0c3c30b7089ae1d48ff49d998b15ffe0e4b

# CloudFront create and read responses publish identifiers, ETags and counters inconsistent with the created resource

> _Note: this issue was identified against the code base at commit `0467b0c3c30b7089ae1d48ff49d998b15ffe0e4b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateInvalidation

## Description
FIVE SEPARATE CAUSES are bundled in this one issue, all in the cloudfront service. Each must be closed before the issue is resolved. They share one fault: a response publishes an identifier, version or counter that does not agree with the resource the emulator itself just created or settled, so a client that follows the published value addresses nothing or loops forever.

Note on scope: the differing HOST and PORT in the Location evidence below (cloudfront.amazonaws.com vs 127.0.0.1:<port>) is an environment difference and is NOT the finding, and the host/authority form of published URLs is already tracked by the open issue 20261114T142904Z-cloudfront-reopens-generated-identifiers-and-published-domain-names.md. The finding here is the RESOURCE-IDENTIFIER segment of the URL: it names a different resource than the response body does. Those Location clusters are not owned by that issue.

Cause 1 of 5: CreateInvalidation's Location header names an invalidation id that is not the one in the response body.
AWS: Smithy CreateInvalidation -> CreateInvalidationResult has member Location bound to httpHeader "Location" and member Invalidation bound as the httpPayload; Invalidation.Id is required ("The identifier for the invalidation request. For example: IDFDVBD632BHDS5"); http {method: POST, uri: /2020-05-31/distribution/{DistributionId}/invalidation, code: 201}. AWS answers 201 with Location = <service-authority>/2020-05-31/distribution/<DistributionId>/invalidation/<Invalidation.Id>, i.e. the final path segment is EXACTLY the Id carried in the body, and the {DistributionId} segment is exactly the distribution addressed by the request. Fixed text of the template is the "/2020-05-31/distribution/" and "/invalidation/" path literals; the variable parts are the distribution id taken from the request path and the invalidation id taken from the created resource.
Emulator: answers 201 but the Location header's trailing invalidation-id segment does not resolve to the invalidation returned in the same response (replay verdict resource_not_identified: expected '.../distribution/E6C9OO8RL8PPI2/invalidation/IBM5B2ULLUSKHZAOLO538EHQTE', got '.../distribution/E6C9OO8RL8PPI2/invalidation/IO9YYNV2CGQ3O9DCOXTGFAKT4K' — the distribution segment resolves, the invalidation segment does not). The id appears to be minted a second time while the header is built rather than read back from the created invalidation.
Why: a client that does a GET on the returned Location (the documented way to poll an invalidation) is pointed at an invalidation that does not exist, so it gets NoSuchInvalidation/404 for a request that succeeded; SDK waiters and CDK/CloudFormation-style pollers that key off Location never observe the batch reaching Completed.
Fix: CreateInvalidation's handler/serializer — build the Location header from the same identifier that is written into the stored invalidation and serialized as Invalidation.Id, instead of generating a new one.
Traces: cfdeep-invalidation-pagination-walk#task#2 (representative), plus 12 further members of the same cluster including cloudfront-invalidation-lifecycle#task#2, cloudfront-invalidation-create-get-list#task#2, cloudfront-icc-reference-invalidation-settles-completed#task#2.

Cause 2 of 5: CreateConnectionFunction's Location header names a connection-function id that is not the one in the response body.
AWS: Smithy CreateConnectionFunction -> CreateConnectionFunctionResult has Location (httpHeader "Location"), ETag (httpHeader "ETag") and ConnectionFunctionSummary as the httpPayload; ConnectionFunctionSummary.Id and .ConnectionFunctionArn are required; http {method: POST, uri: /2020-05-31/connection-function, code: 201}. AWS's Location is <service-authority>/2020-05-31/connection-function/<the created function's ARN/Id>, that value being the one returned in the body.
Emulator: answers 201 with a Location whose connection-function identifier does not resolve to the function in the body (expected '.../connection-function/arn:aws:cloudfront::000000000000:connection-function/cf_3Lao2PJV4a8S4gzBsty1rri5cTR', got '.../connection-function/arn:aws:cloudfront::000000000000:connection-function/cf_zqeLe3jUN5HKC7SEMmqQAg8bA36'); the "cf_" identifier differs from the created resource's.
Why: the publish/describe follow-up a client performs against the returned Location addresses a function that was never created, so the create-then-publish lifecycle cannot be driven from the response AWS gives it.
Fix: CreateConnectionFunction's handler/serializer — derive the Location header from the stored function's Id/ARN rather than minting a fresh identifier for the header.
Traces: cloudfront-connection-function-publish-lifecycle#task#1.

Cause 3 of 5: CreateInvalidationForDistributionTenant's Location header names an invalidation id that is not the one in the response body.
AWS: Smithy CreateInvalidationForDistributionTenant -> output members Location (httpHeader "Location") and Invalidation (httpPayload, Invalidation.Id required); http {method: POST, uri: /2020-05-31/distribution-tenant/{Id}/invalidation, code: 201}. Location is <service-authority>/2020-05-31/distribution-tenant/<tenant Id from the request>/invalidation/<Invalidation.Id from the body>.
Emulator: answers 201; the tenant segment resolves correctly but the invalidation segment does not identify the invalidation returned in the body (expected '.../distribution-tenant/dt_gViC86E8EXA3wNfy6JyCL6zFAMp/invalidation/I7C8ZPV5CUORWZJ8H49T7EODL8', got '.../distribution-tenant/dt_gViC86E8EXA3wNfy6JyCL6zFAMp/invalidation/ICS8JJ6ILN7KCG1UENNQ7MOI4I').
Why: same client breakage as cause 1, on the multi-tenant path: GetInvalidationForDistributionTenant on the returned Location 404s for an invalidation that was accepted.
Fix: CreateInvalidationForDistributionTenant's handler/serializer — share the created invalidation's identifier between the body and the Location header.
Traces: cloudfront-distribution-tenant-create-and-invalidate#task#5.

Cause 4 of 5: ListDistributionTenants publishes an ETag that is not the tenant's current version.
AWS: Smithy DistributionTenantSummary.ETag is a required member documented as "The current version of the distribution tenant." The ETag a tenant summary carries in ListDistributionTenants is therefore the same version string the tenant's own Create/Get response returned, and is the value a client passes as If-Match to update or delete that tenant. The ETag value itself is generated state, but the REQUIREMENT is that the listing's ETag equals the tenant's current version.
Emulator: answers 200 and reports a different ETag in the tenant summary than the tenant's current version established earlier in the same fixture (expected 'EJ8VSA3MVXZJV3', got 'EYBV8C4R8504P0' — the value is per-run, the disagreement with the resource's own version is the defect).
Why: the documented list-then-mutate flow fails: a client taking If-Match from the listing is answered PreconditionFailed (412) even though nothing changed the tenant, so tenants listed from a page can never be updated or deleted without an extra Get.
Fix: ListDistributionTenants' handler/serializer or the distribution-tenant state — read each summary's ETag from the stored tenant's current version instead of recomputing or regenerating one per listing.
Traces: cloudfront-distribution-tenant-lifecycle#task#4.

Cause 5 of 5: GetDistribution still reports an in-progress invalidation batch after the invalidation has settled to Completed.
AWS: Smithy Distribution.InProgressInvalidationBatches is the count of invalidation batches currently in progress, and Invalidation.Status is documented "When the invalidation batch is finished, the status is Completed." Once every invalidation on a distribution reports Completed, AWS reports InProgressInvalidationBatches = 0.
Emulator: after the invalidation created earlier in the fixture has settled to Completed, GetDistribution answers 200 with $.Distribution.InProgressInvalidationBatches = 1 instead of 0 — the counter is incremented on create and never decremented when the batch finishes.
Why: a client that gates deploys or cache-purge completion on InProgressInvalidationBatches reaching 0 (the standard quiescence check, and the signal behind the invalidation-in-progress quota) waits forever, and the distribution looks permanently busy after a single purge.
Fix: the invalidation state transition that moves a batch to Completed — decrement/recompute the owning distribution's InProgressInvalidationBatches when the batch settles, and have GetDistribution derive the count from batches still in progress.
Traces: cloudfront-icc-reference-invalidation-settles-completed#task#3.

## Evidence
Replay of trace set simparity-wire-aws-v1 (1874 steps, 1794 passed, score 95.7%, emulator_up=true) produced 30 divergence clusters for cloudfront; these five carry no stub_path and no owning issue.

Cause 1 — CreateInvalidation, fixture cfdeep-invalidation-pagination-walk step task#2, expected 201 / actual 201, verdict mismatch, key $headers.location: resource_not_identified (expected 'https://cloudfront.amazonaws.com/2020-05-31/distribution/E6C9OO8RL8PPI2/invalidation/IBM5B2ULLUSKHZAOLO538EHQTE', got 'https://127.0.0.1:32919/2020-05-31/distribution/E6C9OO8RL8PPI2/invalidation/IO9YYNV2CGQ3O9DCOXTGFAKT4K'). affected_count=12.

Cause 2 — CreateConnectionFunction, fixture cloudfront-connection-function-publish-lifecycle step task#1, expected 201 / actual 201, key $headers.location: resource_not_identified (expected '.../connection-function/arn:aws:cloudfront::000000000000:connection-function/cf_3Lao2PJV4a8S4gzBsty1rri5cTR', got '.../connection-function/arn:aws:cloudfront::000000000000:connection-function/cf_zqeLe3jUN5HKC7SEMmqQAg8bA36').

Cause 3 — CreateInvalidationForDistributionTenant, fixture cloudfront-distribution-tenant-create-and-invalidate step task#5, expected 201 / actual 201, key $headers.location: resource_not_identified (expected '.../distribution-tenant/dt_gViC86E8EXA3wNfy6JyCL6zFAMp/invalidation/I7C8ZPV5CUORWZJ8H49T7EODL8', got '.../distribution-tenant/dt_gViC86E8EXA3wNfy6JyCL6zFAMp/invalidation/ICS8JJ6ILN7KCG1UENNQ7MOI4I').

Cause 4 — ListDistributionTenants, fixture cloudfront-distribution-tenant-lifecycle step task#4, expected 200 / actual 200, key $.ListDistributionTenantsResult.DistributionTenantList.DistributionTenantSummary.ETag: value_mismatch (expected 'EJ8VSA3MVXZJV3', got 'EYBV8C4R8504P0').

Cause 5 — GetDistribution, fixture cloudfront-icc-reference-invalidation-settles-completed step task#3, expected 200 / actual 200, key $.Distribution.InProgressInvalidationBatches: value_mismatch (expected '0', got '1').

Model evidence: Smithy com.amazonaws.cloudfront CreateInvalidation / CreateInvalidationForDistributionTenant (output Location httpHeader + Invalidation httpPayload with required Id), CreateConnectionFunction (output Location/ETag httpHeaders + ConnectionFunctionSummary httpPayload with required Id and ConnectionFunctionArn), DistributionTenantSummary.ETag (required, "The current version of the distribution tenant"), Invalidation.Status ("When the invalidation batch is finished, the status is Completed").

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the simparity-wire-aws-v1 wire corpus.
3. Cause 1: replay fixture cfdeep-invalidation-pagination-walk, step task#2 — POST /2020-05-31/distribution/<distId>/invalidation, then compare the Location header's trailing invalidation-id segment with $.Invalidation.Id in the same 201 response; they differ. Then GET the returned Location and observe it does not resolve to the created invalidation.
4. Cause 2: replay fixture cloudfront-connection-function-publish-lifecycle, step task#1 — POST /2020-05-31/connection-function and compare the Location header's connection-function identifier with $.ConnectionFunctionSummary.Id/.ConnectionFunctionArn.
5. Cause 3: replay fixture cloudfront-distribution-tenant-create-and-invalidate, step task#5 — POST /2020-05-31/distribution-tenant/<tenantId>/invalidation and compare the Location header's invalidation segment with $.Invalidation.Id.
6. Cause 4: replay fixture cloudfront-distribution-tenant-lifecycle through step task#4 — create/get a distribution tenant, note its ETag, then POST /2020-05-31/distribution-tenants and compare the summary's ETag with the tenant's current version (and try that listing ETag as If-Match).
7. Cause 5: replay fixture cloudfront-icc-reference-invalidation-settles-completed through step task#3 — create an invalidation, wait for its Status to read Completed, then GET /2020-05-31/distribution/<distId> and observe InProgressInvalidationBatches is still 1 instead of 0.
