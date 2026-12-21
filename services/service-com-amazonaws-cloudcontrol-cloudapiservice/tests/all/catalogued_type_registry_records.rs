// SPDX-License-Identifier: CC0-1.0

//! That a resource type the workspace records a provider HANDLER BLOCK for is a record of this
//! emulator's CloudFormation registry, whichever operation names it.
//!
//! The rule every case here holds the service to: **a record ABOUT a resource type is a record OF
//! it, so every type whose `handlers` block the workspace publishes is one the registry holds a
//! record for, and no operation that names such a type is refused as a type that cannot be found
//! — it is answered, or refused on the REQUEST's own merits: the action gate for an event the
//! provider declares no handler for, the `list` handler's own input requirements for a listing it
//! could not be called with, the resource's own existence for a read.**
//!
//! The two answers state different facts. `TypeNotFoundException` says the type name itself names
//! nothing, which sends a caller looking for a typo in a name that is correct and tells a client
//! that classifies it as permanent to give up; a refusal about the request says the call can
//! succeed once the caller changes what it carried. They also differ in class and in status, so
//! an SDK's retry and error classification differ with them.
//!
//! The table is not written here: it is EVERY type whose handler block
//! `service_common::cfn_provisioning` records — the one catalogue the registry reports a type's
//! `handlers` from — against every operation of this service, so the suite covers the whole
//! catalogue rather than the types one check happens to name, and the second axis differs along
//! the operation and along what else the request carries (a desired state, an identifier nothing
//! created, a model the list handler needs and one it does not).
//!
//! The sibling suites state the neighbouring halves: `registered_resource_types` what a type the
//! registry publishes NO record for is refused with, `unlistable_type_listing_gate` the listing's
//! own action gate, and `list_handler_resource_model` the wording of a listing the `list` handler
//! could not be called with. This one is about the registry RECORD those gates are reached
//! through.

use serde_json::{json, Map, Value};

use service_com_amazonaws_cloudcontrol_cloudapiservice::state::list_handler_required_properties;
use service_common::cfn_provisioning::{
    declared_handlers, handler, handler_catalogued_resource_types,
};

use super::emulator::{code, descriptions, message, Emulator};
use super::list_handler_resource_model::missing_input;
use super::unsupported_actions::inert_patch;

/// The modelled refusal of a type the registry holds no record for — the one answer no case here
/// may get.
const TYPE_NOT_FOUND: &str = "TypeNotFoundException";

/// The modelled refusal a fault in the REQUEST is stated with.
const INVALID_REQUEST: &str = "InvalidRequestException";

/// The status this service answers a refusal with.
const REFUSAL_STATUS: u16 = 400;

/// Every resource type whose provider handler block the workspace records, which is every type the
/// registry therefore holds a record for.
fn catalogued_types() -> Vec<&'static str> {
    handler_catalogued_resource_types().collect()
}

/// A resource model carrying every property `required` names, so a listing of a type whose `list`
/// handler needs them can be called at all. The value is immaterial: the handler's input schema
/// states which KEYS the model must carry.
fn model_carrying(required: &[&str]) -> Value {
    let mut model = Map::new();
    for property in required {
        model.insert((*property).to_string(), json!({}));
    }
    Value::Object(model)
}

/// Whether `body` reports the type as one that cannot be found, by either half of the refusal —
/// its error code or its sentence — so neither a code answered with another wording nor a wording
/// answered under another code passes.
fn reports_the_type_as_absent(body: &Value, type_name: &str) -> bool {
    code(body).contains(TYPE_NOT_FOUND)
        || message(body) == format!("The type '{type_name}' cannot be found.")
}

