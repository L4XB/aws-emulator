Issue-Source: trace-sweep-divergence
Issue-Trace: datazone-asset-attribute-metadata-put-then-batch-get
Issue-Step: setup#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: datazone-asset-attribute-metadata-put-then-batch-get datazone-asset-governed-terms-associate-disassociate datazone-asset-filter-update-and-list datazone-custom-asset-type-revisions-read-back datazone-domain-tags-added-overwritten-and-removed datazone-form-type-create-read-delete datazone-glossary-term-create-and-glossary-delete datazone-lineage-event-read-and-delete datazone-subscription-approved-then-revoked datazone-domain-scoped-connection-types-rejected datazone-project-profile-lifecycle datazone-domain-unit-hierarchy datazone-glue-asset-column-filter-lifecycle datazone-glue-asset-revision-history datazone-lineage-graph-query-upstream-of-run-output datazone-project-data-source-listing datazone-project-rename-and-member-round-trip datazone-update-domain-renames-and-redescribes datazone-update-domain-unit-renames-and-redescribes datazone-iam-role-user-profile-register-and-get datazone-search-types-managed-catalog-in-new-domain datazone-project-profile-read-back-and-delete datazone-update-designation-edits-user-created-designation
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone|CreateDomain|2xx->2xx|$.domainServiceRole
Issue-Key: datazone|CreateDomain|2xx->2xx|$.status
Issue-Key: datazone|GetDomain|2xx->2xx|$.domainServiceRole
Issue-Key: datazone|GetDomain|2xx->2xx|$.supportedDomainVersions
Issue-Key: datazone|CreateDomain|2xx->2xx|$.portalUrl
Issue-Key: datazone|CreateDomain|2xx->2xx|$.singleSignOn
Issue-Key: datazone|GetDomain|2xx->2xx|$.portalUrl
Issue-Key: datazone|GetDomain|2xx->2xx|$.singleSignOn
Issue-Commit: 744953589f5915c04c9653917abcd2087aa01c72

# datazone CreateDomain and GetDomain omit singleSignOn, domainServiceRole and supportedDomainVersions and never reach AVAILABLE

> _Note: this issue was identified against the code base at commit `744953589f5915c04c9653917abcd2087aa01c72`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDomain

## Description
The datazone domain read/write surface drops three members of the domain representation and reports a lifecycle status the recorded service never returns. 10 net-new causes are bundled here; all of them are the CreateDomain/GetDomain output projection and the domain's create-time status.

Cause 1 of 10 — CreateDomain omits domainServiceRole and reports status CREATING.
AWS: Smithy CreateDomain -> POST /v2/domains, @http code 201, output member status targets the DomainStatus enum. The recording shows a CreateDomain response whose status is already AVAILABLE and which carries a domainServiceRole member holding the IAM service-role ARN (domainServiceRole is NOT in the on-disk model, so this is recorded behavior only; Hypothesis: it echoes the serviceRole given in the request, which is what the recording shows). The ARN in the recording is one run's generated role name and is not itself a requirement.
Emulator: returns 201 with status "CREATING" and no domainServiceRole key at all.
Why: a client that polls for AVAILABLE, or that reads the domain's service role from the create response, either loops forever or sees a null where AWS guarantees a value.
Fix: the CreateDomain handler's state initialisation (domain status) and its output serializer (domainServiceRole projection).
Traces: datazone-asset-attribute-metadata-put-then-batch-get#setup#3 (also datazone-asset-governed-terms-associate-disassociate#setup#3).

Cause 2 of 10 — GetDomain omits domainServiceRole and supportedDomainVersions.
AWS: Smithy GetDomain -> GET /v2/domains/{identifier}, 200. The recording's response carries domainServiceRole (the domain's service-role ARN) and supportedDomainVersions, a list whose contents match the domain version the domain was created with (the recording shows ["V2"] for a V2 domain and ["V1"] for a V1 domain). Neither member is in the on-disk model: recorded behavior only.
Emulator: both keys are absent from the GetDomain body.
Why: console-style clients and IaC drift checks read the domain version support and the service role from GetDomain; a missing key is indistinguishable from an unconfigured domain.
Fix: the GetDomain output serializer / the domain state record.
Traces: datazone-asset-attribute-metadata-put-then-batch-get#setup#4 (also datazone-asset-governed-terms-associate-disassociate#setup#4).

