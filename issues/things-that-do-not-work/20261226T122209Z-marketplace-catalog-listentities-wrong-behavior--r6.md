Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.marketplacecatalog#AWSMPSeymour
Issue-Commit: 63f30af41b8f7a1558278b95daa8420531d98433

# state.rs's censuses of the entity types and per-type shapes undercount, contradicting the constants and match arms directly beneath them

_Filed: 2026-12-26T12:22:09Z_
_Operation: ListEntities | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `63f30af41b8f7a1558278b95daa8420531d98433`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Four doc comments in `src/state.rs` enumerate or count the model's entity types and per-type shapes, and each one is contradicted by the code immediately under it (and by the model). `ListEntities` is the operation that reads all of them — `is_entity_type` gates its `EntityType`, `entity_type_sort_by_values`/`SHAPED_ENTITY_TYPES` decide its sort attributes, and `EntityRecord::to_summary` builds its page items — so these censuses are what a maintainer checks the per-type surface against, and three of the four silently omit `SubsidiaryAuthorization`, the type the code does handle.

1. `PRODUCT_ENTITY_TYPES`' doc names the non-product summaries as five shapes and points the reader at `EntityRecord::to_summary`; that very function's own comment says there are six and builds six, including `SubsidiaryAuthorizationSummary`.
2. `SHAPED_ENTITY_TYPES`' doc says the set is "read off `EntitySummary`'s per-type summary members … with the suffix dropped" and then enumerates ten of them; the constant under it lists eleven entries, the extra one being `"SubsidiaryAuthorization"`, and the model's `EntitySummary` does declare `SubsidiaryAuthorizationSummary`.
3. `entity_type_sort_by_values`' doc names "the enums the `EntityTypeSort` union carries" and lists ten `*SortBy` enums; the match under it has eleven arms including `"SubsidiaryAuthorization" => SUBSIDIARY_AUTHORIZATION_SORT_BY_VALUES`, and the model's `EntityTypeSort` declares `SubsidiaryAuthorizationSort`.
4. `CHANGE_TYPES`' doc justifies reading change types as one set with the parenthetical "(`ENTITY_TYPES` names fifteen)"; `ENTITY_TYPES` names seventeen.

## Evidence

Symptom 1 — doc says five remaining summaries, the function it cites says six and builds six:
services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/state.rs:563-567 — "/// The remaining types' summaries /// (`OfferSummary`, `PrincipalOfferSummary`, `OfferSetSummary`, /// `ResaleAuthorizationSummary`, `ExpressPrivateOfferConfigurationSummary`) /// name further members, each read /// from the details member of that name — see [`EntityRecord::to_summary`]."
services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/state.rs:1669-1670 — "// The six remaining summaries name members of their own, each the // name of the details member the entity carries that value in."
services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/state.rs:1729 — `subsidiary_authorization_summary: self.is_type("SubsidiaryAuthorization").then(|| {` (the sixth)

Symptom 2 — doc enumerates ten summary members, constant lists eleven types:
services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/state.rs:579-584 — "/// Read off `EntitySummary`'s per-type summary members (`AmiProductSummary`, /// `ContainerProductSummary`, `DataProductSummary`, `SaaSProductSummary`, /// `MachineLearningProductSummary`, `OfferSummary`, `PrincipalOfferSummary`, /// `ResaleAuthorizationSummary`, `OfferSetSummary`, /// `ExpressPrivateOfferConfigurationSummary`) with the suffix dropped, which is /// the same set the `EntityTypeFilters` / `EntityTypeSort` unions name"
services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/state.rs:600 — `    "SubsidiaryAuthorization",` (the eleventh entry of SHAPED_ENTITY_TYPES, state.rs:589-601)
Model: `smithy_query(query="shape", shape="EntitySummary")` declares `"SubsidiaryAuthorizationSummary": {"target": "SubsidiaryAuthorizationSummary", …}`.

Symptom 3 — doc enumerates ten sort enums, match has eleven arms:
services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/state.rs:1986-1990 — "/// whole set per type in that type's own `*SortBy` enum — the enums the /// `EntityTypeSort` union carries (`AmiProductSortBy`, `ContainerProductSortBy`, /// `DataProductSortBy`, `ExpressPrivateOfferConfigurationSortBy`, /// `MachineLearningProductSortBy`, `OfferSortBy`, `OfferSetSortBy`, /// `PrincipalOfferSortBy`, `ResaleAuthorizationSortBy`, `SaaSProductSortBy`),"
services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/state.rs:2010 — `        "SubsidiaryAuthorization" => SUBSIDIARY_AUTHORIZATION_SORT_BY_VALUES,`
Model: `smithy_query(query="shape", shape="EntityTypeSort")` declares `"SubsidiaryAuthorizationSort": {"target": "SubsidiaryAuthorizationSort", "doc": "<p>A sort for subsidiary authorizations.</p>"}`.

Symptom 4 — doc says fifteen, constant names seventeen:
services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/state.rs:659-661 — "/// as a change type per entity type: the pages publish a set per PRODUCT and /// name none at all for several of the types this catalog serves /// ([`ENTITY_TYPES`] names fifteen), so a per-type pairing is nowhere this"
services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/state.rs:626-644 — ENTITY_TYPES lists seventeen entries: AmiProduct, Audience, BrandingSettings, ContainerProduct, DataProduct, Experience, ExpressPrivateOfferConfiguration, MachineLearningProduct, Offer, OfferSet, PrincipalOffer, ProcurementPolicy, ResaleAuthorization, SaaSProduct, Seller, Solution, SubsidiaryAuthorization. (The doc's own derivation agrees: `ListEntitiesRequest$EntityType`'s prose names 14 values and state.rs:619-620 adds three more — 17.)

Test coverage of the surface these censuses describe: tests/all/documented_entity_types.rs, tests/all/entity_type_projections.rs, tests/all/summary_member_contracts.rs, tests/all/model_declared_sort_attributes.rs, tests/all/subsidiary_authorization_entities.rs.

## Steps to Reproduce

1. Open services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/state.rs:563-567 and count the "remaining types' summaries" it names: five.
2. Jump to the function it points at, `EntityRecord::to_summary`, and read state.rs:1669 — "The six remaining summaries" — then state.rs:1729, which builds the sixth (`subsidiary_authorization_summary`).
3. Read state.rs:579-584 and count the per-type summary members enumerated: ten; then count SHAPED_ENTITY_TYPES at state.rs:589-601: eleven, the extra being "SubsidiaryAuthorization".
4. Read state.rs:1986-1990 and count the `*SortBy` enums enumerated as "the enums the EntityTypeSort union carries": ten; then count the match arms of entity_type_sort_by_values at state.rs:1999-2012: eleven, the extra being "SubsidiaryAuthorization".
5. Read state.rs:661 — "([`ENTITY_TYPES`] names fifteen)" — then count ENTITY_TYPES at state.rs:626-644: seventeen.
6. Confirm against the model with smithy_query(query="shape", shape="EntitySummary,EntityTypeSort"): both declare the SubsidiaryAuthorization member the three censuses omit.
