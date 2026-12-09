Issue-Source: trace-sweep-divergence
Issue-Trace: cleanrooms-configured-table-association-get-and-table-listing
Issue-Step: task#12
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cleanrooms-configured-table-association-get-and-table-listing cleanrooms-association-list-rule-policy-update cleanrooms-schema-reads-over-table-association
Issue-Shape-Id: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Key: cleanrooms|GetConfiguredTableAssociation|4xx->4xx|$.message
Issue-Key: cleanrooms|UpdateConfiguredTableAssociationAnalysisRule|4xx->4xx|$.message
Issue-Key: cleanrooms|GetSchema|4xx->4xx|$.message
Issue-Commit: 1d4f9ba57ecbfc5d286555d4e9b8f1a1bad89943

# cleanrooms ResourceNotFoundException messages are emulator-authored on three read and update paths (3 causes)

> _Note: this issue was identified against the code base at commit `1d4f9ba57ecbfc5d286555d4e9b8f1a1bad89943`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetConfiguredTableAssociation

## Description
Three Clean Rooms not-found refusals answer the correct status (404) but carry the emulator's own sentence instead of AWS's. This issue bundles THREE causes; all three must be closed.

Cause 1 of 3: GetConfiguredTableAssociation for an identifier that does not exist in the membership.
  AWS: Smithy: GetConfiguredTableAssociation declares ResourceNotFoundException (httpError 404) and the error carries `message`, `resourceId` and `resourceType`. Recorded response: 404 with message "No configured table association found for membership <membershipId> and table <configuredTableAssociationId>". Fixed text: "No configured table association found for membership " + " and table "; the two variable parts are the membership identifier and the association identifier taken from the request path. No trailing period.
  Emulator: 404 with "configured table association <id> not found in membership <membershipId>" — the same facts in the emulator's own word order and phrasing.
  Why: a client (or a test) that matches AWS's not-found sentence, or that reads the subject/identifier ordering out of it, does not recognise the emulator's refusal.
  Fix: the ResourceNotFoundException message template in the GetConfiguredTableAssociation handler's lookup path.
  Traces: cleanrooms-configured-table-association-get-and-table-listing#task#12.

Cause 2 of 3: UpdateConfiguredTableAssociationAnalysisRule for an analysis-rule type the association does not have.
  AWS: Smithy: UpdateConfiguredTableAssociationAnalysisRule declares ResourceNotFoundException (404); `analysisRuleType` is an httpLabel enum. Recorded response: 404 with message "Analysis rule type <TYPE> isn't valid for configuration table association <configuredTableAssociationId>. Add an analysis rule of the same type to the underlying configured table, and try again." Fixed text: "Analysis rule type ", " isn't valid for configuration table association ", and the whole remediation sentence "Add an analysis rule of the same type to the underlying configured table, and try again."; the variable parts are the requested rule type, rendered in AWS's upper-case enum spelling, and the association id from the path.
  Emulator: 404 with "No such analysis rule with configuredTableAssociationId: <id> and type Aggregation" — a different sentence, no remediation clause, and the rule type rendered in mixed case ("Aggregation") rather than the enum spelling the request used.
  Why: the caller loses the remediation instruction that tells it what to do (add the matching rule to the underlying configured table), and any match on the type token fails because the case differs from the modeled enum.
  Fix: the ResourceNotFoundException message template in UpdateConfiguredTableAssociationAnalysisRule's analysis-rule lookup.
  Traces: cleanrooms-association-list-rule-policy-update#task#16.

Cause 3 of 3: GetSchema for a schema name absent from the collaboration.
  AWS: Smithy: GetSchema declares ResourceNotFoundException (404); inputs are the collaboration identifier and the schema `name`, both httpLabels. Recorded response: 404 with message "No such schema with collaborationId: <collaborationId> and name: <name>". Fixed text: "No such schema with collaborationId: " + " and name: ", variable parts taken from the request path; no trailing period.
  Emulator: 404 with "No schema found with name <name> in collaboration <collaborationId>." — reordered, reworded, and terminated with a period AWS does not emit.
  Why: as cause 1 — a client keyed on AWS's sentence fails to recognise the refusal.
  Fix: the ResourceNotFoundException message template in the GetSchema handler's lookup path.
  Traces: cleanrooms-schema-reads-over-table-association#task#17.

Related but NOT covering these: the resolved issues "DeleteAnalysisTemplate not-found refusal is emulator-worded..." and "GetConfiguredTableAnalysisRule not-found message renders the modeled enum value..." fixed other operations' templates only.

## Evidence
Replay of simparity-wire-aws-v1; all three steps 404 -> 404 with only $.message diverging.

1) cleanrooms-configured-table-association-get-and-table-listing#task#12 GetConfiguredTableAssociation
   expected $.message: "No configured table association found for membership 4c1559a3-1cf8-48e1-8291-2ad2bbdf9ca9 and table 0000bbbb-0000-4000-8000-a54403a59063"
   actual   $.message: "configured table association 0000bbbb-0000-4000-8000-a54403a59063 not found in membership 4c1559a3-1cf8-48e1-8291-2ad2bbdf9ca9"

2) cleanrooms-association-list-rule-policy-update#task#16 UpdateConfiguredTableAssociationAnalysisRule
   expected $.message: "Analysis rule type AGGREGATION isn't valid for configuration table association 05edf9e5-432e-4429-b068-cf89299d5c26. Add an analysis rule of the same type to the underlying configured table, and try again."
   actual   $.message: "No such analysis rule with configuredTableAssociationId: 05edf9e5-432e-4429-b068-cf89299d5c26 and type Aggregation"

3) cleanrooms-schema-reads-over-table-association#task#17 GetSchema
   expected $.message: "No such schema with collaborationId: a5de9f11-cb59-46a3-9d87-89b05f85d036 and name: sim2real_probe_cr_absent_ca99fa9a"
   actual   $.message: "No schema found with name sim2real_probe_cr_absent_ca99fa9a in collaboration a5de9f11-cb59-46a3-9d87-89b05f85d036."

The identifiers and names above are this run's values; the requirement is the fixed text and the placement of the request-derived values, not these literals.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Cause 1: GET /memberships/{membershipId}/configuredTableAssociations/{unknownId} and compare $.message.
3. Cause 2: PATCH /memberships/{membershipId}/configuredTableAssociations/{id}/analysisRule/AGGREGATION where the association has no AGGREGATION rule.
4. Cause 3: GET /collaborations/{collaborationId}/schemas/{unknownName}.
