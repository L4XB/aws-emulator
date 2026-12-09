Issue-Source: trace-sweep-divergence
Issue-Trace: servicecatalog-budget-association-portfolio-and-product
Issue-Step: task#11
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: servicecatalog-budget-association-portfolio-and-product servicecatalog-portfolios-for-product-and-portfolio-listing servicecatalog-provisioned-product-describe-search-and-terminate servicecatalog-provisioned-product-plan-create-describe-and-delete servicecatalog-provisioning-parameters-of-launch-path servicecatalog-service-action-artifact-association servicecatalog-service-action-batch-association servicecatalog-service-action-execute-on-provisioned-product
Issue-Shape-Id: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Key: servicecatalog|AssociateBudgetWithResource|4xx->2xx|$
Issue-Key: servicecatalog|AssociateBudgetWithResource|4xx->2xx|status
Issue-Key: servicecatalog|ListPortfolios|4xx->2xx|$.__type
Issue-Key: servicecatalog|ListPortfolios|4xx->2xx|$.message
Issue-Key: servicecatalog|ListPortfolios|4xx->2xx|status
Issue-Key: servicecatalog|ListPortfoliosForProduct|4xx->4xx|$.Message
Issue-Key: servicecatalog|DescribeProvisionedProduct|4xx->4xx|$.Message
Issue-Key: servicecatalog|CreateProvisionedProductPlan|4xx->4xx|$.Message
Issue-Key: servicecatalog|DescribeProvisioningParameters|4xx->4xx|$.Message
Issue-Key: servicecatalog|DisassociateServiceActionFromProvisioningArtifact|4xx->4xx|$.Message
Issue-Key: servicecatalog|DeleteServiceAction|4xx->2xx|$
Issue-Key: servicecatalog|DeleteServiceAction|4xx->2xx|status
Issue-Key: servicecatalog|ExecuteProvisionedProductServiceAction|4xx->4xx|$.Message
Issue-Commit: 4964d6072d5789161d70a3073722fc26ab8157d1

# Service Catalog error paths skip duplicate, in-use and page-size validation and emit non-AWS message text

