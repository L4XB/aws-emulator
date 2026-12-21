// SPDX-License-Identifier: CC0-1.0

//! How `GetApplication` resolves a reference spread over SEVERAL of its optional
//! identifier members, driven over the wire.
//!
//! RULE: every identifier member a request carries NARROWS what the lookup matches — an
//! `ApplicationId` named must be the application's id, an `ApplicationArn` named must be
//! its ARN and an `AppRegistryArn` named must be the AppRegistry ARN its registration is
//! recorded under — so a reference whose members all name ONE application resolves that
//! application whichever subset of them it carries, and a reference whose members name
//! different applications (or an application this Region does not hold) resolves to
//! nothing and is refused. This is the rule the crate's other reference spread over
//! several optional members already follows (`GetDatabase`, whose `DatabaseArn`,
//! `DatabaseId`, `ComponentId` and `ApplicationId` each narrow the database matched);
//! nothing here is decided by the ORDER the members are read in.
//!
//! The table spans what the rule generalises over: which of the three members the request
//! carries (every non-empty subset of them), which carried member is the one that names
//! something else, and whether that something else is another application of this Region
//! or no application at all. Every single-member lookup is one row of the agreeing table,
//! so the rows the suites `tests/all/app_registry_arn.rs` and
//! `tests/all/application_reference_refusals.rs` already pin are the degenerate case here.
//!
//! Every call goes through `MultiServiceRouter::dispatch` (the harness
//! `tests/all/application_lifecycle.rs` owns), so the restJson1 routing, the boundary
//! constraint walk, the handler and the response serialization all run exactly as they do
//! in the emulator binary. Nothing reaches into `crate::state`: an identifier is only
//! believed to name an application when `GetApplication` reports that application back.

use serde_json::{json, Map, Value};

use crate::application_lifecycle::{valid_registration, Emulator, REGION};
use crate::database_arn_region_scope::wait_until_activated;
use crate::validation_message_rendering::{message, VALIDATION_EXCEPTION};

/// The account every emulated ARN and account-scoped refusal carries, from the core's
/// single source of truth.
const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// The status the clock owes a registration whose discovery succeeded, which every row
/// waits for so two reads of the same application compare as values.
const ACTIVATED: &str = "ACTIVATED";

/// The applications this suite registers: the lookups have each other's identifiers to
/// tell their own from. The `ApplicationId` forms differ (hyphenated upper case, lower
/// case, dotted) so no row depends on one spelling.
const REGISTERED_IDS: &[&str] = &["HDB-TEST", "hdb-other", "abap.app.01"];

/// An `ApplicationId` this suite never registers, in the form the model admits
/// (`ApplicationId`, len 1..60, pattern `^[\w\d\.-]+$`).
const UNREGISTERED_ID: &str = "HDB-GONE";

/// The AppRegistry application id of a reference naming no registration of this Region.
/// Lower case and digits only, so the ARN built from it has the modelled
/// `AppRegistryArn` form (`^arn:aws:servicecatalog:[a-z0-9:\/-]+$`).
const UNREGISTERED_APP_REGISTRY_ID: &str = "0f4b2c8a9d1e4f7a8b3c5d6e7f809123";

/// One of the three identifier members `GetApplication` takes, as the model names them:
/// `smithy_query(query="operation", operation="GetApplication")` gives it `ApplicationId`,
/// `ApplicationArn` and `AppRegistryArn`, every one of them optional.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Identifier {
    ApplicationId,
    ApplicationArn,
    AppRegistryArn,
}

/// The identifier members in the order the operation's refusal reads them, which is also
/// the order the subsets below are built in.
const IDENTIFIERS: [Identifier; 3] = [
    Identifier::ApplicationId,
    Identifier::ApplicationArn,
    Identifier::AppRegistryArn,
];

impl Identifier {
    /// The member name on the wire, spelled as the model spells it.
    fn member(self) -> &'static str {
        match self {
            Identifier::ApplicationId => "ApplicationId",
            Identifier::ApplicationArn => "ApplicationArn",
            Identifier::AppRegistryArn => "AppRegistryArn",
        }
    }
}

