Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Commit: 28531bbb11421dfa5beb09515f2505902337b13f

# The StateError -> modelled-error classification is hand-copied into five operation handlers

_Filed: 2026-12-08T08:48:31Z_
_Operation: ListRegisteredSubscriptionProviders | Class: maintainability_

> _Note: this issue was identified against the code base at commit `28531bbb11421dfa5beb09515f2505902337b13f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The rule "a `crate::state::StateError::Validation` becomes this operation's `ValidationException`; a `StateError::NotFound` becomes `ResourceNotFoundException` where the operation models one and `InternalServerException` where it does not" is written out five times, once per handler that calls into the state layer. The three paged lists carry byte-identical doc comments and byte-identical bodies modulo the error-enum type name; the two provider-plane handlers carry the other variant of the same rule. Nothing forces the five copies to agree, so a change to how a state-layer refusal is classified (or to the `StateError` enum gaining a variant) has to be repeated five times and can drift between the lists and the provider plane. One generic helper over the per-operation error channel would state it once; every response and every existing test stays unchanged.

## Evidence

Copy 1 — `src/ops/list_registered_subscription_providers.rs:206-227`:
```
/// Map a state-layer refusal onto this operation's own modelled error enum. This
/// operation models no `ResourceNotFoundException`, so a lookup failure cannot arise
/// here: only the pagination cursor is refusable, as a `ValidationException`.
fn into_error(error: crate::state::StateError) -> ListRegisteredSubscriptionProvidersError {
    match error {
        crate::state::StateError::NotFound(message) => {
            ListRegisteredSubscriptionProvidersErrorModeled::InternalServerException(
```
Copy 2 — `src/ops/list_linux_subscriptions.rs:246-264`:
```
/// Map a state-layer refusal onto this operation's own modelled error enum. This
/// operation models no `ResourceNotFoundException`, so a lookup failure cannot arise
/// here: only the filters and the pagination cursor are refusable, as a
/// `ValidationException`.
fn into_error(error: crate::state::StateError) -> ListLinuxSubscriptionsError {
    match error {
        crate::state::StateError::NotFound(message) => {
            ListLinuxSubscriptionsErrorModeled::InternalServerException(InternalServerException {
```
Copy 3 — `src/ops/list_linux_subscription_instances.rs:278-298` (same comment, same two arms, `ListLinuxSubscriptionInstancesErrorModeled`). Copy 4 — `src/ops/deregister_subscription_provider.rs:175-193`:
```
/// Map a state-layer refusal onto this operation's own modelled error enum.
fn into_error(error: crate::state::StateError) -> DeregisterSubscriptionProviderError {
    match error {
        crate::state::StateError::NotFound(message) => {
            DeregisterSubscriptionProviderErrorModeled::ResourceNotFoundException(
```
Copy 5 — `src/ops/get_registered_subscription_provider.rs:220-240` (same, `GetRegisteredSubscriptionProviderErrorModeled::ResourceNotFoundException`).

Existing tests that pin the responses these five copies produce: `tests/all/error_taxonomy.rs` (per-operation refusal code/status table), `tests/all/page_cursors_are_only_what_the_listing_minted.rs` and `tests/all/page_cursor_spelling.rs` (NextToken -> ValidationException on all three lists), `tests/all/filter_names_match_their_members.rs` (filter refusals), `tests/all/subscription_providers.rs` (ResourceNotFoundException from the Get/Deregister path).

## Steps to Reproduce

1. Open src/ops/list_registered_subscription_providers.rs, src/ops/list_linux_subscriptions.rs and src/ops/list_linux_subscription_instances.rs and compare the trailing `fn into_error` in each: same doc comment, same two match arms, only the error-enum type name differs.
2. Compare those with the trailing `fn into_error` in src/ops/deregister_subscription_provider.rs and src/ops/get_registered_subscription_provider.rs: the second variant of the same rule, also duplicated.
3. grep -rn 'fn into_error' src/ops — five definitions of the one StateError classification; grep -rn 'StateError::' src/ops — ten match arms implementing it.
