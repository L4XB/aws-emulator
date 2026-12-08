Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Commit: f47883c217b0dd95325d9fd7d0e176ab7303caca

# The absent-SortBy default is decided twice in ListEntities: once through state::sort_attribute, once hand-written for EntityTypeSort

_Filed: 2026-12-08T16:15:31Z_
_Operation: ListEntities | Class: maintainability_

> _Note: this issue was identified against the code base at commit `f47883c217b0dd95325d9fd7d0e176ab7303caca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The crate single-homes the `Sort$SortBy` decision — "an absent member takes the first attribute this list publishes" — in `crate::state::sort_attribute`, whose module doc states it is made "in one place". `ListEntities` honours that for the generic `Sort` member (it calls `sort_attribute(&sort_attributes, sort.sort_by)`), but ten lines further down the SAME handler re-implements the identical defaulting rule by hand for the per-type `EntityTypeSort` member: `type_sort_by.unwrap_or(crate::state::ENTITY_SORT_BY[0])`.

Both copies answer the same question for the same page of the same operation, and today they agree: `entity_sort_attributes(entity_type)` begins with `ENTITY_SORT_BY`, so `sort_attribute`'s `published.first()` and the hand-written `ENTITY_SORT_BY[0]` are both `LastModifiedDate`. That is precisely the drift surface: a change to how the default attribute is chosen in `sort_attribute` (for instance, defaulting to the first attribute of the LISTED TYPE's own published set) silently leaves the `EntityTypeSort` path ordering pages by the old attribute, and nothing in the crate ties the two together. The sibling direction default on the same lines does go through the shared helper (`sorts_descending(... unwrap_or(DEFAULT_SORT_ORDER))`), which shows the intended shape of this code.

No response changes: routing the `EntityTypeSort` branch through `sort_attribute` (the per-type attribute set is a superset of its own enum's values, so it can only return `Ok`) yields the same attribute for every input the model admits.

## Evidence

The rule's single home, `src/state/sort_attribute.rs:3-11`:

    //! The one `Sort$SortBy` decision every list of this service makes: the
    //! attribute a page is ordered by, defaulted and judged in one place.
    ...
    //! so a list operation asks for the attribute to order by rather than spelling the default and the refusal out again.

and `src/state/sort_attribute.rs:40-47`:

    pub fn sort_attribute(
        published: &[&str],
        asked: Option<String>,
    ) -> Result<String, ValidationException> {
        let sort_by = match asked {
            Some(asked) => asked,
            None => published.first().copied().unwrap_or_default().to_string(),
        };

Copy 1 — the generic member, `src/ops/list_entities.rs:301-310` (comment and call):

    // and the attribute is then the one `Sort$SortBy` decision
    // `crate::state::sort_attribute` makes for every list of this service:
    // an absent member takes the first attribute this list publishes, one
    // outside them is refused.
    let sort = input.sort.unwrap_or_default();
    let sort_attributes = crate::state::entity_sort_attributes(&input.entity_type);
    let sort_by = match crate::state::sort_attribute(&sort_attributes, sort.sort_by) {

Copy 2 — the per-type member, same file, `src/ops/list_entities.rs:338-345`:

            orders.push(PageOrder {
                by: type_sort_by
                    .unwrap_or(crate::state::ENTITY_SORT_BY[0])
                    .to_string(),
                descending: crate::state::sorts_descending(
                    type_sort_order.unwrap_or(crate::state::DEFAULT_SORT_ORDER),
                ),
            });

The two sets cannot disagree today, from `src/state.rs:1882-1886`:

    pub fn entity_sort_attributes(entity_type: &str) -> Vec<&'static str> {
        let mut attributes = ENTITY_SORT_BY.to_vec();
        attributes.extend(entity_type_sort_fields(entity_type));
        attributes
    }

Existing tests that cover both copies and must stay unchanged: `tests/all/one_sort_by_decision.rs` (the generic `Sort$SortBy` default and refusal, driven through `ListChangeSets` and `ListEntities`), `tests/all/sort_order_direction.rs:256-262` and `:333-352` (an `EntityTypeSort` carrying `SortOrder` with no `SortBy`, which is exactly the hand-written default), `tests/all/entity_type_projections.rs:700-770` (per-type `EntityTypeSort` ordering) and `tests/all/model_declared_sort_attributes.rs`.

## Steps to Reproduce

1. Read `src/state/sort_attribute.rs`: its module doc states the `Sort$SortBy` attribute is "defaulted and judged in one place", and `sort_attribute` implements the default as `published.first()`.
2. Read `src/ops/list_entities.rs:305-310`: the generic `Sort` member goes through that helper.
3. Read `src/ops/list_entities.rs:338-341` in the same handler: the `EntityTypeSort` member's absent `SortBy` is defaulted by a second, hand-written copy of the same rule (`unwrap_or(crate::state::ENTITY_SORT_BY[0])`), never reaching the helper.
4. Change the default inside `sort_attribute` (for example to the last published attribute) and run the suite: `tests/all/one_sort_by_decision.rs` reacts, while the `EntityTypeSort` cases in `tests/all/sort_order_direction.rs` keep ordering by `LastModifiedDate` — the two copies have drifted with no compiler or test link between them.
