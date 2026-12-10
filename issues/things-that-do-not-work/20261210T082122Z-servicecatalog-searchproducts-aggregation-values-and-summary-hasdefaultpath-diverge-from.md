Issue-Source: trace-sweep-divergence
Issue-Trace: servicecatalog-product-view-describe-and-search-for-launch-path-holder
Issue-Step: task#12
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: servicecatalog-product-view-describe-and-search-for-launch-path-holder
Issue-Shape-Id: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Key: servicecatalog|SearchProducts|2xx->2xx|$.ProductViewSummaries[Name="sim2real-probe-scview-prod-b9ca7178"].HasDefaultPath
Issue-Related: 20261209T145314Z-servicecatalog-service-catalog-read-responses-omit-aws-managed-tags.md
Issue-Finder-Service: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Trace-Services: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Commit: 62eca8dcef7fea96f11ee35ffba50018c05ec9f4

# SearchProducts aggregation values and summary HasDefaultPath diverge from AWS

> _Note: this issue was identified against the code base at commit `62eca8dcef7fea96f11ee35ffba50018c05ec9f4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SearchProducts

## Description
ONE net-new wire divergence in the emulated AWS Service Catalog service (sdkId servicecatalog): the HTTP 200 SearchProducts response is well-formed but carries values AWS does not produce — both facet values in ProductViewAggregations, and the HasDefaultPath flag on the returned ProductViewSummary. One cause, to be closed before this issue is submitted.

Related-but-not-covering open issues: 20261209T145314Z-servicecatalog-service-catalog-read-responses-omit-aws-managed-tags.md carries Issue-Keys for SearchProducts' Owner/ProductType aggregations and for a ProductViewSummaries[...].HasDefaultPath entry, but its summary key is pinned to a different generated product name, so the replay reports this cluster with an EMPTY owned_by — it is not covered by that issue's replay key and is filed here. 20261029T191224Z-servicecatalog-service-catalog-portfolio-and-product-operations-diverge-from.md covers DescribeProductAsAdmin's provisioning-artifact metadata only, not SearchProducts.

Cause 1 of 1: SearchProducts returns non-AWS aggregation facet values and the wrong default-path flag.
AWS: Smithy (services/service-com-amazonaws-servicecatalog-aws242servicecatalogservice/smithy-model/com-amazonaws-servicecatalog-aws242servicecatalogservice.json): SearchProducts input {AcceptLanguage, Filters: ProductViewFilters, PageSize: PageSizeMax100 @range 0..100, SortBy, SortOrder, PageToken}, output {ProductViewSummaries: list<ProductViewSummary>, ProductViewAggregations: map<ProductViewAggregationType, list<ProductViewAggregationValue>>, NextPageToken}, error InvalidParametersException (400). ProductViewAggregationValue = {Value: AttributeValue, ApproximateCount: integer default 0}. ProductViewSummary.HasDefaultPath is a boolean with default false, documented "Indicates whether the product has a default path. If the product does not have a default path, call ListLaunchPaths to disambiguate between paths."
The model does not state what the Owner and ProductType facets aggregate on, so for those two values this is recorded behavior only: the recording shows the Owner facet's Value being the 12-digit AWS account id the request is made under (the account that owns the catalog), and the ProductType facet's Value being the fixed token "ServiceCatalog" — i.e. the facet is aggregated on the service-level product type, NOT on the per-product owner display string and NOT on the artifact's template type. In the same response the summary for a product reachable only through an explicit portfolio launch path has HasDefaultPath false, so the flag must be COMPUTED from whether the product actually has a default launch path. The account id and the product name in the recording are per-environment values filling that template, not requirements.
Emulator: the Owner facet Value is the product's Owner display string ('Example Owner' in this recording), the ProductType facet Value is the provisioning-artifact template type token ('CLOUD_FORMATION_TEMPLATE'), and the matching ProductViewSummaries entry reports HasDefaultPath true. Status is 200 as expected and no error code or message is involved.
Why: the aggregations are search facets a client renders and then feeds straight back as Filters on the next SearchProducts call. Facet values the service will not accept as filter values make filtered/faceted search unusable, and an Owner facet keyed on a display string rather than the owning account id makes cross-account grouping wrong. HasDefaultPath is a branch instruction: told true, a client skips ListLaunchPaths and calls ProvisionProduct with no PathId, which AWS rejects for a product that has no default path — so the emulator steers callers into a request AWS refuses.
Fix: the aggregation construction in the SearchProducts handler (aggregate Owner by the owning account id and ProductType by the catalog's service-level product-type token) plus the shared HasDefaultPath computation in the ProductViewSummary projection the handler reuses, which must derive the flag from the product's launch-path state instead of emitting a constant.
Traces: servicecatalog-product-view-describe-and-search-for-launch-path-holder#task#12.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up true, "/__admin/health answered 200 and the :43037 data listener accepts"; 435 steps total, 364 passed, 63 mismatched, 8 blocked, score 83.7%, 28 divergence clusters). This cluster is verdict=mismatch, expected_status 200 / actual_status 200, stub_path EMPTY and owned_by EMPTY, i.e. net-new.

Cause 1 — servicecatalog-product-view-describe-and-search-for-launch-path-holder#task#12, SearchProducts, divergence_key servicecatalog|SearchProducts|status=200->200|keys=$.ProductViewAggregations.Owner[0].Value,$.ProductViewAggregations.ProductType[0].Value,$.ProductViewSummaries[Name="sim2real-probe-scview-prod-b9ca7178"].HasDefaultPath (affected_count 1):
  $.ProductViewAggregations.Owner[0].Value: value_mismatch (expected '000000000000', got 'Example Owner')
  $.ProductViewAggregations.ProductType[0].Value: value_mismatch (expected 'ServiceCatalog', got 'CLOUD_FORMATION_TEMPLATE')
  $.ProductViewSummaries[Name="sim2real-probe-scview-prod-b9ca7178"].HasDefaultPath: value_mismatch (expected False, got True)

The expected '000000000000' is this environment's account id and 'sim2real-probe-scview-prod-b9ca7178' is a generated product name — neither is a requirement; the requirements are that the Owner facet value IS the owning account id, that the ProductType facet value is the fixed token 'ServiceCatalog', and that HasDefaultPath is false for a product with no default launch path.

Model evidence (smithy_query query=operation operation=SearchProducts and query=shape shape=ProductViewSummary,ProductViewAggregations,ProductViewAggregationValue against services/service-com-amazonaws-servicecatalog-aws242servicecatalogservice/smithy-model/com-amazonaws-servicecatalog-aws242servicecatalogservice.json): SearchProductsOutput = ProductViewSummaries (list<ProductViewSummary>) + ProductViewAggregations (map<ProductViewAggregationType, list<ProductViewAggregationValue>>) + NextPageToken; ProductViewAggregationValue = Value (AttributeValue) + ApproximateCount (integer, default 0); ProductViewSummary.HasDefaultPath = boolean, default false, documented against ListLaunchPaths. The model places no constraint on the facet values themselves, hence "recorded behavior only" for those.

Bootstrap gate: servicecatalog is bootstrapped (service-com-amazonaws-servicecatalog-aws242servicecatalogservice is in get_bootstrap_status().bootstrapped; pending is empty).

## Steps to Reproduce
1. git_clone() the repo and boot the emulator built from that checkout (servicecatalog is bootstrapped).
2. Replay fixture servicecatalog-product-view-describe-and-search-for-launch-path-holder up to step task#12: create a product, attach it to a portfolio so it is reachable only via an explicit launch path, then call SearchProducts with a filter that selects that product.
3. Inspect the 200 response:
   - ProductViewAggregations.Owner[0].Value is the product's Owner display string instead of the owning 12-digit account id.
   - ProductViewAggregations.ProductType[0].Value is 'CLOUD_FORMATION_TEMPLATE' instead of 'ServiceCatalog'.
   - The ProductViewSummaries entry for the product reports HasDefaultPath true where AWS reports false.
4. Full sweep: replay_wire_corpus() reproduces this cluster. Re-replay servicecatalog-product-view-describe-and-search-for-launch-path-holder#task#12 to confirm the fix.