> _Note: this issue was identified against the code base at commit `4964d6072d5789161d70a3073722fc26ab8157d1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociateBudgetWithResource

## Description
NINE net-new wire divergences in the emulated AWS Service Catalog service (sdkId servicecatalog), all on the same underlying fault: the error paths of the budget, portfolio, provisioned-product, plan and service-action handlers either skip AWS's pre-condition checks entirely (returning 2xx where AWS refuses the request) or report the refusal with emulator-invented message text. All nine are servicecatalog and must ALL be closed before this issue is submitted. The only open servicecatalog wire issue (20261029T191224Z-servicecatalog-service-catalog-portfolio-and-product-operations-diverge-from.md) covers AssociatePrincipalWithPortfolio, CreateProduct and DescribeProductAsAdmin only; none of the nine causes below is in it.

Cause 1 of 9: AssociateBudgetWithResource accepts a duplicate budget association instead of refusing it.
AWS: Smithy: AssociateBudgetWithResource input BudgetName (required, @length 1..100) and ResourceId (required, target Id @length 1..100, pattern ^[a-zA-Z0-9_\-]*$); modeled errors DuplicateResourceException | InvalidParametersException | LimitExceededException | ResourceNotFoundException, all errorKind client, httpError 400. The recorded response for associating a budget that is already associated with the resource is HTTP 400 with __type DuplicateResourceException and Message "BudgetAssociation already exists on resource <ResourceId>". Fixed text: "BudgetAssociation already exists on resource "; the only variable part is the ResourceId echoed from the request (the recording's port-... value is that run's value, not part of the template).
Emulator: HTTP 200 with an empty body — the duplicate association is accepted silently.
Why: a client's duplicate-association guard never fires. Code that relies on DuplicateResourceException to detect "already associated" treats the resource as freshly associated, and the emulator's association set can hold an association AWS would have rejected.
Fix: the duplicate pre-condition check in the AssociateBudgetWithResource handler, against the budget-association state it mutates.
Traces: servicecatalog-budget-association-portfolio-and-product#task#11.

Cause 2 of 9: ListPortfolios does not enforce the PageSize ceiling.
AWS: Smithy: ListPortfolios.PageSize targets PageSizeMax100 (@range 0..100, default 0) and the operation models InvalidParametersException (client, httpError 400). The model's range is the generous shape-level one; the recording shows Service Catalog rejecting PageSize above 20 for this operation through the generic request-validation layer — recorded behavior only for the value 20 — as HTTP 400 with __type ValidationException and a lowercase `message` member reading "1 validation error detected: Value '<PageSize>' at 'pageSize' failed to satisfy constraint: Member must have value less than or equal to 20". Fixed text: "1 validation error detected: Value '" ... "' at 'pageSize' failed to satisfy constraint: Member must have value less than or equal to 20"; the variable part is the PageSize value from the request (the recording's '21' is that run's value).
Emulator: HTTP 200 with a populated PortfolioDetails list; no __type and no message at all.
Why: an over-large page request succeeds, so a client never learns its paging parameter is invalid and a pagination test that asserts the ValidationException path passes against AWS and fails against the emulator — in reverse, the emulator will happily serve pages larger than AWS can ever return.
Fix: the input-validation step of the ListPortfolios handler (the shared request-validation layer that emits ValidationException with the lowercase `message` member).
Traces: servicecatalog-portfolios-for-product-and-portfolio-listing#task#11.

Cause 3 of 9: ListPortfoliosForProduct's product-not-found message uses the wrong AWS template.
AWS: Smithy: ListPortfoliosForProduct.ProductId is required (target Id @length 1..100, pattern ^[a-zA-Z0-9_\-]*$); modeled errors InvalidParametersException | ResourceNotFoundException (client, httpError 400). The recorded response for an unknown product id is HTTP 400 with Message "Product <ProductId> not found." Fixed text: "Product " ... " not found." (with the trailing period); variable part: the ProductId from the request. Note this operation's wording differs from DescribeProductAsAdmin's ("There are no local or default products with id <id>") — the two are not interchangeable.
Emulator: same status (400) but Message 'There are no local or default products with id <ProductId>' — it reuses the DescribeProductAsAdmin phrasing here.
Why: clients and recorded-expectation tests that branch on Service Catalog's message text for this call do not match; the per-operation distinction AWS makes between the two not-found phrasings is erased.
Fix: the not-found error construction in the ListPortfoliosForProduct handler.
Traces: servicecatalog-portfolios-for-product-and-portfolio-listing#task#14.

Cause 4 of 9: DescribeProvisionedProduct's not-found message interpolates Name where AWS interpolates the (absent) Id.
AWS: Smithy: DescribeProvisionedProduct takes OPTIONAL Id (target Id) and OPTIONAL Name (ProvisionedProductName @length 1..128) and models ResourceNotFoundException (client, httpError 400). The recorded response when the lookup is by Name and nothing matches is HTTP 400 with Message "Provisioned product not found: null". Fixed text: "Provisioned product not found: "; the variable part is the request's Id member — and when the caller supplied only Name, that member is absent and AWS renders the literal "null". The "null" is therefore part of the template's behavior, not a recorded value.
Emulator: HTTP 400 with Message 'Provisioned product not found: <Name>' — it substitutes the Name the client sent.
Why: a client that parses the identifier out of the message gets a name where AWS puts the id (or "null"), so error-correlation and log-scraping logic keyed on AWS's output misreads which lookup key failed.
Fix: the not-found error construction in the DescribeProvisionedProduct handler — interpolate the Id member (rendering "null" when it was not supplied), not Name.
Traces: servicecatalog-provisioned-product-describe-search-and-terminate#task#15.

Cause 5 of 9: CreateProvisionedProductPlan's artifact-not-found message is emulator-worded.
AWS: Smithy: CreateProvisionedProductPlan.ProvisioningArtifactId is required (target Id @length 1..100) and the operation models InvalidParametersException | InvalidStateException | ResourceNotFoundException (client, httpError 400). The recorded response for an artifact id that does not exist is HTTP 400 with Message "ProvisioningArtifact not found for id: <ProvisioningArtifactId>". Fixed text: "ProvisioningArtifact not found for id: "; variable part: the ProvisioningArtifactId from the request.
Emulator: HTTP 400 with Message 'Provisioning artifact not found: <ProvisioningArtifactId>' — different wording and a different sentence shape.
Why: the status and code are right but the body is not AWS's, so message-matching clients and recorded expectations fail on a correctly-refused request.
Fix: the artifact-lookup error construction in the CreateProvisionedProductPlan handler.
Traces: servicecatalog-provisioned-product-plan-create-describe-and-delete#task#12.

Cause 6 of 9: DescribeProvisioningParameters' mutually-exclusive-input message is emulator-worded.
AWS: Smithy: DescribeProvisioningParameters takes ProductId and ProductName as separate optional members (plus ProvisioningArtifactId/Name and PathId/PathName) and models InvalidParametersException (client, httpError 400). The recorded response when BOTH ProductId and ProductName are supplied is HTTP 400 with Message "Product Id and Product Name cannot be both specified" — entirely fixed text, no variable parts, no trailing period.
Emulator: HTTP 400 with Message 'ProductId and ProductName cannot both be provided: you must provide the name or ID, but not both.' — invented wording with extra explanatory clause.
Why: a client surfacing or asserting on Service Catalog's mutual-exclusion message gets text AWS never emits.
Fix: the mutually-exclusive-input validation in the DescribeProvisioningParameters handler.
Traces: servicecatalog-provisioning-parameters-of-launch-path#task#13 (cluster also covers servicecatalog-provisioning-parameters-of-launch-path#task#14, the same defect on the artifact-id/name pairing path).

Cause 7 of 9: DisassociateServiceActionFromProvisioningArtifact's not-associated message drops the product.
AWS: Smithy: DisassociateServiceActionFromProvisioningArtifact requires ProductId, ProvisioningArtifactId and ServiceActionId (all target Id @length 1..100) and models InvalidParametersException | ResourceNotFoundException (client, httpError 400). The recorded response when the action is not associated with that product/artifact pair is HTTP 400 with Message "Service action <ServiceActionId> is not associated with Product <ProductId> and ProvisioningArtifact <ProvisioningArtifactId>". Fixed text: "Service action " ... " is not associated with Product " ... " and ProvisioningArtifact "; the three variable parts are the three request ids.
Emulator: HTTP 400 with Message 'Service action <ServiceActionId> is not associated with provisioning artifact <ProvisioningArtifactId>' — the ProductId is omitted and the wording/capitalisation differs.
Why: the association is identified by the (product, artifact, action) triple; a message naming only two thirds of it cannot tell a client which association was looked up, and text-matching clients fail.
Fix: the not-associated error construction in the DisassociateServiceActionFromProvisioningArtifact handler — interpolate all three request ids into AWS's template.
Traces: servicecatalog-service-action-artifact-association#task#13.

Cause 8 of 9: DeleteServiceAction deletes an action that still has associated provisioning artifacts.
AWS: Smithy: DeleteServiceAction.Id is required and the operation models ResourceInUseException (errorKind client, httpError 400) alongside InvalidParametersException and ResourceNotFoundException. The recorded response for deleting a service action that still has artifact associations is HTTP 400 with __type ResourceInUseException and Message "Action <Id> still has associated ProvisioningArtifacts". Fixed text: "Action " ... " still has associated ProvisioningArtifacts"; variable part: the Id from the request.
Emulator: HTTP 200 with an empty body — the action is destroyed while its associations exist.
Why: the failure mode is inverted. The caller's in-use error path is never exercised, and the emulator's state loses an action that AWS would have kept, which then breaks every later call that resolves it (see the teardown DeleteServiceAction that subsequently 400s, filed separately).
Fix: the in-use pre-condition check in the DeleteServiceAction handler, against the service-action/provisioning-artifact association state.
Traces: servicecatalog-service-action-batch-association#task#14.

Cause 9 of 9: ExecuteProvisionedProductServiceAction reports a bare not-found instead of AWS's not-associated error.
AWS: Smithy: ExecuteProvisionedProductServiceAction requires ProvisionedProductId, ServiceActionId and ExecuteToken, and models InvalidParametersException | InvalidStateException | ResourceNotFoundException (client, httpError 400). The recorded response for a service action that is not associated with the provisioned product is HTTP 400 with Message "ServiceAction: <ServiceActionId> is not associated with ProvisionedProduct <ProvisionedProductId>". Fixed text: "ServiceAction: " ... " is not associated with ProvisionedProduct "; the two variable parts are the ServiceActionId and ProvisionedProductId from the request.
Emulator: HTTP 400 with Message 'Service action <ServiceActionId> not found' — it answers an existence question AWS does not ask here and never names the provisioned product.
Why: AWS's semantics are about the association, not the action's existence; a client told "not found" will try to create the action rather than associate it, which is the wrong remediation.
Fix: the action-resolution/association check in the ExecuteProvisionedProductServiceAction handler — report the association failure with AWS's template rather than a generic lookup miss.
Traces: servicecatalog-service-action-execute-on-provisioned-product#task#18.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up true, /__admin/health 200 and the data listener accepts; 435 steps, 364 passed, 63 mismatched, 8 blocked, score 83.7%, 28 divergence clusters). All nine clusters below are verdict=mismatch with EMPTY stub_path and EMPTY owned_by, i.e. net-new.

Cause 1 — servicecatalog-budget-association-portfolio-and-product#task#11, AssociateBudgetWithResource, expected 400 / actual 200:
  status: expected 400, got 200
  $: empty_body (expected {'__type': 'DuplicateResourceException', 'Message': 'BudgetAssociation already exists on resource port-wdpeovajetgou'}, got {})

Cause 2 — servicecatalog-portfolios-for-product-and-portfolio-listing#task#11, ListPortfolios, expected 400 / actual 200:
  status: expected 400, got 200
  $.__type: missing (expected 'ValidationException', got None)
  $.message: missing (expected "1 validation error detected: Value '21' at 'pageSize' failed to satisfy constraint: Member must have value less than or equal to 20", got None)

Cause 3 — servicecatalog-portfolios-for-product-and-portfolio-listing#task#14, ListPortfoliosForProduct, expected 400 / actual 400:
  $.Message: value_mismatch (expected 'Product prod-zz0000000000z not found.', got 'There are no local or default products with id prod-zz0000000000z')

Cause 4 — servicecatalog-provisioned-product-describe-search-and-terminate#task#15, DescribeProvisionedProduct, expected 400 / actual 400:
  $.Message: value_mismatch (expected 'Provisioned product not found: null', got 'Provisioned product not found: sim2real-probe-scpp-absent-26ed0b76')

Cause 5 — servicecatalog-provisioned-product-plan-create-describe-and-delete#task#12, CreateProvisionedProductPlan, expected 400 / actual 400:
  $.Message: value_mismatch (expected 'ProvisioningArtifact not found for id: pa-aaaaaaaaaaaaa', got 'Provisioning artifact not found: pa-aaaaaaaaaaaaa')

Cause 6 — servicecatalog-provisioning-parameters-of-launch-path#task#13, DescribeProvisioningParameters, expected 400 / actual 400 (affected_count 2, also task#14):
  $.Message: value_mismatch (expected 'Product Id and Product Name cannot be both specified', got 'ProductId and ProductName cannot both be provided: you must provide the name or ID, but not both.')

Cause 7 — servicecatalog-service-action-artifact-association#task#13, DisassociateServiceActionFromProvisioningArtifact, expected 400 / actual 400:
  $.Message: value_mismatch (expected 'Service action act-hay7zyadcw5xr is not associated with Product prod-wdpeovajetgou and ProvisioningArtifact pa-rvsemhlntkbh7', got 'Service action act-hay7zyadcw5xr is not associated with provisioning artifact pa-rvsemhlntkbh7')

Cause 8 — servicecatalog-service-action-batch-association#task#14, DeleteServiceAction, expected 400 / actual 200:
  status: expected 400, got 200
  $: empty_body (expected {'__type': 'ResourceInUseException', 'Message': 'Action act-hay7zyadcw5xr still has associated ProvisioningArtifacts'}, got {})

Cause 9 — servicecatalog-service-action-execute-on-provisioned-product#task#18, ExecuteProvisionedProductServiceAction, expected 400 / actual 400:
  $.Message: value_mismatch (expected 'ServiceAction: act-aaaaaaaaaaaaa is not associated with ProvisionedProduct pp-4uacajyhxmeql', got 'Service action act-aaaaaaaaaaaaa not found')

Model evidence (services/service-com-amazonaws-servicecatalog-aws242servicecatalogservice/smithy-model/com-amazonaws-servicecatalog-aws242servicecatalogservice.json, via smithy_query query=operation): AssociateBudgetWithResource errors = DuplicateResourceException|InvalidParametersException|LimitExceededException|ResourceNotFoundException (all client/400); ListPortfolios.PageSize -> PageSizeMax100 @range 0..100, errors = InvalidParametersException; ListPortfoliosForProduct errors = InvalidParametersException|ResourceNotFoundException; DescribeProvisionedProduct Id and Name both OPTIONAL, errors = InvalidParametersException|ResourceNotFoundException; CreateProvisionedProductPlan.ProvisioningArtifactId required, errors = InvalidParametersException|InvalidStateException|ResourceNotFoundException; DescribeProvisioningParameters ProductId and ProductName both optional, errors = InvalidParametersException|ResourceNotFoundException; DisassociateServiceActionFromProvisioningArtifact requires ProductId+ProvisioningArtifactId+ServiceActionId; DeleteServiceAction errors = InvalidParametersException|ResourceInUseException|ResourceNotFoundException; ExecuteProvisionedProductServiceAction errors = InvalidParametersException|InvalidStateException|ResourceNotFoundException.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it (servicecatalog is bootstrapped: service-com-amazonaws-servicecatalog-aws242servicecatalogservice is in get_bootstrap_status().bootstrapped; pending is empty).
2. Cause 1 — replay fixture servicecatalog-budget-association-portfolio-and-product to step task#11: create a budget and a portfolio, AssociateBudgetWithResource once (succeeds), then call it again with the same BudgetName and ResourceId. Observe HTTP 200 empty body instead of HTTP 400 DuplicateResourceException 'BudgetAssociation already exists on resource <ResourceId>'.
3. Cause 2 — fixture servicecatalog-portfolios-for-product-and-portfolio-listing step task#11: call ListPortfolios with PageSize 21. Observe HTTP 200 with PortfolioDetails instead of HTTP 400 ValidationException with the lowercase `message` member "1 validation error detected: Value '21' at 'pageSize' failed to satisfy constraint: Member must have value less than or equal to 20".
4. Cause 3 — same fixture step task#14: call ListPortfoliosForProduct with a non-existent ProductId. Observe Message 'There are no local or default products with id <id>' instead of 'Product <id> not found.'
5. Cause 4 — fixture servicecatalog-provisioned-product-describe-search-and-terminate step task#15: call DescribeProvisionedProduct with only Name set to a provisioned product that does not exist. Observe Message 'Provisioned product not found: <Name>' instead of 'Provisioned product not found: null'.
6. Cause 5 — fixture servicecatalog-provisioned-product-plan-create-describe-and-delete step task#12: call CreateProvisionedProductPlan with a ProvisioningArtifactId that does not exist. Observe Message 'Provisioning artifact not found: <id>' instead of 'ProvisioningArtifact not found for id: <id>'.
7. Cause 6 — fixture servicecatalog-provisioning-parameters-of-launch-path steps task#13 and task#14: call DescribeProvisioningParameters with BOTH ProductId and ProductName. Observe the emulator's long invented message instead of 'Product Id and Product Name cannot be both specified'.
8. Cause 7 — fixture servicecatalog-service-action-artifact-association step task#13: call DisassociateServiceActionFromProvisioningArtifact for an action that is not associated with that product/artifact. Observe the message omits the ProductId.
9. Cause 8 — fixture servicecatalog-service-action-batch-association step task#14: after BatchAssociateServiceActionWithProvisioningArtifact, call DeleteServiceAction for that action. Observe HTTP 200 instead of HTTP 400 ResourceInUseException 'Action <Id> still has associated ProvisioningArtifacts'.
10. Cause 9 — fixture servicecatalog-service-action-execute-on-provisioned-product step task#18: call ExecuteProvisionedProductServiceAction with a ServiceActionId that is not associated with the provisioned product. Observe 'Service action <id> not found' instead of 'ServiceAction: <id> is not associated with ProvisionedProduct <ppId>'.
11. Full sweep: replay_wire_corpus() reproduces all nine clusters. Re-replay servicecatalog-budget-association-portfolio-and-product#task#11 plus every fixture#step listed in Issue-Trace-Ids to confirm the fix — all nine must pass.
