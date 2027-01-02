// SPDX-License-Identifier: CC0-1.0

//! The modelled refusals this API's HANDLERS construct, each shaped and worded in ONE place.
//!
//! A refusal that more than one handler answers is one refusal of this API, so its modelled
//! class, its `Reason`, which members it reports in `Fields` and the words it carries are
//! decided here and nowhere else — the same way the invalid-ARN refusal is decided in
//! [`super::resource_arn::invalid_resource_arn`] and the sentences themselves in
//! [`crate::state`]. Each constructor answers the SHARED `crate::ops::types` structure, and
//! a handler only lifts it into its own generated error enum
//! (`…ErrorModeled::ValidationException`, `…ErrorModeled::ResourceNotFoundException`), which
//! is the one part of the answer that is per operation.
//!
//! Four refusals of this API are reached from more than one handler, so they live here:
//!
//! * [`safety_rule_violation`] — both state updates;
//! * [`routing_control_not_found`] — the state read and both state updates, worded for the
//!   resources the asking request addresses ([`AddressedResources`]);
//! * [`routing_control_state_outside_value_set`] — both state updates;
//! * [`registry_unavailable`] — every handler of this API.
//!
//! Where the same refusal guards the same STEP in more than one handler, the step is here
//! too rather than copied into each of them: [`routing_control_state`] is the one reading of
//! a `RoutingControlState` member this API performs, so the two state updates cannot come to
//! read one value set two ways, or to state two different answers for a value outside it.
//!
//! The refusals the WRITE PATH decides ([`crate::state::RoutingControlUpdateRefusal`]) are
//! two of the four, and the answer to a whole refusal of it — which modelled class it is as
//! well as its shape and its words — is stated here for both state updates by
//! [`routing_control_update_refused`]: a handler hands it the two variants of its own
//! generated error enum and how many resources its own request addresses, and states nothing
//! else, so the single update and the batch cannot come to answer one refusal of the one write
//! path with two modelled classes.
//!
//! A refusal only ONE operation can answer (the batch quota, a duplicate entry, a batch
//! spanning two clusters) stays with that operation, where nothing can disagree with it —
//! but the SHAPE every modelled `ValidationException` of this API is stated in is decided
//! here for all of them, by [`member_value_refused`], [`member_value_unparsable`] and
//! [`request_refused`]: `Reason` and `Fields` report the same thing about a refusal, so the
//! two travel together or not at all, and no handler states one without the other.

use crate::ops::types::{
    InternalServerException, ResourceNotFoundException, ValidationException,
    ValidationExceptionField, ROUTING_CONTROL_STATE_VALUES,
};
use crate::state::{RoutingControlUpdateRefusal, SafetyRuleViolation};

/// The modelled `ValidationExceptionReason` a refusal that is about no single member of the
/// request carries: the request's shape is valid and something else about it is not
/// (`smithy_query(query="shape", shape="ValidationExceptionReason", model_path="services/service-com-amazonaws-route53recoverycluster-togglecustomerapi/smithy-model/com-amazonaws-route53recoverycluster-togglecustomerapi.json")`).
const REASON_OTHER: &str = "other";

/// The modelled `ValidationExceptionReason` a refusal of ONE member's value carries — the
/// refusal that also names that member in `Fields`.
const REASON_FIELD_VALIDATION_FAILED: &str = "fieldValidationFailed";

/// The modelled `ValidationExceptionReason` a refusal of ONE member's value that could not be
/// DECODED at all carries — a member-level reason too, so it names that member in `Fields`
/// the same way.
const REASON_CANNOT_PARSE: &str = "cannotParse";

/// The refusal of a request whose cause is the value of ONE member: `message` is the
/// sentence the caller reads, `member_path` is where in the request that value sat (the
/// input's own member, or `<ListMember>.<EntryMember>` for a member of a batch entry) and
/// `requirement` is the member-independent clause the value did not satisfy.
///
/// One member's value is what failed, so the refusal carries `Reason`
/// `fieldValidationFailed` AND names that member in `Fields`: the two modelled members are
/// two reports of the same thing, so a refusal that hands a client a member name cannot also
/// tell it the failure is about no single member. Every member-level refusal of this API is
/// built here, whether one handler can answer it or several.
#[must_use]
pub fn member_value_refused(
    member_path: &str,
    message: String,
    requirement: String,
) -> ValidationException {
    member_refusal(REASON_FIELD_VALIDATION_FAILED, member_path, message, requirement)
}

