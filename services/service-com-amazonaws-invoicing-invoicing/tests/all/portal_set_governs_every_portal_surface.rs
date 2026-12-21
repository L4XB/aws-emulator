// SPDX-License-Identifier: CC0-1.0

//! ONE procurement-portal value set behind every surface of this service that names a
//! portal, driven end to end over its wire (`POST /` with
//! `X-Amz-Target: Invoicing.<OperationName>` and an awsJson1_0 body) through the same
//! `MultiServiceRouter` the production router mounts, on the harness
//! `refused_procurement_portal_writes` already carries for this plane.
//!
//! RULE under test: **the `ProcurementPortalName` value set this service SERVES governs
//! every surface that names a portal at once — a create admits exactly its values and
//! refuses every other with HTTP 400 `ValidationException` advertising that same set, the
//! portal catalog reports exactly one portal per value, and a `PortalIdentifier` resolves
//! for exactly those portals and is `ResourceNotFoundException` for any other.** So a value
//! the service does not serve is served by NO surface of it, and a portal it serves is
//! served by all of them — including the one value the shared enum of the model snapshot
//! declares beside the served set, which names no portal and which no surface serves.
//!
//! What this adds to the two suites beside it: `portal_value_set_advertised.rs` drives the
//! correspondence between the advertised set and the accepted set without naming a value,
//! and `aws_supported_procurement_portals.rs` pins WHICH set that is on the create and the
//! catalog. Neither reaches the `PortalIdentifier` resolution, and neither can catch a set
//! that governs admission but not a read — which is what a caller that discovers portals
//! through `ListProcurementPortals` and then walks one of them depends on.
//!
//! The rows span what the rule generalises over: every served portal on the accepted side,
//! and on the refused side the FORM of a value outside the set — a portal product nothing
//! declares, a served value with a suffix, and the value the shared enum declares that names
//! no portal.

use serde_json::{json, Value};

use service_com_amazonaws_invoicing_invoicing::ops::types::{
    PROCUREMENT_PORTAL_NAMES, PROCUREMENT_PORTAL_NAME_VALUES,
    PROCUREMENT_PORTAL_NAME_WITHOUT_PORTAL,
};

use crate::refused_procurement_portal_writes::{
    arn_of, call, emulator_with_engine, error_code, get_preference, minimal_create, ok,
};

/// The code a request refused for a value outside a modelled set carries
/// (`smithy_query(query="operation",operation="CreateProcurementPortalPreference")`:
/// `ValidationException`, `@httpError 400`).
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The code a reader of one portal answers for a `PortalIdentifier` that names no portal
/// this service serves
/// (`smithy_query(query="operation",operation="ListProcurementPortalSuppliers")`:
/// `ResourceNotFoundException`, `@httpError 404`).
const RESOURCE_NOT_FOUND_EXCEPTION: &str = "ResourceNotFoundException";

/// The member a refusal of the create's portal names, as the wire spells it: the
/// lowerCamelCase form of the modelled member name.
const WIRE_MEMBER: &str = "procurementPortalName";

/// Values outside the set this service serves, by the FORM each one takes: forms no model
/// declares at all.
///
/// Each row's derived `PortalIdentifier` names no served portal, which a row differing from
/// a served value only in CASE could not: the identifier of a portal is its name folded to
/// lower case, so the refused-case row belongs where only the create is asserted
/// (`aws_supported_procurement_portals.rs`).
const UNSERVED_PORTALS: &[&str] = &["ARIBA", "ZIP_SANDBOX"];

/// The envelope a create naming one value outside the served set is refused with, with the
/// served values left for the caller to read out of the brackets: the AWS constraint
/// envelope over the member the request named. WHICH order the set is stated in is
/// `aws_supported_procurement_portals.rs`'s assertion; this suite is about WHICH values.
fn value_set_envelope() -> (String, String) {
    (
        format!(
            "1 validation error detected: Value at '{WIRE_MEMBER}' failed to satisfy \
             constraint: Member must satisfy enum value set: ["
        ),
        "]".to_string(),
    )
}

