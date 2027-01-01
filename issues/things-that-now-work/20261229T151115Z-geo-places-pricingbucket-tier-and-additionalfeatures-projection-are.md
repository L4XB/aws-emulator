Issue-Source: trace-sweep-divergence
Issue-Trace: autocomplete-query-text-length-bounds-rejected
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: autocomplete-query-text-length-bounds-rejected get-place-intended-use-values reverse-geocode-additional-features-count-bounds suggest-additional-features-count-bounds
Issue-Shape-Id: com.amazonaws.geoplaces#PlacesService
Issue-Key: geo-places|GetPlace|2xx->2xx|$headers.x-amz-geo-pricing-bucket
Issue-Key: geo-places|ReverseGeocode|2xx->2xx|$.ResultItems[*].AccessPoints
Issue-Key: geo-places|ReverseGeocode|2xx->2xx|$.ResultItems[*].Intersections
Issue-Key: geo-places|ReverseGeocode|2xx->2xx|$.ResultItems[*].TimeZone
Issue-Key: geo-places|ReverseGeocode|2xx->2xx|$headers.x-amz-geo-pricing-bucket
Issue-Key: geo-places|Suggest|2xx->2xx|$.ResultItems[*]
Issue-Key: geo-places|Suggest|2xx->2xx|$headers.x-amz-geo-pricing-bucket
Issue-Related: 20261229T151115Z-geo-places-catalog-answers-empty-or-truncated-resultitems.md
Issue-Finder-Service: com.amazonaws.geoplaces#PlacesService
Issue-Trace-Services: com.amazonaws.geoplaces#PlacesService
Issue-Commit: 43999cde755369b017dd94f6ad4a5e65e6d92fc3

# geo-places PricingBucket tier and AdditionalFeatures projection are wrong

