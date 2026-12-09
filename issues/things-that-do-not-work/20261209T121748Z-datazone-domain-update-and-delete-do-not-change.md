Issue-Source: trace-sweep-divergence
Issue-Trace: datazone-update-domain-renames-and-redescribes
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: datazone-update-domain-renames-and-redescribes datazone-approved-subscription-cancel datazone-metadata-rule-update-lifecycle datazone-root-domain-unit-owner-handover datazone-update-designation-edits-user-created-designation
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone|GetDomain|2xx->2xx|$.description
Issue-Key: datazone|GetDomain|2xx->2xx|$.name
Issue-Key: datazone|UpdateDomain|4xx->4xx|$.message
Issue-Key: datazone|UpdateDomain|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: datazone|UpdateDomain|4xx->4xx|status
Issue-Key: datazone|DeleteDomain|2xx->2xx|$.status
Issue-Related: 20261209T121748Z-datazone-createdomain-and-getdomain-omit-singlesignon-domainservicerole-and.md
Issue-Commit: 744953589f5915c04c9653917abcd2087aa01c72

# datazone domain update and delete do not change domain state or match AWS status and error

> _Note: this issue was identified against the code base at commit `744953589f5915c04c9653917abcd2087aa01c72`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateDomain

## Description
Mutating and deleting a datazone domain does not move the stored domain to the state AWS reports. 4 net-new causes are bundled here.

Cause 1 of 4 — UpdateDomain does not persist name/description, so GetDomain keeps returning the original values.
AWS: Smithy UpdateDomain (PUT /v2/domains/{identifier}) updates the domain's name and description; the recorded GetDomain that follows returns the NEW name and description (in the recording, the name the update supplied and description "renamed by update"). The specific strings are the recording's values; the requirement is that GetDomain reflects the last successful UpdateDomain.
Emulator: GetDomain still returns the pre-update name and description (and also omits singleSignOn and supportedDomainVersions, cause 4 of the domain-projection issue).
Why: a client that renames a domain and then reads it back sees the rename silently lost; idempotent IaC loops re-issue the update forever.
Fix: the UpdateDomain handler's write into domain state (it currently does not mutate the stored record).
Traces: datazone-update-domain-renames-and-redescribes#task#5 (also #task#7).

Cause 2 of 4 — UpdateDomain with a cross-account/foreign domainExecutionRole returns 400 ValidationException instead of 403.
AWS: Smithy UpdateDomain declares AccessDeniedException (httpError 403). The recording shows status 403 with message "Cross-account pass role is not allowed." — fixed text, no variable parts.
Emulator: 400 with x-amzn-errortype ValidationException and the pattern message "1 validation error detected: Value 'not-a-role-arn' at 'domainExecutionRole' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws[^:]*:iam::\\d{12}:role(/[a-zA-Z0-9+=,.@_-]+)*/[a-zA-Z0-9+=,.@_-]+".
Why: a client distinguishing a retryable input error from a permissions failure branches the wrong way; 400 is not retried by any role-propagation wait loop.
Fix: the UpdateDomain handler's role check — it must raise AccessDeniedException (403, "Cross-account pass role is not allowed.") for a role that is not in the caller's account, before/instead of the pattern validation.
Traces: datazone-update-domain-renames-and-redescribes#task#6.

Cause 3 of 4 — DeleteDomain returns status DELETING where AWS returns DELETED.
AWS: Smithy DeleteDomain -> DELETE /v2/domains/{identifier}, recorded 202 with body status "DELETED" (the DomainStatus enum value the recorded service reports for a synchronously completed delete).
Emulator: 202 with status "DELETING".
Why: teardown logic that waits for DELETED never observes it, and a client cannot tell a finished delete from an in-flight one.
Fix: the DeleteDomain handler's state transition / output serializer.
Traces: datazone-approved-subscription-cancel#teardown#28 (also datazone-metadata-rule-update-lifecycle#teardown#18, datazone-root-domain-unit-owner-handover#teardown#11).

Cause 4 of 4 — GetDomain for a V2 domain omits domainServiceRole, singleSignOn and supportedDomainVersions.
AWS: recorded GetDomain 200 carries singleSignOn {"type": "DISABLED"} (modeled), domainServiceRole and supportedDomainVersions ["V2"] (recorded-only members whose content follows the domain's version).
Emulator: all three absent.
Why: as the domain-projection issue — the domain reads back as unconfigured.
Fix: GetDomain output serializer.
Traces: datazone-update-designation-edits-user-created-designation#setup#4.

## Evidence
Replay of simparity-wire-aws-v1. datazone-update-domain-renames-and-redescribes#task#5 (GetDomain, 200/200): "$.description: value_mismatch (expected 'renamed by update', got 'sim2real domain')", "$.name: value_mismatch (expected 'sim2real-probe-dz-renamed-a496a392', got 'sim2real-probe-dz-b51f671bf2')", singleSignOn + supportedDomainVersions missing.
#task#6 (UpdateDomain): "status: expected 403, got 400"; expected message 'Cross-account pass role is not allowed.', actual "1 validation error detected: Value 'not-a-role-arn' at 'domainExecutionRole' failed to satisfy constraint: Member must satisfy regular expression pattern: ..."; actual x-amzn-errortype ValidationException.
datazone-approved-subscription-cancel#teardown#28 (DeleteDomain, 202/202, 3 affected steps): "$.status: value_mismatch (expected 'DELETED', got 'DELETING')".
datazone-update-designation-edits-user-created-designation#setup#4 (GetDomain): domainServiceRole, singleSignOn and supportedDomainVersions ['V2'] all missing.
Model: UpdateDomain declares AccessDeniedException httpError 403; GetDomain declares singleSignOn.

## Steps to Reproduce
1. Create a domain, then PUT /v2/domains/{id} with a new name and description; GET /v2/domains/{id} — the old name/description come back.
2. PUT /v2/domains/{id} with a domainExecutionRole in another account — the emulator answers 400 ValidationException instead of 403 'Cross-account pass role is not allowed.'.
3. DELETE /v2/domains/{id} — the 202 body reports status DELETING instead of DELETED.
4. Replay datazone-update-domain-renames-and-redescribes step task#5 plus the steps in trace_ids.
