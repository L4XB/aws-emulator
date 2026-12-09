// SPDX-License-Identifier: CC0-1.0

//! The enumerated value sets this service holds a request to are the sets its Smithy model
//! declares, and a value the model DOES declare is judged by this service's own catalogue
//! rather than by that value set — end to end over awsJson1_0.
//!
//! The rule under test: for every enumerated type the model declares, the value set this
//! crate holds a request to is exactly that type's declared set — nothing written into the
//! service narrows it and nothing widens it — so a value INSIDE the set passes that modelled
//! check and is then judged only by this service's own preconditions: hardware the version
//! catalogue provides for the environment's VCF version is built, and hardware it does not
//! provide is refused by the catalogue's own sentence — which names the types that ARE
//! provided and states no value set at all, the clause a string outside the set draws
//! instead. A declared value and an undeclared one are therefore refused by different
//! layers, and which values are declared is the model's to say: a model that declares a new
//! value makes that value spellable at once, without making it hardware the catalogue
//! offers.
//!
//! Where each clause comes from (`smithy_query(query="shape",
//! shape="InstanceType,VcfVersionInfo,HostInfoForCreate,ValidationException")` and
//! `smithy_query(query="operation", operation="GetVersions,CreateEnvironmentHost")`):
//!
//! * "The EC2 instance type that represents the host." (`HostInfoForCreate$instanceType`,
//!   `@required`, an `InstanceType` enum) — so a string outside the enum fails the modelled
//!   constraint and a string inside it does not.
//! * "EC2 instance types provided by Amazon EVS for this VCF version for creating
//!   environments." (`VcfVersionInfo$instanceTypes`, `@required`) — the hardware a create of
//!   that version may ask for, which is the service's own fact and not the enum's.
//! * "Returns information about VCF versions, ESX versions and EC2 instance types provided
//!   by Amazon EVS." (`GetVersions`) — the discovery call the rows read their verdicts from.
//! * `ValidationException` (HTTP 400) is the only client-input error `CreateEnvironmentHost`
//!   models, and it carries a `fieldList`, so either refusal names the member there.
//!
//! The rows differ along what the rule generalises over: every enumerated type the model
//! declares, one row each, held to the value set this crate generates from it; then every
//! value of the one enumerated type an input member of a create carries, each classified by
//! the WIRE catalogue rather than by a verdict written here.
//!
//! The sibling suites own the halves this one does not: which declared types the catalogue
//! provides is `tests/all/provided_instance_types.rs`, the per-version restriction and its
//! sentence `tests/all/host_instance_type_catalogue.rs`, what a string OUTSIDE the declared
//! set is refused with — the clause, its values and the order it states them in —
//! `tests/all/modelled_instance_type_surface.rs` (which reads this suite's
//! [`stated_enum_value_set`] and [`declared_instance_types`]), and the order stated for a
//! type this service DOES publish an order for `tests/all/validation_message_rendering.rs`.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use service_com_amazonaws_evs_amazonelasticvmwareservice::ops::types as evs_types;
use service_com_amazonaws_evs_amazonelasticvmwareservice::state as evs;

use crate::environment_lifecycle::{call, emulator, error_type, Emulator, HOST_KEY_PAIR_NAME};
use crate::host_instance_type_catalogue::{
    deployed_environment, message_for, named_members, published_catalogue, slug,
};