/// The same refusal for a member whose value could not be DECODED — a page token this API
/// did not issue — which the model states with its own reason, `cannotParse`.
#[must_use]
pub fn member_value_unparsable(
    member_path: &str,
    message: String,
    requirement: String,
) -> ValidationException {
    member_refusal(REASON_CANNOT_PARSE, member_path, message, requirement)
}

/// The refusal of a request that is about NO single member of it: the request's shape is
/// valid and something else about it is not.
///
/// There is no member for it to name, so it carries `Reason` `other` and names none —
/// the other half of the pairing [`member_value_refused`] states.
#[must_use]
pub fn request_refused(message: String) -> ValidationException {
    ValidationException {
        message,
        reason: Some(REASON_OTHER.to_string()),
        fields: None,
    }
}

/// A member-level refusal under `reason`: the one place this API pairs a member-level reason
/// with the member that carried the value.
fn member_refusal(
    reason: &str,
    member_path: &str,
    message: String,
    requirement: String,
) -> ValidationException {
    ValidationException {
        message,
        reason: Some(reason.to_string()),
        fields: Some(vec![ValidationExceptionField {
            name: member_path.to_string(),
            message: requirement,
        }]),
    }
}

/// The refusal a deployed safety rule answers a routing-control state update with.
///
/// It is about no single member of the request — the request is well formed and the control
/// panel's standing configuration is what refuses it — so it carries `Reason` `other` and
/// names no member in `Fields`, and its sentence is the violation's own
/// ([`crate::state::DataPlane::safety_rule_violation`]). Both state updates state it from
/// here, so a rule that blocks a single update and a rule that blocks a batch are the same
/// answer.
#[must_use]
pub fn safety_rule_violation(violation: SafetyRuleViolation) -> ValidationException {
    request_refused(violation.message)
}

/// How many resources the REQUEST a refusal answers addresses, which is what the sentence of
/// a not-found refusal is worded for.
///
/// An operation that takes a `RoutingControlArn` of its own addresses ONE routing control; the
/// batch update takes an entry list and addresses a SET of them. Route 53 ARC's cluster API
/// words its not-found refusal for that difference — it names the one resource a request
/// asked about, and says only that one or more of a set was not found — so the two sentences
/// are one rule read off the request's own shape rather than a choice each handler makes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddressedResources {
    /// ONE resource, named by a member of the request.
    One,
    /// A SET of resources, as the batch update's entry list carries.
    Set,
}

/// The refusal a `RoutingControlArn` the control plane minted no routing control for is
/// answered with, worded for the resources the request that carried it addresses
/// ([`AddressedResources`]).
///
/// The sentence is this service's one wording for each of the two:
/// [`crate::state::routing_control_not_found_message`], which names the ARN, for a request
/// about one routing control, and [`crate::state::resources_not_found_message`], which names
/// none, for a request about a set of them. The modelled `ResourceId` and `ResourceType` are
/// required members that report the lookup itself rather than the sentence, so both carry the
/// ARN that did not resolve and the kind of resource every `RoutingControlArn` addresses
/// ([`crate::state::ROUTING_CONTROL_RESOURCE_TYPE`]). The state read and both state updates
/// state this refusal from here.
#[must_use]
pub fn routing_control_not_found(
    addressed: AddressedResources,
    routing_control_arn: &str,
) -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: match addressed {
            AddressedResources::One => {
                crate::state::routing_control_not_found_message(routing_control_arn)
            }
            AddressedResources::Set => crate::state::resources_not_found_message(),
        },
        resource_id: routing_control_arn.to_string(),
        resource_type: crate::state::ROUTING_CONTROL_RESOURCE_TYPE.to_string(),
    }
}

