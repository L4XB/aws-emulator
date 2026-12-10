Issue-Source: trace-sweep-divergence
Issue-Trace: servicecatalog-product-view-describe-and-search-for-launch-path-holder
Issue-Step: task#12
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: servicecatalog-product-view-describe-and-search-for-launch-path-holder
Issue-Shape-Id: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Key: servicecatalog|SearchProducts|2xx->2xx|$.ProductViewSummaries[Name="sim2real-probe-scview-prod-123f815f"].HasDefaultPath
Issue-Related: 20261209T145314Z-servicecatalog-service-catalog-read-responses-omit-aws-managed-tags.md
Issue-Finder-Service: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Trace-Services: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Commit: 622fdbf603d5d707ab4ed9270017e4ed9d9c32cd

# SearchProducts returns non-AWS product-view aggregation values and a wrong HasDefaultPath

> _Note: this issue was identified against the code base at commit `622fdbf603d5d707ab4ed9270017e4ed9d9c32cd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SearchProducts

## Description
ONE net-new wire divergence cluster in the emulated AWS Service Catalog service (service token servicecatalog), carrying THREE field-level causes on the SearchProducts 200 response: both entries of ProductViewAggregations carry values AWS does not use, and the ProductViewSummary projected into ProductViewSummaries reports HasDefaultPath true where AWS reports false. All three are servicecatalog and all three must be closed before this issue is submitted; they all reproduce from the same fixture step (servicecatalog-product-view-describe-and-search-for-launch-path-holder#task#12), so one replay exercises all three.

NOTE ON RELATED OPEN ISSUES: 20261209T145314Z-servicecatalog-service-catalog-read-responses-omit-aws-managed-tags.md describes the same SearchProducts fault in its Cause 8, but the replay reports this cluster with an EMPTY owned_by, i.e. that issue does not carry this cluster's replay key: one of its Issue-Key lines pins the summary path by a per-run generated product name ($.ProductViewSummaries[Name="sim2real-probe-scview-prod-88b1d980"].HasDefaultPath), which does not match this run's generated name, so the key does not join. The divergence is therefore still live and is filed here. 20261029T191224Z-servicecatalog-service-catalog-portfolio-and-product-operations-diverge-from.md covers DescribeProductAsAdmin's ProvisioningArtifactMetadata only and does not cover any cause below.

Cause 1 of 3: the Owner aggregation's Value is the product's free-text Owner string instead of the owning account id.
AWS: Smithy (services/service-com-amazonaws-servicecatalog-aws242servicecatalogservice/smithy-model/com-amazonaws-servicecatalog-aws242servicecatalogservice.json): SearchProductsOutput.ProductViewAggregations is a map of ProductViewAggregationType (string) to a list of ProductViewAggregationValue, whose members are Value (AttributeValue, "The value of the product view aggregation") and ApproximateCount (integer, default 0). ProductViewFilterBy enumerates the values this map is keyed by and that SearchProducts accepts back as Filters: FullTextSearch, Owner, ProductType, SourceProductId. The model does not state what the Owner facet's Value holds, so: recorded behavior only — the recording shows the Owner aggregation Value as the 12-digit AWS account id that owns the product (the account the request is made under), NOT the product's ProductViewSummary.Owner display string. The requirement is the account id taken from the request's credentials/state; the particular digits in any one recording are not part of it.
Emulator: the Owner aggregation Value is the product's Owner display string as supplied at CreateProduct ('Example Owner' in this run).
Why: aggregations are search facets, and a client feeds a facet Value straight back as a Filters["Owner"] entry. A facet value that is not what the service aggregates by makes the follow-up filtered search return nothing, and any UI grouping products by owning account groups them by an arbitrary display string instead.
Fix: the aggregation construction in the SearchProducts handler (aggregate Owner by the owning account id read from the request context/state, not by the product record's Owner attribute).
Traces: servicecatalog-product-view-describe-and-search-for-launch-path-holder#task#12.

Cause 2 of 3: the ProductType aggregation's Value is the ProductType enum token instead of the catalog's product-type facet value.
AWS: Smithy: the same ProductViewAggregations map; ProductViewSummary.Type targets the ProductType enum whose values are CLOUD_FORMATION_TEMPLATE, MARKETPLACE, TERRAFORM_OPEN_SOURCE, TERRAFORM_CLOUD, EXTERNAL. The model does not state the aggregation's vocabulary, so: recorded behavior only — the recording shows the ProductType facet Value as 'ServiceCatalog' for a product whose summary Type is CLOUD_FORMATION_TEMPLATE, i.e. the aggregation uses the catalog's own product-type facet token (the one paired with 'Marketplace' for Marketplace products) and is NOT the summary's enum token.
Emulator: the ProductType aggregation Value is 'CLOUD_FORMATION_TEMPLATE' — the summary's enum member copied into the facet.
Why: same as Cause 1 — the emitted facet value is not a value the service aggregates by, so round-tripping it as Filters["ProductType"] yields an empty result set, and a client comparing facets across accounts sees a vocabulary AWS never emits.
Fix: the aggregation construction in the SearchProducts handler (map each product's type to the catalog facet token when building the ProductType aggregation, rather than projecting ProductViewSummary.Type).
Traces: servicecatalog-product-view-describe-and-search-for-launch-path-holder#task#12.

Cause 3 of 3: the ProductViewSummaries entry reports HasDefaultPath true for a product that has no default path.
AWS: Smithy: ProductViewSummary.HasDefaultPath is a boolean with default false, documented "Indicates whether the product has a default path. If the product does not have a default path, call ListLaunchPaths to disambiguate between paths. Otherwise, ListLaunchPaths is not required, and the output of ProductViewSummary can be used directly with DescribeProvisioningParameters." The recording shows false for a product reachable only through an explicit portfolio launch path, i.e. the flag must be COMPUTED from the product's launch-path state rather than constant.
Emulator: true, in every ProductViewSummary the search returns.
Why: the flag is a branch instruction. Told true, a client skips ListLaunchPaths and calls ProvisionProduct/DescribeProvisioningParameters with no PathId, which AWS rejects for a product without a default path — so the emulator steers callers into a request real AWS refuses, and it does so on the search path as well as the describe paths.
Fix: the shared HasDefaultPath computation behind the ProductViewSummary projection used by SearchProducts (derive it from the product's launch-path state; the same computation is wrong in DescribeProduct/DescribeProductView, covered by the related open issue above).
Traces: servicecatalog-product-view-describe-and-search-for-launch-path-holder#task#12.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up true (/__admin/health answered 200 and the data listener accepts), 435 steps total, 364 passed, 63 mismatched, 8 blocked, score_pct 83.7, 28 divergence clusters. This cluster is the only one with BOTH stub_path EMPTY and owned_by EMPTY, i.e. the only net-new one.

Cluster (verdict=mismatch, service=servicecatalog, operation=SearchProducts, expected_status 200, actual_status 200, affected_count 1):
  fixture_id: servicecatalog-product-view-describe-and-search-for-launch-path-holder
  step_key:   task#12
  divergence_key: service=servicecatalog|SearchProducts|status=200->200|keys=$.ProductViewAggregations.Owner[0].Value,$.ProductViewAggregations.ProductType[0].Value,$.ProductViewSummaries[Name="sim2real-probe-scview-prod-123f815f"].HasDefaultPath
  detail:
    $.ProductViewAggregations.Owner[0].Value: value_mismatch (expected '000000000000', got 'Example Owner')
    $.ProductViewAggregations.ProductType[0].Value: value_mismatch (expected 'ServiceCatalog', got 'CLOUD_FORMATION_TEMPLATE')
    $.ProductViewSummaries[Name="sim2real-probe-scview-prod-123f815f"].HasDefaultPath: value_mismatch (expected False, got True)

Expected vs actual, per cause:
  Cause 1 — ProductViewAggregations["Owner"][*].Value: expected the owning 12-digit account id (recorded as '000000000000' in this environment); actual the product's Owner display string ('Example Owner'). The account id is environment-dependent; the requirement is "the owning account id", not those digits.
  Cause 2 — ProductViewAggregations["ProductType"][*].Value: expected 'ServiceCatalog' (fixed facet token); actual 'CLOUD_FORMATION_TEMPLATE' (the ProductType enum member from the summary).
  Cause 3 — ProductViewSummaries[*].HasDefaultPath: expected false for a product with no default path; actual true. The product name in the JSON path ('sim2real-probe-scview-prod-123f815f') is a per-run generated value and is not part of the requirement.

Status and error code do not diverge here (200 expected, 200 returned) — this is a response-content divergence only; no message text is involved.

Model evidence (smithy_query against services/service-com-amazonaws-servicecatalog-aws242servicecatalogservice/smithy-model/com-amazonaws-servicecatalog-aws242servicecatalogservice.json):
  SearchProducts input = AcceptLanguage/Filters(ProductViewFilters map)/PageSize(0..100)/SortBy/SortOrder/PageToken; output = ProductViewSummaries (list of ProductViewSummary), ProductViewAggregations (map), NextPageToken; errors = InvalidParametersException (400).
  ProductViewAggregations: map ProductViewAggregationType -> list ProductViewAggregationValue{Value: AttributeValue, ApproximateCount: integer default 0}.
  ProductViewFilterBy enum = FullTextSearch, Owner, ProductType, SourceProductId (the facet/filter vocabulary).
  ProductType enum = CLOUD_FORMATION_TEMPLATE, MARKETPLACE, TERRAFORM_OPEN_SOURCE, TERRAFORM_CLOUD, EXTERNAL.
  ProductViewSummary.HasDefaultPath: boolean, default false, documented against ListLaunchPaths (quoted in the description).

Bootstrap gate: servicecatalog is stood up — get_bootstrap_status() lists service-com-amazonaws-servicecatalog-aws242servicecatalogservice under bootstrapped and reports an EMPTY pending list, so this is a fidelity finding, not a bootstrap gap.

## Steps to Reproduce
1. git_clone() the repo and boot the emulator built from that checkout (servicecatalog is bootstrapped; pending is empty).
2. Replay fixture servicecatalog-product-view-describe-and-search-for-launch-path-holder up to step task#12: create a portfolio and a product, associate the product with the portfolio so it is reachable only through that portfolio's launch path, then call SearchProducts (the fixture searches by the product's name).
3. Inspect the 200 response's ProductViewAggregations["Owner"]: the emulator returns the product's free-text Owner string as the facet Value; AWS returns the owning 12-digit account id (Cause 1).
4. Inspect ProductViewAggregations["ProductType"]: the emulator returns the ProductType enum member 'CLOUD_FORMATION_TEMPLATE'; AWS returns the facet token 'ServiceCatalog' (Cause 2).
5. Inspect the matching ProductViewSummaries entry's HasDefaultPath: the emulator returns true; AWS returns false for a product with no default path (Cause 3). Cross-check by calling ListLaunchPaths for the same product — it resolves only the explicit portfolio path, which is exactly the case AWS reports as HasDefaultPath false.
6. Feed either aggregation Value back as a SearchProducts Filters entry (Filters={"Owner": [<the returned Value>]} / {"ProductType": [<the returned Value>]}): against AWS the facet value selects the product, against the emulator the round-trip does not match what the service aggregates by.
7. Full sweep: replay_wire_corpus() reproduces this cluster. Re-replay servicecatalog-product-view-describe-and-search-for-launch-path-holder#task#12 to confirm the fix — all three causes must pass in that one step.
