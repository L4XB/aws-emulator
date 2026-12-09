Issue-Source: trace-sweep-divergence
Issue-Trace: servicecatalog-product-view-describe-and-search-for-launch-path-holder
Issue-Step: task#12
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: servicecatalog-product-view-describe-and-search-for-launch-path-holder
Issue-Shape-Id: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Key: servicecatalog|SearchProducts|2xx->2xx|$.ProductViewSummaries[Name="sim2real-probe-scview-prod-14abb630"].HasDefaultPath
Issue-Related: 20261209T145314Z-servicecatalog-service-catalog-read-responses-omit-aws-managed-tags.md
Issue-Commit: 67435c242c6cc31d9abcc6fcd3c1b8f0f32acf43

# SearchProducts returns wrong ProductViewAggregations vocabulary and HasDefaultPath

> _Note: this issue was identified against the code base at commit `67435c242c6cc31d9abcc6fcd3c1b8f0f32acf43`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SearchProducts

## Description
SearchProducts builds its response by echoing the stored product-view record field-for-field instead of projecting it into the shape AWS serves. Two distinct faults in the same response body.

Cause 1 of 2: ProductViewAggregations values use the wrong vocabulary.
AWS: Smithy: SearchProducts output member ProductViewAggregations targets ProductViewAggregations, a map of ProductViewAggregationType (string) to a list of ProductViewAggregationValue{Value: AttributeValue, ApproximateCount: integer}; ProductViewFilterBy enumerates the same buckets (FullTextSearch, Owner, ProductType, SourceProductId). The model does not state the bucket values, so recorded behavior only: AWS populates the Owner bucket with the OWNING ACCOUNT ID of the products in the result set (in the recording, the 12-digit account id), and the ProductType bucket with the aggregation-level product-type token 'ServiceCatalog' for a CloudFormation-backed product -- NOT the ProductType enum symbol CLOUD_FORMATION_TEMPLATE that ProductViewSummary.Type carries. In other words the aggregation buckets are a separate, coarser facet vocabulary, not a copy of the per-product summary fields.
Emulator: Owner[0].Value is the product's free-text Owner attribute as supplied at CreateProduct ('Example Owner' in the recording), and ProductType[0].Value is the raw ProductViewSummary.Type enum symbol ('CLOUD_FORMATION_TEMPLATE').
Why: a console or client that drives faceted search feeds an aggregation Value straight back as a SearchProducts Filters entry (Filters={Owner:[<value>]} / {ProductType:[<value>]}). Against AWS that round-trips; against the emulator the facet values are from a different vocabulary, so the follow-up filtered search returns nothing and the product appears to vanish from the catalog. Counts and groupings also split per-administrator free text instead of per account.
Fix: the SearchProducts handler's aggregation computation -- derive the Owner bucket from the product's owning account and the ProductType bucket from the aggregation-facet mapping of the product type, rather than copying ProductViewSummary.Owner/Type.
Traces: servicecatalog-product-view-describe-and-search-for-launch-path-holder#task#12.

Cause 2 of 2: ProductViewSummaries[].HasDefaultPath is true for a product reachable through a portfolio launch path.
AWS: Smithy: ProductViewSummary.HasDefaultPath is a boolean with default false, documented as indicating whether the product has a default path, and telling the caller to call ListLaunchPaths to disambiguate when it does not. Recorded behavior: for this product, associated to a portfolio and reachable via that launch path, AWS reports HasDefaultPath=false in the SearchProducts summary.
Emulator: HasDefaultPath=true in the same summary.
Why: a client trusting HasDefaultPath=true skips ListLaunchPaths and provisions with no PathId/PathName, which AWS rejects (or resolves to the wrong path) whenever more than one launch path exists -- so provisioning logic validated against the emulator breaks on real Service Catalog.
Fix: the SearchProducts serializer/state projection for ProductViewSummary -- compute HasDefaultPath from the product's launch-path state instead of hardcoding it true. The same hardcoded value on DescribeProduct/DescribeProductView is already tracked by open issue 20261209T145314Z-servicecatalog-service-catalog-read-responses-omit-aws-managed-tags.md, which does NOT carry the SearchProducts replay key; this cluster is unowned and must be closed on its own fixture step.
Traces: servicecatalog-product-view-describe-and-search-for-launch-path-holder#task#12.

## Evidence
Fixture servicecatalog-product-view-describe-and-search-for-launch-path-holder, step task#12 (SearchProducts), status 200 expected and 200 received; body diverges on three paths:
- $.ProductViewAggregations.Owner[0].Value: expected '000000000000' (the owning account id), got 'Example Owner' (the product's Owner attribute).
- $.ProductViewAggregations.ProductType[0].Value: expected 'ServiceCatalog' (aggregation facet token), got 'CLOUD_FORMATION_TEMPLATE' (the ProductType enum symbol).
- $.ProductViewSummaries[Name="<probe product name>"].HasDefaultPath: expected false, got true.
The recorded account id and product name are per-run values that fill the template; the requirement is that Owner aggregates by owning account, ProductType aggregates to the facet token for a CloudFormation-backed product, and HasDefaultPath reflects actual launch-path state.

## Steps to Reproduce
1. Create a Service Catalog product (CLOUD_FORMATION_TEMPLATE) with a distinct Owner attribute, create a portfolio, associate the product with the portfolio, and associate a principal so the product is visible to the caller.
2. Call SearchProducts with a FullTextSearch filter (or no filter) that matches the product.
3. Inspect ProductViewAggregations: the Owner bucket value is the product's Owner text instead of the owning account id, and the ProductType bucket value is CLOUD_FORMATION_TEMPLATE instead of the aggregation facet token ServiceCatalog.
4. Inspect the matching entry in ProductViewSummaries: HasDefaultPath is true where AWS reports false.
5. Feed the returned Owner/ProductType aggregation value back as SearchProducts Filters -- the filtered search does not return the product, which it does on AWS.
Replay: replay fixture servicecatalog-product-view-describe-and-search-for-launch-path-holder, step task#12.