/// What one application answers each identifier member with.
#[derive(Clone, Debug)]
struct Reference {
    /// How an assertion names the application this reference belongs to.
    name: String,
    application_id: String,
    application_arn: String,
    app_registry_arn: String,
}

impl Reference {
    fn value(&self, which: Identifier) -> &str {
        match which {
            Identifier::ApplicationId => &self.application_id,
            Identifier::ApplicationArn => &self.application_arn,
            Identifier::AppRegistryArn => &self.app_registry_arn,
        }
    }
}

/// Register `application_id`, wait out the status the clock owes it, and read back the
/// three identifiers it answers — none of them assumed, all of them reported.
async fn register(emulator: &Emulator, application_id: &str) -> Reference {
    let registered = emulator
        .send(
            "/register-application",
            valid_registration(application_id, "HANA"),
        )
        .await;
    assert_eq!(
        registered.status, 200,
        "case {application_id:?}: expected 200 from RegisterApplication, got {registered:?}"
    );
    wait_until_activated(emulator, application_id, REGION, application_id).await;

    let read = emulator
        .send(
            "/get-application",
            json!({ "ApplicationId": application_id }),
        )
        .await;
    assert_eq!(
        read.app_str("Status"),
        ACTIVATED,
        "case {application_id:?}: expected the settled status, got {read:?}"
    );
    let reference = Reference {
        name: application_id.to_string(),
        application_id: read.app_str("Id").to_string(),
        application_arn: read.app_str("Arn").to_string(),
        app_registry_arn: read.app_str("AppRegistryArn").to_string(),
    };
    for which in IDENTIFIERS {
        assert!(
            !reference.value(which).is_empty(),
            "case {application_id:?}: GetApplication must report {}, got {read:?}",
            which.member()
        );
    }
    reference
}

/// A reference every member of which names no application of this Region: a well-formed
/// id, the application ARN that id would be registered under, and an AppRegistry
/// application ARN of this account and Region.
fn unregistered() -> Reference {
    Reference {
        name: UNREGISTERED_ID.to_string(),
        application_id: UNREGISTERED_ID.to_string(),
        application_arn: format!("arn:aws:ssm-sap:{REGION}:{ACCOUNT}:application/{UNREGISTERED_ID}"),
        app_registry_arn: format!(
            "arn:aws:servicecatalog:{REGION}:{ACCOUNT}:/applications/{UNREGISTERED_APP_REGISTRY_ID}"
        ),
    }
}

/// Every non-empty subset of the identifier members, in member order.
fn subsets() -> Vec<Vec<Identifier>> {
    (1u8..(1 << IDENTIFIERS.len()))
        .map(|mask| {
            IDENTIFIERS
                .into_iter()
                .enumerate()
                .filter(|(index, _)| mask & (1u8 << index) != 0)
                .map(|(_, which)| which)
                .collect()
        })
        .collect()
}

/// The `GetApplication` body carrying exactly `values`.
fn request(values: &[(Identifier, String)]) -> Value {
    let mut body = Map::new();
    for (which, value) in values {
        body.insert(which.member().to_string(), json!(value));
    }
    Value::Object(body)
}

/// How a row names itself: the member/value pairs the request carried.
fn label(values: &[(Identifier, String)]) -> String {
    values
        .iter()
        .map(|(which, value)| format!("{}={value}", which.member()))
        .collect::<Vec<_>>()
        .join(", ")
}

/// What the refusal quotes: the application reference the request carried, read in member
/// order — the ONE slot this service's wording for an unanswered reference has.
fn refusal_message(values: &[(Identifier, String)]) -> String {
    let reference = IDENTIFIERS
        .into_iter()
        .find_map(|which| {
            values
                .iter()
                .find(|(member, _)| *member == which)
                .map(|(_, value)| value.clone())
        })
        .unwrap_or_default();
    format!("No registered application found for account: {ACCOUNT}, and application: {reference}")
}

