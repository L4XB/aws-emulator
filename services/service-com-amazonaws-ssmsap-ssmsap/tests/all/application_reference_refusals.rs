// SPDX-License-Identifier: CC0-1.0

//! How this service refuses a request naming an SAP application it does not hold, and
//! how `GetApplication` refuses a request that names no application at all.
//!
//! Two rules are pinned here:
//!
//! 1. A request naming an application this account and Region holds no registration for
//!    is refused with a message BUILT FROM THE REQUEST, at the status and error shape
//!    that operation models, in the wording that operation words the condition with — by
//!    EVERY operation the model gives an `ApplicationId`, whether it acts on the
//!    application, reads under it or lists over it. An operation that models
//!    `ResourceNotFoundException` answers `Application <ApplicationId> doesn't exist.`
//!    with it (404); an operation that models no not-found error answers the same
//!    condition with a `ValidationException` (400) — the lookup and read calls with the
//!    wording [`crate::application_lifecycle`] owns for the lookup members, and the
//!    application-scoped listing of operation records with its own.
//! 2. `GetApplication`'s missing-identifier refusal fires exactly when the request
//!    carries NONE of the identifier members the model gives it — and a request that
//!    carries any one of them is never refused for a missing identifier.
//!
//! The tables span what each rule generalises over: the operation, the optional members
//! the request carries, the status/shape pair the operation models, which identifier
//! members are present, and the form of the `ApplicationId` itself (shortest and longest,
//! every character class the modelled pattern admits, digits only, a case-differing
//! spelling). The recorded `sim2real-probe-ssm-sap-ctrl-…` id is ONE row. Which
//! operations rule 1 has to be asked of is READ OFF the shipped model rather than
//! remembered here, so an operation that takes an `ApplicationId` cannot be left out of
//! the census (see
//! [`the_census_spans_every_operation_the_model_gives_an_application_id`]). References
//! arriving as an `ApplicationArn` or an `AppRegistryArn` are pinned by
//! [`crate::application_lifecycle`] and are not restated here.
//!
//! Every call goes through `MultiServiceRouter::dispatch` (the harness
//! `tests/all/application_lifecycle.rs` owns), so the restJson1 routing, the boundary
//! constraint walk, the handler and the error serialization all run as they do in the
//! emulator binary.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use serde_json::{json, Value};
use service_com_amazonaws_ssmsap_ssmsap::ops::types::CONNECTED_ENTITY_TYPE_VALUES;
use service_com_amazonaws_ssmsap_ssmsap::state::TRANSITION_SPAN;

use crate::application_lifecycle::{valid_registration, Emulator, Reply};
use crate::filter_operator_model_contract::{model, NAMESPACE};
use crate::validation_message_rendering::{message, VALIDATION_EXCEPTION};

/// The modelled error code `StartApplication` and `StopApplication` declare for an
/// application that is not registered (`smithy_query(query="operation",
/// operation="StartApplication")`: `ResourceNotFoundException`, `@httpError 404`).
const RESOURCE_NOT_FOUND_EXCEPTION: &str = "ResourceNotFoundException";

/// The region the harness signs for, so an application ARN this test builds is the one
/// `RegisterApplication` mints.
const REGION: &str = "us-east-1";

/// The account every emulated ARN and account-scoped refusal carries, from the core's
/// single source of truth.
const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// An id this suite registers, so the positive rows have a real application to name.
const REGISTERED_ID: &str = "HDB-TEST";

/// What an operation that models `ResourceNotFoundException` reports for an application
/// that is not registered, as the `ssm-sap` application-control recordings show it: the
/// `ApplicationId` the REQUEST carried, inside a fixed template. The control calls, the
/// settings update and the application-scoped listings that model that error all state
/// it.
fn not_found_refusal_message(reference: &str) -> String {
    format!("Application {reference} doesn't exist.")
}

