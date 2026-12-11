Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.personalizeruntime#AmazonPersonalizeRuntime
Issue-Commit: 882a8c99ea36a01d73901918785ac4ba77f90b33

# An absent campaignArn is refused with an invalid-ARN sentence stating the literal `null`, not the one constraint clause this crate states for a handler-required absent member

_Filed: 2026-12-11T08:01:31Z_
_Operation: GetActionRecommendations | Class: error-response_

> _Note: this issue was identified against the code base at commit `882a8c99ea36a01d73901918785ac4ba77f90b33`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`GetActionRecommendations` requires `campaignArn` in the HANDLER (the model puts no `@required` on it), and its own doc says so: "`campaignArn` is the only resource this operation can recommend from and it carries no `@required` trait, so the boundary cannot refuse its absence and this handler is where it is refused". So the absence of `campaignArn` is exactly the class the crate names "a member a HANDLER requires the request to carry and the request left out" — and the crate states that class in ONE dialect, from ONE place (`Denied::absent` -> `Denied::constraint`): `Value at '<member path>' failed to satisfy constraint: Member must not be null`, with no value echoed.

Instead this handler answers `Denied::invalid_arn(ResourceKind::Campaign, "null")`, i.e. `The given campaign ARN is invalid: null`. Two things in this crate contradict that:

1. The dialect: the sibling handler in the same crate refuses the analogous handler-required absent members (`Promotion$name`, `$percentPromotedItems`, `$filterArn`, none of them `@required` either) through `Denied::absent`, "the one constraint clause this service states for a requirement a handler measured a request member against". One crate, one class of requirement, two sentences — a client that lifts the clause out of the message gets the member and the requirement for a promotion member and nothing at all for `campaignArn`.
2. The literal `null`: this service's refusal seam declares that a clause states "neither the bytes a present member submitted nor the `null` an absent member would otherwise be stated with" — yet this is the one refusal of the crate that states exactly that `null`, as if it were the ARN the request sent. A request cannot send it: the crate's own test notes "A member sent as JSON `null` is neither — the request boundary refuses it as a type violation before any handler runs", so the value reported back was invented by the handler rather than taken from the request.

The handler's own doc justifies the sentence as "BUILT FROM THE REQUEST: it reports the campaign ARN the request gave, and an absent member gave the JSON `null`" — which is the inconsistency, not a reason for it: the request gave no ARN at all, and the member whose absence is refused is named nowhere in the message.

## Evidence

The dialect the crate states for this exact class — `services/service-com-amazonaws-personalizeruntime-amazonpersonalizeruntime/src/state.rs:823-845`:
```
    /// The refusal for a member a HANDLER requires the request to carry and the request
    /// left out.
    ///
    /// Being present is one more requirement this plane measures a request member against,
    /// so it is the same statement about the same member as every other handler-checked
    /// requirement and goes through the same clause ([`Denied::constraint`]): the member
    /// path, and the requirement half the framework words for an absent member — the very
    /// sentence the BOUNDARY answers for a member the model marks `@required`. So a member
    /// whose modelled constraint the boundary refuses and whose presence a handler requires
    /// comes back in ONE dialect either way.
    pub fn absent(member_path: &str) -> Self {
        Self::constraint(
            member_path,
            &::service_common::validation_message::requirement(
                ViolationKind::MissingRequiredMember,
            ),
        )
    }
```

The sibling handler of the SAME crate using it for its handler-required absent members — `src/ops/get_recommendations.rs:622-627`:
```
/// The refusal for a member of the request's promotion the request left out: the one
/// constraint clause this service states for a requirement a handler measured a request
/// member against ([`Denied::absent`]), naming that member by the path above.
fn absent_promotion_member(member: &str) -> GetRecommendationsError {
    deny(Denied::absent(&promotion_member_path(member)))
}
```

