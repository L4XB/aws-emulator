Issue-Source: trace-sweep-divergence
Issue-Trace: cfdeep-invalidation-pagination-walk
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cfdeep-invalidation-pagination-walk cloudfront-distribution-create-invalidate-monitor-webacl cloudfront-icc-caller-reference-retry-and-conflict cloudfront-icc-distribution-identifier-mistakes cloudfront-icc-path-format-mistakes cloudfront-icc-per-object-batch-too-large cloudfront-icc-readback-identifier-and-paging-mistakes cloudfront-icc-reference-invalidation-settles-completed cloudfront-icc-sdk-batch-construction-mistakes cloudfront-invalidation-create-get-list cloudfront-invalidation-lifecycle cloudfront-connection-function-publish-lifecycle cloudfront-distribution-tenant-create-and-invalidate
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront|CreateInvalidation|2xx->2xx|$headers.location
Issue-Key: cloudfront|CreateConnectionFunction|2xx->2xx|$headers.location
Issue-Key: cloudfront|CreateInvalidationForDistributionTenant|2xx->2xx|$headers.location
Issue-Commit: 4acdbe645af2eef20638a40e0fb2b2afa27ad3ec

# CloudFront create responses publish the Location URI on the emulator's local listener authority instead of a resolvable service endpoint

> _Note: this issue was identified against the code base at commit `4acdbe645af2eef20638a40e0fb2b2afa27ad3ec`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateInvalidation

## Description
THREE net-new wire causes (1 of 3 .. 3 of 3), one shared fault: on every CloudFront create route that binds an output member to the HTTP `Location` response header, the emulator builds the URI from the authority of its own local data listener (an IP literal with the ephemeral port it happens to be bound to) rather than from a resolvable CloudFront service-endpoint authority, and the identifier segment it appends is not derived the way the recording shows the resource's own id is derived. All three clusters are reported with stub_path empty and owned_by empty, so no open issue carries their replay keys.

Related but NOT covering: the open issue 20261114T142904Z-cloudfront-reopens-generated-identifiers-and-published-domain-names.md describes this same authority fault, but it carries only CreateResponseHeadersPolicy's Location replay key (plus the origin-access-identity canonical-user-id and distribution DomainName keys); and the Location issue it itself cites, 20261109T120741Z-cloudfront-create-responses-announce-a-location-uri-on.md, covers ten OTHER create operations' Location. Neither carries CreateInvalidation, CreateConnectionFunction or CreateInvalidationForDistributionTenant, which is why these three are filed here. A fix that only re-derives the authority for the already-filed routes leaves these three diverging.

