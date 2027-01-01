Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.personalizeruntime#AmazonPersonalizeRuntime
Issue-Commit: e85739eb88a31d5b7deee444b02111c17bda8164

# key_clauses collects the promotion's map clauses after metadataColumns, though its own rule is "the order the input declares the members"

_Filed: 2027-01-01T18:05:03Z_
_Operation: GetRecommendations | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `e85739eb88a31d5b7deee444b02111c17bda8164`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`GetRecommendations` measures the map-entry constraints the request boundary does not measure itself (a map's KEY, and the entry COUNT of every `filterValues` map, which carries `skip_validation`) in `key_clauses`, and answers them in ONE validation envelope whose clauses are rendered in the order they were collected. The function's own documentation states the rule that order follows: "in the order the input declares the members".

The code under that sentence does not follow it. `key_clauses` emits the `metadataColumns` clause BEFORE the clauses of the `promotions` entry's own `filterValues`, while the operation input declares `promotions` before `metadataColumns` — both in the model and in this crate's own generated input struct. So for a request that breaks a rule on both maps (a `metadataColumns` key past its key shape's 256-character maximum, which the boundary walk never measures, plus a promotion `filterValues` map carrying more than 25 entries), the refusal lists the two counted validation errors in the reverse of the order the rule names, and the same handler therefore reports one request's two map faults in an order its own stated rule contradicts.

The clause order is observable: this crate states that a request breaking the rule on two of its maps is "two counted validation errors in one message, in the order the clauses were collected". Either the collection order or the stated rule is wrong; as written the two disagree.

## Evidence

The rule, stated directly above the function — `services/service-com-amazonaws-personalizeruntime-amazonpersonalizeruntime/src/ops/get_recommendations.rs:647-658`:
```
/// Every clause the ENTRIES of this request's maps earn, in the order the input declares the
/// members.
///
/// This operation takes four maps: its own `context`, `filterValues` and `metadataColumns`,
/// and the `filterValues` of each entry of its `promotions` list — which is named by the path
/// that entry's own members are named by ([`promotion_member_path`]), ...
```

The code under it, which puts `metadataColumns` in the vector and only THEN extends it with the promotion's clauses — `src/ops/get_recommendations.rs:659-689`:
```
fn key_clauses(input: &GetRecommendationsInput) -> Vec<Option<String>> {
    let mut clauses = vec![
        registry::map_key_clause(registry::CONTEXT_PATH, input.context.as_ref()),
        registry::filter_values_count_clause(
            registry::FILTER_VALUES_PATH,
            input.filter_values.as_ref(),
        ),
        registry::map_key_clause(registry::FILTER_VALUES_PATH, input.filter_values.as_ref()),
        registry::map_key_clause(
            registry::METADATA_COLUMNS_PATH,
            input.metadata_columns.as_ref(),
        ),
    ];
    clauses.extend(
        input
            .promotions
            .iter()
            .flatten()
            .enumerate()
            .flat_map(|(position, promotion)| {
```

The order the input actually declares those members — `src/ops/types/get_recommendations_types.rs:29-40` (generated from the model; `smithy_query(query="operation",operation="GetRecommendations")` lists the same order: `… recommenderArn, promotions, metadataColumns`):
```
pub struct GetRecommendationsInput {
    pub campaign_arn: Option<String>,
    pub item_id: Option<String>,
    pub user_id: Option<String>,
    pub num_results: i32,
    pub context: Option<std::collections::HashMap<String, String>>,
    pub filter_arn: Option<String>,
    pub filter_values: Option<std::collections::HashMap<String, String>>,
    pub recommender_arn: Option<String>,
    pub promotions: Option<Vec<Promotion>>,
    pub metadata_columns: Option<std::collections::HashMap<String, Vec<String>>>,
}
```

That the collected order is what a caller reads back — `src/state/boundary.rs:355-365`:
```
/// The whole refusal over the clauses a request's maps earned, in AWS's envelope, and `None`
/// when none of them earned one.
///
/// The envelope and its count are the shared renderer's, so a refusal stated here reads
/// exactly as one the boundary itself states: a request breaking the rule on two of its maps
/// is two counted validation errors in one message, in the order the clauses were collected.
```

That the `metadataColumns` key clause is reachable at all (its key shape declares a `@length` the boundary walk never measures) — `src/state/boundary.rs:239-247` and `src/state/boundary.rs:39-45`:
```
    MapMember {
        name: super::METADATA_COLUMNS_PATH,
        key: KeyShape {
            min_length: 0,
            max_length: 256,
            pattern: None,
        },
```
```
//! The centralized constraint walk at the request boundary reports a map VALUE's violation at
//! the entry's KEY and with the one requirement that value broke, and it never measures a KEY
//! at all
```

Test coverage: `tests/all/map_entry_constraint_refusals.rs` and `tests/all/map_key_entry` rows exercise one offending map per request, and `src/state/boundary.rs:443-522` (`a_key_outside_its_shapes_constraints_is_refused_at_the_map_member`) pins only single-map rows — no test in the crate pins the relative order of the `metadataColumns` clause and a promotion's clause, so nothing states a reason for the current order.

## Steps to Reproduce

1. Read `src/ops/get_recommendations.rs:647-649`: the clauses of this request's maps are collected "in the order the input declares the members".
2. Read `src/ops/types/get_recommendations_types.rs:29-40` (and the model): the input declares `promotions` (9th) before `metadataColumns` (10th).
3. Read `src/ops/get_recommendations.rs:659-689`: the vector is built with the `metadataColumns` key clause as its fourth element, and the promotion's `filterValues` count/key clauses are appended after it.
4. Register an ACTIVE campaign and an ACTIVE filter, then POST `/recommendations` with `metadataColumns` keyed by a 257-character dataset-type key AND a `promotions` entry (valid `name`, `percentPromotedItems`, `filterArn`) whose `filterValues` carries 26 entries.
5. Observe the 400 envelope: `2 validation error(s) detected: ` followed by the `Value at 'metadataColumns' …` clause first and the `Value at 'promotions.1.member.filterValues' …` clause second — the reverse of the member order the function's own rule names.