/// What an operation modelling no `ResourceNotFoundException` reports for the same
/// condition: the account the call ran in and the reference the request carried. The
/// wording is the one `tests/all/application_lifecycle.rs` pins on the lookup members,
/// and the one every read under an application states for an id that resolves to nothing.
fn validation_refusal_message(reference: &str) -> String {
    format!("No registered application found for account: {ACCOUNT}, and application: {reference}")
}

/// What the application-scoped listing of operation records reports for the same
/// condition: this service words it PER OPERATION, and `ListOperations` states that the
/// application the request named does not exist, the id quoted and nothing of the account
/// or Region the call reached in the text. `tests/all/validation_refusal_wording.rs` spans
/// that rule; this row is it beside the other operations that take an `ApplicationId`.
fn listing_refusal_message(reference: &str) -> String {
    format!("The application '{reference}' does not exist")
}

/// The ARN `RegisterApplication` mints for `id`.
fn application_arn(id: &str) -> String {
    format!("arn:aws:ssm-sap:{REGION}:{ACCOUNT}:application/{id}")
}

/// An AWS Service Catalog AppRegistry ARN, inside the modelled `AppRegistryArn` pattern
/// `^arn:aws:servicecatalog:[a-z0-9:\/-]+$`. No application in this emulator is
/// registered through AppRegistry, so it resolves to nothing.
const APP_REGISTRY_ARN: &str = "arn:aws:servicecatalog:us-east-1:000000000000:/applications/abc";

/// Register a minimal HANA application and wait out the status change the clock owes it,
/// so a later `StartApplication` is not refused for an operation already under way.
async fn register_settled(emulator: &Emulator, id: &str) {
    let reply = emulator
        .send("/register-application", valid_registration(id, "HANA"))
        .await;
    assert_eq!(
        reply.status, 200,
        "case {id:?}: expected 200 from RegisterApplication, got {reply:?}"
    );
    // The emulator never sleeps; this is the test waiting for the clock, which is the
    // only thing that can make the pending change due.
    tokio::time::sleep(TRANSITION_SPAN + Duration::from_millis(300)).await;
}

/// One operation that refuses an `ApplicationId` naming nothing: its label, the operation
/// shape the model declares it as, its URI path, how the request carrying `reference` is
/// built, the status and error code the model declares for that refusal, and the message
/// that refusal must state.
struct Refusal {
    label: &'static str,
    /// The operation's name in the shipped model, so the census below can be checked
    /// against the model rather than against this file.
    operation: &'static str,
    path: &'static str,
    body: fn(&str) -> Value,
    status: u16,
    code: &'static str,
    message: fn(&str) -> String,
}

