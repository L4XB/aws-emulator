Issue-Source: trace-sweep-divergence
Issue-Trace: servicecatalog-service-action-batch-association
Issue-Step: task#9
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: servicecatalog-service-action-batch-association servicecatalog-provisioning-parameters-of-launch-path servicecatalog-budget-association-portfolio-and-product servicecatalog-provisioned-product-plan-execute
Issue-Shape-Id: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Key: servicecatalog|ListServiceActionsForProvisioningArtifact|2xx->2xx|$.ServiceActionSummaries[*]
Issue-Key: servicecatalog|DeleteServiceAction|2xx->4xx|status
Issue-Key: servicecatalog|DeleteTagOption|2xx->4xx|status
Issue-Key: servicecatalog|ListBudgetsForResource|2xx->2xx|$.Budgets[*]
Issue-Key: servicecatalog|DescribeRecord|2xx->2xx|$.RecordDetail.RecordType
Issue-Commit: 4964d6072d5789161d70a3073722fc26ab8157d1

# Service Catalog loses association and lifecycle state: artifact associations unreadable, deletions and record types wrong

> _Note: this issue was identified against the code base at commit `4964d6072d5789161d70a3073722fc26ab8157d1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListServiceActionsForProvisioningArtifact

## Description
SIX net-new wire divergences in the emulated AWS Service Catalog service (sdkId servicecatalog), all on the same underlying fault: the service's association and lifecycle STATE is not maintained across calls — associations written by one operation are not visible to the operation that reads them, associations that were removed are still returned, resources that AWS can delete cannot be, and the record that describes an operation is labelled with the wrong operation type. All six are servicecatalog and must ALL be closed before this issue is submitted. No open servicecatalog issue covers any of them (the one open wire issue, 20261029T191224Z-servicecatalog-service-catalog-portfolio-and-product-operations-diverge-from.md, is about portfolio/product error text and metadata).

Cause 1 of 6: ListServiceActionsForProvisioningArtifact returns nothing after a successful batch association.
AWS: Smithy: ListServiceActionsForProvisioningArtifact requires ProductId and ProvisioningArtifactId and returns ServiceActionSummaries (a list of ServiceActionSummary with Id, Name, Description and DefinitionType); errors InvalidParametersException | ResourceNotFoundException (client, httpError 400). The recording shows that after BatchAssociateServiceActionWithProvisioningArtifact succeeds, this call lists one summary per associated action — Id, Name and Description as created, DefinitionType SSM_AUTOMATION.
Emulator: HTTP 200 with an EMPTY ServiceActionSummaries list — the association the batch call reported as successful is not readable.
Why: the write succeeds and the read denies it, so the association is unobservable. A client that associates an action and then lists to confirm concludes the association failed, and nothing downstream (execute, disassociate, in-use checks) can be driven off the listing.
Fix: the service-action/provisioning-artifact association state — BatchAssociateServiceActionWithProvisioningArtifact must record the association in the store that ListServiceActionsForProvisioningArtifact queries.
Traces: servicecatalog-service-action-batch-association#task#9.

Cause 2 of 6: the same listing stays empty after a second action is batch-associated.
AWS: as Cause 1; the recording shows BOTH associated actions returned, ordered as AWS returns them, each with its own Id, Name, Description and DefinitionType SSM_AUTOMATION.
Emulator: ServiceActionSummaries is still empty — neither of the two associations is visible.
Why: confirms the association store is never populated rather than one entry being dropped; a client managing several actions on one artifact sees none of them and cannot tell which of its batch calls took effect.
Fix: same association state and the listing's projection of it; the fix must hold for more than one association on the same artifact.
Traces: servicecatalog-service-action-batch-association#task#12.

Cause 3 of 6: DeleteServiceAction fails in teardown for an action AWS still deletes successfully.
AWS: Smithy: DeleteServiceAction.Id is required; errors InvalidParametersException | ResourceInUseException | ResourceNotFoundException (client, httpError 400). The recording shows the teardown delete of the service action, after its artifact associations have been removed, returning HTTP 200 with an empty body.
Emulator: HTTP 400.
Why: teardown cannot complete, so the emulator is left holding state AWS would have released and any client that cleans up its own resources reports a failure on a correct request. Hypothesis: the action was already destroyed by the earlier premature DeleteServiceAction that wrongly returned 200 while associations existed (filed separately as the ResourceInUse cause in the servicecatalog error-path issue), so this delete now resolves nothing; whichever way, a 400 here is a divergence in its own right and this step must pass.
Fix: the service-action record lifecycle in the service state plus the DeleteServiceAction handler's resolution of an existing, no-longer-associated action.
Traces: servicecatalog-service-action-batch-association#teardown#20.

Cause 4 of 6: DeleteTagOption fails in teardown for a tag option AWS deletes successfully.
AWS: Smithy: DeleteTagOption.Id is required (TagOptionId @length 1..100; the operation carries an @httpQuery binding that is inert under this RPC protocol); errors ResourceInUseException | ResourceNotFoundException | TagOptionNotMigratedException (client, httpError 400). The recording shows the teardown delete of the tag option created earlier in the fixture returning HTTP 200 with an empty body.
Emulator: HTTP 400.
Why: a tag option the emulator itself created cannot be deleted, so resources accumulate and a client's cleanup path fails on a request AWS accepts. Hypothesis: the emulator either still considers the tag option in use by the product/portfolio association made during the fixture, or does not resolve the id it handed out; the divergence recorded is on the status alone.
Fix: the tag-option record and its in-use bookkeeping in the service state, plus the DeleteTagOption handler's pre-condition check.
Traces: servicecatalog-provisioning-parameters-of-launch-path#teardown#16.

Cause 5 of 6: ListBudgetsForResource still returns a budget whose association no longer exists.
AWS: Smithy: ListBudgetsForResource requires ResourceId and returns Budgets (a list of BudgetDetail with BudgetName); errors InvalidParametersException | ResourceNotFoundException. The recording shows the call returning NO budgets for the resource at this point in the fixture — the association having been removed by the preceding disassociation — i.e. the listing must reflect the current association set.
Emulator: HTTP 200 with one extra budget entry (a BudgetName) that AWS does not return.
Why: a stale read. A client that disassociates a budget and then lists to confirm still sees it attached, so cleanup and reconciliation loops never converge and cost-attribution logic counts a budget against a resource it is no longer tied to.
Fix: the budget-association state — the disassociation must remove the entry that the ListBudgetsForResource handler projects.
Traces: servicecatalog-budget-association-portfolio-and-product#task#13.

Cause 6 of 6: DescribeRecord labels a plan execution as PROVISION_PRODUCT instead of UPDATE_PROVISIONED_PRODUCT.
AWS: Smithy: RecordDetail.RecordType is documented with exactly the values PROVISION_PRODUCT, UPDATE_PROVISIONED_PRODUCT and TERMINATE_PROVISIONED_PRODUCT. The recording shows that executing a provisioned-product PLAN against an EXISTING provisioned product produces a record whose RecordType is UPDATE_PROVISIONED_PRODUCT — the type must be derived from the operation the record was created by, not from the product's original provisioning.
Emulator: RecordDetail.RecordType is 'PROVISION_PRODUCT'.
Why: RecordType is how a client classifies what happened to a provisioned product. Mislabelling an update as a provision breaks history/audit views, and code that only tracks UPDATE_PROVISIONED_PRODUCT records to detect drift or changes never sees the change at all.
Fix: the record created by ExecuteProvisionedProductPlan (the record state written there) and the RecordType it is projected with in the DescribeRecord handler.
Traces: servicecatalog-provisioned-product-plan-execute#task#12.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up true; 435 steps, 364 passed, 63 mismatched, 8 blocked, score 83.7%, 28 divergence clusters). All six clusters below are verdict=mismatch with EMPTY stub_path and EMPTY owned_by, i.e. net-new.

Cause 1 — servicecatalog-service-action-batch-association#task#9, ListServiceActionsForProvisioningArtifact, expected 200 / actual 200:
  $.ServiceActionSummaries[0]: missing (expected {'DefinitionType': 'SSM_AUTOMATION', 'Description': 'runs the pause document', 'Id': 'act-hay7zyadcw5xr', 'Name': 'sim2real-probe-sc-sa-98624f83'}, got None)

Cause 2 — servicecatalog-service-action-batch-association#task#12, ListServiceActionsForProvisioningArtifact, expected 200 / actual 200:
  $.ServiceActionSummaries[0]: missing (expected {'DefinitionType': 'SSM_AUTOMATION', 'Description': 'runs the pause document again', 'Id': 'act-vlfbju5wpk3ee', 'Name': 'sim2real-probe-sc-sa2-65edd5fb'}, got None)
  $.ServiceActionSummaries[1]: missing (expected {'DefinitionType': 'SSM_AUTOMATION', 'Description': 'runs the pause document', 'Id': 'act-hay7zyadcw5xr', 'Name': 'sim2real-probe-sc-sa-98624f83'}, got None)

Cause 3 — servicecatalog-service-action-batch-association#teardown#20, DeleteServiceAction:
  status: expected 200, got 400

Cause 4 — servicecatalog-provisioning-parameters-of-launch-path#teardown#16, DeleteTagOption:
  status: expected 200, got 400

Cause 5 — servicecatalog-budget-association-portfolio-and-product#task#13, ListBudgetsForResource, expected 200 / actual 200:
  $.Budgets[0]: extra (expected None, got {'BudgetName': 'sim2real-probe-scbud-b-f6fd0209'})

Cause 6 — servicecatalog-provisioned-product-plan-execute#task#12, DescribeRecord, expected 200 / actual 200:
  $.RecordDetail.RecordType: value_mismatch (expected 'UPDATE_PROVISIONED_PRODUCT', got 'PROVISION_PRODUCT')

Model evidence (services/service-com-amazonaws-servicecatalog-aws242servicecatalogservice/smithy-model/com-amazonaws-servicecatalog-aws242servicecatalogservice.json, via smithy_query query=operation/shape): ListServiceActionsForProvisioningArtifact requires ProductId+ProvisioningArtifactId and returns ServiceActionSummaries, errors InvalidParametersException|ResourceNotFoundException; DeleteServiceAction errors InvalidParametersException|ResourceInUseException|ResourceNotFoundException; DeleteTagOption errors ResourceInUseException|ResourceNotFoundException|TagOptionNotMigratedException (httpBindingsInert under the RPC protocol); ListBudgetsForResource requires ResourceId and returns Budgets; RecordDetail.RecordType is documented with the values PROVISION_PRODUCT, UPDATE_PROVISIONED_PRODUCT, TERMINATE_PROVISIONED_PRODUCT.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it (servicecatalog is bootstrapped: service-com-amazonaws-servicecatalog-aws242servicecatalogservice is in get_bootstrap_status().bootstrapped).
2. Causes 1-2 — replay fixture servicecatalog-service-action-batch-association: create a product, a provisioning artifact and a service action, call BatchAssociateServiceActionWithProvisioningArtifact (succeeds), then at step task#9 call ListServiceActionsForProvisioningArtifact with that ProductId/ProvisioningArtifactId. Observe an empty ServiceActionSummaries list. Associate a second action and repeat at step task#12 — still empty, where AWS returns both summaries.
3. Cause 3 — same fixture step teardown#20: after the associations are removed, call DeleteServiceAction for the action. Observe HTTP 400 where AWS returns HTTP 200 with an empty body.
4. Cause 4 — fixture servicecatalog-provisioning-parameters-of-launch-path step teardown#16: call DeleteTagOption with the id of the tag option created earlier in the same fixture. Observe HTTP 400 where AWS returns HTTP 200.
5. Cause 5 — fixture servicecatalog-budget-association-portfolio-and-product step task#13: after disassociating the budget from the resource, call ListBudgetsForResource for that ResourceId. Observe the disassociated budget still listed under Budgets where AWS returns none.
6. Cause 6 — fixture servicecatalog-provisioned-product-plan-execute step task#12: create and execute a provisioned-product plan against an existing provisioned product, then call DescribeRecord for the resulting record. Observe RecordDetail.RecordType = 'PROVISION_PRODUCT' instead of 'UPDATE_PROVISIONED_PRODUCT'.
7. Full sweep: replay_wire_corpus() reproduces all six clusters. Re-replay servicecatalog-service-action-batch-association#task#9 plus every fixture#step listed in Issue-Trace-Ids to confirm the fix — all six must pass.
