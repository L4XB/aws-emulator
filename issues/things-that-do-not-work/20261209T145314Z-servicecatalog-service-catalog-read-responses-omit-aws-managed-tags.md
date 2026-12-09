Issue-Source: trace-sweep-divergence
Issue-Trace: servicecatalog-provisioned-product-describe-search-and-terminate
Issue-Step: task#13
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: servicecatalog-provisioned-product-describe-search-and-terminate servicecatalog-provisioned-product-plan-create-describe-and-delete servicecatalog-provisioned-product-plan-execute servicecatalog-provisioned-product-plan-review-and-delete servicecatalog-service-action-execute-on-provisioned-product servicecatalog-provisioning-parameters-of-launch-path servicecatalog-service-action-batch-association servicecatalog-product-view-describe-and-search-for-launch-path-holder
Issue-Shape-Id: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Key: servicecatalog|SearchProvisionedProducts|2xx->2xx|$.ProvisionedProducts[*].Tags[*]
Issue-Key: servicecatalog|SearchProvisionedProducts|2xx->2xx|$.ProvisionedProducts[*].UserArn
Issue-Key: servicecatalog|SearchProvisionedProducts|2xx->2xx|$.ProvisionedProducts[*].UserArnSession
Issue-Key: servicecatalog|DescribeProvisionedProductPlan|2xx->2xx|$.ProvisionedProductPlanDetails.Tags[*]
Issue-Key: servicecatalog|DescribeRecord|2xx->2xx|$.RecordDetail.RecordTags[*]
Issue-Key: servicecatalog|DescribeRecord|2xx->2xx|$.RecordOutputs[*]
Issue-Key: servicecatalog|DescribeRecord|2xx->2xx|$.RecordOutputs[*].Description
Issue-Key: servicecatalog|DescribeProvisioningParameters|2xx->2xx|$.ProvisioningArtifactOutputKeys
Issue-Key: servicecatalog|DescribeProvisioningParameters|2xx->2xx|$.ProvisioningArtifactOutputs
Issue-Key: servicecatalog|DescribeProvisioningParameters|2xx->2xx|$.ProvisioningArtifactParameters[*].ParameterConstraints.AllowedPattern
Issue-Key: servicecatalog|DescribeProvisioningParameters|2xx->2xx|$.ProvisioningArtifactParameters[*].ParameterConstraints.ConstraintDescription
Issue-Key: servicecatalog|DescribeProvisioningParameters|2xx->2xx|$.ProvisioningArtifactParameters[*].ParameterConstraints.MaxLength
Issue-Key: servicecatalog|DescribeProvisioningParameters|2xx->2xx|$.ProvisioningArtifactParameters[*].ParameterConstraints.MaxValue
Issue-Key: servicecatalog|DescribeProvisioningParameters|2xx->2xx|$.ProvisioningArtifactParameters[*].ParameterConstraints.MinLength
Issue-Key: servicecatalog|DescribeProvisioningParameters|2xx->2xx|$.ProvisioningArtifactParameters[*].ParameterConstraints.MinValue
Issue-Key: servicecatalog|DescribeProvisioningParameters|2xx->2xx|$.ProvisioningArtifactPreferences
Issue-Key: servicecatalog|DescribeProvisioningParameters|2xx->2xx|$.UsageInstructions[*]
Issue-Key: servicecatalog|CreateServiceAction|2xx->2xx|$.ServiceActionDetail.Definition.Parameters
Issue-Key: servicecatalog|DescribeProduct|2xx->2xx|$.ProductViewSummary.HasDefaultPath
Issue-Key: servicecatalog|DescribeProductView|2xx->2xx|$.ProductViewSummary.HasDefaultPath
Issue-Key: servicecatalog|SearchProducts|2xx->2xx|$.ProductViewAggregations.Owner[*].Value
Issue-Key: servicecatalog|SearchProducts|2xx->2xx|$.ProductViewAggregations.ProductType[*].Value
Issue-Key: servicecatalog|SearchProducts|2xx->2xx|$.ProductViewSummaries[Name="sim2real-probe-scview-prod-88b1d980"].HasDefaultPath
Issue-Commit: 4964d6072d5789161d70a3073722fc26ab8157d1

# Service Catalog read responses omit AWS-managed tags, parameter metadata and report wrong product-view values