/// The sentence a request is refused with when the stores this API serves from cannot be
/// reached at all: the control plane's registry of routing controls and this service's own
/// switches ([`crate::state::stores`]). It is about the server rather than about the request,
/// so it carries no value of the request.
const REGISTRY_UNAVAILABLE_MESSAGE: &str = "the routing control registry is unavailable";

/// The `RetryAfterSeconds` that refusal reports: the modelled member's own default
/// (`smithy_query(query="shape", shape="InternalServerException", model_path="services/service-com-amazonaws-route53recoverycluster-togglecustomerapi/smithy-model/com-amazonaws-route53recoverycluster-togglecustomerapi.json")`),
/// which states no wait before a retry.
const NO_RETRY_HINT: i32 = 0;

/// The refusal a request is answered with when the stores this API reads and writes are not
/// reachable on the engine it was mounted over.
///
/// Nothing about the request can be served without them, so the answer is the modelled SERVER
/// fault class rather than any refusal of the caller, and every handler of this API — the
/// state read, the listing and both state updates — states it from here, carrying the same
/// sentence and the same retry hint.
#[must_use]
pub fn registry_unavailable() -> InternalServerException {
    InternalServerException {
        message: REGISTRY_UNAVAILABLE_MESSAGE.to_string(),
        retry_after_seconds: NO_RETRY_HINT,
    }
}

/// The refusal a `RoutingControlState` outside the modelled value set is answered with,
/// `member_path` being where in the request that value sat — the input's own member, or the
/// member of a batch entry — and `value` the token the request carried.
///
/// The sentence is this API's own wording for a state outside the value set, which the
/// boundary states for the same member ([`super::refusal::unexpected_state_message`]): the
/// rejected token and fixed text, naming neither the member nor the value set. One member's
/// value is what failed, so the refusal also carries `Reason` `fieldValidationFailed` and
/// names that member in `Fields` with the requirement the value did not satisfy: the modelled
/// value set, in the order the model declares it ([`ROUTING_CONTROL_STATE_VALUES`]). The
/// requirement clause is the member-independent one a constraint report states, so WHICH
/// member carried the value changes the member path and nothing else, and both state updates
/// cannot word one requirement two ways.
#[must_use]
pub fn routing_control_state_outside_value_set(
    member_path: &str,
    value: &str,
) -> ValidationException {
    let value_set = ROUTING_CONTROL_STATE_VALUES.join(", ");
    member_value_refused(
        member_path,
        super::refusal::unexpected_state_message(value),
        format!("Member must satisfy enum value set: [{value_set}]"),
    )
}

/// The `RoutingControlState` a member carrying `value` asks for, or the refusal above when
/// the value is outside the modelled value set — `member_path` being where in the request
/// that value sat.
///
/// Reading the value is what the refusal guards, so the two are one step of this API and
/// live together: every handler that takes a `RoutingControlState` from a request turns it
/// into the typed switch this service stores ([`crate::state::RoutingControlState`]) here,
/// and WHICH member carried it changes the member path the refusal reports and nothing
/// else. The modelled value set is enforced at the boundary before any handler runs, so the
/// refusal answers no request the framework lets through; reading the value here is what
/// keeps the stored state a switch rather than whatever string arrived.
pub fn routing_control_state(
    member_path: &str,
    value: &str,
) -> Result<crate::state::RoutingControlState, ValidationException> {
    crate::state::RoutingControlState::from_wire(value)
        .ok_or_else(|| routing_control_state_outside_value_set(member_path, value))
}

