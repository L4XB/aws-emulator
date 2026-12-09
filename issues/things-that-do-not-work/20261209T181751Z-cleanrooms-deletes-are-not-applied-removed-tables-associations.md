Issue-Source: trace-sweep-divergence
Issue-Trace: cleanrooms-batch-get-schema-found-missing-and-removed
Issue-Step: task#13
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cleanrooms-batch-get-schema-found-missing-and-removed cleanrooms-configured-table-association-get-and-table-listing cleanrooms-list-schemas-follows-table-association cleanrooms-schema-analysis-rule-batch-get cleanrooms-schema-reads-over-table-association configured-table-association-listing configured-table-update-round-trip
Issue-Shape-Id: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Key: cleanrooms|GetConfiguredTableAssociation|4xx->2xx|$.message
Issue-Key: cleanrooms|GetConfiguredTableAssociation|4xx->2xx|$.resourceId
Issue-Key: cleanrooms|GetConfiguredTableAssociation|4xx->2xx|$.resourceType
Issue-Key: cleanrooms|GetConfiguredTableAssociation|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: cleanrooms|GetConfiguredTableAssociation|4xx->2xx|status
Issue-Key: cleanrooms|ListConfiguredTableAssociations|2xx->2xx|$.configuredTableAssociationSummaries[*]
Issue-Key: cleanrooms|GetConfiguredTable|4xx->2xx|$.message
Issue-Key: cleanrooms|GetConfiguredTable|4xx->2xx|$.resourceId
Issue-Key: cleanrooms|GetConfiguredTable|4xx->2xx|$.resourceType
Issue-Key: cleanrooms|GetConfiguredTable|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: cleanrooms|GetConfiguredTable|4xx->2xx|status
Issue-Key: cleanrooms|GetSchema|4xx->2xx|$.message
Issue-Key: cleanrooms|GetSchema|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: cleanrooms|GetSchema|4xx->2xx|status
Issue-Key: cleanrooms|ListSchemas|2xx->4xx|$.schemaSummaries
Issue-Key: cleanrooms|ListSchemas|2xx->4xx|status
Issue-Commit: 1d4f9ba57ecbfc5d286555d4e9b8f1a1bad89943

# cleanrooms deletes are not applied: removed tables, associations and schemas stay readable (5 causes)

> _Note: this issue was identified against the code base at commit `1d4f9ba57ecbfc5d286555d4e9b8f1a1bad89943`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetConfiguredTableAssociation

## Description
After a Clean Rooms resource is deleted, the emulator keeps serving it: the subsequent read answers 200 with the stale resource where AWS answers 404 ResourceNotFoundException, the subsequent list still contains it, and one list that should become empty fails outright. This issue bundles FIVE causes; all five must be closed.

Cause 1 of 5: GetConfiguredTableAssociation after DeleteConfiguredTableAssociation.
  AWS: Smithy: GetConfiguredTableAssociation declares ResourceNotFoundException (httpError 404) carrying `message`, `resourceId` and `resourceType`. Recorded response once the association is deleted: 404, x-amzn-errortype present, resourceType "CONFIGURED_TABLE_ASSOCIATION", resourceId the deleted association's id, message "No configured table association found for membership <membershipId> and table <configuredTableAssociationId>" (fixed text as written; the two values come from the request path).
  Emulator: 200 with the association body — the delete left the association readable, and no error envelope at all (message/resourceId/resourceType/x-amzn-errortype all absent).
  Why: a client that deletes and then polls for disappearance never observes the delete; a client that relies on 404 to decide an id is free re-uses a live id. The success body also lets callers continue to operate on a resource AWS has removed.
  Fix: DeleteConfiguredTableAssociation's state mutation (the association must be removed from the membership's association store) and/or GetConfiguredTableAssociation's lookup honouring the deleted marker.
  Traces: cleanrooms-batch-get-schema-found-missing-and-removed#task#13 (also observed from cleanrooms-configured-table-association-get-and-table-listing, cleanrooms-list-schemas-follows-table-association, cleanrooms-schema-analysis-rule-batch-get and cleanrooms-schema-reads-over-table-association — one cluster of 5 steps).

Cause 2 of 5: ListConfiguredTableAssociations after the association is deleted.
  AWS: Smithy: ListConfiguredTableAssociations returns `configuredTableAssociationSummaries`. Recorded response after the delete: 200 with NO summary for the deleted association (the list is empty in the recording).
  Emulator: 200 with the deleted association still present as configuredTableAssociationSummaries[0] (its id, arn, name, configuredTableId, membership fields and timestamps).
  Why: inventory and cleanup logic that lists associations sees a resource AWS no longer reports, so a reconciling client never converges.
  Fix: the same delete-time state mutation, as read by ListConfiguredTableAssociations.
  Traces: cleanrooms-configured-table-association-get-and-table-listing#task#15 (also configured-table-association-listing#task#14).

