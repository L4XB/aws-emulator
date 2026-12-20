Issue-Severity: HIGH
Issue-Gap-Class: pagination
Issue-Finder-Service: com.amazonaws.agentregistry#AgentRegistry
Issue-Commit: 3748a7f63ec590a106581a6a6accecd47e416447

# A SEMANTIC search truncates its documented 20-result total to one page of maxResults and withholds nextToken

_Filed: 2026-12-17T21:27:48Z_
_Operation: SearchDiscoverableRegistryRecords | Class: pagination_

> _Note: this issue was identified against the code base at commit `3748a7f63ec590a106581a6a6accecd47e416447`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

SearchDiscoverableRegistryRecords is @paginated (inputToken/outputToken = nextToken, pageSize = maxResults) and the operation's own doc gives HYBRID and SEMANTIC the SAME result total — "at most 20 results" — "across all pages". The handler honours that as a multi-page total for KEYWORD (1000) and for HYBRID (20), but for SEMANTIC it collapses the total to the requested page size: `Self::Semantic => TOTAL_RESULTS_SEMANTIC.min(max_results)`. The ranked set is truncated to that number, so `served == matched` always holds on the first page and no `nextToken` is ever minted.

Consequence: a SEMANTIC search over a registry holding more discoverable records than one page (e.g. the default `maxResults` of 10, or any value below 20) answers with maxResults records and NO pagination token, so results 11..20 of a result set the operation documents as having up to 20 members are reachable through no page of the search at all. The identical request with `searchType=HYBRID` — which the model gives the identical total — pages through to 20. The handler's own justification for withholding the token ("the answer already carries 'the maximum number of results for its search type'") is false for every maxResults below 20: the answer carries maxResults results, and the maximum for SEMANTIC is 20.

## Evidence

MODEL — operation doc (smithy_query query="doc" shape="SearchDiscoverableRegistryRecords"): "Returns at most 1000 results across all pages when <code>searchType</code> is <code>KEYWORD</code>, and at most 20 results when it is <code>HYBRID</code> or <code>SEMANTIC</code>. To retrieve more records, refine the query or filters, or use <code>ListDiscoverableRegistryRecords</code> to list every record."

MODEL — SearchDiscoverableRegistryRecordsResponse$nextToken: "This field is absent when there are no more results, or when the search has returned the maximum number of results for its search type." MODEL — request$maxResults: "The maximum number of results to return in one page." (and the operation's @paginated carries `pageSize: maxResults`).

HANDLER — services/service-com-amazonaws-agentregistry-agentregistry/src/ops/search_discoverable_registry_records.rs:458-464:
```
    fn total_results(self, max_results: usize) -> usize {
        match self {
            Self::Keyword => TOTAL_RESULTS_KEYWORD,
            Self::Hybrid => TOTAL_RESULTS_SEMANTIC,
            Self::Semantic => TOTAL_RESULTS_SEMANTIC.min(max_results),
        }
    }
```
with :333 `ranked.truncate(search_type.total_results(max_results));` and :347-348 `let next_token = (served < matched).then(|| search_page::token(&token_key, &page, served, &fingerprint));` — so for SEMANTIC `matched` can never exceed the page just served and the token is always withheld.

HANDLER COMMENT the code breaks — same file :401-405: "`SEMANTIC` ... — one ranking of the whole registry, cut at the page size, so there is no further page to walk to: the answer already carries \"the maximum number of results for its search type\"." The answer carries `max_results`, not the 20 the same file names as that maximum (:375-376 `const TOTAL_RESULTS_SEMANTIC: usize = 20;`, documented :369-374 as "How many results ONE search answers with across every page of it, by ranking method").

REPO SELF-CONTRADICTION — services/service-com-amazonaws-agentregistry-agentregistry/tests/all/discovery_read_path.rs:2552-2553 declares the total for BOTH ranked methods across pages:
```
/// The total a `HYBRID`- or `SEMANTIC`-ranked search answers with across all its pages.
const TOTAL_RESULTS_RANKED: usize = 20;
```
and :2670-2676 walks exactly that for HYBRID ("answers with \"at most 20 results\" between all of its pages ... each walked at a page that divides the total, one that does not and one at the method's own documented maximum" — page sizes 1, 7, 20 at :2696). But :2762-2791 pins the opposite for SEMANTIC over the same 12-record BULK_REGISTRY:
```
        ("more records than the page", BULK_REGISTRY, 5, 5),
        ("one record per page", BULK_REGISTRY, 1, 1),
...
        assert!(
            response["nextToken"].is_null(),
            "case {case:?}: a similarity ranking is served in one page, got {response}"
```
so the crate asserts a 20-result multi-page total for HYBRID and a 5- (or 1-) result single-page total for SEMANTIC, from one documented sentence that names them together.

## Steps to Reproduce

1. Seed a registry holding more than 10 APPROVED (discoverable) records — the suite's BULK_REGISTRY (`bulkreg00001`, 12 records) does.
2. POST /discoverable-records-search with {"searchQuery":"bulk","registryIds":["bulkreg00001"],"searchType":"SEMANTIC","maxResults":5}.
3. Observe 200 with 5 records in registryRecords and NO nextToken, although the operation documents up to 20 results across all pages for SEMANTIC and nextToken is documented absent only when there are no more results or the type's maximum (20) was returned.
4. Repeat the identical request with "searchType":"HYBRID" — the same documented 20-result total — and observe 5 records WITH a nextToken that walks on to the registry's 12 records.
5. Repeat the SEMANTIC request omitting maxResults (the modelled @default of 10) to see the same truncation at 10 with no token.
