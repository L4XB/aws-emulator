// SPDX-License-Identifier: CC0-1.0

//! Every call that acts on the SAP system an application's registration established asks
//! the SAME precondition, and the application's registration outcome alone decides it.
//!
//! Every case goes through the real router with the owner of the Amazon EC2 instances
//! mounted beside this service (the harness `tests/all/ec2_instance_shutdown.rs` owns, built
//! on the one `tests/all/application_lifecycle.rs` every suite of this target drives), so the
//! restJson1 routing, the boundary constraint walk, the discovery hop into EC2, the handler
//! and the response serialization all run exactly as they do in the emulator binary. Nothing
//! reaches into `crate::state`: what each call answered is read off the wire.
//!
//! RULE under test: a call whose subject is the SAP system an application's registration
//! established requires that registration to have COMPLETED successfully, so for an
//! application whose registration ended without completing EVERY such call is refused with
//! the modelled `ConflictException` (HTTP 409) carrying this service's one fixed sentence for
//! that precondition — which names nothing of the request — and hands back nothing it would
//! have started; the same call against an application whose registration did complete is
//! served. One decision, so the three calls that carry it cannot answer one application's
//! registration outcome in three different ways.
//!
//! The rows span what the rule generalises over: WHICH call asks the precondition
//! (`StartApplicationRefresh`, `StartConfigurationChecks`, `UpdateApplicationSettings` — the
//! three operations of this service that have it), what the request carries (the whole check
//! catalogue or one entry of it, a credential or an AWS Backint Agent configuration), the
//! `ApplicationType`, and the forms the modelled `ApplicationId` admits.
//!
//! Nothing here waits a fixed time: every span this suite crosses is a stored due instant and
//! nothing in the emulator sleeps for one, so a case LOOKS AGAIN until the registration
//! outcome is reported, and no assertion is made about elapsed time.

use serde_json::{json, Value};
use service_com_amazonaws_ssmsap_ssmsap::ops::types::{
    BACKINT_MODE_VALUES, CONFIGURATION_CHECK_TYPE_VALUES,
};
use service_com_amazonaws_ssmsap_ssmsap::state::{
    ABAP_APPLICATION_TYPE, APPLICATION_STATUS_ACTIVATED, APPLICATION_STATUS_FAILED,
    HANA_APPLICATION_TYPE,
};

use crate::application_lifecycle::valid_registration;
use crate::database_status_discovery::wait_until;
use crate::ec2_instance_shutdown::{registration, Emulator as WithEc2, UNHELD_INSTANCE};
use crate::validation_message_rendering::message;

/// The modelled error code a call that cannot act on the application in the state it is in
/// is refused with (`smithy_query(query="operation",
/// operation="StartApplicationRefresh")`: `ConflictException` `@httpError 409`; the other
/// two calls under test model the same error with the same status).
const CONFLICT_EXCEPTION: &str = "ConflictException";

/// How this service states that the application a call names has not been registered
/// successfully: entirely fixed text, naming nothing of the request.
///
/// Spelled out here rather than taken from the crate, so the wording is pinned
/// independently of the one place the handlers decide and build it in.
const NOT_REGISTERED_SUCCESSFULLY: &str =
    "The specified application has not been registered successfully";

/// The `DatabaseName` of a SAP HANA database no registration here names, so a credential
/// declared for it is one the application holds none for.
const ADDED_DATABASE_NAME: &str = "TNT1";

/// One call that acts on the SAP system an application's registration established, and what
/// its request carries.
#[derive(Debug, Clone, Copy)]
enum Call {
    /// `StartApplicationRefresh`, which re-runs the application's discovery.
    Refresh,
    /// `StartConfigurationChecks` with `ConfigurationCheckIds` absent, which asks for the
    /// service's whole catalogue.
    EveryConfigurationCheck,
    /// `StartConfigurationChecks` naming ONE entry of the model's own catalogue.
    OneConfigurationCheck,
    /// `UpdateApplicationSettings` adding a credential for a SAP HANA database.
    SettingsCredential,
    /// `UpdateApplicationSettings` configuring the AWS Backint Agent for SAP HANA.
    SettingsBackint,
}

