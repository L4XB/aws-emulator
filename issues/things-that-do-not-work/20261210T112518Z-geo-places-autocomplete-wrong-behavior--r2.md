Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.geoplaces#PlacesService
Issue-Commit: f9ad0adae5352f127acf1110513b3cbdf9e6eb56

# Filter.IncludeCountries is matched against the default attribution, not the attribution the political view serves

_Filed: 2026-12-10T11:25:18Z_
_Operation: Autocomplete | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `f9ad0adae5352f127acf1110513b3cbdf9e6eb56`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every handler that declares `Filter.IncludeCountries` (Autocomplete, Geocode, SearchNearby, SearchText, Suggest) evaluates the country filter through `PlaceRecord::in_countries`, which reads ONLY the record's default-attribution address (`self.address`). The political view is resolved AFTER the filter has already run, and the `Address` the response then reports is taken from the view-attributed record (`place.address_modeled_in(view, ..)` -> `address_in(view)` -> the `PoliticalAttribution`'s own `AddressRecord`, whose `country_code2`/`country_code3`/`country_name` differ).

So for a place the seeded catalog reattributes (Crimea / Simferopol, default `UA`/`UKR`, attribution `RUS` -> `RU`/`RUS`):

* `IncludeCountries: ["UKR"]` + `PoliticalView: "RUS"` KEEPS the place (its default address is UKR) and then reports `Address.Country.Code3 = "RUS"` — a result that is not in any country the filter named.
* `IncludeCountries: ["RUS"]` + `PoliticalView: "RUS"` DROPS the place, even though, had it been returned, the response would have reported it as being in RUS.

The crate already states this exact rule for itself one layer down, in the search index, and already owns the helper (`PlaceRecord::address_in(view)`) that the filter path does not call.

## Evidence

The model states the filter's contract: `SearchTextFilter$IncludeCountries` / `AutocompleteFilter$IncludeCountries` — "A list of countries that all results must be in. Countries are represented by either their alpha-2 or alpha-3 character codes." (`smithy_query(query="shape",shape="SearchTextFilter,AutocompleteFilter")`).

The crate states the same rule about itself, as the reason the index deliberately omits the view attribution — services/service-com-amazonaws-geoplaces-placesservice/src/state.rs:2563-2566:

    /// A political view's alternative attribution is NOT indexed: a result is reported
    /// under the attribution the request's view selects, and a query answered with an
    /// attribution it did not ask for would name a country the response then
    /// contradicts.

The filter side ignores the view — services/service-com-amazonaws-geoplaces-placesservice/src/state.rs:2360-2365:

    pub fn in_countries(&self, codes: &[String]) -> bool {
        codes.iter().any(|code| {
            code.eq_ignore_ascii_case(&self.address.country_code2)
                || code.eq_ignore_ascii_case(&self.address.country_code3)

while the projection side uses the view, through a helper the filter never calls — services/service-com-amazonaws-geoplaces-placesservice/src/state.rs:1960-1963:

    pub fn address_in(&self, political_view: Option<&str>) -> &AddressRecord {
        self.attribution_in(political_view)
            .map_or(&self.address, |attribution| &attribution.address)

Order inside the handler, with the filter running before the view is even resolved — services/service-com-amazonaws-geoplaces-placesservice/src/ops/autocomplete.rs:279 `candidates.retain(|candidate| state.places[candidate.index].in_countries(countries));` vs services/service-com-amazonaws-geoplaces-placesservice/src/ops/autocomplete.rs:313 `let political_view = match crate::state::resolve_political_view(` and :355 `place.address_modeled_in(view, language, ...)`. The same two-sided split is at geocode.rs:285/:340/:415, search_nearby.rs:240/:337, search_text.rs:429/:523/:550, suggest.rs:293/:322/:374.

The seed proves the two attributions carry different countries — services/service-com-amazonaws-geoplaces-placesservice/src/state/seed.rs:138-141: `let crimea_russia = AddressRecord { country_code2: "RU".to_string(), country_code3: "RUS".to_string(), country_name: "Россия".to_string(), ...` over `crimea_ukraine` (`country_code2: "UA"`, `country_code3: "UKR"`, state.rs seed.rs:96-99).

Test coverage: the country-filter table in tests/all/catalog_coverage_and_position_resolution.rs:247-299 (`a_country_filter_selects_the_homonym_in_that_country`) exercises no political view at all, and tests/all/address_translations.rs:500-508 (`request`) sends `PoliticalView` with no `Filter`, so no existing test pins the current behaviour — the combination is untested.

## Steps to Reproduce

1. POST /v2/geocode with body {"QueryText": "Simferopol", "MaxResults": 100, "PoliticalView": "RUS", "Filter": {"IncludeCountries": ["UKR"]}}
2. Observe a result item is returned whose `Address.Country.Code3` is "RUS" — a country the request's `IncludeCountries` did not name (expected: either no item, or an item in UKR)
3. POST /v2/geocode with body {"QueryText": "Simferopol", "MaxResults": 100, "PoliticalView": "RUS", "Filter": {"IncludeCountries": ["RUS"]}}
4. Observe an empty `ResultItems`, although the place served under that view reports `Address.Country.Code3 = "RUS"`
5. Repeat against /v2/autocomplete, /v2/search-text, /v2/suggest and /v2/search-nearby — all five share `PlaceRecord::in_countries`