Cause 1 of 3: CreateInvalidation's Location URI.
AWS: HTTP 201 with `Location: <CloudFront service endpoint>/2020-05-31/distribution/<DistributionId>/invalidation/<Invalidation Id>` — the authority is the resolvable service endpoint the request was made against, the path is the operation's own URI with the created invalidation appended, and the last segment is the id the same response reports in `Invalidation.Id`, so a client can follow the header straight to GetInvalidation. Smithy (services/service-com-amazonaws-cloudfront-cloudfront2020-05-31/smithy-model/com-amazonaws-cloudfront-cloudfront2020-05-31.json): CreateInvalidation http {method POST, uri /2020-05-31/distribution/{DistributionId}/invalidation, code 201}; output {Location: string @httpHeader("Location"), Invalidation @httpPayload}; input {DistributionId @httpLabel @required, InvalidationBatch @httpPayload @required}. The model fixes the header binding and the path shape; the authority form is recorded behavior only (the recording shows a service-endpoint host name, not an address:port pair).
Emulator: answers 201 and emits `https://127.0.0.1:<ephemeral port>/2020-05-31/distribution/<DistributionId>/invalidation/<id>`; the step diverges on $headers.location with verdict resource_not_identified. Two things about the emitted value are wrong: the authority is a bare IP literal with a port, which is not an endpoint authority a client can resolve or address the invalidation by, and the trailing invalidation id is not derived as the recording's is — note that the DISTRIBUTION id in the same URI reproduces exactly between the recording and this replay, so ids on this route are reproducible and only the invalidation id segment is not.
Why: Location on a 201 is the canonical address of the new resource. A client that follows it to poll the invalidation to Completed, or that parses the last segment to learn the invalidation id, builds a request AWS would never have returned — the host is an address no caller outside the emulator's process namespace can reach, and the id it parses out need not be the invalidation the response actually created.
Fix: CreateInvalidation's response construction in the cloudfront invalidation component — derive the Location authority from the resolved service endpoint the emulator serves this API on (the same authority the request arrived on, not the raw listener socket), and take the last path segment from the created invalidation's own Id as reported in Invalidation.Id.
Traces: cfdeep-invalidation-pagination-walk#task#2 (representative; 12 affected steps, incl. cfdeep-invalidation-pagination-walk#task#3, cloudfront-distribution-create-invalidate-monitor-webacl#task#3, cloudfront-icc-caller-reference-retry-and-conflict#task#2, cloudfront-icc-distribution-identifier-mistakes#task#5, cloudfront-icc-path-format-mistakes#task#5, cloudfront-icc-per-object-batch-too-large#task#3, cloudfront-icc-readback-identifier-and-paging-mistakes#task#2, cloudfront-icc-reference-invalidation-settles-completed#task#2, cloudfront-icc-sdk-batch-construction-mistakes#task#6, cloudfront-invalidation-create-get-list#task#2, cloudfront-invalidation-lifecycle#task#2).

Cause 2 of 3: CreateConnectionFunction's Location URI.
AWS: HTTP 201 with `Location: <CloudFront service endpoint>/2020-05-31/connection-function/<connection function ARN>` — same authority requirement, with the created function's ARN as the trailing segment. Smithy: CreateConnectionFunction http {method POST, uri /2020-05-31/connection-function, code 201}; output {ConnectionFunctionSummary @httpPayload, Location @httpHeader("Location"), ETag @httpHeader}; input {Name @required @length(1,64) @pattern ^[a-zA-Z0-9-_]{1,64}$, ConnectionFunctionConfig @required, ConnectionFunctionCode @required @length(1,40960) @sensitive}. Authority form is recorded behavior only.
Emulator: emits `https://127.0.0.1:<ephemeral port>/2020-05-31/connection-function/<arn>`; $headers.location diverges with verdict resource_not_identified. The ARN segment itself has the right structure (arn:aws:cloudfront::<account>:connection-function/cf_<id>) and the per-run function id inside it is not the requirement; the authority is.
Why/Fix: as cause 1, in CreateConnectionFunction's response construction — a client that follows Location to describe/publish the new function addresses a host the emulator does not serve.
Traces: cloudfront-connection-function-publish-lifecycle#task#1.

Cause 3 of 3: CreateInvalidationForDistributionTenant's Location URI.
AWS: HTTP 201 with `Location: <CloudFront service endpoint>/2020-05-31/distribution-tenant/<Id>/invalidation/<Invalidation Id>`. Smithy: CreateInvalidationForDistributionTenant http {method POST, uri /2020-05-31/distribution-tenant/{Id}/invalidation, code 201}; output {Location @httpHeader("Location"), Invalidation @httpPayload}.
Emulator: emits `https://127.0.0.1:<ephemeral port>/2020-05-31/distribution-tenant/<Id>/invalidation/<id>`; $headers.location diverges with verdict resource_not_identified. Here the TENANT id segment reproduces exactly between recording and replay, so again only the authority and the invalidation-id derivation are at fault.
Why/Fix: as cause 1, on the distribution-tenant invalidation route's response construction; the two invalidation routes should share one Location builder so they cannot drift apart.
Traces: cloudfront-distribution-tenant-create-and-invalidate#task#5.

