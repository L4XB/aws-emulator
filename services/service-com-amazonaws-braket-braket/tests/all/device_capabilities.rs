// SPDX-License-Identifier: CC0-1.0

//! The device-capability document `GetDevice` publishes, over the WHOLE inventory.
//!
//! The rule under test: a published device's `deviceCapabilities` document carries the
//! Braket device-schema properties a client introspects the device through — per
//! action type, the operations, result types and pragmas a program may use and the
//! schema versions the action accepts in their published `major.minor` form; and in
//! the `service` section, the shot range, what a run costs and where the device is
//! documented — each value taken from that device's own catalog row.
//!
//! A device is PUBLISHED by Amazon Braket rather than created through the API, so the
//! last suite pins the other half of that: every value of the document, its two
//! documentation links and its published instant included, is data of the catalog entry,
//! so a later boot of the emulator publishes the same document for the same device.
//!
//! The table is the seeded inventory itself: its rows differ in device type, status,
//! accepted action types, shot range, native gate set, result types, noise support and
//! cost unit, so a document that is a fixed stand-in rather than the device's own row
//! fails here. Every assertion goes over HTTP through the production router.

use serde_json::{json, Value};

use crate::quantum_task_loop::{create_body, member, Braket, Reply};

/// The action types this inventory's devices accept, from
/// `service_com_amazonaws_braket_braket::state`.
use service_com_amazonaws_braket_braket::state::{ACTION_AHS, ACTION_JAQCD, ACTION_OPENQASM};

/// The device vocabularies, as generated from the Smithy model
/// (`ops::types::shared_types`), so a status or a reason code this service publishes is
/// checked against the model rather than against a list written out here.
use service_com_amazonaws_braket_braket::ops::types::{
    DEVICE_STATUS_REASON_CODE_VALUES, DEVICE_STATUS_VALUES,
};

/// The statuses the published catalog reports, from the very type the device inventory is
/// seeded from, beside the status and device-type values the service stores.
use service_com_amazonaws_braket_braket::state::{
    PublishedDeviceStatus, DEVICE_OFFLINE, DEVICE_ONLINE, DEVICE_RETIRED, DEVICE_TYPE_QPU,
    DEVICE_TYPE_SIMULATOR,
};

/// The reading of a JSON document that keeps each object's members where the TEXT put them:
/// what the published member ORDER of a served document is read through, since a
/// general-purpose value sorts them.
use service_common::ordered_json::Document;

/// The GATE-MODEL program actions: only a program of gates names operations, result
/// types or pragmas, so only these entries publish them.
const GATE_MODEL_ACTIONS: &[&str] = &[ACTION_OPENQASM, ACTION_JAQCD];

/// The units a `deviceCost` may be charged per.
///
/// Source: the `deviceCost` property of the Braket device-service-properties schema,
/// whose unit is the pricing unit Amazon Braket's pricing page publishes — simulators
/// are charged per minute of simulation, QPUs per shot and per task.
const COST_UNITS: &[&str] = &["minute", "hour", "shot", "task"];

/// The prefix of the pragmas that ask for a result type.
const RESULT_TYPE_PRAGMA_PREFIX: &str = "braket_result_type_";
/// The prefix of the pragmas that apply a noise channel.
const NOISE_PRAGMA_PREFIX: &str = "braket_noise_";

/// The page every device's `externalDocumentationUrl` names: the Amazon Braket developer
/// guide's supported-devices page, which each device's link anchors on its own section.
const DEVICE_LIST_PAGE: &str =
    "https://docs.aws.amazon.com/braket/latest/developerguide/braket-devices.html";

/// Whether `text` is an instant in the `yyyy-mm-ddThh:mm:ss` form a Braket
/// device-service-properties document carries `updatedAt` in — the published instant of
/// the catalog entry, which is a date and a time of day and nothing else.
///
/// Spelled out here (rather than parsed with a date library) so the suite states the form
/// it requires: ten characters of date, the `T`, eight of time, and digits exactly where
/// the form has digits.
fn is_published_instant(text: &str) -> bool {
    let shape = "0000-00-00T00:00:00";
    text.len() == shape.len()
        && text.chars().zip(shape.chars()).all(|(got, want)| match want {
            '0' => got.is_ascii_digit(),
            other => got == other,
        })
}

/// A result-type name as the OpenQASM pragma that requests it: the Braket pragma
/// names are the result-type name in snake_case under [`RESULT_TYPE_PRAGMA_PREFIX`],
/// so `StateVector` is `braket_result_type_state_vector`. Derived here independently
/// of the service, so the service and the test cannot agree on a wrong name.
fn result_type_pragma(result_type: &str) -> String {
    let mut snake = String::with_capacity(result_type.len() + 4);
    for (index, ch) in result_type.chars().enumerate() {
        if ch.is_ascii_uppercase() && index > 0 {
            snake.push('_');
        }
        snake.push(ch.to_ascii_lowercase());
    }
    format!("{RESULT_TYPE_PRAGMA_PREFIX}{snake}")
}

/// The named member as an array, or a panic naming the case.
fn array<'v>(value: &'v Value, name: &str, case: &str) -> &'v Vec<Value> {
    value
        .get(name)
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case}: expected an array member {name}, got {value}"))
}

/// Every element of the named array member, as strings.
fn string_array(value: &Value, name: &str, case: &str) -> Vec<String> {
    array(value, name, case)
        .iter()
        .map(|element| {
            element
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case}: expected {name} to hold strings, got {element}")
                })
                .to_string()
        })
        .collect()
}

/// Which key a device must publish its computing properties under, derived from the
/// action families its document accepts: a device that computes with gates or with an
/// analog Hamiltonian publishes a `paradigm`, and a device of any other family (an
/// annealer, a photonic processor) has no gate-model paradigm, so what it publishes is
/// its provider's own properties.
fn expected_properties_key(actions: &serde_json::Map<String, Value>) -> &'static str {
    let computes_in_a_paradigm = actions
        .keys()
        .any(|action| GATE_MODEL_ACTIONS.contains(&action.as_str()) || action == ACTION_AHS);
    if computes_in_a_paradigm {
        "paradigm"
    } else {
        "provider"
    }
}

/// The device's own computing-properties section, under the key its family publishes it
/// as: a `paradigm` for a gate-model or analog device, the provider's own properties for
/// a family that has no gate-model paradigm.
fn device_properties<'v>(document: &'v Value, case: &str) -> &'v Value {
    document
        .get("paradigm")
        .or_else(|| document.get("provider"))
        .unwrap_or_else(|| {
            panic!("case {case}: the document publishes no device properties: {document}")
        })
}

/// The parsed capability document of one device, read back over HTTP.
async fn capabilities(braket: &Braket, device_arn: &str) -> Value {
    let reply = braket.get_device(device_arn).await;
    assert_eq!(
        reply.status, 200,
        "case device {device_arn}: GetDevice must answer 200, got {} ({:?}) {}",
        reply.status, reply.error, reply.body
    );
    let document = member(&reply.body, "deviceCapabilities").to_string();
    serde_json::from_str(&document).unwrap_or_else(|e| {
        panic!("case device {device_arn}: deviceCapabilities must be JSON ({e}): {document}")
    })
}

/// Every published device's `service` section carries the shot range, the cost and the
/// documentation properties a client reads, each from that device's catalog row.
#[tokio::test]
async fn the_service_section_publishes_the_cost_and_documentation_properties() {
    let braket = Braket::new();
    let inventory = braket.inventory().await;
    assert!(
        inventory.len() >= 2,
        "the seeded inventory must hold at least two devices to span the rule, got {}",
        inventory.len()
    );

    let mut prices: Vec<String> = Vec::new();
    let mut summaries: Vec<String> = Vec::new();

    for summary in &inventory {
        let arn = member(summary, "deviceArn");
        let case = format!("device {arn}");
        let document = capabilities(&braket, arn).await;
        let service = document
            .get("service")
            .unwrap_or_else(|| panic!("case {case}: no service section: {document}"));

        assert_eq!(
            member(
                service
                    .get("braketSchemaHeader")
                    .unwrap_or_else(|| panic!("case {case}: no service schema header: {service}")),
                "name"
            ),
            "braket.device_schema.device_service_properties",
            "case {case}: the service section names its own schema, got {service}"
        );

        assert!(
            !array(service, "executionWindows", &case).is_empty(),
            "case {case}: expected at least one execution window, got {service}"
        );

        let shots = array(service, "shotsRange", &case);
        let bounds: Vec<i64> = shots.iter().filter_map(Value::as_i64).collect();
        assert_eq!(
            bounds.len(),
            2,
            "case {case}: shotsRange is [min, max] of integers, got {shots:?}"
        );
        assert!(
            bounds[0] <= bounds[1],
            "case {case}: expected min <= max in shotsRange, got {bounds:?}"
        );

        // deviceCost: a price and the unit it is charged per.
        let cost = service
            .get("deviceCost")
            .unwrap_or_else(|| panic!("case {case}: no deviceCost: {service}"));
        let price = cost
            .get("price")
            .and_then(Value::as_f64)
            .unwrap_or_else(|| panic!("case {case}: deviceCost.price must be a number: {cost}"));
        assert!(
            price > 0.0 && price.is_finite(),
            "case {case}: expected a positive finite price, got {price}"
        );
        let unit = member(cost, "unit");
        assert!(
            COST_UNITS.contains(&unit),
            "case {case}: expected a published cost unit from {COST_UNITS:?}, got {unit:?}"
        );
        prices.push(format!("{price}/{unit}"));

        // deviceDocumentation: the summary plus both urls.
        let documentation = service
            .get("deviceDocumentation")
            .unwrap_or_else(|| panic!("case {case}: no deviceDocumentation: {service}"));
        let text = member(documentation, "summary");
        assert!(
            !text.trim().is_empty(),
            "case {case}: expected a non-empty documentation summary, got {text:?}"
        );
        summaries.push(text.to_string());
        for url_member in ["imageUrl", "externalDocumentationUrl"] {
            let url = member(documentation, url_member);
            assert!(
                url.starts_with("https://"),
                "case {case}: expected {url_member} to be an https url, got {url:?}"
            );
        }

        // updatedAt: when the catalog entry a caller is reading was published.
        let updated_at = member(service, "updatedAt");
        assert!(
            is_published_instant(updated_at),
            "case {case}: expected updatedAt as a published instant in the \
             yyyy-mm-ddThh:mm:ss form the device-service-properties document carries, \
             got {updated_at:?}"
        );
    }

    // A document built from the device's own row, not one stand-in served for all:
    // the catalog's costs and summaries differ across the inventory.
    summaries.sort();
    summaries.dedup();
    assert_eq!(
        summaries.len(),
        inventory.len(),
        "each device documents itself: expected {} distinct summaries, got {}",
        inventory.len(),
        summaries.len()
    );
    prices.sort();
    prices.dedup();
    assert!(
        prices.len() >= 2,
        "the catalog prices devices differently: expected at least two distinct \
         deviceCost values across the inventory, got {prices:?}"
    );
}