Cause 3 of 10 — CreateDomain omits singleSignOn and reports status CREATING.
AWS: Smithy CreateDomain output member singleSignOn targets SingleSignOn. When the request supplies no singleSignOn, the recording shows the response echoing {"type": "DISABLED"} — the default — together with status AVAILABLE.
Emulator: no singleSignOn key, status "CREATING". (The portalUrl difference in this cluster is only the emulator's host/port and is NOT part of the requirement.)
Why: SDK callers that read response.singleSignOn().type() get null instead of the modeled default.
Fix: CreateDomain handler default-filling plus its output serializer.
Traces: datazone-asset-filter-update-and-list#setup#2 (also datazone-custom-asset-type-revisions-read-back#setup#2, datazone-domain-tags-added-overwritten-and-removed#setup#2, datazone-form-type-create-read-delete#setup#2, datazone-glossary-term-create-and-glossary-delete#setup#2, datazone-lineage-event-read-and-delete#setup#2, datazone-subscription-approved-then-revoked#setup#2).

Cause 4 of 10 — CreateDomain omits BOTH domainServiceRole and singleSignOn and reports CREATING.
AWS: as causes 1 and 3 — the recorded 201 body carries domainServiceRole, singleSignOn {"type": "DISABLED"} and status AVAILABLE.
Emulator: all three diverge in the same response.
Why: same as above, compounded — nothing in the create response tells the client the domain is usable.
Fix: CreateDomain handler + output serializer.
Traces: datazone-domain-scoped-connection-types-rejected#setup#3 (also datazone-project-profile-lifecycle#setup#5).

Cause 5 of 10 — GetDomain omits singleSignOn and supportedDomainVersions.
AWS: recorded GetDomain 200 body carries singleSignOn {"type": "DISABLED"} (modeled member) and supportedDomainVersions matching the domain's version (["V1"] here).
Emulator: both keys absent (portalUrl host difference ignored as environment-specific).
Why: a client reading the SSO configuration of a domain sees nothing configured.
Fix: GetDomain output serializer.
Traces: datazone-domain-tags-added-overwritten-and-removed#task#10.

Cause 6 of 10 — CreateDomain omits singleSignOn (status correct in this cluster).
AWS: as cause 3; the modeled singleSignOn member is present with type DISABLED in the recorded 201.
Emulator: key absent.
Why: as cause 3.
Fix: CreateDomain output serializer.
Traces: datazone-domain-unit-hierarchy#setup#3 (also datazone-glue-asset-column-filter-lifecycle#setup#5, datazone-glue-asset-revision-history#setup#5, datazone-lineage-graph-query-upstream-of-run-output#setup#2, datazone-project-data-source-listing#setup#3, datazone-project-rename-and-member-round-trip#setup#3, datazone-update-domain-renames-and-redescribes#setup#2, datazone-update-domain-unit-renames-and-redescribes#setup#2).

Cause 7 of 10 — GetDomain omits singleSignOn and supportedDomainVersions (second cluster, V1 domain).
AWS: recorded 200 carries singleSignOn {"type": "DISABLED"} and supportedDomainVersions ["V1"].
Emulator: both absent.
Why/Fix: as cause 5.
Traces: datazone-domain-unit-hierarchy#setup#4 (also datazone-update-domain-renames-and-redescribes#setup#3, datazone-update-domain-unit-renames-and-redescribes#setup#3).

Cause 8 of 10 — CreateDomain omits singleSignOn on the SSO-disabled path used by the user-profile fixtures.
AWS: recorded 201 carries singleSignOn {"type": "DISABLED"}.
Emulator: absent (portalUrl host difference again environment-only).
Why/Fix: as cause 3.
Traces: datazone-iam-role-user-profile-register-and-get#setup#3 (also datazone-search-types-managed-catalog-in-new-domain#setup#2).

Cause 9 of 10 — CreateDomain omits domainServiceRole.
AWS: recorded 201 carries domainServiceRole (recorded behavior only; the value is the request's service role).
Emulator: absent.
Why/Fix: as cause 1 (serializer only; status matched in this cluster).
Traces: datazone-project-profile-read-back-and-delete#setup#3.

Cause 10 of 10 — CreateDomain omits domainServiceRole and singleSignOn.
AWS: recorded 201 carries both.
Emulator: both absent.
Why/Fix: as causes 1 and 3.
Traces: datazone-update-designation-edits-user-created-designation#setup#3.

No existing open issue covers the domain output projection; the only open datazone issues are unimplemented-stub issues for GetLineageNode, DeleteLineageEvent and DeleteNotebook.

## Evidence
Replay of simparity-wire-aws-v1 (48 fixtures, 783 steps). Representative cluster datazone-asset-attribute-metadata-put-then-batch-get#setup#3 (CreateDomain, expected 201 / actual 201): "$.domainServiceRole: missing (expected 'arn:aws:iam::000000000000:role/sim2real-probe-dz-svc-49662708', got None)" and "$.status: value_mismatch (expected 'AVAILABLE', got 'CREATING')".
Other bundled clusters:
- GetDomain setup#4: "$.domainServiceRole: missing ... $.supportedDomainVersions: missing (expected ['V2'], got None)".
- CreateDomain datazone-asset-filter-update-and-list#setup#2: "$.singleSignOn: missing (expected {'type': 'DISABLED'}, got None)" + status CREATING.
- CreateDomain datazone-domain-scoped-connection-types-rejected#setup#3: domainServiceRole + singleSignOn missing + status CREATING.
- GetDomain datazone-domain-tags-added-overwritten-and-removed#task#10: singleSignOn + supportedDomainVersions missing.
- CreateDomain datazone-domain-unit-hierarchy#setup#3 (8 affected steps): singleSignOn missing.
- GetDomain datazone-domain-unit-hierarchy#setup#4: singleSignOn + supportedDomainVersions ['V1'] missing.
- CreateDomain datazone-iam-role-user-profile-register-and-get#setup#3: singleSignOn missing.
- CreateDomain datazone-project-profile-read-back-and-delete#setup#3: domainServiceRole missing.
- CreateDomain datazone-update-designation-edits-user-created-designation#setup#3: domainServiceRole + singleSignOn missing.
Model: Smithy CreateDomain (POST /v2/domains, code 201) and GetDomain (GET /v2/domains/{identifier}) both declare singleSignOn and status; domainServiceRole and supportedDomainVersions are recorded-only members.

## Steps to Reproduce
1. POST /v2/domains with a name, domainExecutionRole and serviceRole and no singleSignOn.
2. Observe the 201 body: status is CREATING and singleSignOn / domainServiceRole are absent (AWS returns status AVAILABLE, singleSignOn {"type":"DISABLED"} and domainServiceRole).
3. GET /v2/domains/{id} and observe singleSignOn, domainServiceRole and supportedDomainVersions are all absent.
4. Replay fixture datazone-asset-attribute-metadata-put-then-batch-get step setup#3 and the fixtures listed in trace_ids.