The concrete hosts, ports, invalidation ids, tenant ids and function ids quoted here are per-run values and are NOT themselves requirements. The requirements are: a 201 whose Location carries a resolvable service-endpoint authority that the emulator also answers on, the operation's own modeled path, and a trailing identifier segment equal to the created resource's own id as the same response reports it.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up=true ("/__admin/health answered 200 and the :32963 data listener accepts"), 260 fixtures replayed, 1829 steps total, 1685 passed, 129 mismatched, 0 errored, 15 blocked, 115 diverged steps, 76 divergence clusters (all cloudfront), 14 not_implemented, score_pct 92.1, bootstrap_signal=false. Seventy-one clusters are reported owned by open issues or blocked by a stub; five are reported with stub_path empty and owned_by empty, and the three Location clusters below are three of those five.

Cause 1 - CreateInvalidation, expected_status 201 -> actual_status 201, verdict mismatch, 12 affected steps:
  fixture cfdeep-invalidation-pagination-walk, step task#2 (representative)
  detail: $headers.location: resource_not_identified (expected 'https://cloudfront.amazonaws.com/2020-05-31/distribution/E7IYCGPKTANSF3/invalidation/IBM5B2ULLUSKHZAOLO538EHQTE', got 'https://127.0.0.1:39045/2020-05-31/distribution/E7IYCGPKTANSF3/invalidation/IJZ50Z92T9DP3GZNI4PND7H2SV')
  divergence_key: service=cloudfront|CreateInvalidation|status=201->201|keys=$headers.location
  Note the distribution id E7IYCGPKTANSF3 is IDENTICAL on both sides, so the divergence is confined to the authority (cloudfront.amazonaws.com vs 127.0.0.1:39045) and the trailing invalidation id.
  other affected: cfdeep-invalidation-pagination-walk#task#3, cloudfront-distribution-create-invalidate-monitor-webacl#task#3, cloudfront-icc-caller-reference-retry-and-conflict#task#2, cloudfront-icc-distribution-identifier-mistakes#task#5, cloudfront-icc-path-format-mistakes#task#5, cloudfront-icc-per-object-batch-too-large#task#3, cloudfront-icc-readback-identifier-and-paging-mistakes#task#2, cloudfront-icc-reference-invalidation-settles-completed#task#2, cloudfront-icc-sdk-batch-construction-mistakes#task#6, cloudfront-invalidation-create-get-list#task#2, cloudfront-invalidation-lifecycle#task#2.

Cause 2 - CreateConnectionFunction, 201 -> 201, verdict mismatch, 1 affected step:
  fixture cloudfront-connection-function-publish-lifecycle, step task#1
  detail: $headers.location: resource_not_identified (expected 'https://cloudfront.amazonaws.com/2020-05-31/connection-function/arn:aws:cloudfront::000000000000:connection-function/cf_3Lao2PJV4a8S4gzBsty1rri5cTR', got 'https://127.0.0.1:44873/2020-05-31/connection-function/arn:aws:cloudfront::000000000000:connection-function/cf_lwnQgf8efPuSTisCCC2UXNPjc43')
  divergence_key: service=cloudfront|CreateConnectionFunction|status=201->201|keys=$headers.location

Cause 3 - CreateInvalidationForDistributionTenant, 201 -> 201, verdict mismatch, 1 affected step:
  fixture cloudfront-distribution-tenant-create-and-invalidate, step task#5
  detail: $headers.location: resource_not_identified (expected 'https://cloudfront.amazonaws.com/2020-05-31/distribution-tenant/dt_YnhSdmG6Nxz9M2BnSLnOc4C12MA/invalidation/I7C8ZPV5CUORWZJ8H49T7EODL8', got 'https://127.0.0.1:39703/2020-05-31/distribution-tenant/dt_YnhSdmG6Nxz9M2BnSLnOc4C12MA/invalidation/I7THQC25A0YN0L00PA318JRIWE')
  divergence_key: service=cloudfront|CreateInvalidationForDistributionTenant|status=201->201|keys=$headers.location
  Note the tenant id dt_YnhSdmG6Nxz9M2BnSLnOc4C12MA is IDENTICAL on both sides.