/// Every enumerated type this service's model declares, with the value set it declares for
/// it and the value set this crate generates from that same model.
///
/// The declared values are written out here, so this table is evidence about the model and
/// not a restatement of the generated constant: a model update that adds or removes a value
/// moves the constant and this row has to be brought with it. Each row is written in the
/// order its type declares its values, which [`declared_instance_types`] is read for, and is
/// compared to the generated constant as a SET.
///
/// Source: `smithy_query(query="shape", shape="CheckResult,CheckType,ConnectorState,\
/// ConnectorType,EntitlementStatus,EntitlementType,EnvironmentState,HostState,InstanceType,\
/// ValidationExceptionReason,VcfVersion,VlanState")`.
const MODELLED_ENUMS: [(&str, &[&str], &[&str]); 12] = [
    (
        "CheckResult",
        &["PASSED", "FAILED", "UNKNOWN"],
        evs_types::CHECK_RESULT_VALUES,
    ),
    (
        "CheckType",
        &[
            "KEY_REUSE",
            "KEY_COVERAGE",
            "REACHABILITY",
            "HOST_COUNT",
            "VCENTER_REACHABILITY",
            "VCENTER_VM_SYNC",
            "VCENTER_VM_EVENT",
            "OPERATIONS_MANAGER_REACHABILITY",
            "SDDC_MANAGER_REACHABILITY",
            "SDDC_MANAGER_HOST_COUNT",
            "SDDC_MANAGER_KEY_COVERAGE",
            "SDDC_MANAGER_KEY_REUSE",
            "CONNECTOR_HEALTH",
        ],
        evs_types::CHECK_TYPE_VALUES,
    ),
    (
        "ConnectorState",
        &[
            "CREATING",
            "CREATE_FAILED",
            "ACTIVE",
            "UPDATING",
            "UPDATE_FAILED",
            "DELETING",
            "DELETED",
        ],
        evs_types::CONNECTOR_STATE_VALUES,
    ),
    (
        "ConnectorType",
        &["OPERATIONS_MANAGER", "SDDC_MANAGER", "VCENTER"],
        evs_types::CONNECTOR_TYPE_VALUES,
    ),
    (
        "EntitlementStatus",
        &[
            "CREATING",
            "CREATED",
            "DELETED",
            "AT_RISK",
            "ENTITLEMENT_REMOVED",
            "CREATE_FAILED",
        ],
        evs_types::ENTITLEMENT_STATUS_VALUES,
    ),
    (
        "EntitlementType",
        &["WINDOWS_SERVER"],
        evs_types::ENTITLEMENT_TYPE_VALUES,
    ),
    (
        "EnvironmentState",
        &["CREATING", "CREATED", "DELETING", "DELETED", "CREATE_FAILED"],
        evs_types::ENVIRONMENT_STATE_VALUES,
    ),
    (
        "HostState",
        &[
            "CREATING",
            "CREATED",
            "UPDATING",
            "DELETING",
            "DELETED",
            "CREATE_FAILED",
            "UPDATE_FAILED",
        ],
        evs_types::HOST_STATE_VALUES,
    ),
    (
        "InstanceType",
        &[
            "i4i.metal",
            "i7i.metal-24xl",
            "i7i.metal-48xl",
            "r7i.metal-24xl",
            "r7i.metal-48xl",
            "i7ie.metal-24xl",
        ],
        evs_types::INSTANCE_TYPE_VALUES,
    ),
    (
        "ValidationExceptionReason",
        &["unknownOperation", "cannotParse", "fieldValidationFailed", "other"],
        evs_types::VALIDATION_EXCEPTION_REASON_VALUES,
    ),
    (
        "VcfVersion",
        &["VCF-5.2.1", "VCF-5.2.2", "SELF_DEPLOYED"],
        evs_types::VCF_VERSION_VALUES,
    ),
    (
        "VlanState",
        &["CREATING", "CREATED", "DELETING", "DELETED", "CREATE_FAILED"],
        evs_types::VLAN_STATE_VALUES,
    ),
];

/// The fixed text the framework puts before the values an enumerated set admits, which is
/// the marker of a refusal by the MODELLED value set rather than by one of this service's
/// own preconditions.
pub(crate) const ENUM_CLAUSE: &str = "enum value set: [";

/// The values a refusal enumerates in its `enum value set: [<values>]` clause, as it
/// enumerates them, or `None` for a message that states no such clause.
///
/// The rows below compare it both ways: WHICH values the clause names is the model's declared
/// set, and the ORDER it names them in is the order the violation carries — the model's — for
/// a type this service publishes no order of its own for.
pub(crate) fn stated_enum_value_set(message: &str) -> Option<Vec<&str>> {
    let (_, tail) = message.split_once(ENUM_CLAUSE)?;
    let (listed, _) = tail.split_once(']')?;
    Some(listed.split(", ").collect())
}

/// The `InstanceType` values the model declares, in the order it declares them: the
/// [`MODELLED_ENUMS`] row for that type, which is the only place this suite writes them.
/// `tests/all/modelled_instance_type_surface.rs` holds a refusal's stated clause to this
/// sequence, because a refusal names the declared values in the order the violation carries
/// for a type this service publishes no order of its own for.
pub(crate) fn declared_instance_types() -> &'static [&'static str] {
    MODELLED_ENUMS
        .iter()
        .find(|(name, _, _)| *name == "InstanceType")
        .map(|(_, declared, _)| *declared)
        .expect("the modelled enums carry the InstanceType row")
}

