// SPDX-License-Identifier: CC0-1.0

//! What `UpdateEnvironmentConnector` answers once this service has ACCEPTED the deletion
//! of the environment the request names, end to end over awsJson1_0.
//!
//! The rule under test: an environment's deletion deletes the resources that belong to it
//! ("Amazon EVS environment deletion also deletes the associated Amazon EVS VLAN
//! subnets", `DeleteEnvironment` doc), and reconfiguring a connector changes a record the
//! environment holds, so from the instant the deletion is accepted there is no
//! environment left to reconfigure a record in: the update is refused with the
//! operation's modelled `ValidationException` naming `environmentId` and the state the
//! environment is in, and nothing is written for it. It is the one gate every operation
//! that changes the resources of an environment applies
//! (`tests/all/connector_create_in_deleting_environment.rs` owns the rule across the
//! operations), asked BEFORE the connector the update would reconfigure — because the
//! accepted deletion has already moved that connector out of its live states while
//! `ListEnvironmentConnectors` against the same environment still returns 200 and still
//! reports that very record, so the environment's accepted deletion and not a missing
//! connector is the reason the update cannot be carried out.
//!
//! The rows differ along what the rule generalises over: the connector type the update
//! addresses (every type of the modelled catalog), which of the two reconfigurable members
//! it names, the form and length of the new value (a multi-label FQDN, a single-label one,
//! one at the modelled 253-character maximum, a secret as a bare name and a secret as an
//! ARN), whether the request asks for a value the connector ALREADY carries (the update
//! that would change nothing at all), and whether the `connectorId` names a connector of
//! the environment at all. The mirror of every row is the same update against a `CREATED`
//! environment, which is served — so the refusal is keyed to the environment's state and
//! to nothing else about the request.
//!
//! What a connector whose OWN teardown `DeleteEnvironmentConnector` started answers is a
//! different rule, owned by `tests/all/connector_update_while_deleting.rs`.
//!
//! The harness (`emulator`, `call`, `settle`) is the one `environment_lifecycle` owns, the
//! connector fixture the one `connector_update_while_deleting` owns, and the deletion
//! window, the refusal assertion and the id counter the ones the cross-operation suite
//! owns, so this suite drives the service the way a client does: `POST /` with
//! `X-Amz-Target: AmazonElasticVMwareService.<Operation>`.

use serde_json::{json, Value};
use service_com_amazonaws_evs_amazonelasticvmwareservice as evs;

use crate::connector_create_in_deleting_environment::{
    assert_refused_for_the_deletion, delete_and_hold_the_window_open, get_environment,
    listed_connectors, minted_ids,
};
use crate::connector_update_while_deleting::{environment_with_connector, stored_connector};
use crate::environment_lifecycle::{call, emulator, error_type, secret_arn_of};
use crate::held_until_finished::settle_held_transitions;

/// Every `ConnectorType` the model declares, from the catalog this crate generated from
/// the model (`smithy_query(query="shape", shape="ConnectorType")`).
const CONNECTOR_TYPES: &[&str] = evs::ops::types::CONNECTOR_TYPE_VALUES;

/// A credential secret the account holds, named as a bare name — one form
/// `secretIdentifier` accepts, and NOT the one the connector fixture creates its records
/// with, so an update naming it really reconfigures the connector.
const SECRET_NAME: &str = "evs/vcf-appliance-credentials";

/// A second held credential secret, named as a full Secrets Manager ARN — the other form
/// it accepts.
const OTHER_SECRET_ARN: &str = "arn:aws:secretsmanager:us-west-2:000000000000:secret:evs/appliance";

/// A `connectorId` that is well formed (`^(cnctr-[a-zA-Z0-9]{10})$`) and names no
/// connector of any environment.
const ABSENT_CONNECTOR: &str = "cnctr-0123456789";

/// An FQDN at the modelled `ApplianceFqdn` maximum of 253 characters: three 63-byte labels
/// (the longest a DNS label can be under that member's own pattern) and a 61-byte one,
/// dot-separated.
fn longest_fqdn() -> String {
    let label = "a".repeat(63);
    format!("{label}.{label}.{label}.{}", "a".repeat(61))
}