> _Note: this issue was identified against the code base at commit `43999cde755369b017dd94f6ad4a5e65e6d92fc3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Autocomplete

## Description
Four causes around the x-amz-geo-pricing-bucket header and the AdditionalFeatures a request asks for. Every geo-places response declares PricingBucket as @required and binds it to the x-amz-geo-pricing-bucket header, and the emulator resolves it from a flat per-operation table, so the tier it announces is wrong for a whole operation at a time and never reflects the features a request paid for. All four must be closed.

=== Cause 1 of 4: Autocomplete announces the Core tier instead of Label ===
AWS: Smithy — AutocompleteResponse$PricingBucket (String, @required, @httpHeader x-amz-geo-pricing-bucket); the model enumerates no values, so the tier token is recorded behavior only: Autocomplete requests are charged in the type-ahead tier and the header reads 'Label'.
Emulator: the header reads 'Core' for every Autocomplete response, because PRICED_OPERATIONS maps Autocomplete to PRICING_BUCKET_CORE.
Why: a client that reads the header to attribute spend (or a cost dashboard built on it) books every autocomplete call into the wrong tier.
Fix: the service's pricing-tier table in its state — PRICED_OPERATIONS in state.rs:4286-4294, read by ComAmazonawsGeoplacesPlacesserviceState::pricing_bucket (state.rs:3923-3937).
Traces: autocomplete-query-text-length-bounds-rejected#task#1.

=== Cause 2 of 4: IntendedUse Storage announces 'Storage' instead of 'Stored' ===
AWS: Smithy — GetPlaceResponse$PricingBucket (@required, @httpHeader) with GetPlaceRequest$IntendedUse; the docs say a request that persists results "will be charged at a higher rate", and the recorded token for that higher tier is 'Stored'.
Emulator: the header reads 'Storage' — the emulator reuses the IntendedUse enum VALUE ('Storage') as the tier token (PRICING_BUCKET_STORAGE in state.rs:114, keyed as "<operation>/Storage" in pricing_bucket).
Why: the storage tier is announced under a token AWS never emits, so spend attribution for stored-results requests is wrong and any allow-list of tier values rejects it.
Fix: the pricing-tier constant/table in the service's state — the storage tier token must be the one AWS reports, independent of the IntendedUse enum value that selects it.
Traces: get-place-intended-use-values#task#3.

=== Cause 3 of 4: ReverseGeocode ignores AdditionalFeatures and keeps the base tier ===
AWS: Smithy — ReverseGeocodeRequest$AdditionalFeatures (ReverseGeocodeAdditionalFeatureList, 1..3) selects extra result members, and ReverseGeocodeResultItem carries $AccessPoints, $TimeZone and $Intersections. Recorded: a request that asks for those features is answered with them populated — AccessPoints with a Position, TimeZone with Name/Offset/OffsetSeconds, Intersections with the crossing places' PlaceId, Title, Address.Intersection, Position and Distance — and is charged in the higher 'Advanced' tier, so x-amz-geo-pricing-bucket reads 'Advanced'.
Emulator: the result item carries none of AccessPoints, TimeZone or Intersections, and the header reads 'Core' — AdditionalFeatures neither drives the projection nor the tier.
Why: a client that requests time zones, access points or intersections receives a response silently missing them (no error, no indication), and the call is attributed to the base tier.
Fix: ReverseGeocode's handler (ops/reverse_geocode.rs) — projecting the requested AdditionalFeatures onto each result item — plus the pricing-tier resolution in state.rs, which must take the requested features into account instead of keying on the operation alone.
Traces: reverse-geocode-additional-features-count-bounds#task#1.

=== Cause 4 of 4: Suggest ignores AdditionalFeatures and announces the wrong tier ===
AWS: Smithy — SuggestRequest$AdditionalFeatures (SuggestAdditionalFeatureList, 1..5); SuggestResultItem$Place carries $AccessPoints, $TimeZone, $Phonemes and $Contacts behind them. Recorded: a suggestion for a POI with those features requested comes back with the full Place (PlaceId, PlaceType, full Address, Position, Distance, Categories, AccessPoints, TimeZone, Phonemes) and the pricing-bucket header the fixture pins for a feature-bearing Suggest call, which is not the flat per-operation token.
Emulator: ResultItems[0] is absent entirely and the header carries the flat per-operation tier from PRICED_OPERATIONS ('Label'), so neither the feature projection nor the tier matches.
Why: a client asking for phonemes/time zones/access points on suggestions gets neither the data nor the right cost attribution.
Fix: Suggest's handler (ops/suggest.rs) — the AdditionalFeatures projection onto SuggestResultItem$Place — plus the same pricing-tier resolution in state.rs. (The empty ResultItems half of this step shares the catalog root cause filed in the companion catalog-coverage issue; the feature projection and the tier are this issue's.)
Traces: suggest-additional-features-count-bounds#task#1.

No open geo-places issue mentions PricingBucket or AdditionalFeatures: 20261223T213330Z-geo-places-autocomplete-wrong-behavior--r3.md is about AutocompleteResultItem$Language, 20261228T192212Z-geo-places-searchtext-omits-maxresults-from-the-queryid-mutual-exclusion.md about a SearchText refusal, and 20261229T143526Z-geo-places-data-plane-searchnearby-filters-suggest-and.md about catalog coverage.

## Evidence
Cause 1 — expected header x-amz-geo-pricing-bucket 'Label'; actual 'Core' (autocomplete-query-text-length-bounds-rejected#task#1, HTTP 200 both; the same header mismatch rides along on autocomplete-bias-position-entry-count#task#1 and siblings).
Cause 2 — expected 'Stored'; actual 'Storage' (get-place-intended-use-values#task#3, HTTP 200 both).
Cause 3 — expected ResultItems[0].AccessPoints [{Position: [-104.99025, 39.73924]}], ResultItems[0].TimeZone {Name 'America/Denver', Offset '-07:00', OffsetSeconds -25200}, ResultItems[0].Intersections [two crossing places with PlaceId, Title, Address.Intersection, Position, Distance] and header 'Advanced'; actual all three members None and header 'Core' (HTTP 200 both).
Cause 4 — expected ResultItems[0] a full 'Place' suggestion (Amtrak-Denver Union Station: PlaceId, PlaceType 'PointOfInterest', full Address, Position, Distance, Categories, AccessPoints, TimeZone, Phonemes) and the pinned x-amz-geo-pricing-bucket value; actual ResultItems[0] None and the flat per-operation header value (HTTP 200 both).
Supporting source: services/service-com-amazonaws-geoplaces-placesservice/src/state.rs:4280-4294 (PRICED_OPERATIONS maps six operations to 'Core' and Suggest to 'Label'), :3913-3937 (pricing_bucket keys only on operation name and the "<operation>/Storage" variant), :105-114 (the three tier constants); handlers call it as a one-liner, e.g. ops/autocomplete.rs:321, and the AdditionalFeatures member is documented there as having no effect (ops/autocomplete.rs:15-17).

## Steps to Reproduce
1. Boot the emulator and point a geo-places client at it.
2. Cause 1: client.autocomplete(QueryText="Spok") and read the x-amz-geo-pricing-bucket response header -> observe 'Core' instead of 'Label'.
3. Cause 2: client.get_place(PlaceId=<a handle from any search>, IntendedUse="Storage") and read the header -> observe 'Storage' instead of 'Stored'.
4. Cause 3: client.reverse_geocode(QueryPosition=[-104.99007,39.73924], AdditionalFeatures=["TimeZone","Access","Intersections"]) -> observe no TimeZone/AccessPoints/Intersections on the result item and header 'Core' instead of 'Advanced'.
5. Cause 4: client.suggest(QueryText="Amtrak", AdditionalFeatures=[...]) -> observe no result items and the flat per-operation header value.
6. Or replay the fixture steps in Issue-Trace/Issue-Step and trace_ids.