/// The answer a routing-control state update refused by this API's write path
/// ([`crate::state::DataPlane::update_states`]) is stated in, lifted into the calling
/// operation's own generated error enum by the variant it hands for that modelled class.
///
/// Both state updates drive that one write path, so each refusal of it is one refusal of
/// this API rather than of either operation: an ARN the control plane minted no routing
/// control for is the not-found class ([`routing_control_not_found`]), a deployed safety
/// rule the transaction would leave unsatisfied is the validation class
/// ([`safety_rule_violation`]), and both of those choices are made here. `not_found` and
/// `validation` are the handler's own variants for those two classes — the one part of the
/// answer that is per operation — and each takes the structure of its own class, so a
/// handler cannot hand the two the other way round and still compile.
///
/// `addressed` is how many resources the calling operation's request addresses, which is what
/// the not-found sentence is worded for ([`AddressedResources`]): the single update addresses
/// the one routing control its own member names, the batch the set its entries do.
#[must_use]
pub fn routing_control_update_refused<E>(
    addressed: AddressedResources,
    refusal: RoutingControlUpdateRefusal,
    not_found: impl FnOnce(ResourceNotFoundException) -> E,
    validation: impl FnOnce(ValidationException) -> E,
) -> E {
    match refusal {
        RoutingControlUpdateRefusal::RoutingControlNotFound(routing_control_arn) => {
            not_found(routing_control_not_found(addressed, &routing_control_arn))
        }
        RoutingControlUpdateRefusal::SafetyRule(violation) => {
            validation(safety_rule_violation(violation))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a refusal several handlers answer has ONE shape and ONE wording, so the only
    /// thing that varies between two callers of a constructor is what the request carried:
    /// the sentence varies with the rejected token alone, and the requirement clause with
    /// nothing at all.
    #[test]
    fn the_enum_refusal_states_one_requirement_whatever_member_carried_the_value() {
        // (case, the member path a handler reports) — the two places this model carries a
        // `RoutingControlState`: the single update's own member and a batch entry's.
        let rows = [
            ("the input's own member", "RoutingControlState"),
            (
                "a batch entry's member",
                "UpdateRoutingControlStateEntries.RoutingControlState",
            ),
        ];
        // The tokens a request can carry outside the value set differ in form: wrong case, an
        // unrelated word and an empty value.
        let values = ["ON", "disabled", ""];
        let expected_requirement = "Member must satisfy enum value set: [Off, On]";
        for (case, member_path) in rows {
            for value in values {
                let case = format!("{case} carrying {value:?}");
                let refusal = routing_control_state_outside_value_set(member_path, value);
                let expected_message = format!("Unexpected state {value}");
                assert_eq!(
                    refusal.message, expected_message,
                    "case {case}: expected message {expected_message:?}, got {:?}",
                    refusal.message
                );
                assert_eq!(
                    refusal.reason.as_deref(),
                    Some(REASON_FIELD_VALIDATION_FAILED),
                    "case {case}: expected reason {REASON_FIELD_VALIDATION_FAILED:?}, got {:?}",
                    refusal.reason
                );
                let fields = refusal
                    .fields
                    .unwrap_or_else(|| panic!("case {case}: the refusal names the member"));
                assert_eq!(
                    fields.len(),
                    1,
                    "case {case}: expected one named member, got {fields:?}"
                );
                assert_eq!(
                    (fields[0].name.as_str(), fields[0].message.as_str()),
                    (member_path, expected_requirement),
                    "case {case}: expected the member {member_path:?} with requirement \
                     {expected_requirement:?}, got {:?}",
                    fields[0]
                );
            }
        }
    }

    /// RULE: a `RoutingControlState` member is read into the switch this service stores
    /// exactly when its value is one the model declares, and every other value is refused
    /// with this API's one enum refusal naming the member that carried it — the same reading
    /// and the same answer whichever member of the request that is.
    #[test]
    fn a_state_member_is_read_or_refused_the_same_way_whichever_member_carried_it() {
        // (case, the value a member carried, the wire form of the stored switch it asks for —
        // `None` for a value outside the declared set). The accepted rows are the model's own
        // enum values (`ROUTING_CONTROL_STATE_VALUES`); the refused ones differ in form: wrong
        // case, a prefix or suffix of a declared value, surrounding space, empty, and an
        // unrelated word.
        let mut rows: Vec<(&str, &str, Option<&str>)> = vec![
            ("upper case", "ON", None),
            ("lower case", "on", None),
            ("upper case, the other value", "OFF", None),
            ("lower case, the other value", "off", None),
            ("a declared value with a suffix", "Offline", None),
            ("a declared value with a trailing space", "On ", None),
            ("a declared value with a leading space", " Off", None),
            ("a prefix of a declared value", "Of", None),
            ("an empty value", "", None),
            ("an unrelated word", "Unknown", None),
        ];
        for value in ROUTING_CONTROL_STATE_VALUES {
            rows.push(("a value the model declares", value, Some(value)));
        }

        // The requirement clause every such refusal carries, spelled out rather than taken
        // from the constructor under test; the sentence carries the rejected token, so it is
        // built per row below.
        let expected_requirement = "Member must satisfy enum value set: [Off, On]";

        // The two places this model carries a `RoutingControlState`: the single update's own
        // member and a batch entry's.
        for member_path in [
            "RoutingControlState",
            "UpdateRoutingControlStateEntries.RoutingControlState",
        ] {
            for (case, value, expected) in &rows {
                let case = format!("{case} {value:?} at {member_path:?}");
                match (expected, routing_control_state(member_path, value)) {
                    // The switch asked for is the one whose wire form is the value read, so a
                    // mapping that answered the other value would fail here.
                    (Some(expected), Ok(actual)) => assert_eq!(
                        actual.as_wire(),
                        *expected,
                        "case {case}: expected the switch for {expected:?}, got {actual:?}"
                    ),
                    (None, Err(refusal)) => {
                        let expected_message = format!("Unexpected state {value}");
                        assert_eq!(
                            (refusal.message.as_str(), refusal.reason.as_deref()),
                            (
                                expected_message.as_str(),
                                Some(REASON_FIELD_VALIDATION_FAILED)
                            ),
                            "case {case}: expected this API's enum refusal, got {refusal:?}"
                        );
                        let named: Vec<(String, String)> = refusal
                            .fields
                            .iter()
                            .flatten()
                            .map(|field| (field.name.clone(), field.message.clone()))
                            .collect();
                        let expected_named =
                            vec![(member_path.to_string(), expected_requirement.to_string())];
                        assert_eq!(
                            named, expected_named,
                            "case {case}: expected the refusal to name {expected_named:?}, got \
                             {named:?}"
                        );
                    }
                    (expected, actual) => panic!(
                        "case {case}: expected {expected:?}, got {actual:?}"
                    ),
                }
            }
        }
    }

    /// RULE: the not-found refusal reports the ARN the request carried as the resource that
    /// was not found and the kind of resource a `RoutingControlArn` addresses, and words its
    /// sentence for how many resources the asking request addresses: it names that ARN for a
    /// request about ONE routing control, and says only that one or more was not found for a
    /// request about a set of them.
    #[test]
    fn the_not_found_refusal_reports_the_arn_the_request_carried() {
        // (case, the ARN a request carried)
        let rows = [
            (
                "a routing control ARN naming nothing",
                "arn:aws:route53-recovery-control::000000000000:controlpanel/p0/routingcontrol/r0",
            ),
            (
                "another partition's",
                "arn:aws-us-gov:route53-recovery-control::000000000000:controlpanel/p1/routingcontrol/r1",
            ),
            (
                "one carrying a Region",
                "arn:aws:route53-recovery-control:us-east-1:000000000000:controlpanel/p2/routingcontrol/r2",
            ),
        ];
        for (case, arn) in rows {
            // (what the asking request addresses, the sentence it is refused with)
            let worded = [
                (
                    AddressedResources::One,
                    format!("Routing Control '{arn}' not found"),
                ),
                (
                    AddressedResources::Set,
                    "One or more resources not found".to_string(),
                ),
            ];
            for (addressed, expected_message) in worded {
                let case = format!("{case}, addressing {addressed:?}");
                let refusal = routing_control_not_found(addressed, arn);
                assert_eq!(
                    refusal.message, expected_message,
                    "case {case:?}: expected message {expected_message:?}, got {:?}",
                    refusal.message
                );
                assert_eq!(
                    (refusal.resource_id.as_str(), refusal.resource_type.as_str()),
                    (arn, crate::state::ROUTING_CONTROL_RESOURCE_TYPE),
                    "case {case:?}: expected the ARN and the routing control resource type, got \
                     {refusal:?}"
                );
            }
        }
    }

    /// RULE: the store-unavailable refusal is the modelled server fault with this API's one
    /// sentence for it and the modelled retry hint, whichever handler could not reach the
    /// stores — it carries nothing of the request, so there is nothing for it to vary with.
    #[test]
    fn the_store_unavailable_refusal_states_one_sentence_and_the_modelled_retry_hint() {
        let refusal = registry_unavailable();
        assert_eq!(
            refusal.message, REGISTRY_UNAVAILABLE_MESSAGE,
            "case \"the store-unavailable refusal\": expected message \
             {REGISTRY_UNAVAILABLE_MESSAGE:?}, got {:?}",
            refusal.message
        );
        assert_eq!(
            refusal.retry_after_seconds, NO_RETRY_HINT,
            "case \"the store-unavailable refusal\": expected retry hint {NO_RETRY_HINT}, got {}",
            refusal.retry_after_seconds
        );
    }

    /// RULE: `Reason` and `Fields` are two reports of the same thing, so every refusal this
    /// API states either names the member whose value failed AND carries a member-level
    /// reason for it, or names none AND carries `other` — never one of the two.
    #[test]
    fn a_refusal_names_a_member_exactly_when_its_reason_is_about_one() {
        let sentence = "a sentence the caller reads".to_string();
        let requirement = "Member must satisfy the rule it failed".to_string();
        // (case, the refusal, the member it must name — `None` for a refusal about the
        // request as a whole).
        let rows: Vec<(&str, ValidationException, Option<&str>)> = vec![
            (
                "a value outside a modelled value set",
                routing_control_state_outside_value_set("RoutingControlState", "ON"),
                Some("RoutingControlState"),
            ),
            (
                "a value of a batch entry's member",
                member_value_refused("Entries.Arn", sentence.clone(), requirement.clone()),
                Some("Entries.Arn"),
            ),
            (
                "a value that could not be decoded",
                member_value_unparsable("NextToken", sentence.clone(), requirement),
                Some("NextToken"),
            ),
            ("about the request as a whole", request_refused(sentence.clone()), None),
            (
                "a deployed safety rule's refusal",
                safety_rule_violation(SafetyRuleViolation {
                    safety_rule_arn: "rule-a".to_string(),
                    message: sentence,
                }),
                None,
            ),
        ];

        for (case, refusal, named) in rows {
            let reason = refusal.reason.clone().unwrap_or_default();
            let members: Vec<String> = refusal
                .fields
                .iter()
                .flatten()
                .map(|field| field.name.clone())
                .collect();
            match named {
                // The member-level reasons are the modelled ones that report a member.
                Some(member_path) => assert_eq!(
                    (
                        [REASON_FIELD_VALIDATION_FAILED, REASON_CANNOT_PARSE]
                            .contains(&reason.as_str()),
                        members.as_slice()
                    ),
                    (true, [member_path.to_string()].as_slice()),
                    "case {case:?}: expected a member-level reason naming only \
                     {member_path:?}, got {reason:?} with {members:?}"
                ),
                None => assert_eq!(
                    (reason.as_str(), members.as_slice()),
                    (REASON_OTHER, [].as_slice()),
                    "case {case:?}: expected reason {REASON_OTHER:?} and no named member, \
                     got {reason:?} with {members:?}"
                ),
            }
        }
    }

    /// RULE: the safety-rule refusal carries the violation's own sentence, is about no
    /// member of the request, and so names none.
    #[test]
    fn the_safety_rule_refusal_carries_the_violation_sentence_and_names_no_member() {
        // (case, the violation a rule evaluation reported)
        let rows = [
            ("an assertion rule", "rule-a", "At least 2 routing controls must be On"),
            ("a gating rule", "rule-g", "Fewer than 1 routing control must be On"),
        ];
        for (case, rule, sentence) in rows {
            let refusal = safety_rule_violation(SafetyRuleViolation {
                safety_rule_arn: rule.to_string(),
                message: sentence.to_string(),
            });
            assert_eq!(
                refusal.message, sentence,
                "case {case:?}: expected the violation's sentence {sentence:?}, got {:?}",
                refusal.message
            );
            assert_eq!(
                refusal.reason.as_deref(),
                Some(REASON_OTHER),
                "case {case:?}: expected reason {REASON_OTHER:?}, got {:?}",
                refusal.reason
            );
            assert!(
                refusal.fields.is_none(),
                "case {case:?}: the refusal names no member, got {:?}",
                refusal.fields
            );
        }
    }
}
