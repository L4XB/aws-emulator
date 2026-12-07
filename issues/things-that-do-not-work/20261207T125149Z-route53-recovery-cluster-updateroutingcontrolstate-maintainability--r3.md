Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Commit: 674317b97fc776176c916759a2ea6cd07dbd6b4a

# The "parse RoutingControlState or refuse the member" rule is written out twice, once per update handler

_Filed: 2026-12-07T12:51:49Z_
_Operation: UpdateRoutingControlState | Class: maintainability_

> _Note: this issue was identified against the code base at commit `674317b97fc776176c916759a2ea6cd07dbd6b4a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Both update handlers re-parse the modelled `RoutingControlState` value into the crate's typed switch and, on failure, return the member-level `ValidationException` built by `crate::service::handler_refusal::routing_control_state_outside_value_set`. The two copies are the same two-step rule with ONE parameter different (the member path the refusal reports), and each copy's own comment says it states the refusal its sibling states — so the rule is implemented twice in this crate and the copies can drift (for example if one handler stopped parsing, or started reporting a different reason, while the other did not). A single parameterised helper (a `Result<RoutingControlState, ValidationException>` taking the member path) would collapse both copies; every response and every existing test stays byte-identical, since the refusal's message, reason and fields already come from the one constructor in `handler_refusal`.

## Evidence

Copy 1 — services/service-com-amazonaws-route53recoverycluster-togglecustomerapi/src/ops/update_routing_control_state.rs:226-235:
```
        let Some(new_state) =
            crate::state::RoutingControlState::from_wire(&input.routing_control_state)
        else {
            return Err(UpdateRoutingControlStateErrorModeled::ValidationException(
                crate::service::handler_refusal::routing_control_state_outside_value_set(
                    "RoutingControlState",
                ),
            )
            .into());
        };
```
Copy 2 — src/ops/update_routing_control_states.rs:278-289:
```
            let Some(new_state) =
                crate::state::RoutingControlState::from_wire(&entry.routing_control_state)
            else {
                return Err(
                    UpdateRoutingControlStatesErrorModeled::ValidationException(
                        crate::service::handler_refusal::routing_control_state_outside_value_set(
                            "UpdateRoutingControlStateEntries.RoutingControlState",
                        ),
                    )
                    .into(),
                );
            };
```
Each copy's comment names the other as the single source of the answer — update_routing_control_state.rs:220-225: "the refusal it would state is the one its sibling handler states ([`crate::service::handler_refusal::routing_control_state_outside_value_set`])", and update_routing_control_states.rs:272-277 repeats the same sentence verbatim.

The crate's stated principle the duplication sits against — src/service/handler_refusal.rs:3-12: "The modelled refusals this API's HANDLERS construct, each shaped and worded in ONE place. A refusal that more than one handler answers is one refusal of this API, so its modelled class, its `Reason`, which members it reports in `Fields` and the words it carries are decided here and nowhere else" — the WORDS are single-sourced, the parse-and-refuse step guarding them is not.

Tests that pin the behaviour and must stay unchanged: tests/all/routing_control_toggle.rs:123 `a_state_outside_the_modelled_value_set_is_refused` (every bogus value sent to BOTH update operations, asserting 400 `ValidationException` and that nothing is written), tests/all/routing_control_toggle.rs:896 `every_modelled_state_value_round_trips_through_the_stored_form`, and the unit test src/service/handler_refusal.rs:193 `the_enum_refusal_states_one_requirement_whatever_member_carried_the_value`, which already drives both member paths through the shared constructor.

## Steps to Reproduce

1. Open src/ops/update_routing_control_state.rs:226-235 and src/ops/update_routing_control_states.rs:278-289 side by side: the same `RoutingControlState::from_wire(..) else { return Err(..ValidationException(routing_control_state_outside_value_set(<member path>))) }` rule appears in both, differing only in the member path string and in which generated error enum wraps it.
2. Note that each copy's preceding comment (update_routing_control_state.rs:220-225, update_routing_control_states.rs:272-277) states the refusal is the sibling's, i.e. one rule.
3. Change the rule in one copy only (e.g. stop parsing, or report `cannotParse` instead) and observe that the two update operations now answer the same bad value differently, while tests/all/routing_control_toggle.rs:123 drives both — the drift the single helper would make impossible.
