Issue-Source: trace-sweep-divergence
Issue-Trace: cloudextensions-profile-entry-execution-role-grammar
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudextensions-profile-entry-execution-role-grammar cloudextensions-profile-entry-tags-and-settings-update
Issue-Shape-Id: com.amazonaws.cloudextensions#ControlPlane
Issue-Key: cloudextensions|UpdateProfileEntry|2xx->2xx|$.latestVersion
Issue-Key: cloudextensions|UpdateProfileEntry|2xx->2xx|$.resolvedVersion
Issue-Key: cloudextensions|UpdateProfileEntry|2xx->2xx|$.versionPolicy
Issue-Key: cloudextensions|UpdateProfileEntry|4xx->4xx|$.errors[*].fieldConstraint.constraint
Issue-Key: cloudextensions|UpdateProfileEntry|4xx->4xx|$.errors[*].fieldConstraint.value
Issue-Finder-Service: com.amazonaws.cloudextensions#ControlPlane
Issue-Trace-Services: com.amazonaws.cloudextensions#ControlPlane
Issue-Commit: 6b686b590ffaf3becd1cd802b17b119e798edbb5

# UpdateProfileEntry response and validation errors diverge from the stored entry

> _Note: this issue was identified against the code base at commit `6b686b590ffaf3becd1cd802b17b119e798edbb5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateProfileEntry

## Description
UpdateProfileEntry diverges from AWS on both of its response paths: the 200 body it returns for a successful update is projected from the extension catalog's defaults instead of the entry that was just written (the caller's versionPolicy is dropped and the version members report the catalog's newest release), and the 400 ValidationException it returns for an out-of-range settings value describes the failing field with a constraint token AWS does not use and omits the evaluated value. Two causes, both on cloudextensions, both on UpdateProfileEntry, both with a matching HTTP status and a diverging body.

Cause 1 of 2: the UpdateProfileEntry 200 body drops versionPolicy and reports the catalog's newest version instead of the selector-resolved one.
AWS: Smithy (services/service-com-amazonaws-cloudextensions-controlplane/smithy-model/com-amazonaws-cloudextensions-controlplane.json) UpdateProfileEntryOutput carries versionPolicy -> VersionPolicy {updateStrategy, versionSelector}, plus resolvedVersion and latestVersion -> SemanticVersion (pattern ^(0|[1-9]\d{0,7})\.(0|[1-9]\d{0,7})\.(0|[1-9]\d{0,7})$); UpdateProfileEntryInput also accepts versionPolicy, so the policy stored on the entry is echoed on every update response, and resolvedVersion is the catalog version the entry's versionSelector admits — latestVersion is the catalog's newest release only when the selector admits it. Recorded behavior: for an entry pinned with versionSelector '1.x.x' the update response reports versionPolicy {updateStrategy: AUTOMATIC, versionSelector: '1.x.x'} and resolvedVersion = latestVersion = the selector-matched release.
Emulator: the 200 body has NO versionPolicy member at all, and reports resolvedVersion and latestVersion as the catalog's newest release (2.1.0) rather than the selector-matched one (1.0.0).
Why: a client that pins an entry to a minor-version line gets an update response saying the entry resolved to a version the selector explicitly excludes, and cannot read back the policy it just sent; reconciliation loops rewrite the policy forever because the write is never observable on the response.
Fix: the UpdateProfileEntry handler's state mutation and the profile-entry projection it shares with create/read — the stored versionPolicy must be echoed and resolvedVersion computed from the selector rather than taken from the catalog head.
Traces: cloudextensions-profile-entry-execution-role-grammar#task#6 (cluster also covers that fixture's task#8). Open issue 20261217T125705Z-cloudextensions-profile-entry-projection-serves-catalog-defaults-instead-of.md records the same projection fault on CreateProfileEntry and GetProfileEntry; it does NOT carry this UpdateProfileEntry cluster's replay key, so the update path is unfiled and unexercised by that issue's replay.

Cause 2 of 2: the ValidationException for an out-of-range settings value uses the wrong constraint token and omits fieldConstraint.value.
AWS: Smithy ValidationException {message (required), reason: ValidationExceptionReason = FIELD_VALIDATION_FAILED, errors: ValidationErrors}, each ValidationError a union whose fieldConstraint member targets FieldConstraint {field, value — "The value the constraint evaluated: the field's value, or its length when the constraint is len", constraint — "The reason why the field's value is invalid", constraintValuesFrom}. The model does not enumerate the constraint vocabulary, so recorded behavior only: for a numeric settings value outside its permitted interval AWS reports constraint as the fixed token 'between(' + min + ',' + max + ')' and sets value to the rejected value as sent in the request. In the recording's shape, 'between' and the parentheses/comma are fixed text; the two bounds come from the setting's declared range and the value from the request (recorded here as constraint 'between(0,3600)' with value '3601' — those numbers are that request's values, not part of the requirement). HTTP status 400 and error code ValidationException match.
Emulator: returns 400 ValidationException as expected, but $.errors[0].fieldConstraint.constraint is 'range(0,3600)' — the token 'range(' where AWS writes 'between(' — and $.errors[0].fieldConstraint.value is absent entirely instead of carrying the rejected value.
Why: the field-level error detail is the only machine-readable part of this exception (message is documented as identical for every ValidationException), so a client that branches on the constraint token never matches, and one that surfaces the offending value to a user has nothing to show — the caller cannot tell which value of a multi-key settings document was rejected.
Fix: the shared field-constraint formatter used by UpdateProfileEntry's settings validation — emit the 'between(min,max)' token for an interval constraint and always populate FieldConstraint.value with the evaluated value from the request.
Traces: cloudextensions-profile-entry-tags-and-settings-update#task#10 (cluster also covers that fixture's task#13).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (score 87.5%, 14 mismatched steps). Two divergence clusters, verdict=mismatch, with no stub_path and no owning open issue:
- cloudextensions-profile-entry-execution-role-grammar#task#6, UpdateProfileEntry, expected 200 / actual 200: $.latestVersion value_mismatch (expected '1.0.0', got '2.1.0'); $.resolvedVersion value_mismatch (expected '1.0.0', got '2.1.0'); $.versionPolicy missing (expected {'updateStrategy': 'AUTOMATIC', 'versionSelector': '1.x.x'}, got None). affected_count 2, also task#8.
- cloudextensions-profile-entry-tags-and-settings-update#task#10, UpdateProfileEntry, expected 400 / actual 400: $.errors[0].fieldConstraint.constraint value_mismatch (expected 'between(0,3600)', got 'range(0,3600)'); $.errors[0].fieldConstraint.value missing (expected '3601', got None). affected_count 2, also task#13.
Smithy evidence: UpdateProfileEntryOutput members versionPolicy (VersionPolicy{updateStrategy,versionSelector}), resolvedVersion/latestVersion (SemanticVersion); UpdateProfileEntryInput member versionPolicy (VersionPolicy); error ValidationException (httpError 400) with members message/reason/errors, ValidationError union member fieldConstraint -> FieldConstraint{field,value,constraint,constraintValuesFrom}.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Create a profile entry for a catalog extension that has more than one published release, with versionPolicy {updateStrategy: AUTOMATIC, versionSelector: '1.x.x'}.
3. PATCH /profiles/{profileIdentifier}/entries/{identifier} with any mutation (e.g. an executionRole) — the 200 body contains no versionPolicy member and reports resolvedVersion/latestVersion as the catalog's newest release rather than the release the selector admits.
4. PATCH the same entry with a settings document whose ttlSeconds exceeds its permitted maximum — the 400 ValidationException reports errors[0].fieldConstraint.constraint as 'range(min,max)' instead of 'between(min,max)' and omits errors[0].fieldConstraint.value, which should echo the rejected value from the request.