/// RULE, first half: an absent member narrows nothing, so every subset of the identifier
/// members that names ONE application resolves that application — and answers exactly what
/// the `ApplicationId` alone answers.
#[tokio::test]
async fn every_subset_of_identifiers_naming_one_application_resolves_it() {
    let emulator = Emulator::new();
    let mut registered = Vec::new();
    for application_id in REGISTERED_IDS {
        registered.push(register(&emulator, application_id).await);
    }

    for application in &registered {
        let by_id = emulator
            .send(
                "/get-application",
                json!({ "ApplicationId": &application.application_id }),
            )
            .await;
        assert_eq!(
            by_id.status, 200,
            "case {:?}: expected 200 resolving by ApplicationId alone, got {by_id:?}",
            application.name
        );

        for subset in subsets() {
            let values: Vec<(Identifier, String)> = subset
                .iter()
                .map(|which| (*which, application.value(*which).to_string()))
                .collect();
            let case = label(&values);
            let reply = emulator.send("/get-application", request(&values)).await;
            assert_eq!(
                reply.status, 200,
                "case {case:?}: every member names this application, got {reply:?}"
            );
            assert_eq!(
                reply.app_str("Id"),
                application.application_id,
                "case {case:?}: expected the application every member names, got {reply:?}"
            );
            assert_eq!(
                reply.body, by_id.body,
                "case {case:?}: the extra members narrow to the same application, got {reply:?} vs {by_id:?}"
            );
        }
    }
}

/// RULE, second half: a reference whose members name different applications — or an
/// application this Region holds no registration for — resolves to nothing, whichever of
/// its members would have answered on its own and whichever position that member is in.
#[tokio::test]
async fn a_reference_whose_identifiers_disagree_resolves_nothing() {
    let emulator = Emulator::new();
    let mut registered = Vec::new();
    for application_id in REGISTERED_IDS {
        registered.push(register(&emulator, application_id).await);
    }
    let subject = registered[0].clone();
    let foreign = [registered[1].clone(), unregistered()];

    // Each of the OTHER application's members resolves that application on its own, so a
    // refusal below is the disagreement and not an identifier nothing answers.
    for which in IDENTIFIERS {
        let values = ::std::vec![(which, registered[1].value(which).to_string())];
        let case = label(&values);
        let reply = emulator.send("/get-application", request(&values)).await;
        assert_eq!(
            reply.app_str("Id"),
            registered[1].application_id,
            "case {case:?}: this member resolves its own application alone, got {reply:?}"
        );
    }

    for subset in subsets().into_iter().filter(|subset| subset.len() > 1) {
        for other in &foreign {
            for position in 0..subset.len() {
                let values: Vec<(Identifier, String)> = subset
                    .iter()
                    .enumerate()
                    .map(|(index, which)| {
                        let source = if index == position { other } else { &subject };
                        (*which, source.value(*which).to_string())
                    })
                    .collect();
                let case = format!("{} (the odd member names {:?})", label(&values), other.name);
                let reply = emulator.send("/get-application", request(&values)).await;
                assert_eq!(
                    reply.status, 400,
                    "case {case:?}: no application answers every member, got {reply:?}"
                );
                assert_eq!(
                    reply.code(),
                    VALIDATION_EXCEPTION,
                    "case {case:?}: expected {VALIDATION_EXCEPTION}, got {reply:?}"
                );
                assert_eq!(
                    message(&reply),
                    refusal_message(&values),
                    "case {case:?}: the refusal names the reference the request carried, got {reply:?}"
                );
            }
        }
    }

    // The refused lookups changed nothing: both applications are still resolvable by each
    // of their own identifiers.
    for application in &registered {
        for which in IDENTIFIERS {
            let values = ::std::vec![(which, application.value(which).to_string())];
            let case = label(&values);
            let reply = emulator.send("/get-application", request(&values)).await;
            assert_eq!(
                reply.app_str("Id"),
                application.application_id,
                "case {case:?}: a refused reference leaves every application resolvable, got {reply:?}"
            );
        }
    }
}