The emulator's data listener in this run is :32963 (from the replay summary), yet the three Location authorities announce ports 39045, 44873 and 39703 — so the published authority is not even the socket the emulator is reached on, which is the decisive signal that the authority is synthesised per response rather than resolved from the served endpoint.

Model evidence (smithy_query query='operation' model_path='services/service-com-amazonaws-cloudfront-cloudfront2020-05-31/smithy-model/com-amazonaws-cloudfront-cloudfront2020-05-31.json'):
  CreateInvalidation — http {POST, /2020-05-31/distribution/{DistributionId}/invalidation, code 201}; output {Location @httpHeader 'Location', Invalidation @httpPayload}; errors AccessDenied(403), BatchTooLarge(413), InconsistentQuantities(400), InvalidArgument(400), MissingBody(400), NoSuchDistribution(404), TooManyInvalidationsInProgress(400).
  CreateConnectionFunction — http {POST, /2020-05-31/connection-function, code 201}; output {ConnectionFunctionSummary @httpPayload, Location @httpHeader 'Location', ETag @httpHeader}.
  CreateInvalidationForDistributionTenant — http {POST, /2020-05-31/distribution-tenant/{Id}/invalidation, code 201}; output {Location @httpHeader 'Location', Invalidation @httpPayload}.
The model binds the header and fixes the path; it says nothing about the authority, so the service-endpoint authority form is recorded behavior only.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from that checkout; replay the wire corpus with replay_wire_corpus (trace set simparity-wire-aws-v1).
2. Cause 1 (representative): replay fixture cfdeep-invalidation-pagination-walk to step task#2 — POST /2020-05-31/distribution/{DistributionId}/invalidation and read the Location response header. Observe the authority is '127.0.0.1:<ephemeral port>' rather than a resolvable CloudFront service endpoint, and that the trailing invalidation id does not reproduce. Compare the header's last segment with the Invalidation.Id in the same response body: they must be the same invalidation.
3. Confirm the cluster is systemic, not fixture-specific, by replaying any other member, e.g. cloudfront-invalidation-lifecycle#task#2 or cloudfront-icc-reference-invalidation-settles-completed#task#2 (12 steps in this cluster).
4. Cause 2: replay cloudfront-connection-function-publish-lifecycle step task#1 — POST /2020-05-31/connection-function; read Location; same authority fault with the function ARN as trailing segment.
5. Cause 3: replay cloudfront-distribution-tenant-create-and-invalidate step task#5 — POST /2020-05-31/distribution-tenant/{Id}/invalidation; read Location; same authority fault.
6. Cross-check against the replay summary's data-listener port: the port announced in each Location differs from it, so the authority is not the one the emulator is reached on.
7. Follow the emitted Location with a GET: it must address the created resource on an endpoint the emulator serves. That is the acceptance test for all three causes.
8. Confirm the modeled contract with smithy_query(query='operation', operation='CreateInvalidation,CreateConnectionFunction,CreateInvalidationForDistributionTenant', model_path='services/service-com-amazonaws-cloudfront-cloudfront2020-05-31/smithy-model/com-amazonaws-cloudfront-cloudfront2020-05-31.json').
9. Re-replay all three representatives — cfdeep-invalidation-pagination-walk#task#2, cloudfront-connection-function-publish-lifecycle#task#1 and cloudfront-distribution-tenant-create-and-invalidate#task#5 — plus at least one other member of the 12-step CreateInvalidation cluster. All THREE causes must close before submitting; fixing only the invalidation routes leaves cause 2 open.