Cause 3 of 5: GetConfiguredTable after DeleteConfiguredTable.
  AWS: Smithy: GetConfiguredTable declares ResourceNotFoundException (404) carrying `message`, `resourceId`, `resourceType`. Recorded response after the delete: 404, resourceType "CONFIGURED_TABLE", resourceId the deleted table's id, message "No such table '<configuredTableId>'" — fixed text "No such table '" + "'", value from the request path.
  Emulator: 200 with the configured table body; no error envelope.
  Why: as cause 1, for configured tables.
  Fix: DeleteConfiguredTable's state mutation / GetConfiguredTable's lookup. Note the still-open issue "Implement cleanrooms DeleteConfiguredTable: unimplemented scaffold stub" — if the delete is a stub, this read path is its wire-visible consequence and must be verified by these steps once it is implemented.
  Traces: cleanrooms-configured-table-association-get-and-table-listing#task#17 (also configured-table-update-round-trip#task#11).

Cause 4 of 5: GetSchema after the configured table association backing the schema is deleted.
  AWS: recorded behavior: a collaboration schema exists only while a configured table association publishes it, so once the association is deleted GetSchema answers 404 ResourceNotFoundException with x-amzn-errortype set and message "No such schema with collaborationId: <collaborationId> and name: <name>" (fixed text as written, values from the request path). Smithy: GetSchema declares ResourceNotFoundException (404).
  Emulator: 200, still serving the schema that the removed association published.
  Why: a client that removes an association to withdraw a table from the collaboration still sees the table's schema advertised to collaborators, and can start queries against a relation AWS reports as gone.
  Fix: the schema projection in the state layer must be derived from the live set of configured table associations (schema removal on association delete), with GetSchema refusing the absent name.
  Traces: cleanrooms-schema-reads-over-table-association#task#20.

Cause 5 of 5: ListSchemas after the association is deleted answers 400 instead of an empty list.
  AWS: Smithy: ListSchemas output member `schemaSummaries` is required (a list); errors include ValidationException (400) and ResourceNotFoundException (404). Recorded response after the association is deleted: 200 with `schemaSummaries` present and empty — an empty collaboration still lists successfully.
  Emulator: 400, with no `schemaSummaries` member at all.
  Why: a client enumerating a collaboration's schemas treats the empty case as a request error and aborts, instead of seeing "no schemas".
  Fix: the ListSchemas handler (an empty projection must serialize as an empty required list, not a refusal).
  Traces: cleanrooms-list-schemas-follows-table-association#task#14.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout.

1) cleanrooms-batch-get-schema-found-missing-and-removed#task#13 GetConfiguredTableAssociation — status: expected 404, got 200; $.message missing (expected "No configured table association found for membership 1e9e1cd9-5b17-4592-8c5d-f6c208f080e2 and table 3b5594ad-5c65-40e7-97dd-2b464cc5bc25"), $.resourceId missing (expected the association id), $.resourceType missing (expected "CONFIGURED_TABLE_ASSOCIATION"), $headers.x-amzn-errortype missing. Cluster of 5 steps (also cleanrooms-configured-table-association-get-and-table-listing#task#14, cleanrooms-list-schemas-follows-table-association#task#16, cleanrooms-schema-analysis-rule-batch-get#task#14, cleanrooms-schema-reads-over-table-association#task#19).

2) cleanrooms-configured-table-association-get-and-table-listing#task#15 ListConfiguredTableAssociations — 200 -> 200 but $.configuredTableAssociationSummaries[0]: extra (expected none, got the deleted association's summary: id 120aaa14-c3b4-4acb-bf82-280419e03e57, arn .../configuredtableassociation/120aaa14-..., analysisRuleTypes []). Also configured-table-association-listing#task#14.

3) cleanrooms-configured-table-association-get-and-table-listing#task#17 GetConfiguredTable — status: expected 404, got 200; $.message missing (expected "No such table '40b1e52a-fb50-4459-8fa1-1ca475c2726a'"), $.resourceId missing, $.resourceType missing (expected "CONFIGURED_TABLE"), $headers.x-amzn-errortype missing. Also configured-table-update-round-trip#task#11.

4) cleanrooms-schema-reads-over-table-association#task#20 GetSchema — status: expected 404, got 200; $.message missing (expected "No such schema with collaborationId: a5de9f11-cb59-46a3-9d87-89b05f85d036 and name: sim2real_probe_cr_sch_d5e64fb2"), $headers.x-amzn-errortype missing.

5) cleanrooms-list-schemas-follows-table-association#task#14 ListSchemas — status: expected 200, got 400; $.schemaSummaries missing (expected []).

The ids/names above are this run's values; the requirement is the status, the error class and the sentence template.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Cause 1/2: create a configured table association in a membership, DELETE it, then GET /memberships/{id}/configuredTableAssociations/{id} (expect 404 + resourceId/resourceType) and GET /memberships/{id}/configuredTableAssociations (expect no summary for it).
3. Cause 3: create a configured table, DELETE it, then GET /configuredTables/{id} (expect 404 CONFIGURED_TABLE).
4. Cause 4/5: with a collaboration whose only schema comes from that association, after the delete GET /collaborations/{id}/schemas/{name} (expect 404) and GET /collaborations/{id}/schemas (expect 200 with schemaSummaries: []).