impl Call {
    /// The route this call is made on (`smithy_query(query="operation", operation="...")`:
    /// each operation's `@http` uri).
    fn path(self) -> &'static str {
        match self {
            Self::Refresh => "/start-application-refresh",
            Self::EveryConfigurationCheck | Self::OneConfigurationCheck => {
                "/start-configuration-checks"
            }
            Self::SettingsCredential | Self::SettingsBackint => "/update-application-settings",
        }
    }

    /// The request body this call makes against `application_id`.
    fn body(self, application_id: &str) -> Value {
        let mut body = json!({"ApplicationId": application_id});
        match self {
            Self::Refresh | Self::EveryConfigurationCheck => {}
            Self::OneConfigurationCheck => {
                // The model's own `ConfigurationCheckType` catalogue, so the row names a
                // check the API defines rather than one spelled here.
                body["ConfigurationCheckIds"] = json!([CONFIGURATION_CHECK_TYPE_VALUES[0]]);
            }
            Self::SettingsCredential => {
                // `ApplicationCredential` requires `DatabaseName`, `CredentialType` — an
                // enum whose value is `ADMIN` — and `SecretId`.
                body["CredentialsToAddOrUpdate"] = json!([{
                    "DatabaseName": ADDED_DATABASE_NAME,
                    "CredentialType": "ADMIN",
                    "SecretId": "sap/tnt1/admin",
                }]);
            }
            Self::SettingsBackint => {
                // The model's own `BackintMode` catalogue, for the same reason.
                body["Backint"] = json!({
                    "BackintMode": BACKINT_MODE_VALUES[0],
                    "EnsureNoBackupInProcess": false,
                });
            }
        }
        body
    }

    /// The output member a SERVED call reports the work it started in
    /// (`smithy_query(query="operation", operation="...")`: `StartApplicationRefresh$`
    /// `OperationId`, `StartConfigurationChecks$ConfigurationCheckOperations`,
    /// `UpdateApplicationSettings$OperationIds`) — which a refused one hands back none of.
    fn started_member(self) -> &'static str {
        match self {
            Self::Refresh => "OperationId",
            Self::EveryConfigurationCheck | Self::OneConfigurationCheck => {
                "ConfigurationCheckOperations"
            }
            Self::SettingsCredential | Self::SettingsBackint => "OperationIds",
        }
    }
}

/// One row: the call under test, the application whose registration ends without completing
/// and the one whose registration completes, both of the same `ApplicationType`.
#[derive(Debug)]
struct Row {
    case: &'static str,
    /// The `ApplicationId` of the application registered on an instance EC2 does not hold,
    /// so its registration settles without completing.
    failed_id: &'static str,
    /// The `ApplicationId` of the control, registered on an instance EC2 holds.
    ///
    /// A row of its own per call, so each served call is the FIRST work filed against its
    /// application and no row is answered for what another row left in flight.
    registered_id: &'static str,
    /// An `ApplicationType` value (`smithy_query(query="shape", shape="ApplicationType")`:
    /// `HANA` | `SAP_ABAP`).
    application_type: &'static str,
    call: Call,
}

/// The table: every call of this service that carries the precondition, asked of both
/// registration outcomes. The ids span the forms the modelled `^[\w\d\.-]+$` admits.
const ROWS: &[Row] = &[
    Row {
        case: "a refresh of a HANA application",
        failed_id: "refresh-gate-failed",
        registered_id: "refresh-gate-registered",
        application_type: HANA_APPLICATION_TYPE,
        call: Call::Refresh,
    },
    Row {
        case: "a refresh of an ABAP application",
        failed_id: "ABAP.REFRESH_GATE",
        registered_id: "abap.refresh-gate-registered",
        application_type: ABAP_APPLICATION_TYPE,
        call: Call::Refresh,
    },
    Row {
        case: "every configuration check of an ABAP application",
        failed_id: "checks_gate_failed",
        registered_id: "checks_gate_registered",
        application_type: ABAP_APPLICATION_TYPE,
        call: Call::EveryConfigurationCheck,
    },
    Row {
        case: "one configuration check of a HANA application",
        failed_id: "c",
        registered_id: "c-registered",
        application_type: HANA_APPLICATION_TYPE,
        call: Call::OneConfigurationCheck,
    },
    Row {
        case: "a credential added to a HANA application",
        failed_id: "settings-gate-failed",
        registered_id: "settings-gate-registered",
        application_type: HANA_APPLICATION_TYPE,
        call: Call::SettingsCredential,
    },
    Row {
        case: "the Backint agent configured on a HANA application",
        failed_id: "settings.backint_gate-failed",
        registered_id: "settings.backint_gate-registered",
        application_type: HANA_APPLICATION_TYPE,
        call: Call::SettingsBackint,
    },
];