/// One case of the table below.
struct Row {
    /// The case, named in every assertion message.
    case: &'static str,
    /// The type of the connector the environment holds and the update addresses.
    connector_type: &'static str,
    /// The appliance FQDN that connector is created with.
    created_fqdn: &'static str,
    /// The member the update names: `applianceFqdn` or `secretIdentifier`.
    member: &'static str,
    /// The value it names it with.
    new_value: String,
    /// Whether the request carries the environment's OWN connector id.
    own_connector: bool,
}

/// An `UpdateEnvironmentConnector` request naming one member.
fn update_request(environment_id: &str, connector_id: &str, member: &str, value: &str) -> Value {
    json!({
        "environmentId": environment_id,
        "connectorId": connector_id,
        member: value,
    })
}

#[tokio::test]
async fn a_connector_update_in_an_environment_whose_deletion_was_accepted_is_refused() {
    let router = emulator();

    let rows: Vec<Row> = vec![
        Row {
            case: "a vCenter connector, a new multi-label appliance FQDN",
            connector_type: "VCENTER",
            created_fqdn: "vcenter.evs.example.com",
            member: "applianceFqdn",
            new_value: "vcenter-2.evs.example.com".to_string(),
            own_connector: true,
        },
        Row {
            case: "a vCenter connector, a new single-label appliance FQDN",
            connector_type: "VCENTER",
            created_fqdn: "vcenter.evs.example.com",
            member: "applianceFqdn",
            new_value: "vcenter2".to_string(),
            own_connector: true,
        },
        Row {
            case: "an SDDC Manager connector, a new FQDN at the modelled 253-character maximum",
            connector_type: "SDDC_MANAGER",
            created_fqdn: "sddc-manager.evs.example.com",
            member: "applianceFqdn",
            new_value: longest_fqdn(),
            own_connector: true,
        },
        Row {
            case: "an Operations Manager connector, a new secret given as a bare name",
            connector_type: "OPERATIONS_MANAGER",
            created_fqdn: "operations-manager",
            member: "secretIdentifier",
            new_value: SECRET_NAME.to_string(),
            own_connector: true,
        },
        Row {
            case: "a vCenter connector, a new secret given as an ARN",
            connector_type: "VCENTER",
            created_fqdn: "vcenter.evs.example.com",
            member: "secretIdentifier",
            new_value: OTHER_SECRET_ARN.to_string(),
            own_connector: true,
        },
        Row {
            // The update that would change NOTHING: the appliance the connector already
            // carries, spelled in another case (a domain name is matched as the name it
            // is). It reconfigures no record, and it is refused all the same — the
            // environment is the resource the request could not be carried out on.
            case: "the appliance the connector already carries, in another case",
            connector_type: "SDDC_MANAGER",
            created_fqdn: "sddc-manager.evs.example.com",
            member: "applianceFqdn",
            new_value: "SDDC-Manager.EVS.Example.COM".to_string(),
            own_connector: true,
        },
        Row {
            // The environment's accepted deletion is answered before the connector is
            // looked up, so it is the answer whatever connector the request names.
            case: "a connector id no environment holds",
            connector_type: "VCENTER",
            created_fqdn: "vcenter.evs.example.com",
            member: "applianceFqdn",
            new_value: "vcenter-3.evs.example.com".to_string(),
            own_connector: false,
        },
    ];
    // Every type the model declares is addressed by some row, so the table and the
    // modelled catalog cannot drift apart.
    for connector_type in CONNECTOR_TYPES {
        assert!(
            rows.iter().any(|row| &row.connector_type == connector_type),
            "the table must cover the modelled connector type {connector_type:?}"
        );
    }

    for Row {
        case,
        connector_type,
        created_fqdn,
        member,
        new_value,
        own_connector,
    } in rows
    {
        // THE MIRROR, first, in an environment of its own so the refused call below is
        // made against a store the mirror did not touch: the very same update against an
        // environment that is still CREATED is SERVED (or, for the row naming no connector
        // of it, refused for THAT connector) — so what the refusal below answers is the
        // environment's state and nothing about the request.
        let (mirror_environment, mirror_connector) =
            environment_with_connector(&router, case, connector_type, created_fqdn).await;
        let mirror_asked = if own_connector {
            mirror_connector.as_str()
        } else {
            ABSENT_CONNECTOR
        };
        let (status, body) = call(
            &router,
            "UpdateEnvironmentConnector",
            &update_request(&mirror_environment, mirror_asked, member, &new_value),
        )
        .await;
        if own_connector {
            assert_eq!(
                status, 200,
                "case {case:?}: the same update in a CREATED environment expected 200, got \
                 {status} {body}"
            );
            let reported = if member == "applianceFqdn" {
                body["connector"]["applianceFqdn"].clone()
            } else {
                body["connector"]["secretArn"].clone()
            };
            let expected = if member == "applianceFqdn" {
                // A no-change update keeps the stored spelling, so either the new value or
                // the one the connector was created with is the right answer here.
                vec![json!(new_value), json!(created_fqdn)]
            } else {
                vec![json!(secret_arn_of(&new_value))]
            };
            assert!(
                expected.contains(&reported),
                "case {case:?}: the served update must report one of {expected:?}, got {body}"
            );
        } else {
            assert_eq!(
                status, 400,
                "case {case:?}: an update naming no connector expected HTTP 400, got {status} \
                 {body}"
            );
            assert_eq!(
                error_type(&body).rsplit(['#', '/']).next().unwrap_or(""),
                "ResourceNotFoundException",
                "case {case:?}: a CREATED environment answers for the connector, got {}",
                error_type(&body)
            );
        }

        // The environment the row's update is addressed to, with its own settled
        // connector, so any later state of that record is the deletion's doing.
        let (environment, connector) =
            environment_with_connector(&router, case, connector_type, created_fqdn).await;
        let asked_connector = if own_connector {
            connector.clone()
        } else {
            ABSENT_CONNECTOR.to_string()
        };

        delete_and_hold_the_window_open(&router, case, &environment).await;
        // The connector the update would reconfigure is a record this service STILL
        // reports in this window, which is why a refusal naming it would be the wrong
        // answer.
        let reported_connectors = listed_connectors(&router, case, &environment).await;
        assert!(
            reported_connectors
                .iter()
                .any(|reported| reported["connectorId"] == json!(connector)),
            "case {case:?}: the environment still reports its connector in the deletion \
             window, got {reported_connectors:?}"
        );
        let before_connector = stored_connector(&router, case, &environment, &connector).await;
        let before_environment = get_environment(&router, case, &environment).await;
        let before_ids = minted_ids(&router);

        // THE POINT: the update addressed to an environment this service has already
        // agreed to destroy is refused for that environment, whatever it asks for — and
        // not for the connector the same environment still reports.
        let (status, body) = call(
            &router,
            "UpdateEnvironmentConnector",
            &update_request(&environment, &asked_connector, member, &new_value),
        )
        .await;
        assert_refused_for_the_deletion(case, status, &body);
        assert!(
            body["connector"].is_null(),
            "case {case:?}: a refused update reports no connector, got {body}"
        );

        // Nothing was written for it: the connector record is exactly the one the deletion
        // left, the environment's own record was not re-stamped, and the counter every id
        // this service mints is drawn from stands where it stood.
        let after_connector = stored_connector(&router, case, &environment, &connector).await;
        assert_eq!(
            after_connector, before_connector,
            "case {case:?}: a refused update must write nothing, got {after_connector}"
        );
        let after_environment = get_environment(&router, case, &environment).await;
        assert_eq!(
            after_environment, before_environment,
            "case {case:?}: a refused update must not change the environment, got \
             {after_environment}"
        );
        let after_ids = minted_ids(&router);
        assert_eq!(
            after_ids, before_ids,
            "case {case:?}: a refused update must consume no id, but the store had minted \
             {before_ids} before it and reports {after_ids} after it"
        );

        // And the deletion the service already owed still comes due — the refused update
        // neither delayed nor dropped it, and the environment it was addressed to is gone
        // (every modelled client error of this awsJson1_0 surface is reported with HTTP
        // 400; `tests/all/error_wire_status.rs` owns that rule).
        settle_held_transitions(&router);
        let (status, body) = call(
            &router,
            "ListEnvironmentConnectors",
            &json!({ "environmentId": environment }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: a DELETED environment resolves to nothing, got {status} {body}"
        );
        assert_eq!(
            error_type(&body).rsplit(['#', '/']).next().unwrap_or(""),
            "ResourceNotFoundException",
            "case {case:?}: a DELETED environment is not found, got {}",
            error_type(&body)
        );
    }
}
