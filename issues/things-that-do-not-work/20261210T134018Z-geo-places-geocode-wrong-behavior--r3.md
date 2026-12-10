Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.geoplaces#PlacesService
Issue-Commit: e820faef5d2a09202f966768a9707d0d62656018

# ParsedQuery indices are measured against the trimmed QueryText, not the query the caller sent

_Filed: 2026-12-10T13:40:18Z_
_Operation: Geocode | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `e820faef5d2a09202f966768a9707d0d62656018`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Geocode trims `QueryText` before tokenizing it, then reports `ParsedQuery`'s `StartIndex`/`EndIndex` from the tokens of that TRIMMED string. For any `QueryText` the model allows that carries leading whitespace (`SensitiveString`, `@length 1..200`, no pattern), every reported span is short by the number of leading whitespace characters, so the indices no longer locate the reported `Value` inside the query the caller actually sent: slicing the caller's query with the returned indices yields a different sub-string than the `Value` beside them. The service's own `locate` helper claims the opposite — it documents the span it reports as pointing at the text "AS THE CALLER TYPED IT".

## Evidence

Smithy, `com.amazonaws.geoplaces#ParsedQueryComponent`: structure doc "Parsed components in the provided QueryText.", member `StartIndex` doc "Start index of the parsed query component." (smithy_query query="shape" shape="ParsedQueryComponent").

Handler trims before tokenizing:
- services/service-com-amazonaws-geoplaces-placesservice/src/ops/geocode.rs:245 `let query_text = input.query_text.as_deref().map(str::trim);`
- services/service-com-amazonaws-geoplaces-placesservice/src/ops/geocode.rs:389 `let query = crate::state::QueryTokens::new(query_text.unwrap_or_default());`
- geocode.rs:404 `let explanation = place.explain_match(candidate.score, &query, &components);` and geocode.rs:511-516 copies `start_index`/`end_index` straight into `ParsedQueryComponent`.

The indices come from the trimmed string's own token offsets:
- services/service-com-amazonaws-geoplaces-placesservice/src/state.rs:873-878 `Some(Located { score, start_index: first.start as i32, end_index: last.end as i32, value: query.text[first.byte_start..last.byte_end].to_string(), })`

And the crate asserts the span points into the caller's text:
- state.rs:836-839 "/// Locate a place's own text ... inside a tokenized query: the best consecutive run of query tokens that answers it word for word, scored as the mean [`affinity`] over those words, and reported with the span and the text AS THE CALLER TYPED IT."

Test coverage: tests/all/result_item_composition.rs:377-393 pins the rule ("with the indices it occupies in the query, the text as the caller typed it") but every row's query has no leading whitespace (`("leading-locality", "Seattle", "Locality", 0, 7, "Seattle")`), so the trimmed-offset case is unpinned.

## Steps to Reproduce

1. POST /v2/geocode with body {"QueryText": "  Seattle", "MaxResults": 100} (two leading spaces).
2. Read ResultItems[].ParsedQuery.Address.Locality[0].
3. Observe StartIndex=0, EndIndex=7, Value="Seattle" — the span of the TRIMMED query.
4. Slice the QueryText the request sent with those indices: "  Seattle"[0..7] == "  Seatt", which is not the reported Value; the span that actually holds "Seattle" in the provided QueryText is 2..9.
