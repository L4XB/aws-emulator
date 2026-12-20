Issue-Source: trace-sweep-divergence
Issue-Trace: datazone-asset-attribute-metadata-put-then-batch-get
Issue-Step: setup#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: datazone-asset-attribute-metadata-put-then-batch-get datazone-asset-governed-terms-associate-disassociate datazone-asset-filter-update-and-list datazone-custom-asset-type-revisions-read-back datazone-domain-tags-added-overwritten-and-removed datazone-form-type-create-read-delete datazone-glossary-term-create-and-glossary-delete datazone-iam-role-user-profile-register-and-get datazone-lineage-event-read-and-delete datazone-search-types-managed-catalog-in-new-domain datazone-subscription-approved-then-revoked
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone|CreateProject|2xx->2xx|$.environmentDeploymentDetails.environmentFailureReasons
Issue-Key: datazone|CreateProject|2xx->2xx|$.environmentDeploymentDetails.overallDeploymentStatus
Issue-Key: datazone|GetProject|2xx->2xx|$.environmentDeploymentDetails.environmentFailureReasons
Issue-Key: datazone|CreateDomain|2xx->2xx|$.portalUrl
Issue-Key: datazone|GetDomain|2xx->2xx|$.portalUrl
Issue-Key: datazone|SearchTypes|4xx->4xx|$.message
Issue-Related: 20261219T054050Z-datazone-project-read-domain-refusal-and-subscription-acceptance.md
Issue-Finder-Service: com.amazonaws.datazone#DataZone
Issue-Trace-Services: com.amazonaws.datazone#DataZone
Issue-Commit: 27c770089797030b077d4ef32b61dbd457c80ccc

# datazone project domain and validation responses carry wrong field values