> _Note: this issue was identified against the code base at commit `4964d6072d5789161d70a3073722fc26ab8157d1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SearchProvisionedProducts

## Description
EIGHT net-new wire divergences in the emulated AWS Service Catalog service (sdkId servicecatalog), all on the same underlying fault: the successful (HTTP 200) read responses are under-populated — the AWS-managed aws:servicecatalog:* tag set, the provisioning principal/user ARNs, the template-derived parameter constraints/outputs/usage instructions and the echoed service-action definition are missing, and the product-view summary fields that ARE emitted carry values AWS does not use. All eight are servicecatalog and must ALL be closed before this issue is submitted. The open issue 20261029T191224Z-servicecatalog-service-catalog-portfolio-and-product-operations-diverge-from.md covers only DescribeProductAsAdmin's ProvisioningArtifactMetadata; none of the eight causes below is in it.

Cause 1 of 8: SearchProvisionedProducts omits the AWS-managed tags and the user ARNs.
AWS: Smithy: SearchProvisionedProductsOutput.ProvisionedProducts is a list of ProvisionedProductAttribute, which carries Tags (Tags, @length 0..50, "One or more tags"), UserArn ("The Amazon Resource Name (ARN) of the user") and UserArnSession ("The ARN of the user in the session. This ARN might contain a session ID"). The recording shows that every provisioned product created through a portfolio launch path carries five AWS-managed tags, whose keys are fixed text and whose values are derived from the emulator's own state: aws:servicecatalog:productArn = arn:aws:catalog:<region>:<account>:product/<productId>, aws:servicecatalog:provisioningPrincipalArn = the calling principal's ARN (corpus marks the value shaped-not-asserted), aws:servicecatalog:provisioningArtifactIdentifier = the provisioning artifact id, aws:servicecatalog:portfolioArn = arn:aws:catalog:<region>:<account>:portfolio/<portfolioId>, aws:servicecatalog:provisionedProductArn = arn:aws:servicecatalog:<region>:<account>:stack/<provisionedProductName>/<provisionedProductId>; UserArn and UserArnSession are present too (shaped-not-asserted). The requirement is the presence of those keys with values taken from the request and state — never the recording's literal ids.
Emulator: the Tags list is absent entirely and UserArn / UserArnSession are null.
Why: these tags are how clients attribute a provisioned product to its product, portfolio, artifact and provisioning principal without extra API calls; cost-allocation, ownership and lineage logic that indexes Tags by aws:servicecatalog:portfolioArn (etc.) finds nothing, and auditing that reads UserArn/UserArnSession sees no caller at all.
Fix: the provisioned-product record in the service state (the managed tags and provisioning principal must be stamped at ProvisionProduct time) plus the SearchProvisionedProducts response shaping that projects them.
Traces: servicecatalog-provisioned-product-describe-search-and-terminate#task#13.

Cause 2 of 8: DescribeProvisionedProductPlan omits the plan's AWS-managed tags.
AWS: Smithy: DescribeProvisionedProductPlanOutput.ProvisionedProductPlanDetails is a ProvisionedProductPlanDetails whose Tags member is a Tags list (@length 0..50). The recording shows the plan inheriting four AWS-managed tags with the fixed keys aws:servicecatalog:portfolioArn, aws:servicecatalog:productArn, aws:servicecatalog:provisioningPrincipalArn and aws:servicecatalog:provisioningArtifactIdentifier, with the same state-derived values described in Cause 1.
Emulator: ProvisionedProductPlanDetails.Tags is absent.
Why: a client reviewing a plan before executing it cannot see which portfolio/product/artifact and principal the plan is bound to; tag-driven policy checks run on a plan with no tags.
Fix: the plan record in the service state (inherit the managed tag set at CreateProvisionedProductPlan time) plus the DescribeProvisionedProductPlan response shaping.
Traces: servicecatalog-provisioned-product-plan-create-describe-and-delete#task#10 (cluster also covers servicecatalog-provisioned-product-plan-execute#task#13 and servicecatalog-provisioned-product-plan-review-and-delete#task#10 — the same omission reached through the execute and review flows).

Cause 3 of 8: DescribeRecord omits RecordTags and most RecordOutputs (and their descriptions) for a service-action execution.
AWS: Smithy: DescribeRecordOutput carries RecordDetail (whose RecordTags member is a RecordTags list @length 0..50, "One or more tags") and RecordOutputs (a list of RecordOutput with OutputKey, OutputValue and Description). The recording for the record produced by ExecuteProvisionedProductServiceAction shows RecordDetail.RecordTags holding the same five AWS-managed aws:servicecatalog:* tags as Cause 1, and RecordOutputs holding the launched stack's outputs each WITH a Description — the CloudFormation stack ARN under OutputKey CloudformationStackARN described "The ARN of the launched Cloudformation Stack", the action id under ProvisionedProductActionId described "The id of provisioned product action.", the stack's own template outputs read back, and the SSM automation execution id described "The execution id for SSM automation." Those Description strings are fixed text; the OutputValues come from state.
Emulator: RecordDetail.RecordTags is absent, and RecordOutputs contains a single entry (ProvisionedProductActionId) with no Description — the stack ARN, the template read-back output and the SSM execution-id output are all missing.
Why: a client polling DescribeRecord after a self-service action cannot find the stack it affected, cannot read the action's outputs, and gets no attribution tags; anything that keys on OutputKey CloudformationStackARN or on the output descriptions reads nothing.
Fix: the record projection for service-action executions — the RecordDetail/RecordOutputs shaping in the DescribeRecord handler plus the record state written when the service action executes.
Traces: servicecatalog-service-action-execute-on-provisioned-product#task#17.

Cause 4 of 8: DescribeProvisioningParameters omits parameter constraints, artifact outputs, preferences and usage instructions.
AWS: Smithy: DescribeProvisioningParametersOutput declares ProvisioningArtifactParameters (each with ParameterConstraints), UsageInstructions, ProvisioningArtifactPreferences, ProvisioningArtifactOutputKeys (list of ProvisioningArtifactOutput: Key @length 1..255 pattern ^[a-zA-Z0-9]*$, Description @length 0..1024) and the deprecated ProvisioningArtifactOutputs (same shape; the model's deprecation note says it "returns the Id and Description of the Provisioning Artifact"). ParameterConstraints declares AllowedValues, AllowedPattern, ConstraintDescription, MaxLength, MinLength, MaxValue and MinValue (all strings). The recording shows all of these populated FROM THE TEMPLATE the artifact was created from: numeric parameters carry MinValue/MaxValue, string parameters carry MinLength/MaxLength/AllowedPattern/ConstraintDescription exactly as the template declares them; ProvisioningArtifactOutputKeys carries one entry per template output (Key = output name, Description = the output's description); ProvisioningArtifactOutputs carries the artifact id as Key with the artifact's description; ProvisioningArtifactPreferences is present (an empty object when there are no stack-set preferences); and UsageInstructions carries Type/Value pairs with the fixed Types rules, version, description and tagUpdateOnProvisionedProduct, whose values come from the artifact/template and the product's tag-update setting.
Emulator: every one of those is absent (None) — only the bare parameter list is returned.
Why: this call is the contract a client uses to build a provisioning form: without constraints it cannot validate input before calling ProvisionProduct, without ProvisioningArtifactOutputKeys it cannot tell the user what the launch will output, and without UsageInstructions it loses the template version and the tag-update rule. Validation that AWS performs client-side therefore silently disappears.
Fix: the DescribeProvisioningParameters response shaping plus the provisioning-artifact state it reads — the template's parameter constraints, outputs and metadata must be parsed and stored when the artifact is created.
Traces: servicecatalog-provisioning-parameters-of-launch-path#task#11 (cluster also covers servicecatalog-provisioning-parameters-of-launch-path#task#12, the same omission when the artifact is addressed by name).

Cause 5 of 8: CreateServiceAction's echoed Definition drops the Parameters key.
AWS: Smithy: CreateServiceActionOutput.ServiceActionDetail is a ServiceActionDetail whose Definition member is a ServiceActionDefinitionMap (@length 1..100), "A map that defines the self-service action". The recording shows AWS echoing that map with a Parameters entry present even when the caller supplied none — its value is the string "[]" (an empty JSON array rendered as a string), alongside the keys the request did supply.
Emulator: ServiceActionDetail.Definition.Parameters is absent from the echoed map.
Why: a client that round-trips the Definition map (reading it back to drive UpdateServiceAction or to render the action's parameter form) finds no Parameters key and cannot distinguish "no parameters" from "field not returned"; a map re-sent without the key is no longer the map AWS returned.
Fix: the Definition map construction in the CreateServiceAction handler / the service-action record it stores — default the Parameters entry to "[]" when the request omits it.
Traces: servicecatalog-service-action-batch-association#setup#5 (cluster also covers servicecatalog-service-action-batch-association#setup#6, a second action created the same way).

Cause 6 of 8: DescribeProduct reports HasDefaultPath true where AWS reports false.
AWS: Smithy: ProductViewSummary.HasDefaultPath is a boolean with default false, documented "Indicates whether the product has a default path. If the product does not have a default path, call ListLaunchPaths to disambiguate between paths." The recording shows false for a product that is reachable only through an explicit portfolio launch path — i.e. the flag must be computed from whether the product actually has a default path, not hard-set.
Emulator: true.
Why: the flag is a branch instruction for clients. Told true, a client skips ListLaunchPaths and calls ProvisionProduct without a PathId — which AWS rejects for a product that has no default path. The emulator thus steers callers into a request AWS refuses.
Fix: the HasDefaultPath computation behind the DescribeProduct response shaping (derive it from the product's launch-path state).
Traces: servicecatalog-product-view-describe-and-search-for-launch-path-holder#task#9 (cluster also covers task#11 of the same fixture).

Cause 7 of 8: DescribeProductView reports the same wrong HasDefaultPath.
AWS: same ProductViewSummary.HasDefaultPath member and semantics as Cause 6; the recording shows false for this product.
Emulator: true.
Why: as Cause 6 — the console-facing view of the product carries the same misleading flag, so a client that reads the product view rather than the admin view is steered the same wrong way.
Fix: the shared ProductViewSummary projection used by DescribeProductView (it must use the computed flag rather than a constant).
Traces: servicecatalog-product-view-describe-and-search-for-launch-path-holder#task#10.

Cause 8 of 8: SearchProducts' aggregations carry non-AWS values (plus the same HasDefaultPath defect).
AWS: Smithy: SearchProductsOutput.ProductViewAggregations is a map of aggregation name to a list of ProductViewAggregationValue (Value: AttributeValue, ApproximateCount: integer), and ProductViewSummaries is a list of ProductViewSummary. Recorded behavior only for the aggregation values: the Owner aggregation's Value is the owning AWS account id (the 12-digit account the request is made under) and the ProductType aggregation's Value is "ServiceCatalog"; the summaries in the same response carry HasDefaultPath false.
Emulator: the Owner aggregation Value is the literal 'Example Owner' (the product's Owner display string, not the account id), the ProductType aggregation Value is 'CLOUD_FORMATION_TEMPLATE', and the matching ProductViewSummaries entry again has HasDefaultPath true.
Why: the aggregations are what a client renders as search facets and then feeds back as Filters; facet values the service does not accept as filter values make filtered search unusable, and the HasDefaultPath defect of Causes 6-7 reaches the search path as well.
Fix: the aggregation construction in the SearchProducts handler (Owner aggregated by account id, ProductType by the catalog's own product-type token) and the shared HasDefaultPath computation in the summary projection.
Traces: servicecatalog-product-view-describe-and-search-for-launch-path-holder#task#12.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up true; 435 steps, 364 passed, 63 mismatched, 8 blocked, score 83.7%, 28 divergence clusters). All eight clusters below are verdict=mismatch, expected 200 / actual 200, with EMPTY stub_path and EMPTY owned_by, i.e. net-new.

Cause 1 — servicecatalog-provisioned-product-describe-search-and-terminate#task#13, SearchProvisionedProducts:
  $.ProvisionedProducts[0].Tags[0]: missing (expected {'Key': 'aws:servicecatalog:productArn', 'Value': 'arn:aws:catalog:us-west-2:000000000000:product/prod-gaypp62njlsi4'}, got None)
  $.ProvisionedProducts[0].Tags[1]: missing (expected {'Key': 'aws:servicecatalog:provisioningPrincipalArn', 'Value': '<shaped-not-asserted>'}, got None)
  $.ProvisionedProducts[0].Tags[2]: missing (expected {'Key': 'aws:servicecatalog:provisioningArtifactIdentifier', 'Value': 'pa-hay7zyadcw5xr'}, got None)
  $.ProvisionedProducts[0].Tags[3]: missing (expected {'Key': 'aws:servicecatalog:portfolioArn', 'Value': 'arn:aws:catalog:us-west-2:000000000000:portfolio/port-wdpeovajetgou'}, got None)
  $.ProvisionedProducts[0].Tags[4]: missing (expected {'Key': 'aws:servicecatalog:provisionedProductArn', 'Value': 'arn:aws:servicecatalog:us-west-2:000000000000:stack/sim2real-probe-scpp-pp-f7e1035f/pp-idfjpimeb23ss'}, got None)
  $.ProvisionedProducts[0].UserArn: missing (expected '<shaped-not-asserted>', got None)
  $.ProvisionedProducts[0].UserArnSession: missing (expected '<shaped-not-asserted>', got None)

Cause 2 — servicecatalog-provisioned-product-plan-create-describe-and-delete#task#10, DescribeProvisionedProductPlan (affected_count 3):
  $.ProvisionedProductPlanDetails.Tags[0]: missing (expected {'Key': 'aws:servicecatalog:portfolioArn', ...}, got None)
  $.ProvisionedProductPlanDetails.Tags[1]: missing (expected {'Key': 'aws:servicecatalog:productArn', ...}, got None)
  $.ProvisionedProductPlanDetails.Tags[2]: missing (expected {'Key': 'aws:servicecatalog:provisioningPrincipalArn', 'Value': '<shaped-not-asserted>'}, got None)
  $.ProvisionedProductPlanDetails.Tags[3]: missing (expected {'Key': 'aws:servicecatalog:provisioningArtifactIdentifier', 'Value': 'pa-hay7zyadcw5xr'}, got None)
  also affects servicecatalog-provisioned-product-plan-execute#task#13 and servicecatalog-provisioned-product-plan-review-and-delete#task#10

Cause 3 — servicecatalog-service-action-execute-on-provisioned-product#task#17, DescribeRecord:
  $.RecordDetail.RecordTags[0..4]: missing (the five aws:servicecatalog:* tags, got None)
  $.RecordOutputs[0]: missing (expected {'Description': 'The ARN of the launched Cloudformation Stack', 'OutputKey': 'CloudformationStackARN', 'OutputValue': '<shaped-not-asserted>'}, got {'OutputKey': 'ProvisionedProductActionId', 'OutputValue': 'act-idfjpimeb23ss'})
  $.RecordOutputs[1].Description: missing (expected 'The id of provisioned product action.', got None)
  $.RecordOutputs[2]: missing (expected {'OutputKey': 'readBack.Stored', 'OutputValue': "['final']"}, got None)
  $.RecordOutputs[3].Description: missing (expected 'The execution id for SSM automation.', got None)

Cause 4 — servicecatalog-provisioning-parameters-of-launch-path#task#11, DescribeProvisioningParameters (affected_count 2, also task#12):
  $.ProvisioningArtifactOutputKeys: missing (expected [{'Description': 'Name of the stored parameter', 'Key': 'MarkerName'}, {'Description': 'Type of the stored parameter', 'Key': 'MarkerKind'}], got None)
  $.ProvisioningArtifactOutputs: missing (expected [{'Description': 'first version', 'Key': 'pa-hay7zyadcw5xr'}], got None)
  $.ProvisioningArtifactParameters[0].ParameterConstraints.MaxValue / .MinValue: missing (expected '5' / '1', got None)
  $.ProvisioningArtifactParameters[2].ParameterConstraints.AllowedPattern / .ConstraintDescription / .MaxLength / .MinLength: missing (expected '[a-z]+' / 'lowercase letters only' / '12' / '3', got None)
  $.ProvisioningArtifactPreferences: missing (expected {}, got None)
  $.UsageInstructions[0..3]: missing (expected Type/Value pairs rules='{}', version='2010-09-09', description='One String parameter in Parameter Store, described by typed inputs', tagUpdateOnProvisionedProduct='NOT_ALLOWED', got None)

Cause 5 — servicecatalog-service-action-batch-association#setup#5, CreateServiceAction (affected_count 2, also setup#6):
  $.ServiceActionDetail.Definition.Parameters: missing (expected '[]', got None)

Cause 6 — servicecatalog-product-view-describe-and-search-for-launch-path-holder#task#9, DescribeProduct (affected_count 2, also task#11):
  $.ProductViewSummary.HasDefaultPath: value_mismatch (expected False, got True)

Cause 7 — servicecatalog-product-view-describe-and-search-for-launch-path-holder#task#10, DescribeProductView:
  $.ProductViewSummary.HasDefaultPath: value_mismatch (expected False, got True)

Cause 8 — servicecatalog-product-view-describe-and-search-for-launch-path-holder#task#12, SearchProducts:
  $.ProductViewAggregations.Owner[0].Value: value_mismatch (expected '000000000000', got 'Example Owner')
  $.ProductViewAggregations.ProductType[0].Value: value_mismatch (expected 'ServiceCatalog', got 'CLOUD_FORMATION_TEMPLATE')
  $.ProductViewSummaries[Name="sim2real-probe-scview-prod-88b1d980"].HasDefaultPath: value_mismatch (expected False, got True)

Model evidence (services/service-com-amazonaws-servicecatalog-aws242servicecatalogservice/smithy-model/com-amazonaws-servicecatalog-aws242servicecatalogservice.json, via smithy_query query=operation/shape): ProvisionedProductAttribute has Tags (@length 0..50), UserArn, UserArnSession; ProvisionedProductPlanDetails has Tags (@length 0..50); RecordDetail has RecordTags (@length 0..50) and DescribeRecordOutput has RecordOutputs (RecordOutput = OutputKey/OutputValue/Description); DescribeProvisioningParametersOutput declares ProvisioningArtifactParameters, ConstraintSummaries, UsageInstructions, TagOptions, ProvisioningArtifactPreferences, ProvisioningArtifactOutputs (deprecated) and ProvisioningArtifactOutputKeys (ProvisioningArtifactOutput = Key/Description); ParameterConstraints = AllowedValues/AllowedPattern/ConstraintDescription/MaxLength/MinLength/MaxValue/MinValue; ServiceActionDetail.Definition is a ServiceActionDefinitionMap @length 1..100; ProductViewSummary.HasDefaultPath is a boolean default false documented against ListLaunchPaths; SearchProductsOutput.ProductViewAggregations maps to ProductViewAggregationValue (Value/ApproximateCount).

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it (servicecatalog is bootstrapped: service-com-amazonaws-servicecatalog-aws242servicecatalogservice is in get_bootstrap_status().bootstrapped).
2. Cause 1 — replay fixture servicecatalog-provisioned-product-describe-search-and-terminate to step task#13: provision a product through a portfolio launch path, then call SearchProvisionedProducts. Inspect ProvisionedProducts[0]: Tags is absent (no aws:servicecatalog:productArn / provisioningPrincipalArn / provisioningArtifactIdentifier / portfolioArn / provisionedProductArn) and UserArn / UserArnSession are null.
3. Cause 2 — fixture servicecatalog-provisioned-product-plan-create-describe-and-delete step task#10 (also plan-execute#task#13 and plan-review-and-delete#task#10): create a plan and call DescribeProvisionedProductPlan. ProvisionedProductPlanDetails.Tags is absent.
4. Cause 3 — fixture servicecatalog-service-action-execute-on-provisioned-product step task#17: execute a self-service action on a provisioned product and call DescribeRecord for the resulting record. RecordDetail.RecordTags is absent and RecordOutputs holds only ProvisionedProductActionId with no Description.
5. Cause 4 — fixture servicecatalog-provisioning-parameters-of-launch-path steps task#11 and task#12: call DescribeProvisioningParameters for the launch path. ProvisioningArtifactOutputKeys, ProvisioningArtifactOutputs, ProvisioningArtifactPreferences, UsageInstructions and every ParameterConstraints min/max/pattern field are absent.
6. Cause 5 — fixture servicecatalog-service-action-batch-association steps setup#5 and setup#6: call CreateServiceAction with DefinitionType SSM_AUTOMATION and no parameters. ServiceActionDetail.Definition has no Parameters key (AWS returns Parameters = '[]').
7. Causes 6-8 — fixture servicecatalog-product-view-describe-and-search-for-launch-path-holder steps task#9/#11 (DescribeProduct), task#10 (DescribeProductView) and task#12 (SearchProducts): HasDefaultPath comes back true where AWS reports false, and the SearchProducts Owner/ProductType aggregation values are 'Example Owner' / 'CLOUD_FORMATION_TEMPLATE' instead of the account id / 'ServiceCatalog'.
8. Full sweep: replay_wire_corpus() reproduces all eight clusters. Re-replay servicecatalog-provisioned-product-describe-search-and-terminate#task#13 plus every fixture#step listed in Issue-Trace-Ids to confirm the fix — all eight must pass.