/// Every action entry carries its action type and the `major.minor` schema versions it
/// accepts, and a gate-model entry carries the operations, result types and pragmas a
/// program may use — while an entry of any other action family, whose problems and
/// programs name no gates or pragmas, carries none of them.
#[tokio::test]
async fn every_action_entry_publishes_the_properties_its_schema_defines() {
    let braket = Braket::new();
    let inventory = braket.inventory().await;

    let mut native_gate_sets: Vec<String> = Vec::new();
    let mut gate_model_entries = 0usize;
    let mut other_family_entries = 0usize;
    let mut declared_schemas: Vec<String> = Vec::new();

    for summary in &inventory {
        let arn = member(summary, "deviceArn");
        let is_qpu = member(summary, "deviceType") == "QPU";
        let document = capabilities(&braket, arn).await;
        let actions = document
            .get("action")
            .and_then(Value::as_object)
            .unwrap_or_else(|| panic!("case device {arn}: no action map: {document}"));
        assert!(
            !actions.is_empty(),
            "case device {arn}: expected at least one action type, got {document}"
        );

        // The properties go under the key the device's FAMILY publishes them as, and
        // under that key only: a gate-model device publishing a provider section, or an
        // annealer publishing a paradigm, is not the document its schema defines.
        let expected_key = expected_properties_key(actions);
        let other_key = if expected_key == "paradigm" {
            "provider"
        } else {
            "paradigm"
        };
        assert!(
            document.get(expected_key).is_some() && document.get(other_key).is_none(),
            "case device {arn}: the action types {:?} are published under {expected_key}, \
             and not under {other_key}, got {document}",
            actions.keys().collect::<Vec<_>>()
        );

        // Each section of the document names the schema it is an instance of, so a
        // client knows which device-schema model to read it with.
        for (section, header) in [
            ("document", document.get("braketSchemaHeader")),
            (
                "device properties",
                device_properties(&document, &format!("device {arn}")).get("braketSchemaHeader"),
            ),
        ] {
            let header = header.unwrap_or_else(|| {
                panic!("case device {arn}: the {section} names no schema: {document}")
            });
            let name = member(header, "name").to_string();
            assert!(
                name.starts_with("braket.device_schema."),
                "case device {arn} {section}: expected a braket device schema name, got {name:?}"
            );
            if section == "document" {
                declared_schemas.push(name);
            }
        }

        // deviceParameters is the schema a client validates its task parameters
        // against, so it is a schema document rather than an empty object — and the
        // document it describes is this device's OWN parameters document: it defaults the
        // document's schema header to that device's parameters schema and requires the
        // paradigm parameters a program's register is stated in, rather than admitting
        // every document alike.
        let parameters = document
            .get("deviceParameters")
            .unwrap_or_else(|| panic!("case device {arn}: no deviceParameters: {document}"));
        assert!(
            parameters.get("$schema").and_then(Value::as_str).is_some()
                && parameters.get("type").and_then(Value::as_str) == Some("object"),
            "case device {arn}: expected deviceParameters to be a JSON Schema object, \
             got {parameters}"
        );
        assert!(
            parameters["properties"]["braketSchemaHeader"]["default"]["name"]
                .as_str()
                .is_some_and(|schema| schema.starts_with("braket.device_schema.")
                    && schema.ends_with("_device_parameters")),
            "case device {arn}: expected the published section to name the device's own \
             parameters schema, got {parameters}"
        );
        assert!(
            string_array(parameters, "required", &format!("device {arn}"))
                .iter()
                .any(|member| member == "paradigmParameters"),
            "case device {arn}: expected the paradigm parameters to be required by the \
             published schema, got {parameters}"
        );

        let paradigm = device_properties(&document, &format!("device {arn}"));
        let native_gates: Vec<String> = paradigm
            .get("nativeGateSet")
            .map(|_| string_array(paradigm, "nativeGateSet", &format!("device {arn}")))
            .unwrap_or_default();
        native_gate_sets.push(native_gates.join(","));

        for (action_type, entry) in actions {
            let case = format!("device {arn} action {action_type}");
            assert_eq!(
                member(entry, "actionType"),
                action_type,
                "case {case}: the entry names the action type it is keyed by, got {entry}"
            );

            // The action `version` is the LIST of program schema versions the action
            // accepts, each a `major.minor` BraketSchemas version.
            let versions = string_array(entry, "version", &case);
            assert!(
                !versions.is_empty(),
                "case {case}: expected at least one accepted schema version, got {entry}"
            );
            for version in &versions {
                let parts: Vec<&str> = version.split('.').collect();
                assert!(
                    parts.len() == 2
                        && parts
                            .iter()
                            .all(|part| !part.is_empty()
                                && part.chars().all(|c| c.is_ascii_digit())),
                    "case {case}: expected a major.minor schema version, got {version:?}"
                );
            }

            if !GATE_MODEL_ACTIONS.contains(&action_type.as_str()) {
                other_family_entries += 1;
                for absent in [
                    "supportedOperations",
                    "supportedPragmas",
                    "forbiddenPragmas",
                    "supportedResultTypes",
                ] {
                    assert!(
                        entry.get(absent).is_none(),
                        "case {case}: a program that names no gates has no pragmas or result \
                         types either, so {absent} must be absent, got {entry}"
                    );
                }
                continue;
            }

            gate_model_entries += 1;
            let operations = string_array(entry, "supportedOperations", &case);
            assert!(
                !operations.is_empty(),
                "case {case}: expected the operations a program may use, got {entry}"
            );
            for gate in &native_gates {
                assert!(
                    operations.contains(gate),
                    "case {case}: the native gate {gate:?} must be an operation a program \
                     may use, but supportedOperations is {operations:?}"
                );
            }

            // supportedResultTypes: what the device computes, and the shots each needs.
            let result_types = array(entry, "supportedResultTypes", &case).clone();
            let mut names: Vec<String> = Vec::new();
            for result_type in &result_types {
                let name = member(result_type, "name").to_string();
                let min_shots = result_type
                    .get("minShots")
                    .and_then(Value::as_i64)
                    .unwrap_or_else(|| {
                        panic!("case {case}: result type {name} needs minShots: {result_type}")
                    });
                let max_shots = result_type
                    .get("maxShots")
                    .and_then(Value::as_i64)
                    .unwrap_or_else(|| {
                        panic!("case {case}: result type {name} needs maxShots: {result_type}")
                    });
                assert!(
                    min_shots <= max_shots && min_shots >= 0,
                    "case {case} result type {name}: expected 0 <= minShots <= maxShots, \
                     got {min_shots}..{max_shots}"
                );
                let device_max = array(
                    document.get("service").expect("a service section"),
                    "shotsRange",
                    &case,
                )[1]
                .as_i64()
                .expect("an integer shot bound");
                assert!(
                    max_shots <= device_max,
                    "case {case} result type {name}: a result type cannot need more shots \
                     than the device accepts ({device_max}), got {max_shots}"
                );
                names.push(name);
            }

            if action_type != ACTION_OPENQASM {
                // Pragmas are an OpenQASM concept; the legacy action declares none.
                continue;
            }

            let supported = string_array(entry, "supportedPragmas", &case);
            let forbidden = string_array(entry, "forbiddenPragmas", &case);
            assert!(
                !supported.is_empty() && !forbidden.is_empty(),
                "case {case}: expected both pragma lists to be published, got \
                 supported {supported:?} forbidden {forbidden:?}"
            );
            for pragma in &supported {
                assert!(
                    !forbidden.contains(pragma),
                    "case {case}: {pragma:?} cannot be both supported and forbidden \
                     (forbidden is {forbidden:?})"
                );
            }

            // A result-type pragma is supported exactly where the device publishes the
            // result type it asks for.
            for name in &names {
                let pragma = result_type_pragma(name);
                assert!(
                    supported.contains(&pragma),
                    "case {case}: result type {name} is published, so {pragma:?} must be \
                     a supported pragma, got {supported:?}"
                );
            }
            for pragma in &forbidden {
                if let Some(suffix) = pragma.strip_prefix(RESULT_TYPE_PRAGMA_PREFIX) {
                    let forbidden_type = names
                        .iter()
                        .find(|name| result_type_pragma(name) == *pragma)
                        .map(String::as_str);
                    assert!(
                        forbidden_type.is_none(),
                        "case {case}: {pragma:?} is forbidden, so the result type it asks \
                         for ({suffix}) must not be published, got {names:?}"
                    );
                }
            }

            // The noise pragmas are an all-or-nothing family: a device either models
            // noise or it does not.
            let noise_supported = supported
                .iter()
                .filter(|pragma| pragma.starts_with(NOISE_PRAGMA_PREFIX))
                .count();
            let noise_forbidden = forbidden
                .iter()
                .filter(|pragma| pragma.starts_with(NOISE_PRAGMA_PREFIX))
                .count();
            assert!(
                (noise_supported == 0) != (noise_forbidden == 0),
                "case {case}: the noise pragmas belong to one list or the other, got \
                 {noise_supported} supported and {noise_forbidden} forbidden"
            );

            // The array limits the OpenQASM action schema defines.
            for limit in ["maximumQubitArrays", "maximumClassicalArrays"] {
                let value = entry
                    .get(limit)
                    .and_then(Value::as_i64)
                    .unwrap_or_else(|| panic!("case {case}: {limit} must be a number: {entry}"));
                assert!(
                    value >= 1,
                    "case {case}: expected {limit} to admit at least one array, got {value}"
                );
            }
            assert!(
                !string_array(entry, "forbiddenArrayOperations", &case).is_empty(),
                "case {case}: expected the forbidden array operations, got {entry}"
            );

            // The hardware constraints a client checks before it builds a program —
            // booleans, and coherent with the device type and the pragmas the same
            // response publishes.
            for property in [
                "supportPhysicalQubits",
                "requiresAllQubitsMeasurement",
                "requiresContiguousQubitIndices",
                "disabledQubitRewiringSupported",
                "supportsUnassignedMeasurements",
                "supportsPartialVerbatimBox",
            ] {
                assert!(
                    entry.get(property).and_then(Value::as_bool).is_some(),
                    "case {case}: expected {property} as a boolean, got {entry}"
                );
            }
            assert_eq!(
                entry.get("supportPhysicalQubits").and_then(Value::as_bool),
                Some(is_qpu),
                "case {case}: a physical qubit can only be addressed on hardware \
                 (deviceType QPU: {is_qpu}), got {entry}"
            );
            assert_eq!(
                entry
                    .get("supportsPartialVerbatimBox")
                    .and_then(Value::as_bool),
                Some(supported.iter().any(|pragma| pragma == "verbatim")),
                "case {case}: a partial verbatim box is supported exactly where the \
                 verbatim pragma is (supported pragmas {supported:?}), got {entry}"
            );
        }
    }

    declared_schemas.sort();
    declared_schemas.dedup();
    assert!(
        declared_schemas.len() >= 2,
        "a device declares the schema of its OWN family: expected at least two distinct \
         document schemas across the inventory, got {declared_schemas:?}"
    );

    assert!(
        gate_model_entries >= 2 && other_family_entries >= 1,
        "the inventory must span both action families: got {gate_model_entries} gate-model \
         and {other_family_entries} non-gate-model action entries"
    );

    // The device properties report each device's OWN native gates, not one fixed set.
    native_gate_sets.sort();
    native_gate_sets.dedup();
    assert!(
        native_gate_sets.len() >= 3,
        "the catalog's devices run different native gates: expected at least three \
         distinct native gate sets across the inventory, got {native_gate_sets:?}"
    );
}

