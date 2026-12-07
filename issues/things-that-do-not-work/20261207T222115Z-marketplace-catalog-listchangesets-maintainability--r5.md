Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Commit: bebab751b3b3cdb2c5fc57a8d808d400cb8810ee

# Centralise the Sort$SortBy default-and-validate decision the two list handlers each spell out

_Filed: 2026-12-07T22:21:14Z_
_Operation: ListChangeSets | Class: maintainability_

> _Note: this issue was identified against the code base at commit `bebab751b3b3cdb2c5fc57a8d808d400cb8810ee`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate deliberately keeps every cross-operation list decision in exactly one place in `crate::state` — the page size, the page token, the sort DIRECTION and the `FilterList` rule each carry a doc sentence saying so. The one list decision left duplicated is the `Sort$SortBy` rule: "an absent SortBy takes the first attribute the list publishes, and a SortBy outside the attributes the list publishes is refused with `invalid_sort_by`". `ListChangeSets` and `ListEntities` each spell that rule out in their own handler, so the two copies can drift (one could gain a different default, a different refusal, or a check that is skipped) while `invalid_sort_by` — the shared half — keeps them looking identical. A single helper in `crate::state` taking the published attribute set and the asked-for value (returning the attribute or the modelled `ValidationException`) would make it one decision, exactly as `crate::state::page_size`, `crate::state::page_offset`, `crate::state::sorts_descending` and `crate::state::filter_predicates` already are. No response and no existing test changes: the default stays the first element of the published set and the refusal stays `crate::state::invalid_sort_by`.

## Evidence

Copy 1 — services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/ops/list_change_sets.rs:224-233:
```
        let sort = input.sort.unwrap_or_default();
        let sort_by = sort
            .sort_by
            .unwrap_or_else(|| crate::state::CHANGE_SET_SORT_BY[0].to_string());
        if !crate::state::CHANGE_SET_SORT_BY.contains(&sort_by.as_str()) {
            return Err(ListChangeSetsErrorModeled::ValidationException(
                crate::state::invalid_sort_by(&sort_by),
            )
            .into());
        }
```

Copy 2 — services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/ops/list_entities.rs:297-311:
```
        let sort = input.sort.unwrap_or_default();
        let sort_by = sort
            .sort_by
            .unwrap_or_else(|| crate::state::ENTITY_SORT_BY[0].to_string());
        ...
        let sort_attributes = crate::state::entity_sort_attributes(&input.entity_type);
        if !sort_attributes.contains(&sort_by.as_str()) {
            return Err(ListEntitiesErrorModeled::ValidationException(
                crate::state::invalid_sort_by(&sort_by),
            )
            .into());
        }
```

The crate's own standard for the sibling decisions, which this one departs from — services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/state.rs:2120-2123 (`page_size`): "This is the one place that decision is made, so each paginated operation judges a page size the same way: `default` is the page its own member documents for an absent `MaxResults` and `limit` the maximum its own range declares." And state.rs:343-345 (`sorts_descending`): "This is the one place that decision is made, so each list operation turns a `SortOrder` into a direction the same way, whatever order the default happens to be." Also state.rs:422-424 (`filter_predicates`): "This is the one place a list operation turns its `FilterList` into predicates, so every list refuses the same list the same way."

Test coverage that must stay green and pins both behaviours end to end: tests/all/handler_judged_shape_members.rs:332-333 and :436-452 (every attribute each list publishes is accepted, and `[Requested sort by '…' is invalid. It should be one of '[]'.]` is the refusal for both operations), tests/all/model_declared_sort_attributes.rs:249, :282, :297 (per-type attribute sets for `ListEntities`), tests/all/entity_reads.rs:653-700 (RULE 3, the `ListEntities` sort attribute), tests/all/sort_order_direction.rs:320-329 (the default attribute of each list), tests/all/change_set_lifecycle.rs:1293-1308 (an unsupported `SortBy` on `ListChangeSets`).

## Steps to Reproduce

1. Open services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/ops/list_change_sets.rs and read lines 224-233: the handler defaults `Sort$SortBy` to `CHANGE_SET_SORT_BY[0]` and then refuses a value outside `CHANGE_SET_SORT_BY` with `crate::state::invalid_sort_by`.
2. Open services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/ops/list_entities.rs and read lines 297-311: the same two steps appear again, over `ENTITY_SORT_BY[0]` and `crate::state::entity_sort_attributes(&input.entity_type)`.
3. Compare with services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/state.rs:2134 (`page_size`), :2167 (`page_offset`), :346 (`sorts_descending`) and :425 (`filter_predicates`) — the sibling list decisions, each held in one place with a doc sentence stating that is deliberate.
4. Change the default or the refusal in one of the two handlers only: both lists still compile and every other list keeps the old wording, which is the drift the single decision point prevents.
