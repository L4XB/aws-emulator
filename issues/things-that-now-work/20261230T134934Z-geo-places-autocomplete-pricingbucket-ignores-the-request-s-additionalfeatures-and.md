Issue-Source: trace-sweep-divergence
Issue-Trace: autocomplete-validation-rejected
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: autocomplete-validation-rejected
Issue-Shape-Id: com.amazonaws.geoplaces#PlacesService
Issue-Key: geo-places|Autocomplete|2xx->2xx|$headers.x-amz-geo-pricing-bucket
Issue-Finder-Service: com.amazonaws.geoplaces#PlacesService
Issue-Trace-Services: com.amazonaws.geoplaces#PlacesService
Issue-Commit: 531802651ab7ee32ee8cdfbdfff5200bc48ecb4b

# Autocomplete PricingBucket ignores the request's AdditionalFeatures and always announces the type-ahead tier

> _Note: this issue was identified against the code base at commit `531802651ab7ee32ee8cdfbdfff5200bc48ecb4b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Autocomplete

## Description
One cause: the tier Autocomplete announces in x-amz-geo-pricing-bucket is resolved from a flat per-operation table, so it cannot differ between an Autocomplete request that asks for additional features and one that does not.

AWS: Smithy - AutocompleteResponse$PricingBucket (String, @required, @httpHeader x-amz-geo-pricing-bucket), documented as "the pricing bucket for which the query is charged at", with AutocompleteRequest$AdditionalFeatures (AutocompleteAdditionalFeatureList, len 1..1, uniqueItems; the enum's sole value is 'Core'). The model enumerates no bucket tokens, so the tier values are recorded behavior only: a plain type-ahead Autocomplete is charged in the type-ahead tier and the header reads 'Label', while the recorded response for an Autocomplete request in this fixture reads 'Core' - the tier therefore varies PER REQUEST, not per operation. Hypothesis: the request that is charged in the 'Core' tier is the one that asks for the 'Core' additional feature, the one value AutocompleteAdditionalFeature models.
Emulator: every Autocomplete response carries the single tier its per-operation table holds - 'Label' - whatever the request asked for, so the recorded 'Core' response comes back as 'Label' (HTTP 200 both). PRICED_OPERATIONS maps Autocomplete to PRICING_BUCKET_LABEL and pricing_bucket keys only on the operation name (and the "<operation>/Storage" variant); the handler's own module doc states AdditionalFeatures has no effect on the response at all.
Why: a client that reads x-amz-geo-pricing-bucket to attribute spend books every feature-bearing autocomplete call into the type-ahead tier, so cost attribution for exactly the calls that are charged differently is wrong, and an allow-list keyed on the tier a feature-bearing call should report never sees it.
Fix: the pricing-tier resolution in the service's state (ComAmazonawsGeoplacesPlacesserviceState::pricing_bucket and the PRICED_OPERATIONS table it is seeded from) plus Autocomplete's handler, which must pass the request's AdditionalFeatures into that resolution instead of keying on the operation name alone.
Traces: autocomplete-validation-rejected#task#1.

Related but not covering: open issue 20261229T151115Z-geo-places-pricingbucket-tier-and-additionalfeatures-projection-are.md names the same table, but its cause 1 is the OPPOSITE direction for Autocomplete (it required 'Label' where the emulator then served 'Core'); that half is now served as 'Label' for every Autocomplete, which is what this step diverges on. Neither it nor 20261230T005439Z-geo-places-mishandles-the-additionalfeatures-member-on-getplace.md (GetPlace/Suggest) carries this step's replay key.

## Evidence
autocomplete-validation-rejected#task#1, HTTP 200 expected and 200 actual: response header x-amz-geo-pricing-bucket expected 'Core', actual 'Label' - the only diverging member of the step. Supporting source: services/service-com-amazonaws-geoplaces-placesservice/src/state.rs:4432-4440 (PRICED_OPERATIONS maps 'Autocomplete' to PRICING_BUCKET_LABEL), :4027-4041 (pricing_bucket keys on operation name and "<operation>/Storage" only), and src/ops/autocomplete.rs:15-17 (AdditionalFeatures documented as affecting nothing).

## Steps to Reproduce
1. Boot the emulator and point a geo-places client at it.
2. Call client.autocomplete(QueryText=<a partial place name>, AdditionalFeatures=['Core']) and read the x-amz-geo-pricing-bucket response header.
3. Observe 'Label' where the recorded AWS response for that request carries 'Core'; compare with a plain client.autocomplete(QueryText=...) call, which also reports 'Label' - the emulator cannot distinguish the two.
4. Or replay autocomplete-validation-rejected#task#1.