/// Reading a device twice reports the same document: a published catalog entry does
/// not change because somebody looked at it.
#[tokio::test]
async fn reading_a_device_twice_publishes_the_same_document() {
    let braket = Braket::new();
    for summary in braket.inventory().await {
        let arn = member(&summary, "deviceArn");
        let first = member(&braket.get_device(arn).await.body, "deviceCapabilities").to_string();
        let second = member(&braket.get_device(arn).await.body, "deviceCapabilities").to_string();
        assert_eq!(
            first, second,
            "case device {arn}: the capability document must be stable across reads"
        );
    }
}

/// A published catalog entry is DATA OF THE CATALOG, not of the emulator serving it:
/// every value in it — its two documentation links and the instant it states it was last
/// published included — comes from the device's own entry, so the document one emulator
/// publishes for a device is the document a later one publishes for it. A restart is not
/// a change to the catalog.
///
/// The table is the inventory itself, and the second emulator stands in for the restart:
/// it is built over its own engine, so it seeds its devices again from scratch.
#[tokio::test]
async fn a_published_catalog_entry_is_the_same_document_after_a_restart() {
    let published_by = Braket::new();
    let republished_by = Braket::new();

    let inventory = published_by.inventory().await;
    assert!(
        inventory.len() >= 2,
        "the seeded inventory must hold at least two devices to span the rule, got {}",
        inventory.len()
    );

    let mut images: Vec<String> = Vec::new();
    let mut anchors: Vec<String> = Vec::new();

    for summary in &inventory {
        let arn = member(summary, "deviceArn");
        let case = format!("device {arn}");
        let published = capabilities(&published_by, arn).await;
        let republished = capabilities(&republished_by, arn).await;
        assert_eq!(
            published, republished,
            "case {case}: a later boot must publish the same document, got {published} \
             then {republished}"
        );

        let service = published
            .get("service")
            .unwrap_or_else(|| panic!("case {case}: no service section: {published}"));
        let updated_at = member(service, "updatedAt");
        assert!(
            is_published_instant(updated_at),
            "case {case}: updatedAt is the entry's published instant in the \
             yyyy-mm-ddThh:mm:ss form, got {updated_at:?}"
        );

        let documentation = service
            .get("deviceDocumentation")
            .unwrap_or_else(|| panic!("case {case}: no deviceDocumentation: {service}"));
        let link = member(documentation, "externalDocumentationUrl");
        let anchor = link
            .strip_prefix(DEVICE_LIST_PAGE)
            .and_then(|fragment| fragment.strip_prefix('#'))
            .unwrap_or_else(|| {
                panic!(
                    "case {case}: expected the guide's device page anchored on the \
                     device's own documentation section ({DEVICE_LIST_PAGE}#<section>), \
                     got {link:?}"
                )
            });
        assert!(
            !anchor.is_empty(),
            "case {case}: the documentation link must name the section documenting the \
             device, got {link:?}"
        );
        anchors.push(anchor.to_string());
        images.push(member(documentation, "imageUrl").to_string());
    }

    // Each entry carries its OWN published image, not one asset served for every
    // device.
    let mut distinct_images = images.clone();
    distinct_images.sort();
    distinct_images.dedup();
    assert_eq!(
        distinct_images.len(),
        inventory.len(),
        "each device publishes its own image: expected {} distinct imageUrl values, \
         got {images:?}",
        inventory.len()
    );
    // And the catalog documents devices in more than one section, so a link is a
    // property of the entry rather than a single page everything points at.
    let mut distinct_anchors = anchors.clone();
    distinct_anchors.sort();
    distinct_anchors.dedup();
    assert!(
        distinct_anchors.len() >= 2,
        "the catalog documents its devices in different sections: expected at least two \
         distinct anchors across the inventory, got {anchors:?}"
    );
}

/// The hex-digest lengths a content fingerprint is published in: the hex form of the
/// content hashes an asset pipeline addresses a file by (128, 160 and 256 bits).
const FINGERPRINT_HEX_LENGTHS: &[usize] = &[32, 40, 64];

/// Whether `segment` is a content fingerprint — the lowercase hex form of a content hash
/// of the published file, which is what stands between a content-addressed asset's name
/// and its extension.
fn is_content_fingerprint(segment: &str) -> bool {
    FINGERPRINT_HEX_LENGTHS.contains(&segment.len())
        && segment
            .chars()
            .all(|ch| ch.is_ascii_hexdigit() && !ch.is_ascii_uppercase())
}

/// The published documentation asset link of a parsed capability document.
fn image_url(document: &Value, case: &str) -> String {
    let service = document
        .get("service")
        .unwrap_or_else(|| panic!("case {case}: no service section: {document}"));
    let documentation = service
        .get("deviceDocumentation")
        .unwrap_or_else(|| panic!("case {case}: no deviceDocumentation: {service}"));
    member(documentation, "imageUrl").to_string()
}

/// RULE: the documentation asset link a device's capability document publishes is data of
/// that device's catalog entry and is served WHOLE — the content fingerprint a
/// content-addressed asset states between its name and its extension included — so
/// nothing on the serving side derives, rebuilds or drops a segment of it, and the same
/// device answers with the same link on a later read and on a later boot.
///
/// The table is the inventory itself: its rows differ in provider, device type, status and
/// asset path, and — the form this rule generalises over — in whether the entry's asset is
/// published under a content-addressed name or a plain one. Both forms are asserted to be
/// present, so the suite spans the class rather than one row, and a link whose segments
/// were trimmed to what the emulator could recompute fails here.
#[tokio::test]
async fn a_published_documentation_asset_link_is_served_whole() {
    let published_by = Braket::new();
    let republished_by = Braket::new();
    let inventory = published_by.inventory().await;
    assert!(
        inventory.len() >= 2,
        "the seeded inventory must hold at least two devices to span the rule, got {}",
        inventory.len()
    );

    let mut content_addressed: Vec<String> = Vec::new();
    let mut plain: Vec<String> = Vec::new();

    for summary in &inventory {
        let arn = member(summary, "deviceArn");
        let case = format!("device {arn}");
        let url = image_url(&capabilities(&published_by, arn).await, &case);

        // A published asset is an absolute location whose path ends in the asset's file
        // name: that file name is what the fingerprint belongs to.
        let location = url.strip_prefix("https://").unwrap_or_else(|| {
            panic!("case {case}: expected a published https asset link, got {url:?}")
        });
        let (asset_path, file_name) = location.rsplit_once('/').unwrap_or_else(|| {
            panic!("case {case}: expected an asset path ending in the asset's file name, got {url:?}")
        });
        assert!(
            !asset_path.is_empty() && !file_name.is_empty(),
            "case {case}: expected a host, an asset path and a file name, got {url:?}"
        );

        // The file name is <asset name>(.<fingerprint>)*.<extension>: the extension and
        // the name are the asset's own, and anything between them identifies the
        // published file by the hash of its bytes. A truncated digest, or a name whose
        // fingerprint segment was dropped altogether where the catalog publishes one,
        // resolves to no asset.
        let mut segments: Vec<&str> = file_name.split('.').collect();
        assert!(
            segments.len() >= 2,
            "case {case}: expected the asset's file name to carry an extension, got {file_name:?}"
        );
        let extension = segments.pop().expect("the name has at least two segments");
        assert!(
            !extension.is_empty() && extension.chars().all(|ch| ch.is_ascii_alphanumeric()),
            "case {case}: expected an asset file extension, got {extension:?} in {url:?}"
        );
        let asset_name = segments.remove(0);
        assert!(
            !asset_name.is_empty(),
            "case {case}: expected the asset's own name before its extension, got {url:?}"
        );
        for segment in &segments {
            assert!(
                is_content_fingerprint(segment),
                "case {case}: every segment between the asset name and the extension is \
                 the published file's content fingerprint, in lowercase hex of \
                 {FINGERPRINT_HEX_LENGTHS:?} digits, got {segment:?} in {url:?}"
            );
        }
        if segments.is_empty() {
            plain.push(url.clone());
        } else {
            content_addressed.push(url.clone());
        }

        // Data of the entry, not of the emulator serving it: the same link on a second
        // read, and the same link from an emulator that seeded its catalog from scratch.
        let read_again = image_url(&capabilities(&published_by, arn).await, &case);
        assert_eq!(
            url, read_again,
            "case {case}: a published asset link must not change between reads, got \
             {url:?} then {read_again:?}"
        );
        let republished = image_url(&capabilities(&republished_by, arn).await, &case);
        assert_eq!(
            url, republished,
            "case {case}: a later boot must publish the same asset link, got {url:?} \
             then {republished:?}"
        );
    }

    assert!(
        !content_addressed.is_empty(),
        "the catalog publishes content-addressed assets: expected at least one device \
         whose asset link carries the published file's fingerprint between the asset \
         name and its extension, got none across {} devices (plain links: {plain:?})",
        inventory.len()
    );
    assert!(
        !plain.is_empty(),
        "the catalog also publishes assets under a plain name: expected at least one \
         device whose asset link carries no fingerprint segment, got none across {} \
         devices (content-addressed links: {content_addressed:?})",
        inventory.len()
    );
}

