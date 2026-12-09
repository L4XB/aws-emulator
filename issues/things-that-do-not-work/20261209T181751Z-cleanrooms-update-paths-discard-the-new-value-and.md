Issue-Source: trace-sweep-divergence
Issue-Trace: configured-table-update-round-trip
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: configured-table-update-round-trip analysis-template-list-read-update cleanrooms-analysis-template-description-update-and-collaboration-listing cleanrooms-analysis-template-member-view-update-delete cleanrooms-analysis-template-membership-and-collaboration-views cleanrooms-collaboration-update-and-member-status-listing cleanrooms-update-configured-table-association-description-persists cleanrooms-association-list-rule-policy-update cleanrooms-membership-update-and-leave
Issue-Shape-Id: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Key: cleanrooms|UpdateConfiguredTable|4xx->2xx|$.message
Issue-Key: cleanrooms|UpdateConfiguredTable|4xx->2xx|$.reason
Issue-Key: cleanrooms|UpdateConfiguredTable|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: cleanrooms|UpdateConfiguredTable|4xx->2xx|status
Issue-Key: cleanrooms|GetConfiguredTable|2xx->2xx|$.configuredTable.allowedColumns[*]
Issue-Key: cleanrooms|GetAnalysisTemplate|2xx->2xx|$.analysisTemplate.description
Issue-Key: cleanrooms|GetAnalysisTemplate|2xx->2xx|$.analysisTemplate.validations
Issue-Key: cleanrooms|ListAnalysisTemplates|2xx->2xx|$.analysisTemplateSummaries[*].description
Issue-Key: cleanrooms|GetCollaboration|2xx->2xx|$.collaboration.description
Issue-Key: cleanrooms|GetCollaboration|2xx->2xx|$.collaboration.name
Issue-Key: cleanrooms|GetConfiguredTableAssociation|2xx->2xx|$.configuredTableAssociation.description
Issue-Key: cleanrooms|UpdateConfiguredTableAssociationAnalysisRule|4xx->2xx|$.message
Issue-Key: cleanrooms|UpdateConfiguredTableAssociationAnalysisRule|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: cleanrooms|UpdateConfiguredTableAssociationAnalysisRule|4xx->2xx|status
Issue-Key: cleanrooms|GetMembership|2xx->2xx|$.membership.collaborationCreatorDisplayName
Issue-Key: cleanrooms|GetMembership|2xx->2xx|$.membership.collaborationName
Issue-Commit: 1d4f9ba57ecbfc5d286555d4e9b8f1a1bad89943

# cleanrooms update paths discard the new value and skip two update-time validations (7 causes)

> _Note: this issue was identified against the code base at commit `1d4f9ba57ecbfc5d286555d4e9b8f1a1bad89943`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateConfiguredTable

## Description
Clean Rooms mutations in this emulator do not change the state the subsequent read serves, and two update-time validations never fire so a request AWS refuses is accepted. This issue bundles SEVEN causes; all seven must be closed.

Cause 1 of 7: UpdateConfiguredTable accepts an `allowedColumns` list naming a column the underlying table does not have.
  AWS: Smithy: UpdateConfiguredTable input `allowedColumns` is an AllowedColumnList with minimum length 1; the operation declares ValidationException (httpError 400), whose body carries `message` and `reason`. Recorded response: 400 with reason "INVALID_CONFIGURATION", x-amzn-errortype set, and message "The following columns in the allowedColumns list do not exist in the underlying table <tableName>: [<columnNames>]. Review the schema and try again." Fixed text: "The following columns in the allowedColumns list do not exist in the underlying table ", ": [", "]. Review the schema and try again."; the variable parts are the underlying table's name from the configured table's tableReference and the bracketed list of the offending column names taken from the request.
  Emulator: 200 — the update is accepted, with no message/reason/errortype.
  Why: a caller can publish a configured table whose allowed columns do not exist, so the misconfiguration surfaces later (at query time) instead of at the write AWS rejects.
  Fix: UpdateConfiguredTable's validation (resolve the configured table's underlying schema and diff the requested allowedColumns against it before applying).
  Traces: configured-table-update-round-trip#task#8.

Cause 2 of 7: GetConfiguredTable serves the allowedColumns that the refused update wrote.
  AWS: Smithy: GetConfiguredTable output `configuredTable.allowedColumns`. Recorded response: the pre-update allowed-column list, because the update in cause 1 was refused and nothing was applied.
  Emulator: 200 with the list the refused request supplied, replacing the stored one (one column substituted and the third dropped).
  Why: the state is now a list AWS would never store; every later read and every protected query planned from it is wrong.
  Fix: the same handler's ordering — validate before mutating configured-table state; the state write must not happen on the refusal path.
  Traces: configured-table-update-round-trip#task#9.

Cause 3 of 7: GetAnalysisTemplate serves the pre-update description after UpdateAnalysisTemplate.
  AWS: Smithy: UpdateAnalysisTemplate sets AnalysisTemplate.description (ResourceDescription, max 255); GetAnalysisTemplate returns the template. Recorded response: the description supplied by the update.
  Emulator: the description from creation — the update is not reflected.
  Why: a client reads back its own write and sees the old value, so update-then-verify loops never converge.
  Fix: UpdateAnalysisTemplate's state write (and the template store's read path). Note the still-open issue "Implement cleanrooms UpdateAnalysisTemplate: unimplemented scaffold stub" — this read divergence is its wire-visible consequence and must be re-replayed with these steps once that stub is implemented; it does not carry these replay keys.
  Traces: analysis-template-list-read-update#task#8 (cluster also covers cleanrooms-analysis-template-description-update-and-collaboration-listing#task#6 and #task#10 and cleanrooms-analysis-template-member-view-update-delete#task#6).