/// The values one refusal advertises, read out of its message — the only place a caller
/// learns them — sorted, so the assertion is about the SET rather than its order.
fn advertised(case: &str, message: &str) -> Vec<String> {
    let (opening, closing) = value_set_envelope();
    let listed = message
        .strip_prefix(opening.as_str())
        .and_then(|rest| rest.strip_suffix(closing.as_str()))
        .unwrap_or_else(|| {
            panic!("case {case}: expected this service's value-set envelope, got {message:?}")
        });
    let mut values: Vec<String> = listed.split(", ").map(str::to_string).collect();
    values.sort_unstable();
    values
}

/// The served set, sorted, to compare an advertised set against.
fn served_sorted() -> Vec<String> {
    let mut served: Vec<String> = PROCUREMENT_PORTAL_NAMES
        .iter()
        .map(|portal| (*portal).to_string())
        .collect();
    served.sort_unstable();
    served
}

/// The text a refusal of this plane carries.
fn refusal_text(body: &Value) -> String {
    body.get("Message")
        .or_else(|| body.get("message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The `PortalIdentifier` of one portal name, as `ListProcurementPortals` reports it: the
/// name lowercased with its underscores hyphenated
/// (`crate::state::procurement_portal_identifier`, which the catalog below is checked
/// against rather than trusted).
fn portal_identifier(portal_name: &str) -> String {
    portal_name.to_ascii_lowercase().replace('_', "-")
}

/// The portal catalog, by `PortalIdentifier`, as `ListProcurementPortals` reports it. The
/// page size is the model's maximum, so the whole catalog arrives in one page.
async fn catalog(
    router: &smithy_server_runtime::multi_service_router::MultiServiceRouter,
) -> Vec<(String, String)> {
    let body = ok(router, "ListProcurementPortals", &json!({"MaxResults": 100})).await;
    body.get("ProcurementPortals")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("expected ProcurementPortals in {body}"))
        .iter()
        .map(|portal| {
            (
                portal
                    .get("PortalIdentifier")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                portal
                    .get("PortalName")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
            )
        })
        .collect()
}

#[tokio::test]
async fn every_served_portal_is_admitted_catalogued_and_resolvable() {
    let (router, _engine) = emulator_with_engine();
    let listed = catalog(&router).await;

    // Rows: every portal of the served set. Each one is created under identities of its own,
    // so what the row turns on is the portal; then read back, found in the catalog, and
    // walked through the identifier the catalog reports for it.
    for (index, portal) in PROCUREMENT_PORTAL_NAMES.iter().enumerate() {
        let (status, created) = call(
            &router,
            "CreateProcurementPortalPreference",
            &minimal_create(
                portal,
                &format!("served-{index}-buyer"),
                &format!("served-{index}-supplier"),
            ),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {portal}: expected a served portal to be accepted, got {status} {created}"
        );
        let preference = get_preference(&router, &arn_of(&created)).await;
        assert_eq!(
            preference.get("ProcurementPortalName").and_then(Value::as_str),
            Some(*portal),
            "case {portal}: expected the preference to report the portal it was created \
             for, got {preference}"
        );

        let identifier = portal_identifier(portal);
        assert!(
            listed
                .iter()
                .any(|(reported, name)| reported == &identifier && name == portal),
            "case {portal}: expected the catalog to report this portal under {identifier:?}, \
             got {listed:?}"
        );

        let (status, suppliers) = call(
            &router,
            "ListProcurementPortalSuppliers",
            &json!({"PortalIdentifier": identifier, "MaxResults": 100}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {portal}: expected the identifier of a served portal to resolve, got \
             {status} {suppliers}"
        );
        assert!(
            suppliers.get("ProcurementPortalSuppliers").is_some(),
            "case {portal}: expected a supplier listing for a served portal, got {suppliers}"
        );
    }

    assert_eq!(
        listed.len(),
        PROCUREMENT_PORTAL_NAMES.len(),
        "expected one catalog entry per served portal and no more, got {listed:?}"
    );
}

/// The one value the model snapshot's shared enum declares that names NO procurement
/// portal: no surface of this service serves it — a create refuses it like any other value
/// outside the served set, the catalog holds no entry for it, and the identifier it would
/// derive resolves to nothing. So the partition between the values this service serves and
/// the shared enum's own declaration holds on every surface at once.
#[tokio::test]
async fn the_value_that_names_no_portal_is_served_by_no_surface() {
    let (router, _engine) = emulator_with_engine();
    let case = PROCUREMENT_PORTAL_NAME_WITHOUT_PORTAL;
    assert!(
        PROCUREMENT_PORTAL_NAME_VALUES.contains(&case),
        "case {case}: expected the shared enum {PROCUREMENT_PORTAL_NAME_VALUES:?} to declare \
         the value this row is about"
    );

    let (status, body) = call(
        &router,
        "CreateProcurementPortalPreference",
        &minimal_create(case, "no-portal-buyer", "no-portal-supplier"),
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case}: expected HTTP 400 for a value outside the served set, got {status} \
         {body}"
    );
    assert_eq!(
        error_code(&body),
        VALIDATION_EXCEPTION,
        "case {case}: expected {VALIDATION_EXCEPTION}, got {body}"
    );
    let message = refusal_text(&body);
    assert_eq!(
        advertised(case, &message),
        served_sorted(),
        "case {case}: expected the refusal to advertise the served set, got {message:?}"
    );

    let listed = catalog(&router).await;
    let identifier = portal_identifier(case);
    assert!(
        !listed.iter().any(|(reported, _)| reported == &identifier),
        "case {case}: expected no catalog entry for a value that names no portal, got \
         {listed:?}"
    );

    let (status, body) = call(
        &router,
        "ListProcurementPortalSuppliers",
        &json!({"PortalIdentifier": identifier, "MaxResults": 100}),
    )
    .await;
    assert_eq!(
        status, 404,
        "case {case}: expected HTTP 404 for the identifier of a value that names no portal, \
         got {status} {body}"
    );
    assert_eq!(
        error_code(&body),
        RESOURCE_NOT_FOUND_EXCEPTION,
        "case {case}: expected {RESOURCE_NOT_FOUND_EXCEPTION}, got {body}"
    );
}

#[tokio::test]
async fn no_surface_serves_a_portal_outside_the_set() {
    let (router, _engine) = emulator_with_engine();
    let expected_set = served_sorted();
    let listed = catalog(&router).await;

    // Rows: the forms a value outside the served set takes. Every one of them is refused by
    // the create with the SAME advertised set, is absent from the catalog, and its derived
    // identifier resolves to nothing.
    for (index, rejected) in UNSERVED_PORTALS.iter().enumerate() {
        let case = format!("ProcurementPortalName={rejected:?}");
        let (status, body) = call(
            &router,
            "CreateProcurementPortalPreference",
            &minimal_create(
                rejected,
                &format!("unserved-{index}-buyer"),
                &format!("unserved-{index}-supplier"),
            ),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case}: expected HTTP 400 for a value outside the served set, got \
             {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            VALIDATION_EXCEPTION,
            "case {case}: expected {VALIDATION_EXCEPTION}, got {body}"
        );
        let message = refusal_text(&body);
        assert_eq!(
            advertised(&case, &message),
            expected_set,
            "case {case}: expected the refusal to advertise the served set \
             {expected_set:?}, got {message:?}"
        );

        let identifier = portal_identifier(rejected);
        assert!(
            !listed.iter().any(|(reported, _)| reported == &identifier),
            "case {case}: expected no catalog entry for an unserved portal, got {listed:?}"
        );

        let (status, body) = call(
            &router,
            "ListProcurementPortalSuppliers",
            &json!({"PortalIdentifier": identifier, "MaxResults": 100}),
        )
        .await;
        assert_eq!(
            status, 404,
            "case {case}: expected HTTP 404 for the identifier of an unserved portal, got \
             {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            RESOURCE_NOT_FOUND_EXCEPTION,
            "case {case}: expected {RESOURCE_NOT_FOUND_EXCEPTION}, got {body}"
        );
    }
}