> _Note: this issue was identified against the code base at commit `27c770089797030b077d4ef32b61dbd457c80ccc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateProject

## Description
The emulator now emits the project-deployment and domain-portal members, but with values AWS never reports: a profile-backed project is declared fully deployed the instant it is created, the per-environment failure map is dropped, the project kind is reported as the domain version, the domain portal URL is an emulator-internal loopback endpoint, and the maxResults validation message embeds the rejected value AWS leaves out. 5 causes, all on service datazone, all replayed from simparity-wire-aws-v1 with an empty owned_by and an empty stub_path.

Cause 1 of 5: CreateProject reports a profile-backed project as already SUCCESSFULLY deployed and omits environmentFailureReasons.
  AWS: Smithy (services/service-com-amazonaws-datazone-datazone/smithy-model/com-amazonaws-datazone-datazone.json) models CreateProject as POST /v2/domains/{domainIdentifier}/projects, HTTP 201, with environmentDeploymentDetails -> EnvironmentDeploymentDetails {overallDeploymentStatus -> OverallDeploymentStatus enum [PENDING_DEPLOYMENT, IN_PROGRESS, SUCCESSFUL, FAILED_VALIDATION, FAILED_DEPLOYMENT], environmentFailureReasons -> EnvironmentFailureReasons map}. The recording shows a project created with a projectProfileId answering 201 with overallDeploymentStatus = PENDING_DEPLOYMENT and environmentFailureReasons present as an empty map — a profile-backed project starts out NOT yet deployed, and the failure map is always serialized.
  Emulator: answers 201 with overallDeploymentStatus = SUCCESSFUL and environmentFailureReasons absent.
  Why: the documented way to use a project profile is to create the project and then wait for its environments to deploy. A client is told deployment finished before any environment exists, so it proceeds to use environments that are not there; and because environmentFailureReasons is never serialized, a client cannot tell a clean deployment from a failed one.
  Fix: the CreateProject handler's output projection and the project deployment state it reads (a profile-backed project must enter PENDING_DEPLOYMENT and settle later, the way the existing clock settles the domain lifecycle), plus always emitting the failure map.
  Traces: datazone-asset-attribute-metadata-put-then-batch-get#setup#6 (representative); the cluster also covers datazone-asset-governed-terms-associate-disassociate#setup#6.

Cause 2 of 5: GetProject omits environmentFailureReasons and reports the domain version as projectType.
  AWS: Smithy models GetProject as GET /v2/domains/{domainIdentifier}/projects/{identifier}, HTTP 200, with the same environmentDeploymentDetails (environmentFailureReasons map included). projectType is recorded behavior only — this model revision does not declare it — and the recording shows the read of a profile-backed project reporting the project kind CLOSED, a value drawn from the project's own type, not from the domain's version.
  Emulator: answers 200 with environmentFailureReasons absent and projectType = 'V2', i.e. it echoes the domain version enum into the project-kind member.
  Why: a client that branches on project kind (open vs closed project semantics) reads a value from a different vocabulary entirely and cannot match it against any documented project type; and again a failed deployment is indistinguishable from a clean one.
  Fix: the GetProject handler's output projection and the Project record in state — projectType must come from the project's own kind, and environmentDeploymentDetails must always carry the failure map.
  Traces: datazone-asset-attribute-metadata-put-then-batch-get#setup#7.

Cause 3 of 5: CreateDomain's portalUrl is an emulator-internal loopback endpoint rather than a DataZone portal URL.
  AWS: Smithy models CreateDomain as POST /v2/domains, HTTP 201, with portalUrl -> String (no pattern), so the URL form is recorded behavior only: the recording shows an https data-portal URL whose host identifies the domain in the DataZone portal namespace, with no port and no emulator-internal path segment, and the fixture asserts that recorded shape rather than a literal value.
  Emulator: answers 201 with a portalUrl of the form https://127.0.0.1:<data-port>/_aws/datazone-portal/<domainId>, which fails that shape. The loopback host and the port number are per-environment values and are NOT the requirement; the requirement is the URL form — an https portal URL derived from the domain identifier, without an emulator-internal /_aws/ path.
  Why: a client that hands portalUrl to a user, stores it, or parses the domain out of its host gets an address that is neither a portal nor resolvable outside the emulator host.
  Fix: the CreateDomain handler's portalUrl construction (the domain record's portal URL in state), which must synthesize a portal-shaped URL from the domain id instead of the listener address.
  Traces: datazone-asset-filter-update-and-list#setup#2 (cluster of 9 steps across the domain-creating fixtures).

Cause 4 of 5: GetDomain repeats the same portalUrl form.
  AWS: Smithy models GetDomain as GET /v2/domains/{identifier}, HTTP 200, with the same portalUrl member; recorded behavior only, same portal URL form as Cause 3.
  Emulator: answers 200 with the same loopback https://<host>:<port>/_aws/datazone-portal/<domainId> value.
  Why: as Cause 3 — the read-back of a domain is where a console or client picks up the portal link.
  Fix: same portal URL construction as Cause 3, shared by the GetDomain projection.
  Traces: datazone-domain-tags-added-overwritten-and-removed#task#10.

Cause 5 of 5: the SearchTypes maxResults range violation embeds the rejected value in the ValidationException message.
  AWS: Smithy models SearchTypes as POST /v2/domains/{domainIdentifier}/types-search with maxResults -> MaxResults @range(min 1, max 50) and ValidationException @httpError 400. The recording shows HTTP 400 with the message "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 50" — the fixed text is "1 validation error detected: Value at '" ... "' failed to satisfy constraint: Member must have value less than or equal to " and the variable parts are the member name taken from the request and the limit taken from the model's @range max; the rejected value itself is NOT echoed for this constraint.
  Emulator: answers 400 with the right class but the message "1 validation error detected: Value '51' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 50", inserting the request's value after "Value".
  Why: clients and test suites match AWS's validation sentences exactly; the extra "'<value>' " fragment means the emulator's message never equals AWS's for any range violation on this service.
  Fix: the shared validation-message formatter for range constraints must use the value-less template for numeric range violations (the member name and the limit stay interpolated).
  Traces: datazone-search-types-managed-catalog-in-new-domain#task#6.

Open issues that do NOT cover these clusters (the replay reports all five with an empty owned_by): 20261216T000653Z-datazone-project-create-and-read-responses-omit-domainunitid.md was filed when CreateProject/GetProject omitted environmentDeploymentDetails and domainUnitId entirely and serialized epoch timestamps — the member is now present, so the live defects are the wrong overallDeploymentStatus, the missing environmentFailureReasons and the projectType value in Causes 1-2; 20261216T214714Z-datazone-iam-getproject-never-reports-environmentdeploymentdetails-so-every.md is a cross-service behavioral issue with no wire replay key and no coverage of these fixture steps; 20261215T073144Z-datazone-mutation-refusals-missing-and-error-responses-carry.md owns x-amzn-errortype defects on other clusters, not the validation message wording in Cause 5.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout: 818 steps, 652 passed, 142 mismatched, 24 blocked, score 79.7%, 33 divergence clusters. All five clusters carry stub_path="" and owned_by=[].

Cause 1 — CreateProject, expected 201, actual 201 (cluster of 2 steps):
  $.environmentDeploymentDetails.environmentFailureReasons: missing (expected {}, got None)
  $.environmentDeploymentDetails.overallDeploymentStatus: value_mismatch (expected 'PENDING_DEPLOYMENT', got 'SUCCESSFUL')
  Members: datazone-asset-attribute-metadata-put-then-batch-get#setup#6, datazone-asset-governed-terms-associate-disassociate#setup#6.

Cause 2 — GetProject, expected 200, actual 200 (cluster of 1 step):
  $.environmentDeploymentDetails.environmentFailureReasons: missing (expected {}, got None)
  $.projectType: value_mismatch (expected 'CLOSED', got 'V2')
  Member: datazone-asset-attribute-metadata-put-then-batch-get#setup#7.

Cause 3 — CreateDomain, expected 201, actual 201 (cluster of 9 steps):
  $.portalUrl: shape divergence (expected the recorded DataZone portal URL form, shape-asserted; got 'https://127.0.0.1:<port>/_aws/datazone-portal/<domainId>')
  Members: datazone-asset-filter-update-and-list#setup#2, datazone-custom-asset-type-revisions-read-back#setup#2, datazone-domain-tags-added-overwritten-and-removed#setup#2, datazone-form-type-create-read-delete#setup#2, datazone-glossary-term-create-and-glossary-delete#setup#2, datazone-iam-role-user-profile-register-and-get#setup#3, datazone-lineage-event-read-and-delete#setup#2, datazone-search-types-managed-catalog-in-new-domain#setup#2, datazone-subscription-approved-then-revoked#setup#2. The host and port in the recorded actual are per-run values; the diverging thing is the URL form.

Cause 4 — GetDomain, expected 200, actual 200 (cluster of 1 step):
  $.portalUrl: shape divergence (expected the recorded portal URL form; got the same loopback https://<host>:<port>/_aws/datazone-portal/<domainId> value)
  Member: datazone-domain-tags-added-overwritten-and-removed#task#10.

Cause 5 — SearchTypes, expected 400, actual 400 (cluster of 1 step):
  $.message: value_mismatch (expected "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 50", got "1 validation error detected: Value '51' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 50")
  Fixed text vs variable parts: fixed "1 validation error detected: Value at '<member>' failed to satisfy constraint: Member must have value less than or equal to <max>"; the member name comes from the request and <max> from the model's @range, and the rejected value (51 in this run) must not appear.
  Member: datazone-search-types-managed-catalog-in-new-domain#task#6.

Smithy cited: CreateProjectOutput/GetProjectOutput.environmentDeploymentDetails -> EnvironmentDeploymentDetails {overallDeploymentStatus -> OverallDeploymentStatus [PENDING_DEPLOYMENT, IN_PROGRESS, SUCCESSFUL, FAILED_VALIDATION, FAILED_DEPLOYMENT], environmentFailureReasons -> EnvironmentFailureReasons map}; CreateDomainOutput.portalUrl -> String (no pattern); SearchTypesInput.maxResults -> MaxResults @range(min 1, max 50) with ValidationException @httpError 400. projectType is not declared in this model revision — recorded behavior only.

## Steps to Reproduce
1. git_clone the project repo and build/boot the emulator from that checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
3. Cause 1: fixture datazone-asset-attribute-metadata-put-then-batch-get, step setup#6 — CreateDomain (V2), CreateProjectProfile, then POST /v2/domains/{domainId}/projects with that projectProfileId. The 201 reports environmentDeploymentDetails.overallDeploymentStatus=SUCCESSFUL and no environmentFailureReasons; AWS reports PENDING_DEPLOYMENT with environmentFailureReasons={}. Repeats at datazone-asset-governed-terms-associate-disassociate#setup#6.
4. Cause 2: same fixture, step setup#7 — GET /v2/domains/{domainId}/projects/{projectId}. The 200 reports projectType='V2' (the domain version) and still omits environmentFailureReasons.
5. Cause 3: fixture datazone-asset-filter-update-and-list, step setup#2 — POST /v2/domains and read portalUrl: it is an emulator loopback URL under /_aws/datazone-portal/. Repeats in the eight other domain-creating fixtures listed in Evidence.
6. Cause 4: fixture datazone-domain-tags-added-overwritten-and-removed, step task#10 — GET /v2/domains/{domainId} and read the same portalUrl.
7. Cause 5: fixture datazone-search-types-managed-catalog-in-new-domain, step task#6 — POST /v2/domains/{domainId}/types-search with maxResults=51. The 400 message inserts "'51' " after "Value"; AWS omits the value.
8. Re-replay all five fixture steps to confirm the fix.