The side that diverges — `src/ops/get_action_recommendations.rs:342-361` (reached from `:227-229`):
```
/// The refusal for a request whose `campaignArn` names no campaign at all.
///
/// The message is BUILT FROM THE REQUEST: it reports the campaign ARN the request
/// gave, and an absent member gave the JSON `null`. `campaignArn` is the only resource
/// this operation can recommend from and it carries no `@required` trait, so the
/// boundary cannot refuse its absence and this handler is where it is refused
...
fn invalid_campaign_arn(given: Option<&str>) -> GetActionRecommendationsError {
    deny(Denied::invalid_arn(
        registry::ResourceKind::Campaign,
        given.unwrap_or("null"),
    ))
}
```
and the call site, `src/ops/get_action_recommendations.rs:227-229`:
```
        let Some(campaign_arn) = registry::present(input.campaign_arn.as_deref()) else {
            return Err(invalid_campaign_arn(input.campaign_arn.as_deref()));
        };
```
with the sentence it produces — `src/state.rs:873-875`:
```
    pub fn invalid_arn(kind: ResourceKind, given: &str) -> Self {
        Self::invalid(format!("The given {} ARN is invalid: {given}", kind.as_str()))
    }
```

The `null` this crate says it never states — `src/service.rs:50-58`:
```
/// * a clause names the offending MEMBER PATH and the CONSTRAINT it broke and states NO
///   value — `Value at '<path>' failed to satisfy constraint: <requirement>` — neither the
///   bytes a present member submitted nor the `null` an absent member would otherwise be
///   stated with;
```

That the request cannot have sent `null` — `tests/all/optional_input_refusal_order.rs:94-99`:
```
/// The ways a request can leave an optional member out, each of which the service reads
/// as "not supplied": the member is absent from the body, or present and empty ... A member sent
/// as JSON `null` is neither — the request boundary refuses it as a type violation before
/// any handler runs.
```

Test coverage, which pins the two dialects side by side in ONE file — `tests/all/request_only_refusal_order.rs:151-154`:
```
/// `GetActionRecommendations`'s refusal for a request that names no campaign at all:
/// the same operation's reading of its one ARN member, reporting the value the request
/// gave (`refusal_wording.rs` owns the sentence itself).
const NO_CAMPAIGN_NAMED: &str = "The given campaign ARN is invalid: null";
```
against `tests/all/request_only_refusal_order.rs:167-178`:
```
/// The refusal for a member of the request's `promotions` entry that the request left out:
/// the member path ... The
/// same constraint-clause dialect [`num_results_past`] states, which is the one dialect this
/// service answers a handler-checked requirement in
fn absent_promotion_member(member: &str) -> String {
    format!(
        "Value at 'promotions.1.member.{member}' failed to satisfy constraint: Member must \
         not be null"
    )
}
```
and the suite that owns the absent-member rule, `tests/all/absent_member_constraint_clause.rs:3-12`, which claims it for the whole service: "How this service states a member a HANDLER requires the request to carry and the request left out ... the one constraint clause `Value at '<member path>' failed to satisfy constraint: <requirement>` ... and no byte of the value the request sent." Its rows cover the promotion members only; `refusal_wording.rs:581` pins the diverging sentence for `campaignArn`.

## Steps to Reproduce

1. Read `src/state.rs:823-845` and `tests/all/absent_member_constraint_clause.rs:3-12`: a member a HANDLER requires and the request left out is refused through `Denied::absent` — `Value at '<member path>' failed to satisfy constraint: Member must not be null`, with no value stated.
2. Read `src/ops/get_recommendations.rs:622-627`: the sibling handler refuses its own handler-required absent members (the three `Promotion` members, none `@required` in the model) exactly that way.
3. Read `src/ops/get_action_recommendations.rs:342-361` and `:227-229`: this handler requires `campaignArn` itself (its doc: "it carries no `@required` trait, so the boundary cannot refuse its absence and this handler is where it is refused") and refuses the absence with `Denied::invalid_arn(Campaign, "null")`.
4. POST `/action-recommendations` with body `{"userId": "user-1"}` (no `campaignArn`): the answer is HTTP 400 `InvalidInputException` with message `The given campaign ARN is invalid: null` — no `Value at 'campaignArn' failed to satisfy constraint:` clause, and the member whose absence was refused is not named.
5. POST `/recommendations` with a campaign and `"promotions": [{"percentPromotedItems": 50, "filterArn": "<filter>"}]` (no `name`): the same crate answers `Value at 'promotions.1.member.name' failed to satisfy constraint: Member must not be null` — the dialect step 1 states.
6. Compare with `src/service.rs:50-58`: the clause is declared to state "neither the bytes a present member submitted nor the `null` an absent member would otherwise be stated with", yet step 4's message is that `null` — a value `tests/all/optional_input_refusal_order.rs:94-99` says no request can even send.