/// The rows: every implemented operation the model gives an `ApplicationId` and that
/// refuses one naming no registered application — the ones that act on the application,
/// the ones that read a resource under it, and the ones that list over it — except the
/// operation in [`CREATES_THE_REGISTRATION`], which has no such refusal to make. The two
/// `StopApplication` rows differ in the optional members they carry, so the refusal is
/// shown to be the reference's and not the switches'; the other rows carry the smallest
/// body that reaches the application lookup.
///
/// That the census really is complete is not a claim this doc makes alone:
/// [`the_census_spans_every_operation_the_model_gives_an_application_id`] reads the
/// operations out of the shipped model and requires each one to be a row here, so a
/// handler added or reworded later is checked against a census that contains it.
fn id_refusals() -> Vec<Refusal> {
    vec![
        Refusal {
            label: "StartApplication",
            operation: "StartApplication",
            path: "/start-application",
            body: |reference| json!({ "ApplicationId": reference }),
            status: 404,
            code: RESOURCE_NOT_FOUND_EXCEPTION,
            message: not_found_refusal_message,
        },
        Refusal {
            label: "StopApplication",
            operation: "StopApplication",
            path: "/stop-application",
            body: |reference| json!({ "ApplicationId": reference }),
            status: 404,
            code: RESOURCE_NOT_FOUND_EXCEPTION,
            message: not_found_refusal_message,
        },
        Refusal {
            label: "StartApplicationRefresh",
            operation: "StartApplicationRefresh",
            path: "/start-application-refresh",
            body: |reference| json!({ "ApplicationId": reference }),
            status: 404,
            code: RESOURCE_NOT_FOUND_EXCEPTION,
            message: not_found_refusal_message,
        },
        Refusal {
            label: "StopApplication with every switch set",
            operation: "StopApplication",
            path: "/stop-application",
            body: |reference| {
                json!({
                    "ApplicationId": reference,
                    // The model's only `ConnectedEntityType` value.
                    "StopConnectedEntity": CONNECTED_ENTITY_TYPE_VALUES[0],
                    "IncludeEc2InstanceShutdown": true,
                })
            },
            status: 404,
            code: RESOURCE_NOT_FOUND_EXCEPTION,
            message: not_found_refusal_message,
        },
        Refusal {
            // The settings update acts on the application it names, so it reports the
            // same 404 the other control calls do. It needs a setting to change, or it
            // refuses the empty request before it resolves anything.
            label: "UpdateApplicationSettings",
            operation: "UpdateApplicationSettings",
            path: "/update-application-settings",
            body: |reference| {
                json!({
                    "ApplicationId": reference,
                    "CredentialsToAddOrUpdate": [{
                        "DatabaseName": "TNT1",
                        "CredentialType": "ADMIN",
                        "SecretId": "sap/tnt1/admin",
                    }],
                })
            },
            status: 404,
            code: RESOURCE_NOT_FOUND_EXCEPTION,
            message: not_found_refusal_message,
        },
        Refusal {
            label: "StartConfigurationChecks",
            operation: "StartConfigurationChecks",
            path: "/start-configuration-checks",
            body: |reference| json!({ "ApplicationId": reference }),
            status: 404,
            code: RESOURCE_NOT_FOUND_EXCEPTION,
            message: not_found_refusal_message,
        },
        Refusal {
            // An application-scoped listing that DOES model the not-found error reports
            // the condition as that 404, like the control calls and unlike the listing of
            // operation records below.
            label: "ListConfigurationCheckOperations",
            operation: "ListConfigurationCheckOperations",
            path: "/list-configuration-check-operations",
            body: |reference| json!({ "ApplicationId": reference }),
            status: 404,
            code: RESOURCE_NOT_FOUND_EXCEPTION,
            message: not_found_refusal_message,
        },
        Refusal {
            // `ApplicationId` is OPTIONAL here: a request that names one scopes the
            // listing to that application, so an id naming none is refused rather than
            // answered with the components of every application.
            label: "ListComponents scoped to an application",
            operation: "ListComponents",
            path: "/list-components",
            body: |reference| json!({ "ApplicationId": reference }),
            status: 404,
            code: RESOURCE_NOT_FOUND_EXCEPTION,
            message: not_found_refusal_message,
        },
        Refusal {
            label: "ListDatabases scoped to an application",
            operation: "ListDatabases",
            path: "/list-databases",
            body: |reference| json!({ "ApplicationId": reference }),
            status: 404,
            code: RESOURCE_NOT_FOUND_EXCEPTION,
            message: not_found_refusal_message,
        },
        Refusal {
            // Models no `ResourceNotFoundException`, so the same condition is a 400
            // `ValidationException` here, with the service's wording for it.
            label: "DeregisterApplication",
            operation: "DeregisterApplication",
            path: "/deregister-application",
            body: |reference| json!({ "ApplicationId": reference }),
            status: 400,
            code: VALIDATION_EXCEPTION,
            message: validation_refusal_message,
        },
        Refusal {
            label: "GetApplication by ApplicationId",
            operation: "GetApplication",
            path: "/get-application",
            body: |reference| json!({ "ApplicationId": reference }),
            status: 400,
            code: VALIDATION_EXCEPTION,
            message: validation_refusal_message,
        },
        Refusal {
            // A read UNDER the application: the application is what fails to resolve,
            // before any component is looked for, and this operation models no
            // `ResourceNotFoundException` either.
            label: "GetComponent",
            operation: "GetComponent",
            path: "/get-component",
            body: |reference| {
                json!({
                    "ApplicationId": reference,
                    // Inside the modelled `ComponentId` pattern `^[\w\d-]+$`.
                    "ComponentId": "HDB-HANA",
                })
            },
            status: 400,
            code: VALIDATION_EXCEPTION,
            message: validation_refusal_message,
        },
        Refusal {
            // The other read under the application. Every member of it is optional, so
            // the body carries the whole path of ids a database is named by — otherwise
            // the request names no database and is refused for that instead.
            label: "GetDatabase by the path of ids",
            operation: "GetDatabase",
            path: "/get-database",
            body: |reference| {
                json!({
                    "ApplicationId": reference,
                    "ComponentId": "HDB-HANA",
                    // Inside the modelled `DatabaseId` pattern `[\w\d]+$`.
                    "DatabaseId": "HDB",
                })
            },
            status: 400,
            code: VALIDATION_EXCEPTION,
            message: validation_refusal_message,
        },
        Refusal {
            // Also models no `ResourceNotFoundException`, so the application-scoped
            // listing of operation records answers the same condition with a 400 — in its
            // OWN wording for it.
            label: "ListOperations",
            operation: "ListOperations",
            path: "/list-operations",
            body: |reference| json!({ "ApplicationId": reference }),
            status: 400,
            code: VALIDATION_EXCEPTION,
            message: listing_refusal_message,
        },
    ]
}