/// One `date-time` member of a reported structure, as epoch seconds, so two instants can
/// be compared. A `Timestamp` of this service travels as an RFC 3339 STRING
/// (`@timestampFormat("date-time")`).
fn instant(value: &Value, name: &str, case: &str) -> f64 {
    let rendered = value
        .get(name)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case}: expected a date-time {name}, got {value}"));
    ::aws_smithy_types::DateTime::from_str(
        rendered,
        ::aws_smithy_types::date_time::Format::DateTime,
    )
    .unwrap_or_else(|e| {
        panic!("case {case}: {name} {rendered:?} is not an RFC 3339 date-time: {e}")
    })
    .as_secs_f64()
}

/// RULE: `GetDevice` reports a `deviceStatusReason` for exactly those devices the catalog
/// publishes in a status that HOLDS them out of service — a device taking work has nothing
/// to explain and a device the service has retired is gone for good rather than for a
/// reason that ends — and that reason carries a code the model declares together with the
/// instants it is published with.
///
/// The table is the inventory itself, whose rows differ along the status under test (every
/// status the published catalog reports is carried by some device), the device type and the
/// provider.
#[tokio::test]
async fn a_device_publishes_the_reason_for_the_status_it_is_published_in() {
    let braket = Braket::new();
    let inventory = braket.inventory().await;

    let mut statuses: Vec<String> = Vec::new();
    let mut with_reason: Vec<String> = Vec::new();
    let mut without_reason: Vec<String> = Vec::new();

    for summary in &inventory {
        let arn = member(summary, "deviceArn");
        let status = member(summary, "deviceStatus").to_string();
        let case = format!("the {status} device {arn}");
        assert!(
            DEVICE_STATUS_VALUES.contains(&status.as_str()),
            "case {case}: a published status is one the model declares \
             ({DEVICE_STATUS_VALUES:?}), got {status:?}"
        );
        statuses.push(status.clone());

        let reply = braket.get_device(arn).await;
        assert_eq!(
            reply.status, 200,
            "case {case}: GetDevice must answer 200, got {} ({:?}) {}",
            reply.status, reply.error, reply.body
        );
        assert_eq!(
            member(&reply.body, "deviceStatus"),
            status,
            "case {case}: the device reports the status the catalog publishes it in, \
             got {}",
            reply.body
        );

        // Whether a reason is published is decided by the status alone: `ONLINE` is a
        // device taking work and `RETIRED` a device that is gone, and every other status
        // is the device held out of service for a reason.
        let held_out_of_service = status != "ONLINE" && status != "RETIRED";
        let Some(reason) = reply.body.get("deviceStatusReason") else {
            assert!(
                !held_out_of_service,
                "case {case}: a device held out of service publishes why, got {}",
                reply.body
            );
            without_reason.push(status);
            continue;
        };
        assert!(
            held_out_of_service,
            "case {case}: this status has no reason to publish, got {reason}"
        );

        let code = member(reason, "reason");
        assert!(
            DEVICE_STATUS_REASON_CODE_VALUES.contains(&code),
            "case {case}: a published reason is one the model declares \
             ({DEVICE_STATUS_REASON_CODE_VALUES:?}), got {code:?}"
        );
        // `updatedAt` is required, so it is always there; the two window members are
        // optional, and whichever of them is published bounds the other way round.
        let updated_at = instant(reason, "updatedAt", &case);
        if reason.get("startedAt").is_some() {
            let started_at = instant(reason, "startedAt", &case);
            assert!(
                started_at <= updated_at,
                "case {case}: the reason cannot be updated ({updated_at}) before it \
                 started ({started_at})"
            );
            if reason.get("estimatedEndAt").is_some() {
                let estimated_end_at = instant(reason, "estimatedEndAt", &case);
                assert!(
                    estimated_end_at >= started_at,
                    "case {case}: the reason cannot be estimated to end \
                     ({estimated_end_at}) before it started ({started_at})"
                );
            }
        }
        with_reason.push(status);
    }

    // Both halves of the rule are exercised by the catalog, and every status the catalog
    // reports is carried by some device, so no row of the vocabulary goes untested.
    assert!(
        !with_reason.is_empty() && !without_reason.is_empty(),
        "case the published catalog: the table must span both halves of the rule, got \
         {with_reason:?} with a reason and {without_reason:?} without one"
    );
    for published in PublishedDeviceStatus::ALL {
        let status = published.as_str();
        assert!(
            statuses.iter().any(|reported| reported == status),
            "case the published catalog: every status the catalog reports is carried by \
             some device, got {statuses:?} with no {status}"
        );
    }
}

/// RULE: a status reason is DATA OF THE CATALOG ENTRY, like every other value of it: a
/// device published in a status reports the same reason however often it is read and
/// whichever emulator publishes it, so nothing about it is observed from the clock.
///
/// The table is the inventory again, and the second emulator stands in for a restart.
#[tokio::test]
async fn a_published_status_reason_is_the_same_reason_after_a_restart() {
    let published_by = Braket::new();
    let republished_by = Braket::new();

    let mut published_reasons = 0_usize;
    for summary in published_by.inventory().await {
        let arn = member(&summary, "deviceArn");
        let case = format!("device {arn}");
        let reason = |reply: Reply| reply.body.get("deviceStatusReason").cloned();
        let first = reason(published_by.get_device(arn).await);
        let again = reason(published_by.get_device(arn).await);
        let republished = reason(republished_by.get_device(arn).await);
        assert_eq!(
            first, again,
            "case {case}: reading a device twice reports the same status reason, got \
             {first:?} then {again:?}"
        );
        assert_eq!(
            first, republished,
            "case {case}: a later boot publishes the same status reason, got {first:?} \
             then {republished:?}"
        );
        if first.is_some() {
            published_reasons += 1;
        }
    }

    assert!(
        published_reasons >= 1,
        "case the published catalog: the rule is only exercised by a device that \
         publishes a status reason, and the catalog published none"
    );
}

/// The operations Amazon Braket accepts in a gate-model program, in the names its
/// device-action schemas publish them under.
///
/// Source: the `supportedOperations` property of the Braket gate-model device-action
/// schemas — Amazon Braket's supported-operations documentation for a program, whose
/// standard catalog is published first and the provider-native gates it also compiles
/// after it. Written out here, independently of the service, so a catalog the service
/// grew or shrank by itself fails this suite. A device publishes these and the gates it
/// runs natively, and nothing else.
const PROGRAM_OPERATIONS: &[&str] = &[
    "barrier",
    "ccnot",
    "cnot",
    "cphaseshift",
    "cphaseshift00",
    "cphaseshift01",
    "cphaseshift10",
    "cswap",
    "cy",
    "cz",
    "ecr",
    "h",
    "i",
    "iswap",
    "pswap",
    "phaseshift",
    "rx",
    "ry",
    "rz",
    "s",
    "si",
    "swap",
    "t",
    "ti",
    "v",
    "vi",
    "x",
    "xx",
    "xy",
    "y",
    "yy",
    "z",
    "zz",
    "gpi",
    "gpi2",
    "ms",
];

/// What a gate-model program expresses WITHOUT naming an operation, so no published
/// `supportedOperations` carries it: the statements that measure, reset or globally
/// phase a register, the standard gate library's general single-qubit unitary the named
/// gates are built out of, and a caller-supplied matrix — which a program asks for with
/// a pragma, not by naming a gate.
const NOT_PUBLISHED_AS_OPERATIONS: &[&str] = &["measure", "reset", "gphase", "u", "unitary"];

/// The pragmas that apply a matrix the PROGRAM supplies: an arbitrary unitary, and the
/// rotation into the basis a measurement is taken in.
///
/// Source: the `supportedPragmas` / `forbiddenPragmas` vocabulary of the Braket OpenQASM
/// device-action schema.
const MATRIX_PRAGMAS: &[&str] = &["braket_unitary_matrix", "braket_basis_rotation"];

/// The result types that report the WHOLE computed state, which an OpenQASM program
/// cannot ask for.
///
/// Source: the `braket_result_type_*` pragmas the Braket OpenQASM device-action schema
/// forbids; a JAQCD program names its result types directly instead.
const WHOLE_STATE_RESULT_TYPES: &[&str] = &["StateVector", "DensityMatrix"];

/// The gate-model action entries of one device's document, as (action type, entry).
fn gate_model_entries(document: &Value, case: &str) -> Vec<(String, Value)> {
    document
        .get("action")
        .and_then(Value::as_object)
        .unwrap_or_else(|| panic!("case {case}: no action map: {document}"))
        .iter()
        .filter(|(action_type, _)| GATE_MODEL_ACTIONS.contains(&action_type.as_str()))
        .map(|(action_type, entry)| (action_type.clone(), entry.clone()))
        .collect()
}

/// The names of the result types one action entry publishes.
fn result_type_names(entry: &Value, case: &str) -> Vec<String> {
    array(entry, "supportedResultTypes", case)
        .iter()
        .map(|result_type| member(result_type, "name").to_string())
        .collect()
}