#[tokio::test]
async fn no_operation_reports_a_catalogued_type_as_one_that_cannot_be_found() {
    let emulator = Emulator::new();
    let catalogued = catalogued_types();
    assert!(
        catalogued.len() > 1,
        "expected the workspace to record a handler block for more than one type, got \
         {catalogued:?}"
    );

    for type_name in &catalogued {
        // A listing is asked twice: once carrying no model and once carrying whatever the type's
        // own `list` handler schema requires — so a type enumerated THROUGH a resource is covered
        // on both sides of its input requirement, and the type's existence is never what either
        // answer is about.
        let required = list_handler_required_properties(type_name).unwrap_or_default();
        let model = model_carrying(required);
        let answers = [
            (
                "CreateResource",
                emulator.create(type_name, &json!({}), None).await,
            ),
            (
                "GetResource",
                emulator.get(type_name, "nothing-created-this").await,
            ),
            (
                "ListResources carrying no model",
                emulator
                    .cc(
                        "ListResources",
                        Emulator::list_request(type_name, None, None, None),
                    )
                    .await,
            ),
            (
                "ListResources carrying the model its list handler needs",
                emulator
                    .cc(
                        "ListResources",
                        Emulator::list_request(type_name, None, None, Some(&model)),
                    )
                    .await,
            ),
            (
                "UpdateResource",
                emulator
                    .update(type_name, "nothing-created-this", &inert_patch(), None)
                    .await,
            ),
            (
                "DeleteResource",
                emulator.delete(type_name, "nothing-created-this").await,
            ),
        ];
        for (operation, (status, body)) in answers {
            let case = format!("{type_name} ({operation})");
            assert!(
                !reports_the_type_as_absent(&body, type_name),
                "case {case:?}: the registry holds a record for the type, so the answer must not \
                 report it as one that cannot be found, got {status} with body {body:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_listing_a_list_handler_cannot_be_called_with_is_refused_on_the_request() {
    let emulator = Emulator::new();
    // The rows: every catalogued type whose provider's `handlers.list.handlerSchema` records a
    // `required` property, so the table follows the catalogue rather than naming a type.
    let parameterised: Vec<(&'static str, &'static [&'static str])> = catalogued_types()
        .into_iter()
        .filter_map(|type_name| {
            list_handler_required_properties(type_name).map(|required| (type_name, required))
        })
        .collect();
    assert!(
        !parameterised.is_empty(),
        "expected the workspace to record at least one type whose list handler requires a \
         property of the model, got none"
    );

    for (type_name, required) in &parameterised {
        // Such a type declares the `list` handler in the first place — a requirement OF a handler
        // the provider does not publish would never be reached.
        assert!(
            declared_handlers(type_name).is_some_and(|handlers| handlers.contains(&handler::LIST)),
            "case {type_name:?}: a list handler input requirement is only reachable for a type \
             whose provider declares that handler, got {:?}",
            declared_handlers(type_name)
        );

        let (status, body) = emulator
            .cc(
                "ListResources",
                Emulator::list_request(type_name, None, None, None),
            )
            .await;
        // The property the refusal names is the FIRST the handler schema lists, which is the rule
        // the service states: a request missing several is always refused for the same one, in the
        // order that schema lists them.
        let expected = missing_input(type_name, required[0]);
        assert_eq!(
            (status, code(&body), message(&body)),
            (REFUSAL_STATUS, INVALID_REQUEST.to_string(), expected.clone()),
            "case {type_name:?}: expected HTTP {REFUSAL_STATUS} {INVALID_REQUEST} \
             {expected:?}, got {status} with body {body:?}"
        );

        // And the control: the same listing naming what the handler needs is SERVED, reporting the
        // empty inventory of an account that holds none of the type — so the refusal above is
        // about the request rather than about the type.
        let (status, served) = emulator
            .cc(
                "ListResources",
                Emulator::list_request(type_name, None, None, Some(&model_carrying(required))),
            )
            .await;
        assert_eq!(
            (status, code(&served)),
            (200, String::new()),
            "case {type_name:?}: a listing naming what the handler needs must be served, got \
             {served:?}"
        );
        assert!(
            descriptions(&served).is_empty(),
            "case {type_name:?}: nothing was created, so the page must be empty, got {served:?}"
        );
    }
}