/// The ONE operation the model gives an `ApplicationId` that is NOT in the census above:
/// it CREATES the registration every other operation resolves, so an id naming no
/// registered application is the condition it serves rather than one it refuses — what it
/// refuses is the opposite, an id that IS registered already
/// (`crate::register_application_conditional_requirements` pins that `ConflictException`).
const CREATES_THE_REGISTRATION: &str = "RegisterApplication";

/// The shape the model declares under the shape id `shape_id`.
fn shape<'a>(model: &'a Value, shape_id: &str) -> &'a Value {
    model
        .get("shapes")
        .and_then(|shapes| shapes.get(shape_id))
        .unwrap_or_else(|| panic!("the model must declare {shape_id}"))
}

/// The last segment of a shape id: the name an operation is known by beside its
/// namespace.
fn short_name(shape_id: &str) -> String {
    shape_id
        .split('#')
        .next_back()
        .unwrap_or(shape_id)
        .to_string()
}

/// The operations the model BINDS to this service, by their short names.
fn modelled_operations(model: &Value) -> BTreeSet<String> {
    let shapes = model
        .get("shapes")
        .and_then(Value::as_object)
        .expect("the shipped model declares shapes");
    let service = shapes
        .values()
        .find(|shape| shape.get("type").and_then(Value::as_str) == Some("service"))
        .expect("the shipped model declares this service");
    service
        .get("operations")
        .and_then(Value::as_array)
        .expect("the service binds operations")
        .iter()
        .filter_map(|binding| binding.get("target").and_then(Value::as_str))
        .map(short_name)
        .collect()
}