/// The `message` an error body carries.
fn said(body: &Value) -> String {
    body["message"].as_str().unwrap_or_default().to_string()
}

/// A published VCF version Amazon EVS INSTALLS, with the instance types the catalogue
/// publishes it as provided on: the version the rows below add their hosts to, chosen as the
/// one the catalogue provides the most hardware on, so the served half of the table is as
/// wide as the catalogue allows. Read from the wire rather than written here.
async fn widest_installed_version(router: &Emulator) -> (String, Vec<String>) {
    let catalogue = published_catalogue(router).await;
    catalogue
        .into_iter()
        .filter(|(vcf_version, _)| evs::installs_vcf(vcf_version))
        .max_by_key(|(_, provided)| provided.len())
        .expect("the catalogue provides at least one VCF version Amazon EVS installs")
}

#[test]
fn every_generated_value_set_is_the_set_the_model_declares() {
    for (name, declared, generated) in MODELLED_ENUMS {
        let declared_set: BTreeSet<&str> = declared.iter().copied().collect();
        let generated_set: BTreeSet<&str> = generated.iter().copied().collect();
        assert_eq!(
            generated_set.len(),
            generated.len(),
            "case {name:?}: a value set names no value twice, got {generated:?}"
        );
        assert_eq!(
            generated_set, declared_set,
            "case {name:?}: the value set this crate holds a request to must be the set the \
             model declares, expected {declared_set:?}, got {generated_set:?}"
        );
    }
}

#[tokio::test]
async fn a_declared_instance_type_is_refused_by_the_catalogue_and_never_by_the_value_set() {
    let router = emulator();
    let (vcf_version, provided) = widest_installed_version(&router).await;
    let case = format!("an environment of {vcf_version}");
    let environment =
        deployed_environment(&router, &case, &vcf_version, "declared-instance-types").await;

    // One row per declared `InstanceType`: the value is spellable, so the modelled value set
    // never refuses it — the catalogue decides, and says so in its own words.
    for (ordinal, instance_type) in evs_types::INSTANCE_TYPE_VALUES.iter().enumerate() {
        let case = format!("the declared instanceType {instance_type}");
        let request = json!({
            "environmentId": environment,
            "host": {
                "hostName": format!("esx-{}-{ordinal}", slug(instance_type)),
                "keyName": HOST_KEY_PAIR_NAME,
                "instanceType": instance_type,
            },
        });
        let (status, answer) = call(&router, "CreateEnvironmentHost", &request).await;
        if provided.iter().any(|listed| listed == instance_type) {
            assert_eq!(
                status, 200,
                "case {case:?}: hardware the catalogue provides for {vcf_version} must be \
                 built, got {status} ({}) {answer}",
                error_type(&answer)
            );
            let reported = answer["host"]["instanceType"].as_str().unwrap_or("<none>");
            assert_eq!(
                reported, *instance_type,
                "case {case:?}: the host must report the hardware it was built on, got \
                 {reported:?}"
            );
            continue;
        }
        assert_eq!(
            status, 400,
            "case {case:?}: hardware the catalogue does not provide for {vcf_version} must be \
             refused, got {status} {answer}"
        );
        assert_eq!(
            error_type(&answer),
            "ValidationException",
            "case {case:?}: expected a ValidationException, got {answer}"
        );
        assert_eq!(
            named_members(&answer),
            vec!["host.instanceType".to_string()],
            "case {case:?}: the refusal must name the member that asked for it, got {answer}"
        );
        let sentence = message_for(&answer, "host.instanceType").unwrap_or_default();
        let envelope = said(&answer);
        for stated in [&envelope, &sentence] {
            assert!(
                !stated.contains(ENUM_CLAUSE),
                "case {case:?}: a value the model declares is refused by the catalogue and \
                 never by the modelled value set, got {stated:?}"
            );
        }
        // And the catalogue says what it does provide, so the caller can correct the request
        // without a second call.
        for expected in std::iter::once(instance_type.to_string())
            .chain(std::iter::once(vcf_version.clone()))
            .chain(provided.iter().cloned())
        {
            assert!(
                sentence.contains(&expected),
                "case {case:?}: the catalogue's sentence must name {expected:?}, got \
                 {sentence:?}"
            );
        }
    }
}


