Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.ssmsap#SsmSap
Issue-Commit: 3fc24d99f34ebd7b5de52a707c9ec8e165bbbcaa

# The crate states twice that a 400-family "no such registered application" refusal is worded in one place, while ListOperations words it with its own sentence

_Filed: 2027-01-01T18:47:37Z_
_Operation: ListOperations | Class: error-response_

> _Note: this issue was identified against the code base at commit `3fc24d99f34ebd7b5de52a707c9ec8e165bbbcaa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate holds three mutually-contradictory statements of WHICH sentence a call that models no not-found error answers the condition "this Region holds no application of that id" with, and the code implements only the third.

`application_not_found_message`'s doc states a dichotomy: the calls that model a 404 carry its template, and "A call that models NO not-found error answers the same condition with [`no_registered_application`] (400) instead." `registered_application`'s doc backs that up by declaring the `no_registered_application` construction site the single authoritative census of the 400-family calls ("WHICH calls answer this condition is enumerated once, at the construction site of the refusal"), and that census names exactly four operations — `GetApplication`, `DeregisterApplication`, `GetComponent`, `GetDatabase`.

`ListOperations` models no `ResourceNotFoundException` and DOES answer that condition — but it open-codes the lookup and words it with `application_does_not_exist` ("The application '<id>' does not exist"), a sentence neither the census nor `application_not_found_message`'s dichotomy admits. `application_does_not_exist`'s own doc says the opposite of the other two: "The service words this condition PER OPERATION rather than once for the whole API."

So a reader extending the rule — adding a clause, changing the template a client matches on, or adding a new operation that takes an `ApplicationId` and models no 404 — cannot tell from the crate whether the wording is one sentence for the whole 400 family (statements #1 and #2) or per operation (statement #3), and the one census the crate nominates as authoritative silently omits the operation that is the exception. Exactly one of the three statements is true.

## Evidence

Statement #1 — services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:4303-4309 (doc of `application_not_found_message`):
```
/// Built from the request: the `ApplicationId` the caller sent is the only variable part,
/// so every handler that acts on or reads under the application a request names reports
/// the SAME template around it — which is what a client surfacing or matching on the
/// service's not-found wording reads. The template is AWS's, as the `ssm-sap`
/// application-control recordings show it, and it goes with the 404
/// `ResourceNotFoundException` those operations model. A call that models NO not-found
/// error answers the same condition with [`no_registered_application`] (400) instead.
```

Statement #2 — services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:2548-2554 (doc of `RegionState::registered_application`):
```
    /// The same convention [`Self::existing_application`] holds for the 404 family: ONE
    /// rule decides whether an `ApplicationId` names an application registered here and
    /// ONE place words the refusal, while the error channel stays the handler's — each
    /// call that models no `ResourceNotFoundException` lifts what comes back into its own
    /// modelled variant. WHICH calls answer this condition is enumerated once, at the
    /// construction site of the refusal ([`no_registered_application`]), rather than a
    /// second time here.
```

The census that nomination points at — services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:4167-4172 (doc of `no_registered_application`), which names four operations and not `ListOperations`:
```
/// The ONE construction site of this refusal, so this is also the ONE census of the
/// calls that answer the condition with it: `GetApplication` builds it here for the
/// reference it resolved by ([`RegionState::resolve_application_id`]), and
/// `DeregisterApplication`, `GetComponent` and `GetDatabase` reach it through the
/// Region's own id resolver ([`RegionState::registered_application`]), which words it
/// for the `ApplicationId` those requests carried.
```

Statement #3, which contradicts both — services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:4198-4205 (doc of `application_does_not_exist`):
```
/// The service words this condition PER OPERATION rather than once for the whole API: the
/// lookup an application-scoped listing of operation records runs states that the
/// application named does not exist, with the id the request carried quoted and nothing
/// of the environment the call reached in the text, while the application-lookup calls
/// state it as [`no_registered_application`] does. `ListOperations` models no
/// `ResourceNotFoundException` (`smithy_query(query="operation",
/// operation="ListOperations")`: `ValidationException` 400 and `InternalServerException`
/// 500 only), so the condition is the 400 it does model.
```

The code implements statement #3 — services/service-com-amazonaws-ssmsap-ssmsap/src/ops/list_operations.rs:187-192:
```
        if !region_state.applications.contains_key(&input.application_id) {
            return Err(ListOperationsErrorModeled::ValidationException(
                crate::state::application_does_not_exist(&input.application_id),
            )
            .into());
        }
```
and the two templates really are different sentences — state.rs:4187-4191 renders `"No registered application found for account: {}, and application: {reference}"` while state.rs:4206-4208 renders `"The application '{application_id}' does not exist"`.

That `ListOperations` models no 404 is confirmed by services/service-com-amazonaws-ssmsap-ssmsap/OPERATIONS.md:141: "**Errors:** `InternalServerException (HTTP 500)`, `ValidationException (HTTP 400)`" — so it falls squarely inside statement #1's "A call that models NO not-found error" clause.

Test coverage: `tests/all/not_found_error_families.rs` and `tests/all/application_reference_refusals.rs` pin the four-call 400-family wording over the wire; `tests/all/list_operations.rs` pins ListOperations' own sentence. Neither suite asserts which of the three crate statements is the rule, so the contradiction is invisible to them.

## Steps to Reproduce

1. Read services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:4303-4309 — a call that models NO not-found error is said to answer the condition with `no_registered_application` (400).
2. Read state.rs:2548-2554 — the census of which calls answer that condition is declared to live once, at `no_registered_application`.
3. Read state.rs:4167-4172 — that census names GetApplication, DeregisterApplication, GetComponent and GetDatabase, and no listing.
4. Read state.rs:4198-4205 — `application_does_not_exist` states the opposite: the condition is worded PER OPERATION, and ListOperations has its own sentence.
5. Read services/service-com-amazonaws-ssmsap-ssmsap/src/ops/list_operations.rs:187-192 — the handler open-codes `applications.contains_key` and answers `application_does_not_exist`, matching statement #3 and contradicting #1 and #2.
6. Confirm from OPERATIONS.md:141 that ListOperations declares only InternalServerException and ValidationException, i.e. it is exactly the class statement #1 speaks about.
