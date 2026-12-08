Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Commit: 4ee12a5c9d42073e7c18d33cdcb4b4f4d236ed4e

# Suggest mints a QueryId longer than the modeled 500-character ceiling, which SearchText (and the crate's own decoder) then refuses

_Filed: 2026-12-08T21:24:42Z_
_Operation: Suggest | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `4ee12a5c9d42073e7c18d33cdcb4b4f4d236ed4e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`Suggest` mints the `QueryId` of every `Query` result item by hex-encoding a payload that now carries the whole retained query context (`IncludeCountries`, `BiasPosition`, `BoundingBox`, `Circle`, `PoliticalView`, `Language`). `encode_query_id` applies no bound to the result, and hex doubles the payload length, so for request shapes the model explicitly allows the minted id exceeds the 500-character ceiling the model declares on BOTH ends of the round trip:

* `SuggestQueryResult$QueryId` is modeled `@length 0..500` — the response member Suggest writes the id into;
* `SearchTextRequest$QueryId` is modeled `@length 1..500` — the member the id must be handed back on.

Arithmetic of the minted id (query_id.rs:258-263): payload = `"SuggestQuery"` (12) + separator (1) + query type (8 for `Category`) + separator (1) + term (11 for `Coffee Shop`) + separator (1) + entries, and the entries for N alpha-3 country codes are `"IncludeCountries="` (17) + 3N + (N-1) separators = 16 + 4N. The id is the hex of that, i.e. 2*(50 + 4N) = 100 + 8N characters. It passes 500 at N = 51 and reaches 900 characters at N = 100 — and `CountryCodeList` is modeled `@length 1..100`, so a 100-code `Filter.IncludeCountries` is a request the framework accepts.

Two consequences, both inside this crate:

1. The documented follow-up flow breaks. `SuggestQueryResult$QueryId`: "QueryId can be used to complete a follow up query through the SearchText API." Handing the minted id back to `POST /v2/search-text` is refused HTTP 400 `ValidationException` on `QueryId`'s modeled `@length` before any handler runs, so the id Suggest just issued can never be used.
2. The crate contradicts itself. `decode_query_id` refuses an id longer than 500 characters, on the stated ground that such an id "is not one this service minted" — but this service DOES mint one. The encoder and the decoder of the same token disagree about what this service can issue.

This is not a request to drop the retained context that issue `20261203T220543Z-geo-places-suggest-parameter-ignored` introduced: the retained shaping must still travel inside the id. The defect is that the minted id is not held to the one ceiling the model declares for it and the crate's own decoder enforces.

## Evidence

Model — `smithy_query(query="shape", shape="SuggestQueryResult")`, member `QueryId`: `"length": {"min": 0, "max": 500}`, doc: "QueryId can be used to complete a follow up query through the SearchText API. The QueryId retains context from the original Suggest request such as filters, political view and language."

Model — `smithy_query(query="operation", operation="SearchText")`, input member `QueryId`: `{"target": "SensitiveString", "length": {"min": 1, "max": 500}, "sensitive": true}`.

Model — `smithy_query(query="shape", shape="CountryCodeList")`: `{"type": "list", "length": {"min": 1, "max": 100}, "uniqueItems": true, ...}` — so a 100-code `Filter.IncludeCountries` is an allowed input.

The unbounded encoder — services/service-com-amazonaws-geoplaces-placesservice/src/state/query_id.rs:258-263:
```
pub fn encode_query_id(query_type: &str, term: &str, context: &QueryContext) -> String {
    hex::encode(format!(
        "{QUERY_ID_KIND}{TOKEN_SEPARATOR}{query_type}{TOKEN_SEPARATOR}{term}{TOKEN_SEPARATOR}{}",
        context.entries().join(&CONTEXT_SEPARATOR.to_string())
    ))
}
```
and the entry it writes for the country filter, query_id.rs:115-117:
```
        if let Some(countries) = non_empty(self.include_countries.as_deref()) {
            entries.push(entry(RETAINED_INCLUDE_COUNTRIES, &joined(countries)));
        }
```

The crate's own rule the encoder breaks — query_id.rs:61-65 and 272-275:
```
/// The characters a `QueryId` may carry (`SearchTextRequest$QueryId`,
/// `len 1..500`): an id longer than a request may send is not one this service
/// minted, and the ceiling bounds the decoding work one id can ask for before any
/// of it is done.
const QUERY_ID_MAX: usize = 500;
...
pub fn decode_query_id(query_id: &str) -> Option<SuggestedQuery> {
    if query_id.len() > QUERY_ID_MAX {
        return None;
    }
```

The mint site — services/service-com-amazonaws-geoplaces-placesservice/src/ops/suggest.rs:414-422:
```
            result_items.push(SuggestResultItem {
                suggest_result_item_type: crate::state::SUGGEST_ITEM_QUERY.to_string(),
                query: Some(SuggestQueryResult {
                    query_id: Some(crate::state::encode_query_id(
                        term.query_type,
                        &term.term,
                        &retained,
                    )),
```
with `retained.include_countries` taken straight from the request, suggest.rs:349-353:
```
        let retained = crate::state::QueryContext {
            include_countries: crate::state::non_empty(
                filter.and_then(|filter| filter.include_countries.as_deref()),
            )
            .map(<[String]>::to_vec),
```

Test coverage: the input side of the ceiling is pinned — tests/all/suggest_query_id_retained_context.rs:733-734 `/// The published ceiling of `SearchTextRequest$QueryId` (`len 1..500`).` / `const QUERY_ID_MAX: usize = 500;` and :918-929 "An id longer than a `QueryId` may be (`SearchTextRequest$QueryId`, `len 1..500`) is refused on that published bound" asserting `"'QueryId' must have a length of at most 500"`. No test mints an id with more than three retained country codes (the rows at :126-142 use `["FRA"]`, `["US"]`, `["FRA", "USA"]`), so nothing pins or justifies the oversized mint.

## Steps to Reproduce

1. POST /v2/suggest with {"QueryText": "coffee shop", "Filter": {"IncludeCountries": [<100 distinct alpha-3 ISO 3166-1 codes, including "USA" and "FRA" so the catalog still matches>]}} — the body is accepted (`CountryCodeList` is modeled `@length 1..100`).
2. Take the `QueryId` off a `Query` result item of the response (the query "coffee shop" yields one, as tests/all/suggest_query_id_retained_context.rs:44 relies on). Measure its length: it is ~900 characters, against the `@length 0..500` the model declares on `SuggestQueryResult$QueryId`.
3. POST /v2/search-text with {"QueryId": "<that id>"} — observe HTTP 400 ValidationException naming `QueryId` with "'QueryId' must have a length of at most 500" instead of the resumed query's results, so the id Suggest just handed out cannot complete the follow-up query the model documents it for.
4. Repeat with 50 codes instead of 100: the id is 500 characters and resumes normally, which locates the break exactly at the ceiling (id length = 100 + 8 * number_of_alpha3_codes).