Cause 4 of 7: ListAnalysisTemplates serves the pre-update description.
  AWS: Smithy: ListAnalysisTemplates returns analysisTemplateSummaries, each with `description`. Recorded response: the updated description.
  Emulator: the creation-time description in the summary.
  Why: as cause 3, on the list projection.
  Fix: the summary projection must read the same (updated) stored template.
  Traces: cleanrooms-analysis-template-membership-and-collaboration-views#task#6.

Cause 5 of 7: GetCollaboration serves the pre-rename name and description after UpdateCollaboration.
  AWS: Smithy: GetCollaboration returns Collaboration.name (CollaborationName, 1-100) and .description. Recorded response: the renamed name and the new description.
  Emulator: the original name and description.
  Why: a client that renames a collaboration and reads it back sees the rename silently lost.
  Fix: UpdateCollaboration's state write, as read by GetCollaboration. Related open issue "cleanrooms: UpdateCollaboration answers 501 NotImplemented (no name-pattern refusal, no rename)..." describes the write side; it does NOT carry this read step's replay key, so this cause must be confirmed with the trace below.
  Traces: cleanrooms-collaboration-update-and-member-status-listing#task#6 (cluster also covers #task#9).

Cause 6 of 7: GetConfiguredTableAssociation serves the pre-update description after UpdateConfiguredTableAssociation.
  AWS: Smithy: ConfiguredTableAssociation.description (TableDescription, max 255). Recorded response: the description supplied by the most recent update.
  Emulator: the description from the first write.
  Why: as cause 3, for configured table associations.
  Fix: UpdateConfiguredTableAssociation's state write / the association store's read path.
  Traces: cleanrooms-update-configured-table-association-description-persists#task#12.

Cause 7 of 7: UpdateConfiguredTableAssociationAnalysisRule accepts a LIST policy with no result receivers.
  AWS: Smithy: UpdateConfiguredTableAssociationAnalysisRule takes a required ConfiguredTableAssociationAnalysisRulePolicy and declares ValidationException (400). Recorded response: 400 with x-amzn-errortype set and message "You must specify at least one result receiver in the collaboration analysis rule." — the whole sentence is fixed text with no variable part.
  Emulator: 200, the empty-receiver policy is accepted and stored.
  Why: a collaboration analysis rule with no result receiver is a configuration AWS refuses; accepting it leaves a rule that cannot behave as the caller believes, and the caller never learns its request was invalid.
  Fix: UpdateConfiguredTableAssociationAnalysisRule's policy validation (v1.list.allowedResultReceivers must be non-empty).
  Traces: cleanrooms-association-list-rule-policy-update#task#14.

Bonus observation filed with cause set (counted inside cause 7's family is NOT intended): GetMembership after the member leaves the collaboration is tracked separately in the companion issue on response members.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout.

1) configured-table-update-round-trip#task#8 UpdateConfiguredTable — status: expected 400, got 200; $.message missing (expected "The following columns in the allowedColumns list do not exist in the underlying table sim2real_probe_cr_ctu_tbl_bb3cc857: [loyalty_tier]. Review the schema and try again."), $.reason missing (expected "INVALID_CONFIGURATION"), $headers.x-amzn-errortype missing.

2) configured-table-update-round-trip#task#9 GetConfiguredTable — 200 -> 200 but $.configuredTable.allowedColumns[1]: expected 'segment', got 'loyalty_tier'; $.configuredTable.allowedColumns[2]: expected 'spend', got None.

3) analysis-template-list-read-update#task#8 GetAnalysisTemplate — $.analysisTemplate.description: expected 'constant row, revised', got 'constant row'.

4) cleanrooms-analysis-template-membership-and-collaboration-views#task#6 ListAnalysisTemplates — $.analysisTemplateSummaries[0].description: expected 'threshold count, revised', got 'threshold count'.

5) cleanrooms-collaboration-update-and-member-status-listing#task#6 GetCollaboration — $.collaboration.name: expected 'sim2real-probe-cr-ren-5862165c-renamed', got 'sim2real-probe-cr-ren-5862165c'; $.collaboration.description: expected 'collaboration after rename', got 'collaboration before rename'.

6) cleanrooms-update-configured-table-association-description-persists#task#12 GetConfiguredTableAssociation — $.configuredTableAssociation.description: expected 'second description', got 'first description'.

7) cleanrooms-association-list-rule-policy-update#task#14 UpdateConfiguredTableAssociationAnalysisRule — status: expected 400, got 200; $.message missing (expected "You must specify at least one result receiver in the collaboration analysis rule."), $headers.x-amzn-errortype missing.

The names/values above are this run's; the requirement is that a read reflects the preceding write, and the quoted refusal text/status.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Cause 1/2: PATCH /configuredTables/{id} with allowedColumns containing a column absent from the underlying table — expect 400 ValidationException reason INVALID_CONFIGURATION; then GET /configuredTables/{id} and confirm allowedColumns is unchanged.
3. Cause 3/4: PATCH /memberships/{id}/analysistemplates/{id} with a new description, then GET the template and GET /memberships/{id}/analysistemplates.
4. Cause 5: PATCH /collaborations/{id} with a new name and description, then GET /collaborations/{id}.
5. Cause 6: PATCH /memberships/{id}/configuredTableAssociations/{id} with a second description, then GET it.
6. Cause 7: PATCH /memberships/{id}/configuredTableAssociations/{id}/analysisRule/LIST with a v1.list policy whose allowedResultReceivers is empty — expect 400.