/// The shapes the members of the structure `structure_id` target, by member name.
fn member_targets(model: &Value, structure_id: &str) -> BTreeMap<String, String> {
    shape(model, structure_id)
        .get("members")
        .and_then(Value::as_object)
        .map(|members| {
            members
                .iter()
                .filter_map(|(name, member)| {
                    let target = member.get("target").and_then(Value::as_str)?;
                    Some((name.clone(), target.to_string()))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The shape id of `operation`'s input or output, whichever `side` names.
fn io_shape_id(model: &Value, operation: &str, side: &str) -> Option<String> {
    shape(model, &format!("{NAMESPACE}#{operation}"))
        .get(side)
        .and_then(|io| io.get("target"))
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// The operations of this service whose INPUT carries a member targeting the modelled
/// `ApplicationId` — the ones rule 1 has to be asked of, read off the shipped model rather
/// than remembered.
fn operations_taking_an_application_id(model: &Value) -> BTreeSet<String> {
    let application_id = format!("{NAMESPACE}#ApplicationId");
    modelled_operations(model)
        .into_iter()
        .filter(|operation| {
            io_shape_id(model, operation, "input").is_some_and(|input| {
                member_targets(model, &input)
                    .values()
                    .any(|target| *target == application_id)
            })
        })
        .collect()
}

/// Whether `operation` declares the modelled `ResourceNotFoundException`, which is what
/// decides the family it answers an unresolvable application reference on.
fn declares_not_found(model: &Value, operation: &str) -> bool {
    let not_found = format!("{NAMESPACE}#{RESOURCE_NOT_FOUND_EXCEPTION}");
    shape(model, &format!("{NAMESPACE}#{operation}"))
        .get("errors")
        .and_then(Value::as_array)
        .is_some_and(|errors| {
            errors
                .iter()
                .filter_map(|error| error.get("target").and_then(Value::as_str))
                .any(|target| target == not_found)
        })
}

/// The URI the model binds `operation` to.
fn modelled_uri(model: &Value, operation: &str) -> String {
    shape(model, &format!("{NAMESPACE}#{operation}"))
        .get("traits")
        .and_then(|traits| traits.get("smithy.api#http"))
        .and_then(|http| http.get("uri"))
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("the model must bind {operation} to a URI"))
        .to_string()
}

/// The members `operation`'s OUTPUT reports — the values a refusal of it must report none
/// of.
///
/// A member spelling the restJson1 error body's own diagnostic field is left out: the
/// refusal states its wording THERE, which is what the assertion above it reads, so such
/// a member says nothing about whether the operation answered
/// (`UpdateApplicationSettingsOutput$Message` is one).
fn output_members(model: &Value, operation: &str) -> Vec<String> {
    io_shape_id(model, operation, "output")
        .map(|output| {
            member_targets(model, &output)
                .into_keys()
                .filter(|member| !member.eq_ignore_ascii_case("message"))
                .collect()
        })
        .unwrap_or_default()
}

/// References inside the modelled `ApplicationId` class (`@length(1, 60)`,
/// `@pattern ^[\w\d\.-]+$`, from `smithy_query(query="operation",
/// operation="StartApplication")`) that name no registered application: the shortest, the
/// longest, every character class the pattern admits, the recorded probe id, and the
/// registered id spelled in another case.
fn unregistered_ids() -> Vec<String> {
    vec![
        "NO-SUCH".to_string(),
        // The recorded instance: ONE row of the class.
        "sim2real-probe-ssm-sap-ctrl-dd8b8c28".to_string(),
        // The minimum modelled length.
        "a".to_string(),
        // Word characters, digits, a dot, a hyphen and an underscore.
        "app.1-2_3".to_string(),
        // Digits only.
        "0".to_string(),
        // The maximum modelled length.
        "L".repeat(60),
        // The registered id in another case: the lookup is exact, and the refusal echoes
        // what the CALLER sent rather than what is stored.
        REGISTERED_ID.to_lowercase(),
    ]
}

/// RULE 1: a request naming an application this account and Region holds no registration
/// for is refused with a message built from the request, at the status and error shape the
/// operation models — `Application <ApplicationId> doesn't exist.` with the 404
/// `ResourceNotFoundException` the operations that declare one model, and the service's
/// 400 `ValidationException` wording where none is modelled — by every operation of the
/// census.
#[tokio::test]
async fn an_unregistered_application_id_is_refused_with_the_request_derived_wording() {
    let emulator = Emulator::new();
    register_settled(&emulator, REGISTERED_ID).await;
    let model = model();

    for refusal in id_refusals() {
        // What the operation would have reported had it answered, read off the model: a
        // refusal reports none of it, whichever operation it came from.
        let reported = output_members(&model, refusal.operation);
        for reference in unregistered_ids() {
            let case = format!("{} / {reference:?}", refusal.label);
            let reply = emulator.send(refusal.path, (refusal.body)(&reference)).await;

            assert_eq!(
                reply.status, refusal.status,
                "case {case}: expected {}, got {reply:?}",
                refusal.status
            );
            assert_eq!(
                reply.code(),
                refusal.code,
                "case {case}: expected {}, got {reply:?}",
                refusal.code
            );

            let actual = message(&reply);
            let expected = (refusal.message)(&reference);
            assert_eq!(
                actual, expected,
                "case {case}: expected {expected:?}, got {actual:?}"
            );
            for member in &reported {
                assert!(
                    reply.member(member).is_none(),
                    "case {case}: a refused reference may mint or report nothing, got \
                     {member} in {reply:?}"
                );
            }
        }
    }

    // The registered application is untouched by every refusal above: it is still
    // readable, and it is NOT reported as missing.
    let fetched = emulator
        .send("/get-application", json!({ "ApplicationId": REGISTERED_ID }))
        .await;
    assert_eq!(
        fetched.status, 200,
        "case {REGISTERED_ID:?}: the registered application is still readable, got {fetched:?}"
    );
    let started = emulator
        .send(
            "/start-application",
            json!({ "ApplicationId": REGISTERED_ID }),
        )
        .await;
    assert_eq!(
        started.status, 200,
        "case {REGISTERED_ID:?}: a registered application starts, got {started:?}"
    );
}

/// RULE 1, as a CENSUS: the operations rule 1 is asked of are every operation the model
/// gives an `ApplicationId`, save the one that creates the registration the others
/// resolve — so the table above cannot be short of an operation the model gives one, and
/// each of its rows is on the path and the error family that operation's own model
/// declares.
///
/// The expectation is derived from the shipped model
/// (`smithy-model/com-amazonaws-ssmsap-ssmsap.json`) rather than written out beside the
/// assertion, so an operation that gains or loses an `ApplicationId`, a URI binding or a
/// `ResourceNotFoundException` moves the census with it instead of leaving a hand-copied
/// list to be trusted.
#[test]
fn the_census_spans_every_operation_the_model_gives_an_application_id() {
    let model = model();
    let modelled = operations_taking_an_application_id(&model);
    let census: BTreeSet<String> = id_refusals()
        .iter()
        .map(|refusal| refusal.operation.to_string())
        .collect();

    // The creator is one of the operations the model gives an `ApplicationId`, and it is
    // left out by NAME rather than silently.
    assert!(
        modelled.contains(CREATES_THE_REGISTRATION),
        "case {CREATES_THE_REGISTRATION:?}: expected the model to give it an ApplicationId, \
         got {modelled:?}"
    );
    assert!(
        !census.contains(CREATES_THE_REGISTRATION),
        "case {CREATES_THE_REGISTRATION:?}: it registers the application rather than \
         resolving one, so it has no such refusal to make, got {census:?}"
    );

    let expected: BTreeSet<String> = modelled
        .iter()
        .filter(|operation| *operation != CREATES_THE_REGISTRATION)
        .cloned()
        .collect();
    assert_eq!(
        census, expected,
        "case \"the census\": expected a row for every operation the model gives an \
         ApplicationId ({expected:?}), got {census:?}"
    );

    for refusal in id_refusals() {
        let case = refusal.label;
        let uri = modelled_uri(&model, refusal.operation);
        assert_eq!(
            refusal.path, uri,
            "case {case:?}: expected the URI the model binds {} to ({uri:?}), got {:?}",
            refusal.operation, refusal.path
        );

        // The family is the operation's MODEL's: it reports the condition as the 404 when
        // it declares `ResourceNotFoundException`, and as the 400 `ValidationException`
        // every operation of this service declares when it does not.
        let expected = if declares_not_found(&model, refusal.operation) {
            (404, RESOURCE_NOT_FOUND_EXCEPTION)
        } else {
            (400, VALIDATION_EXCEPTION)
        };
        assert_eq!(
            (refusal.status, refusal.code),
            expected,
            "case {case:?}: expected the family {} declares ({expected:?}), got {:?}",
            refusal.operation,
            (refusal.status, refusal.code)
        );
    }
}

/// The wording `GetApplication` reports when the request names no application at all.
/// Recorded AWS behaviour for this operation: no request value goes into it, so the
/// recording is the only evidence of the text, and a constant is the only form it can
/// take.
const MISSING_IDENTIFIER_MESSAGE: &str = "applicationId or applicationArn need to be specified";

/// RULE 2: the missing-identifier refusal fires exactly on the request that carries NONE
/// of `GetApplication`'s identifier members, and never on one that carries any of them.
///
/// The table is every subset of the three identifier members the model gives the
/// operation (`smithy_query(query="operation", operation="GetApplication")`:
/// `ApplicationId`, `ApplicationArn`, `AppRegistryArn`) — all eight.
#[tokio::test]
async fn get_application_refuses_only_the_request_that_names_no_identifier() {
    let emulator = Emulator::new();
    register_settled(&emulator, REGISTERED_ID).await;
    let arn = application_arn(REGISTERED_ID);

    for members in 0u8..8 {
        let mut body = serde_json::Map::new();
        if members & 0b001 != 0 {
            body.insert("ApplicationId".to_string(), json!(REGISTERED_ID));
        }
        if members & 0b010 != 0 {
            body.insert("ApplicationArn".to_string(), json!(arn));
        }
        if members & 0b100 != 0 {
            body.insert("AppRegistryArn".to_string(), json!(APP_REGISTRY_ARN));
        }
        let case = format!("identifier members {members:03b}");
        let reply = emulator.send("/get-application", Value::Object(body)).await;

        if members == 0 {
            assert_eq!(
                reply.status, 400,
                "case {case}: a request naming no application is refused, got {reply:?}"
            );
            assert_eq!(
                reply.code(),
                VALIDATION_EXCEPTION,
                "case {case}: expected {VALIDATION_EXCEPTION}, got {reply:?}"
            );
            let actual = message(&reply);
            assert_eq!(
                actual, MISSING_IDENTIFIER_MESSAGE,
                "case {case}: expected {MISSING_IDENTIFIER_MESSAGE:?}, got {actual:?}"
            );
            continue;
        }

        // Any identifier member present is an identifier the operation considers, so the
        // missing-identifier refusal must not fire.
        let stated = stated_message(&reply);
        assert_ne!(
            stated.as_deref(),
            Some(MISSING_IDENTIFIER_MESSAGE),
            "case {case}: an identifier IS present, got {reply:?}"
        );

        // `ApplicationId` and `ApplicationArn` name the registered application, so the
        // subsets carrying only those are answered; every member present NARROWS what the
        // lookup matches (`tests/all/application_reference_narrowing.rs` spans that rule),
        // so any subset carrying this AppRegistry ARN — which this Region's registration
        // does not answer — resolves to nothing whatever the other members name, and is
        // refused as an unresolvable reference rather than as a missing one.
        if members & 0b100 == 0 {
            assert_eq!(
                reply.status, 200,
                "case {case}: a resolvable reference is answered, got {reply:?}"
            );
            assert_eq!(
                reply
                    .member("Application")
                    .and_then(|application| application.get("Id"))
                    .and_then(Value::as_str),
                Some(REGISTERED_ID),
                "case {case}: expected the registered application, got {reply:?}"
            );
        } else {
            // The refusal has ONE slot for the reference, filled in member order.
            let reference = if members & 0b001 != 0 {
                REGISTERED_ID
            } else if members & 0b010 != 0 {
                arn.as_str()
            } else {
                APP_REGISTRY_ARN
            };
            assert_eq!(
                reply.status, 400,
                "case {case}: an AppRegistry ARN matching nothing is refused, got {reply:?}"
            );
            assert_eq!(
                stated.as_deref(),
                Some(validation_refusal_message(reference).as_str()),
                "case {case}: expected the unresolved-reference wording, got {reply:?}"
            );
        }
    }
}

/// The failure message a reply states, if it states one. Unlike the shared `message`,
/// this tolerates a success, so a row that is answered rather than refused is read with
/// the same helper.
fn stated_message(reply: &Reply) -> Option<String> {
    reply
        .body
        .get("message")
        .and_then(Value::as_str)
        .or_else(|| reply.body.get("Message").and_then(Value::as_str))
        .map(str::to_string)
}