/// The device's native gate set, empty for a device that publishes none.
fn native_gate_set(document: &Value, case: &str) -> Vec<String> {
    let properties = device_properties(document, case);
    properties
        .get("nativeGateSet")
        .map(|_| string_array(properties, "nativeGateSet", case))
        .unwrap_or_default()
}

/// RULE: a gate-model action entry publishes the operations the service ACCEPTS in a
/// program for that device — the catalog of operations Braket compiles for a gate-model
/// device, plus the gates the device runs natively — and nothing a program expresses in
/// any other way, because `supportedOperations` is what a client builds a submittable
/// program out of.
///
/// The table is the whole inventory, whose rows differ in device type, provider, native
/// gate set (empty, and three different hardware sets) and action family, so the rule is
/// checked on entries the catalog publishes for every family rather than on one device.
#[tokio::test]
async fn a_gate_model_entry_publishes_the_operations_the_service_accepts() {
    let braket = Braket::new();
    let inventory = braket.inventory().await;

    let mut checked_entries = 0usize;
    let mut with_native_gates = 0usize;
    let mut beyond_the_catalog: Vec<String> = Vec::new();

    for summary in &inventory {
        let arn = member(summary, "deviceArn");
        let case = format!("device {arn}");
        let document = capabilities(&braket, arn).await;
        let natives = native_gate_set(&document, &case);

        for (action_type, entry) in gate_model_entries(&document, &case) {
            let case = format!("device {arn} action {action_type}");
            checked_entries += 1;
            let published = string_array(&entry, "supportedOperations", &case);

            for operation in &published {
                assert!(
                    PROGRAM_OPERATIONS.contains(&operation.as_str())
                        || natives.contains(operation),
                    "case {case}: {operation:?} is neither an operation Braket accepts \
                     in a program ({PROGRAM_OPERATIONS:?}) nor a gate this device runs \
                     natively ({natives:?}), so it must not be published, got {published:?}"
                );
            }
            for statement in NOT_PUBLISHED_AS_OPERATIONS {
                assert!(
                    !published.contains(&(*statement).to_string()),
                    "case {case}: {statement:?} is not an operation a program names, so \
                     it must not be published, got {published:?}"
                );
            }
            for native in &natives {
                assert!(
                    published.contains(native),
                    "case {case}: the device runs {native:?} natively, so a program may \
                     name it, got {published:?}"
                );
                if !PROGRAM_OPERATIONS.contains(&native.as_str()) {
                    beyond_the_catalog.push(native.clone());
                }
            }
            if natives.is_empty() {
                let published: Vec<&str> = published.iter().map(String::as_str).collect();
                assert_eq!(
                    published, PROGRAM_OPERATIONS,
                    "case {case}: a device with no native gate layer publishes exactly \
                     the catalog Braket compiles for it, got {published:?}"
                );
            } else {
                with_native_gates += 1;
            }
        }
    }

    assert!(
        checked_entries >= 2 && with_native_gates >= 1,
        "case the published catalog: the table must span devices with and without a \
         native gate layer, got {checked_entries} gate-model entries of which \
         {with_native_gates} publish native gates"
    );
    assert!(
        !beyond_the_catalog.is_empty(),
        "case the published catalog: the rule's second half is only exercised by a \
         device whose native gates the catalog does not already name, and the inventory \
         published none"
    );
}

/// RULE: the two pragma lists of an OpenQASM entry classify the pragmas by what the
/// DEVICE can do: a pragma that applies a matrix the program supplies is supported
/// exactly where the device applies any matrix it is handed (a device with no native
/// gate layer) and forbidden on a device that compiles the program to its own native
/// gates; and `verbatim`, which addresses that native gate layer, is published only
/// where there IS one — a device without one publishes it in neither list rather than
/// refusing a pragma that means nothing to it.
///
/// The table is the whole inventory again: it spans devices with and without a native
/// gate layer, and the simulator that models noise.
#[tokio::test]
async fn the_pragma_lists_classify_a_pragma_by_what_the_device_can_do() {
    let braket = Braket::new();
    let inventory = braket.inventory().await;

    let mut applies_any_matrix = 0usize;
    let mut compiles_to_natives = 0usize;

    for summary in &inventory {
        let arn = member(summary, "deviceArn");
        let case = format!("device {arn}");
        let document = capabilities(&braket, arn).await;
        let natives = native_gate_set(&document, &case);

        for (action_type, entry) in gate_model_entries(&document, &case) {
            if action_type != ACTION_OPENQASM {
                continue;
            }
            let case = format!("device {arn} action {action_type}");
            let supported = string_array(&entry, "supportedPragmas", &case);
            let forbidden = string_array(&entry, "forbiddenPragmas", &case);

            for pragma in MATRIX_PRAGMAS {
                let pragma = (*pragma).to_string();
                assert_eq!(
                    supported.contains(&pragma),
                    natives.is_empty(),
                    "case {case}: {pragma:?} applies a matrix the program supplies, so \
                     it is supported exactly where the device has no native gate layer \
                     (native gates {natives:?}), got supported {supported:?}"
                );
                assert!(
                    supported.contains(&pragma) != forbidden.contains(&pragma),
                    "case {case}: {pragma:?} belongs to exactly one list, got supported \
                     {supported:?} forbidden {forbidden:?}"
                );
            }

            let verbatim = "verbatim".to_string();
            assert!(
                !forbidden.contains(&verbatim),
                "case {case}: a device that runs no verbatim box publishes no verbatim \
                 pragma at all, got forbidden {forbidden:?}"
            );
            assert_eq!(
                supported.contains(&verbatim),
                !natives.is_empty(),
                "case {case}: a verbatim box addresses the device's native gate layer \
                 (native gates {natives:?}), got supported {supported:?}"
            );

            if natives.is_empty() {
                applies_any_matrix += 1;
            } else {
                compiles_to_natives += 1;
            }
        }
    }

    assert!(
        applies_any_matrix >= 1 && compiles_to_natives >= 1,
        "case the published catalog: the table must span both halves of the rule, got \
         {applies_any_matrix} devices with no native gate layer and \
         {compiles_to_natives} with one"
    );
}

/// RULE: a result type is published for the action whose language can ASK for it. An
/// OpenQASM program asks for a result type with a `braket_result_type_*` pragma, and the
/// OpenQASM action schema forbids the two pragmas that read the whole computed state, so
/// an OpenQASM entry publishes neither of those result types and forbids both pragmas;
/// the legacy JAQCD entry, whose programs name their result types directly, publishes
/// whichever of them the device computes.
///
/// The table is the inventory: it spans the device that computes the state vector, the
/// one that computes the density matrix, a simulator that computes neither and hardware
/// that only ever samples.
#[tokio::test]
async fn an_openqasm_entry_publishes_only_the_result_types_a_pragma_can_ask_for() {
    let braket = Braket::new();
    let inventory = braket.inventory().await;

    let mut published_by_jaqcd: Vec<String> = Vec::new();
    let mut openqasm_entries = 0usize;

    for summary in &inventory {
        let arn = member(summary, "deviceArn");
        let case = format!("device {arn}");
        let document = capabilities(&braket, arn).await;

        for (action_type, entry) in gate_model_entries(&document, &case) {
            let case = format!("device {arn} action {action_type}");
            let names = result_type_names(&entry, &case);
            if action_type != ACTION_OPENQASM {
                for name in &names {
                    if WHOLE_STATE_RESULT_TYPES.contains(&name.as_str()) {
                        published_by_jaqcd.push(format!("{arn} {name}"));
                    }
                }
                continue;
            }
            openqasm_entries += 1;
            let forbidden = string_array(&entry, "forbiddenPragmas", &case);
            for whole_state in WHOLE_STATE_RESULT_TYPES {
                assert!(
                    !names.contains(&(*whole_state).to_string()),
                    "case {case}: an OpenQASM program cannot ask for {whole_state:?}, so \
                     the entry publishes no such result type, got {names:?}"
                );
                let pragma = result_type_pragma(whole_state);                assert!(
                    forbidden.contains(&pragma),
                    "case {case}: {pragma:?} is forbidden in an OpenQASM program, got \
                     forbidden {forbidden:?}"
                );
            }
            assert!(
                !names.is_empty(),
                "case {case}: the entry still publishes the result types a pragma can \
                 ask for, got {entry}"
            );
        }
    }

    assert!(
        openqasm_entries >= 2,
        "case the published catalog: expected the rule to be checked on more than one \
         OpenQASM entry, got {openqasm_entries}"
    );
    // The other half: a device that COMPUTES a whole-state result type still publishes
    // it for the action whose programs can name it.
    assert!(
        published_by_jaqcd.len() >= 2,
        "case the published catalog: the devices that compute a whole-state result type \
         publish it on their legacy action, got {published_by_jaqcd:?}"
    );
}

/// RULE: the published document carries its sections in the order the published catalog
/// document lays them out, led by the `service` section a client reads to decide whether
/// it may submit work at all.
///
/// The table is the whole inventory, whose documents differ in schema, action families
/// and device-properties section.
#[tokio::test]
async fn the_published_document_leads_with_the_service_section() {
    let braket = Braket::new();
    for summary in braket.inventory().await {
        let arn = member(&summary, "deviceArn");
        let document = member(&braket.get_device(arn).await.body, "deviceCapabilities").to_string();
        assert!(
            document.starts_with("{\"service\":"),
            "case device {arn}: the document leads with its service section, got {document}"
        );
    }
}

// ---------------------------------------------------------------------------
// The TEXT of the published document: the order of every object's members, and the
// framing between the tokens. A client caches, fingerprints or diffs the document it
// reads, so both are published data rather than a rendering choice of whoever serves it.
// ---------------------------------------------------------------------------

/// The names `document` declares, in the order it holds them.
fn declared<'d>(document: &'d Document, case: &str) -> Vec<&'d str> {
    document
        .members()
        .unwrap_or_else(|| panic!("case {case}: expected a JSON object, got {document}"))
        .iter()
        .map(|(name, _)| name.as_str())
        .collect()
}

/// The member `name` names, or a panic naming the case.
fn declared_member<'d>(document: &'d Document, name: &str, case: &str) -> &'d Document {
    document
        .get(name)
        .unwrap_or_else(|| panic!("case {case}: expected a member {name}, got {document}"))
}