/// The `RegisterApplication` body for an application of `application_type` running on
/// `instance`.
///
/// A HANA registration goes through the builder this target's EC2 harness shares (which
/// supplies the SID, instance number and credentials that type requires); an ABAP
/// registration carries what ITS type requires
/// (`service_com_amazonaws_ssmsap_ssmsap::state::CONDITIONALLY_REQUIRED_MEMBERS`).
fn registration_of(application_id: &str, application_type: &str, instance: &str) -> Value {
    if application_type == HANA_APPLICATION_TYPE {
        return registration(application_id, instance, &[]);
    }
    let mut body = valid_registration(application_id, application_type);
    body["Instances"] = json!([instance]);
    body
}

/// Register `application_id` of `application_type` on `instance`, with no wait.
async fn register(
    emulator: &WithEc2,
    case: &str,
    application_id: &str,
    application_type: &str,
    instance: &str,
) {
    let reply = emulator
        .reply(
            "/register-application",
            registration_of(application_id, application_type, instance),
        )
        .await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from RegisterApplication for {application_id:?}, got \
         {reply:?}"
    );
}

/// RULE: a call whose subject is the SAP system an application's registration established
/// requires that registration to have completed successfully, so each such call is refused
/// with `ConflictException` (409) in the one fixed wording for an application whose
/// registration ended without completing, and served for one whose registration completed.
#[tokio::test]
async fn every_call_with_the_registration_precondition_answers_it_the_same_way() {
    for row in ROWS {
        let case = row.case;
        // An emulator of its own per row, so what a row's own two applications are is all
        // its answers depend on — and the account's application allotment
        // (`service_com_amazonaws_ssmsap_ssmsap::state::APPLICATIONS_QUOTA`) is not spent
        // by the rows before it.
        let emulator = WithEc2::new();
        // One instance the owner of the account's instances holds, for the application
        // whose discovery has to be able to run.
        let held = emulator.launch_running(1).await[0].clone();

        // Both registrations are filed first and waited for afterwards: each settles on its
        // own stored due instant, so the waits overlap instead of adding up.
        register(
            &emulator,
            case,
            row.failed_id,
            row.application_type,
            UNHELD_INSTANCE,
        )
        .await;
        register(
            &emulator,
            case,
            row.registered_id,
            row.application_type,
            &held,
        )
        .await;
        wait_until(&emulator, case, row.failed_id, APPLICATION_STATUS_FAILED).await;
        wait_until(
            &emulator,
            case,
            row.registered_id,
            APPLICATION_STATUS_ACTIVATED,
        )
        .await;

        let path = row.call.path();
        let started = row.call.started_member();

        let refused = emulator.reply(path, row.call.body(row.failed_id)).await;
        assert_eq!(
            (refused.status, refused.code()),
            (409, CONFLICT_EXCEPTION),
            "case {case:?}: expected 409 {CONFLICT_EXCEPTION} from {path} for a registration \
             that did not complete, got {refused:?}"
        );
        let refusal = message(&refused);
        assert_eq!(
            refusal, NOT_REGISTERED_SUCCESSFULLY,
            "case {case:?}: expected the one fixed precondition wording from {path}, got \
             {refusal:?}"
        );
        assert!(
            refused.member(started).is_none(),
            "case {case:?}: a refused {path} hands back no {started}, got {refused:?}"
        );

        // The SAME call, against an application whose registration DID complete: served, so
        // the refusal above is about the registration outcome and not about the request.
        let served = emulator.reply(path, row.call.body(row.registered_id)).await;
        assert_eq!(
            served.status, 200,
            "case {case:?}: expected 200 from {path} for a registration that completed, got \
             {served:?}"
        );
        assert!(
            served.member(started).is_some(),
            "case {case:?}: a served {path} reports what it started in {started}, got {served:?}"
        );
    }
}