/// Asserts that `names` is the order the published document carries and NOT the order a
/// sort would produce, so a document rendered through a sorted map cannot satisfy the case.
fn assert_published_order(names: &[&str], published: &[&str], what: &str, case: &str) {
    assert_eq!(
        names, published,
        "case {case}: expected {what} in the published order {published:?}, got {names:?}"
    );
    let mut alphabetical = names.to_vec();
    alphabetical.sort_unstable();
    assert_ne!(
        names, alphabetical,
        "case {case}: the published order of {what} must not be the sorted one, or this \
         case asserts nothing: {names:?}"
    );
}

/// RULE: a published device-capability document carries the members of every object in it
/// in the order the published Braket device schemas lay them out — the document is read as
/// TEXT by a client that caches, fingerprints or diffs it, so the order is data of the
/// published document and not an order a map type imposes on it.
///
/// The table is the whole inventory: its rows differ in device type, provider, status, the
/// action families the device accepts (one gate-model action, two, an analog one, an
/// annealing problem, a photonic program) and the section its own computing properties are
/// published under — and every assertion also states that the published order is NOT the
/// sorted one, so a document rendered through a sorted map fails on every row.
#[tokio::test]
async fn a_published_document_carries_its_members_in_the_published_order() {
    // The sections of a capability document, in the published order; the device's own
    // computing properties follow them, under the key its family publishes them as.
    const PUBLISHED_SECTIONS: &[&str] = &[
        "service",
        "action",
        "deviceParameters",
        "braketSchemaHeader",
    ];
    const PROPERTY_SECTIONS: &[&str] = &["paradigm", "provider"];
    // The `service` section and its documentation block, as the published
    // device-service-properties document carries them.
    const SERVICE_MEMBERS: &[&str] = &[
        "braketSchemaHeader",
        "executionWindows",
        "shotsRange",
        "deviceCost",
        "deviceDocumentation",
        "updatedAt",
    ];
    const DOCUMENTATION_MEMBERS: &[&str] = &["imageUrl", "summary", "externalDocumentationUrl"];
    // What a device-action entry leads with, and what the OpenQASM action schema publishes
    // after it.
    const ACTION_LEAD: &[&str] = &["version", "actionType"];
    const OPENQASM_MEMBERS: &[&str] = &[
        "supportedOperations",
        "supportedPragmas",
        "forbiddenPragmas",
        "maximumQubitArrays",
        "maximumClassicalArrays",
        "forbiddenArrayOperations",
    ];

    let braket = Braket::new();
    let mut property_sections: Vec<String> = Vec::new();
    let mut with_two_actions = 0_usize;
    let mut openqasm_entries = 0_usize;

    for summary in braket.inventory().await {
        let arn = member(&summary, "deviceArn");
        let case = format!("device {arn}");
        let text = member(&braket.get_device(arn).await.body, "deviceCapabilities").to_string();
        let document = Document::read(&text).unwrap_or_else(|error| {
            panic!("case {case}: deviceCapabilities must be JSON ({error}): {text}")
        });

        // The document's own sections: the published four, then the device-properties
        // section of the device's family.
        let sections = declared(&document, &case);
        let (published, properties) = sections.split_at(sections.len().min(PUBLISHED_SECTIONS.len()));
        assert_published_order(published, PUBLISHED_SECTIONS, "the document's sections", &case);
        assert_eq!(
            properties.len(),
            1,
            "case {case}: expected one device-properties section after the published ones, \
             got {properties:?}"
        );
        assert!(
            PROPERTY_SECTIONS.contains(&properties[0]),
            "case {case}: expected the device properties under one of {PROPERTY_SECTIONS:?}, \
             got {:?}",
            properties[0]
        );
        property_sections.push(properties[0].to_string());

        // The service section, and the documentation block inside it.
        let service = declared_member(&document, "service", &case);
        assert_published_order(
            &declared(service, &case),
            SERVICE_MEMBERS,
            "the service section",
            &case,
        );
        let documentation = declared_member(service, "deviceDocumentation", &case);
        assert_published_order(
            &declared(documentation, &case),
            DOCUMENTATION_MEMBERS,
            "the documentation block",
            &case,
        );

        // The action map: one entry per action type the device accepts, each led by the
        // members every device-action entry carries. A device that accepts both gate-model
        // actions publishes the OpenQASM entry before the legacy one.
        let actions = declared_member(&document, "action", &case);
        let entries = declared(actions, &case);
        assert!(
            !entries.is_empty(),
            "case {case}: a published device accepts at least one action, got {actions}"
        );
        if entries.contains(&ACTION_OPENQASM) && entries.contains(&ACTION_JAQCD) {
            with_two_actions += 1;
            let openqasm = entries.iter().position(|entry| *entry == ACTION_OPENQASM);
            let jaqcd = entries.iter().position(|entry| *entry == ACTION_JAQCD);
            assert!(
                openqasm < jaqcd,
                "case {case}: the OpenQASM entry is published before the legacy one, got \
                 {entries:?}"
            );
        }
        for action_type in &entries {
            let entry = declared_member(actions, action_type, &case);
            let members = declared(entry, &case);
            let case = format!("{case}, action {action_type}");
            assert_eq!(
                &members[..ACTION_LEAD.len().min(members.len())],
                ACTION_LEAD,
                "case {case}: an action entry leads with {ACTION_LEAD:?}, got {members:?}"
            );
            if *action_type != ACTION_OPENQASM {
                continue;
            }
            openqasm_entries += 1;
            let published: Vec<&str> = members
                .iter()
                .copied()
                .filter(|name| OPENQASM_MEMBERS.contains(name))
                .collect();
            assert_published_order(
                &published,
                OPENQASM_MEMBERS,
                "the OpenQASM action properties",
                &case,
            );
        }
    }

    // The table really spans the class: both device-properties sections, devices that
    // accept two gate-model actions and more than one OpenQASM entry.
    property_sections.sort_unstable();
    property_sections.dedup();
    assert_eq!(
        property_sections.len(),
        PROPERTY_SECTIONS.len(),
        "case the published catalog: the inventory publishes its device properties under \
         both sections, got {property_sections:?}"
    );
    assert!(
        with_two_actions >= 1 && openqasm_entries >= 2,
        "case the published catalog: expected devices accepting both gate-model actions \
         and several OpenQASM entries, got {with_two_actions} and {openqasm_entries}"
    );
}

/// Where `document`'s text frames its tokens otherwise than the published document does:
/// one space after every member-name colon and every separating comma, and nothing else
/// between the tokens. A space inside a string literal is that value's own and is never
/// framing, so the scan skips string literals.
fn framing_faults(document: &str) -> Vec<String> {
    let text: Vec<char> = document.chars().collect();
    let mut faults: Vec<String> = Vec::new();
    let mut in_string = false;
    let mut escaped = false;
    for (at, ch) in text.iter().copied().enumerate() {
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        match ch {
            '"' => in_string = true,
            ':' | ',' => {
                if text.get(at + 1) != Some(&' ') {
                    faults.push(format!("no space after the {ch:?} at {at}"));
                } else if text.get(at + 2) == Some(&' ') {
                    faults.push(format!("more than one space after the {ch:?} at {at}"));
                }
            }
            ' ' => {
                let after_separator = at
                    .checked_sub(1)
                    .and_then(|before| text.get(before))
                    .is_some_and(|before| *before == ':' || *before == ',');
                if !after_separator {
                    faults.push(format!("a space at {at} that follows no separator"));
                }
            }
            other if other.is_whitespace() => {
                faults.push(format!("the whitespace {other:?} between tokens at {at}"));
            }
            _ => {}
        }
    }
    faults
}

/// RULE: a published device-capability document is served in the framing the catalog
/// publishes it in — one space after every member-name colon and every separating comma,
/// and nothing else between its tokens — because a client reads the document as text and
/// compares, caches or fingerprints those bytes, while every byte INSIDE a value is the
/// value's own and is untouched.
///
/// The table is the whole inventory again: the rows differ in device type, provider, action
/// families and in the values they carry (numbers, booleans, empty and populated lists,
/// strings carrying spaces), so framing imposed by a general-purpose writer fails on every
/// row.
#[tokio::test]
async fn a_published_document_is_served_in_the_published_framing() {
    let braket = Braket::new();
    let mut checked = 0_usize;

    for summary in braket.inventory().await {
        let arn = member(&summary, "deviceArn");
        let case = format!("device {arn}");
        let text = member(&braket.get_device(arn).await.body, "deviceCapabilities").to_string();

        let faults = framing_faults(&text);
        assert!(
            faults.is_empty(),
            "case {case}: expected the published framing, got {faults:?} in {text}"
        );
        // Not vacuous: the document really does separate members and name their values.
        assert!(
            text.contains("\": ") && text.contains(", \""),
            "case {case}: expected a framed document with separated members, got {text}"
        );
        // The framing is the bytes BETWEEN the tokens: every value is unchanged, including
        // a string that carries spaces of its own.
        let parsed: Value = serde_json::from_str(&text).unwrap_or_else(|error| {
            panic!("case {case}: deviceCapabilities must be JSON ({error}): {text}")
        });
        let summary_text = parsed
            .pointer("/service/deviceDocumentation/summary")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case}: expected a published summary, got {parsed}"));
        assert!(
            summary_text.contains(' ') && text.contains(&format!("\"{summary_text}\"")),
            "case {case}: a value's own spaces survive the framing, got {summary_text:?}"
        );
        checked += 1;
    }

    assert!(
        checked >= 2,
        "case the published catalog: the rule is checked on the whole inventory, got \
         {checked} document(s)"
    );
}

// ---------------------------------------------------------------------------
// The statuses the published catalog reports
// ---------------------------------------------------------------------------

/// RULE: every device the catalog lists is reported in a status a published device can be
/// in — taking work, not taking work for the moment, or withdrawn and still listed — so no
/// listing and no per-device read reports a status outside that set, however the catalog is
/// asked for it.
///
/// The table spans how the catalog is READ: the unfiltered listing, a listing filtered by
/// each status the catalog reports, by each device type and by each provider it publishes,
/// and the per-device read of every listed device. The statuses the model declares and the
/// catalog does not report are a filter row each, and they select nothing.
#[tokio::test]
async fn the_catalog_reports_only_the_statuses_a_published_device_can_be_in() {
    let braket = Braket::new();

    // The set under test, taken from the type the inventory is seeded from rather than
    // written out here.
    let reported: Vec<&str> = PublishedDeviceStatus::ALL
        .iter()
        .map(|status| status.as_str())
        .collect();
    // The other half of the rule: the statuses the MODEL declares that the catalog does
    // not report, from the generated model vocabulary.
    let unreported: Vec<&str> = DEVICE_STATUS_VALUES
        .iter()
        .copied()
        .filter(|value| !reported.contains(value))
        .collect();
    assert!(
        !unreported.is_empty(),
        "case the modelled vocabulary: the model declares statuses the catalog does not \
         report, so the rule has two halves, got {DEVICE_STATUS_VALUES:?} against \
         {reported:?}"
    );

    let inventory = braket.inventory().await;
    let mut listed: Vec<String> = Vec::new();
    let mut providers: Vec<String> = Vec::new();
    for summary in &inventory {
        let arn = member(summary, "deviceArn");
        let status = member(summary, "deviceStatus").to_string();
        let case = format!("the listed device {arn}");
        assert!(
            reported.contains(&status.as_str()),
            "case {case}: expected a status the catalog reports ({reported:?}), got \
             {status:?}"
        );
        // The per-device read reports the same status the listing does, so a client that
        // branches on either sees the same set.
        let reply = braket.get_device(arn).await;
        assert_eq!(
            reply.status, 200,
            "case {case}: GetDevice must answer 200, got {} ({:?}) {}",
            reply.status, reply.error, reply.body
        );
        assert_eq!(
            member(&reply.body, "deviceStatus"),
            status,
            "case {case}: expected the status the listing reports ({status}), got {}",
            reply.body
        );
        listed.push(status);
        providers.push(member(summary, "providerName").to_string());
    }
    providers.sort();
    providers.dedup();

    // Every status the catalog reports is carried by some listed device, so each row of
    // the set is exercised by the catalog itself.
    for status in &reported {
        assert!(
            listed.iter().any(|carried| carried == status),
            "case the published catalog: expected some device to be listed {status}, got \
             {listed:?}"
        );
    }

    // (case, filter name, filter value, how many devices the filter must select) — the
    // ways a client reads the catalog, each of which may only report statuses it reports.
    // Every row's count is derived from the unfiltered listing, so a filter is pinned to
    // what the catalog itself holds rather than to a figure written out here.
    let selected_on = |name: &str, value: &str| {
        inventory
            .iter()
            .filter(|summary| member(summary, name) == value)
            .count()
    };
    let mut rows: Vec<(String, String, String, usize)> = Vec::new();
    for status in reported.iter().chain(unreported.iter()) {
        // A status the catalog does not report selects nothing: no device is listed in it,
        // so a client filtering on it is handed an empty catalog rather than a row.
        rows.push((
            format!("the listing filtered to the {status} devices"),
            "deviceStatus".to_string(),
            (*status).to_string(),
            selected_on("deviceStatus", status),
        ));
    }
    for device_type in [DEVICE_TYPE_QPU, DEVICE_TYPE_SIMULATOR] {
        rows.push((
            format!("the listing filtered to the {device_type} devices"),
            "deviceType".to_string(),
            device_type.to_string(),
            selected_on("deviceType", device_type),
        ));
    }
    for provider in &providers {
        rows.push((
            format!("the listing filtered to the devices of {provider}"),
            "providerName".to_string(),
            provider.clone(),
            selected_on("providerName", provider),
        ));
    }

    // The counts above come from the listing itself, so they are cross-checked here
    // against what the listing cannot be: the statuses the catalog reports PARTITION it,
    // so their selections add up to the whole listing and each of them selects a device.
    let partitioned: usize = reported
        .iter()
        .map(|status| selected_on("deviceStatus", status))
        .sum();
    assert_eq!(
        partitioned,
        inventory.len(),
        "case the published catalog: the statuses the catalog reports ({reported:?}) \
         partition the listing, so they must account for all {} listed devices, got \
         {partitioned}",
        inventory.len()
    );
    for status in &reported {
        let selected = selected_on("deviceStatus", status);
        assert!(
            selected >= 1,
            "case the listing filtered to the {status} devices: expected at least one \
             listed device, got {selected}"
        );
    }

    for (case, name, value, selected) in &rows {
        let reply = braket
            .call(
                "POST",
                "/devices",
                Some(json!({
                    "filters": [{ "name": name, "values": [value] }],
                    "maxResults": 100,
                })),
            )
            .await;
        assert_eq!(
            reply.status, 200,
            "case {case}: expected HTTP 200, got {} ({:?}) {}",
            reply.status, reply.error, reply.body
        );
        let devices = reply
            .body
            .get("devices")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_else(|| {
                panic!(
                    "case {case}: devices is a required output member, got {}",
                    reply.body
                )
            });
        assert_eq!(
            devices.len(),
            *selected,
            "case {case}: expected {selected} device(s), got {}",
            reply.body
        );
        for device in &devices {
            let status = member(device, "deviceStatus").to_string();
            assert!(
                reported.contains(&status.as_str()),
                "case {case}: device {} is reported {status:?}, which is not a status the \
                 catalog reports ({reported:?})",
                member(device, "deviceArn")
            );
            // The filtered member of every selected device is the value asked for,
            // whichever member was filtered on.
            assert_eq!(
                member(device, name),
                value.as_str(),
                "case {case}: expected only devices whose {name} is {value}, got {}",
                member(device, "deviceArn")
            );
        }
    }
}

/// RULE: a listed device is submitted to, or refused, by the status it is listed in — a
/// device taking work accepts a quantum task, a device not taking work for the moment is
/// refused as offline and a withdrawn one as retired — so every status the catalog reports
/// has the submission behaviour the API models for it.
///
/// The table is the whole inventory: every listed device that cannot take work is a row,
/// spanning both statuses that cannot, both device types and several providers, plus a
/// device that is taking work.
#[tokio::test]
async fn a_listed_device_is_refused_work_by_the_status_it_is_listed_in() {
    let braket = Braket::new();
    let inventory = braket.inventory().await;

    let mut covered: Vec<String> = Vec::new();
    for (index, summary) in inventory.iter().enumerate() {
        let arn = member(summary, "deviceArn").to_string();
        let status = member(summary, "deviceStatus").to_string();
        let case = format!("the {status} device {arn}");
        // (expected HTTP status, expected modelled error) for the status the device is
        // listed in. A device taking work is driven once below, on the harness's own
        // online device, so the accepted path does not depend on which program family a
        // row happens to be.
        let (expected_status, expected_error) = match status.as_str() {
            DEVICE_ONLINE => continue,
            DEVICE_OFFLINE => (424, "DeviceOfflineException"),
            DEVICE_RETIRED => (410, "DeviceRetiredException"),
            other => panic!(
                "case {case}: the catalog reports {other:?}, a status this API models no \
                 CreateQuantumTask behaviour for"
            ),
        };
        let reply = braket
            .create_task(create_body(&format!("tok-status-{index}"), &arn, 1))
            .await;
        assert_eq!(
            reply.status, expected_status,
            "case {case}: expected HTTP {expected_status}, got {} {}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.error.as_deref(),
            Some(expected_error),
            "case {case}: expected {expected_error}, got {:?} ({})",
            reply.error,
            reply.body
        );
        covered.push(status);
    }

    for status in [DEVICE_OFFLINE, DEVICE_RETIRED] {
        assert!(
            covered.iter().any(|carried| carried == status),
            "case the published catalog: a device that cannot take work is listed {status}, \
             so the refusal is exercised, got {covered:?}"
        );
    }

    // The other half: the status that CAN take work accepts the task.
    let online = braket.an_online_device().await;
    let accepted = braket
        .create_task(create_body("tok-status-online", &online, 1))
        .await;
    assert_eq!(
        accepted.status, 200,
        "case the ONLINE device {online}: expected HTTP 200, got {} {}",
        accepted.status, accepted.body
    );
}

/// The array expressions an OpenQASM device-action entry forbids, in the order the
/// published schema names them.
///
/// Source: the `forbiddenArrayOperations` member of the published OpenQASM
/// device-action properties, which names every way of addressing other than one element
/// of a declared array by its index — joining two arrays, counting from the end, a span
/// with and without a stride, a sub-array, and an explicit set of indices.
const PUBLISHED_FORBIDDEN_ARRAY_OPERATIONS: &[&str] = &[
    "concatenation",
    "negativeIndex",
    "range",
    "rangeWithStep",
    "slicing",
    "selection",
];

/// The noise-channel pragma family, in the order the published device-action schema lists
/// it.
///
/// Source: the `braket_noise_*` family of the published OpenQASM device-action
/// properties. The order is the schema's own and is NOT alphabetical, which is the point
/// of the rule under test.
const PUBLISHED_NOISE_PRAGMAS: &[&str] = &[
    "braket_noise_amplitude_damping",
    "braket_noise_bit_flip",
    "braket_noise_depolarizing",
    "braket_noise_kraus",
    "braket_noise_pauli_channel",
    "braket_noise_generalized_amplitude_damping",
    "braket_noise_phase_flip",
    "braket_noise_phase_damping",
    "braket_noise_two_qubit_dephasing",
    "braket_noise_two_qubit_depolarizing",
];

/// The pragmas of `list` that belong to the noise family, and where in `list` the first
/// of them is.
fn noise_run(list: &[String]) -> (Vec<String>, Option<usize>) {
    let first = list
        .iter()
        .position(|pragma| pragma.starts_with(NOISE_PRAGMA_PREFIX));
    let family: Vec<String> = list
        .iter()
        .filter(|pragma| pragma.starts_with(NOISE_PRAGMA_PREFIX))
        .cloned()
        .collect();
    (family, first)
}

/// RULE: a catalog list the published device schema defines is published WHOLE and in the
/// published order — a device-action entry carries every member of the family the schema
/// names, in the schema's own sequence, never re-sorted and never abridged.
///
/// The table is every device of the inventory that accepts an OpenQASM action, so its rows
/// differ in device type, status, provider, noise support and which of the two pragma lists
/// the noise family lands in — including devices the recorded run never read. A list that
/// is alphabetised, or one short of an entry, fails here.
#[tokio::test]
async fn an_openqasm_entry_publishes_the_schema_s_catalogs_whole_and_in_order() {
    let braket = Braket::new();
    let inventory = braket.inventory().await;

    // The published order is the schema's, not one a sort produces: pinned so a catalog
    // that was alphabetised cannot satisfy this suite by accident.
    let mut alphabetical = PUBLISHED_NOISE_PRAGMAS.to_vec();
    alphabetical.sort_unstable();
    assert_ne!(
        alphabetical.as_slice(),
        PUBLISHED_NOISE_PRAGMAS,
        "case the published noise family: the schema's order is not the alphabetical one, \
         so the two lists must differ"
    );

    let mut openqasm_entries = 0usize;
    let mut noise_supported_devices = 0usize;
    let mut noise_forbidden_devices = 0usize;

    for summary in &inventory {
        let arn = member(summary, "deviceArn");
        let document = capabilities(&braket, arn).await;
        let actions = document
            .get("action")
            .and_then(Value::as_object)
            .unwrap_or_else(|| panic!("case device {arn}: no action map: {document}"));
        let Some(entry) = actions.get(ACTION_OPENQASM) else {
            continue;
        };
        openqasm_entries += 1;
        let case = format!("device {arn}");

        assert_eq!(
            string_array(entry, "forbiddenArrayOperations", &case),
            PUBLISHED_FORBIDDEN_ARRAY_OPERATIONS,
            "case {case}: expected the published forbidden array operations \
             {PUBLISHED_FORBIDDEN_ARRAY_OPERATIONS:?}, got {:?}",
            string_array(entry, "forbiddenArrayOperations", &case)
        );

        // The noise family is published in whichever list the device's own ability puts
        // it in, and in both cases it is the published family, in the published order and
        // in one unbroken run.
        let supported = string_array(entry, "supportedPragmas", &case);
        let forbidden = string_array(entry, "forbiddenPragmas", &case);
        let (in_supported, supported_at) = noise_run(&supported);
        let (in_forbidden, forbidden_at) = noise_run(&forbidden);
        let (list_name, family, list, first) = if in_supported.is_empty() {
            noise_forbidden_devices += 1;
            ("forbiddenPragmas", in_forbidden, &forbidden, forbidden_at)
        } else {
            noise_supported_devices += 1;
            ("supportedPragmas", in_supported, &supported, supported_at)
        };
        assert_eq!(
            family,
            PUBLISHED_NOISE_PRAGMAS,
            "case {case}: {list_name} carries the published noise family \
             {PUBLISHED_NOISE_PRAGMAS:?}, got {family:?}"
        );
        let first = first.unwrap_or_else(|| {
            panic!("case {case}: {list_name} carries no noise pragma at all: {list:?}")
        });
        let run = &list[first..(first + family.len()).min(list.len())];
        assert_eq!(
            run,
            PUBLISHED_NOISE_PRAGMAS,
            "case {case}: the noise family is one unbroken run of {list_name} in the \
             published order, got {run:?} at index {first} of {list:?}"
        );
    }

    assert!(
        openqasm_entries >= 2,
        "the inventory must publish at least two OpenQASM action entries to span the \
         rule, got {openqasm_entries}"
    );
    assert!(
        noise_supported_devices >= 1 && noise_forbidden_devices >= 1,
        "the rule holds in BOTH pragma lists: expected at least one device publishing the \
         noise family as supported and one as forbidden, got {noise_supported_devices} \
         and {noise_forbidden_devices}"
    );
}

// ---------------------------------------------------------------------------
// The shot range a published result type is askable over.
// ---------------------------------------------------------------------------

/// What a result type's value is arrived at FROM, which is what decides the shots a run
/// asking for it may take.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ArrivedFrom {
    /// The measurement itself, so a run asking for it takes at least one shot.
    Measurements,
    /// The measurements of a run that takes shots, or the whole state of one that takes
    /// none — either kind of run produces it.
    Either,
    /// The whole state only a shot-less run reports, so no number of shots produces it.
    WholeState,
}

/// Every result type a Braket program can ask for, with what its value is arrived at from.
///
/// Source: the result-type documentation of the Amazon Braket developer guide, which states
/// which result types a run that takes NO shots may ask for and which a run that takes shots
/// may — `Sample` is the measurement itself; `Expectation`, `Variance` and `Probability` are
/// estimated from the measurements of a shot-taking run and computed exactly by a shot-less
/// one; and `StateVector`, `DensityMatrix`, `Amplitude` and `AdjointGradient` are properties
/// of the whole state, which only a shot-less run reports. Written out here rather than read
/// from the service, so the service and this suite cannot agree on a wrong classification.
const RESULT_TYPE_VALUE_SOURCES: &[(&str, ArrivedFrom)] = &[
    ("Sample", ArrivedFrom::Measurements),
    ("Expectation", ArrivedFrom::Either),
    ("Variance", ArrivedFrom::Either),
    ("Probability", ArrivedFrom::Either),
    ("StateVector", ArrivedFrom::WholeState),
    ("DensityMatrix", ArrivedFrom::WholeState),
    ("Amplitude", ArrivedFrom::WholeState),
    ("AdjointGradient", ArrivedFrom::WholeState),
];

/// The named member as a shot count, or a panic naming the case.
fn shot_bound(value: &Value, name: &str, case: &str) -> i64 {
    value
        .get(name)
        .and_then(Value::as_i64)
        .unwrap_or_else(|| panic!("case {case}: expected an integer {name}, got {value}"))
}

/// RULE: a published result-type entry states the shot range a run may ask that result type
/// for over, which is where the result type's own requirement and the device's published
/// shot range meet — a value only the whole state yields is published over no shots at all
/// (`0`..`0`), a value only a measurement yields starts at the first shot, a value either
/// kind of run yields starts where the device's own range starts, and the upper bound is
/// always the device's own.
///
/// The table is the whole published inventory crossed with every gate-model action entry of
/// each device, so its rows differ in what the value is arrived at from (all three classes),
/// in where the device's own range starts (a simulator that runs shot-less starts at no
/// shots, hardware at the first shot) and in where it ends (several distinct maxima), and in
/// the action language the entry belongs to. Rows the issue did not cite — the density-matrix
/// simulator's `DensityMatrix`, the tensor-network simulator's `Amplitude`, a QPU's
/// `Probability` — are covered by the same table.
#[tokio::test]
async fn a_published_result_type_is_askable_over_the_shots_its_value_needs() {
    let braket = Braket::new();

    // What the table saw, so the assertions above cannot all be vacuous: the classes
    // published, the published minima per class, and the devices' own range minima.
    let mut classes: Vec<ArrivedFrom> = Vec::new();
    let mut either_minima: Vec<i64> = Vec::new();
    let mut device_minima: Vec<i64> = Vec::new();
    let mut entries = 0_usize;

    for summary in braket.inventory().await {
        let arn = member(&summary, "deviceArn");
        let case = format!("device {arn}");
        let document = capabilities(&braket, arn).await;
        let service = document
            .get("service")
            .unwrap_or_else(|| panic!("case {case}: no service section: {document}"));
        let bounds = array(service, "shotsRange", &case);
        let device_min = bounds[0]
            .as_i64()
            .unwrap_or_else(|| panic!("case {case}: shotsRange holds integers, got {bounds:?}"));
        let device_max = bounds[1]
            .as_i64()
            .unwrap_or_else(|| panic!("case {case}: shotsRange holds integers, got {bounds:?}"));
        device_minima.push(device_min);

        for (action_type, entry) in gate_model_entries(&document, &case) {
            let case = format!("device {arn} action {action_type}");
            for result_type in array(&entry, "supportedResultTypes", &case) {
                let name = member(result_type, "name").to_string();
                let arrived = RESULT_TYPE_VALUE_SOURCES
                    .iter()
                    .find(|(known, _)| *known == name)
                    .map(|(_, arrived)| *arrived)
                    .unwrap_or_else(|| {
                        panic!(
                            "case {case}: {name:?} is not a result type a Braket program can \
                             ask for, so no shot range of it is publishable"
                        )
                    });
                let expected = match arrived {
                    ArrivedFrom::Measurements => (device_min.max(1), device_max),
                    ArrivedFrom::Either => (device_min, device_max),
                    ArrivedFrom::WholeState => (0, 0),
                };
                let published = (
                    shot_bound(result_type, "minShots", &case),
                    shot_bound(result_type, "maxShots", &case),
                );
                assert_eq!(
                    published, expected,
                    "case {case} result type {name} ({arrived:?}, device range \
                     {device_min}..{device_max}): expected minShots..maxShots \
                     {}..{}, got {}..{}",
                    expected.0, expected.1, published.0, published.1
                );
                classes.push(arrived);
                if arrived == ArrivedFrom::Either {
                    either_minima.push(published.0);
                }
                entries += 1;
            }
        }
    }

    // The table spans the class: all three kinds of value, and a device's own range both
    // starting at no shots and starting at the first shot — so a published minimum that
    // ignored either half of the rule fails on some row.
    for class in [
        ArrivedFrom::Measurements,
        ArrivedFrom::Either,
        ArrivedFrom::WholeState,
    ] {
        assert!(
            classes.contains(&class),
            "case the published catalog: expected the rule to be checked on a {class:?} \
             result type, got {classes:?}"
        );
    }
    either_minima.sort_unstable();
    either_minima.dedup();
    assert_eq!(
        either_minima,
        vec![0, 1],
        "case the published catalog: a result type either kind of run yields is published \
         from no shots on a device that runs shot-less and from the first shot on one that \
         does not, so both minima must appear, got {either_minima:?}"
    );
    device_minima.sort_unstable();
    device_minima.dedup();
    assert_eq!(
        device_minima,
        vec![0, 1],
        "case the published catalog: the inventory must hold devices whose own shot range \
         starts at no shots and devices whose range starts at the first shot, got \
         {device_minima:?}"
    );
    assert!(
        entries >= 10,
        "case the published catalog: expected the rule to be checked over the inventory's \
         result-type entries, got {entries}"
    );
}
