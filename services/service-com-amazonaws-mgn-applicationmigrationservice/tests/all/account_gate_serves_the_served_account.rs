// SPDX-License-Identifier: CC0-1.0

//! What the account gate SERVES: the whole wave/application control plane of the account the
//! caller onboarded, end to end over HTTP.
//!
//! THE RULE UNDER TEST: `InitializeService` records the onboarding of the account the request
//! was signed for, and from that record on, every operation whose model declares
//! `UninitializedAccountException` answers that account by its OWN contract — so the migration
//! plan a client builds (a wave, an application, their listings, an update and a delete) runs
//! on it and every record a create answers is the record this service's own listings report.
//! That the gate REFUSES the same account until the record exists, and keeps refusing an
//! account the caller cannot onboard, is `account_gate_needs_onboarding.rs`; the operations
//! whose model declares no such error are `served_account_needs_no_onboarding.rs`.
//!
//! The rows differ along what the rule generalises over: the FORM of each create (members
//! present or absent, a one-character name, an empty description, the modelled maximum name
//! length, tags) and whether the request names the account it acts on or leaves it to the
//! signature.
//!
//! Every assertion goes through the router's `dispatch`, so it exercises the same restJson1
//! deserialize → handle → serialize path a client drives, and reads the service's state back
//! only through its own operations. The harness (`Mgn`, the account constants) is the one
//! `application_lifecycle.rs` defines; `InitializeService`'s own idempotence is `probe.rs`.

use serde_json::{json, Value};

use crate::application_lifecycle::{Mgn, EMULATOR_ACCOUNT};

/// `^wave-[0-9a-zA-Z]{17}$` — the model's `WaveID` pattern (`@length` 22..22).
fn is_wave_id(value: &str) -> bool {
    value.len() == 22
        && value.starts_with("wave-")
        && value[5..].chars().all(|c| c.is_ascii_alphanumeric())
}

/// `^app-[0-9a-zA-Z]{17}$` — the model's `ApplicationID` pattern (`@length` 21..21).
fn is_application_id(value: &str) -> bool {
    value.len() == 21
        && value.starts_with("app-")
        && value[4..].chars().all(|c| c.is_ascii_alphanumeric())
}

/// The ids a listing reports under `member`, in the order it reported them.
fn listed_ids(listing: &Value, member: &str) -> Vec<String> {
    listing["items"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item[member].as_str().map(ToString::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// The request forms the migration plan is built in: the wave's members and the application's
/// members, differing in how much of each record the request supplies and whether it names the
/// account it acts on.
fn plan_forms() -> Vec<(&'static str, Value, Value)> {
    vec![
        (
            "names only, the account left to the signature",
            json!({"name": "cutover-wave"}),
            json!({"name": "billing"}),
        ),
        (
            "names, descriptions and tags",
            json!({"name": "wave two", "description": "the second wave", "tags": {"env": "dev"}}),
            json!({"name": "app two", "description": "the second app", "tags": {"tier": "web"}}),
        ),
        (
            "the caller's own account named explicitly",
            json!({"name": "explicit-account-wave", "accountID": EMULATOR_ACCOUNT}),
            json!({"name": "explicit-account-app", "accountID": EMULATOR_ACCOUNT}),
        ),
        (
            "single-character names, an empty description",
            json!({"name": "w", "description": ""}),
            json!({"name": "a", "description": ""}),
        ),
        (
            // `WaveName` and `ApplicationName` are `@length` 1..256
            // (`smithy_query(query="shape",shape="WaveName,ApplicationName")`), so this row is
            // the longest name either create accepts.
            "names at the modelled maximum length",
            json!({"name": "w".repeat(256)}),
            json!({"name": "a".repeat(256)}),
        ),
    ]
}

/// RULE: once the account the caller onboarded is recorded, the whole wave/application control
/// plane runs on it — the two creates, their listings, an update and a delete, each read back
/// through this service's own operations — and a repeat of the onboarding leaves it served.
///
/// The plan's remaining steps (`ArchiveWave`, `UnarchiveWave`, `DeleteWave`) are still scaffold
/// stubs of this crate, each with its own issue, so they are left out rather than asserted
/// about here; its membership steps are `wave_application_membership.rs`.
#[tokio::test]
async fn the_wave_and_application_plan_runs_on_an_onboarded_account() {
    for (case, wave_request, application_request) in plan_forms() {
        // One fresh emulator per row, onboarded by the client's own first call, so each row is
        // read against a store holding its records alone.
        let mgn = Mgn::new();
        mgn.initialize().await;

        let (status, wave) = mgn.call("CreateWave", &wave_request).await;
        assert_eq!(
            status, 201,
            "case {case:?}: CreateWave expected 201, got {status} with {wave:?}"
        );
        let wave_id = wave["waveID"].as_str().unwrap_or_default().to_string();
        assert!(
            is_wave_id(&wave_id),
            "case {case:?}: the minted waveID must be in the modelled shape, got {wave_id:?}"
        );

        let (status, waves) = mgn
            .call("ListWaves", &json!({"filters": {"waveIDs": [wave_id.clone()]}}))
            .await;
        assert_eq!(
            (status, listed_ids(&waves, "waveID").as_slice()),
            (200, [wave_id.clone()].as_slice()),
            "case {case:?}: the created wave must be the one the listing reports, got {status} \
             with {waves:?}"
        );

        let (status, application) = mgn.call("CreateApplication", &application_request).await;
        assert_eq!(
            status, 201,
            "case {case:?}: CreateApplication expected 201, got {status} with {application:?}"
        );
        let application_id = application["applicationID"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert!(
            is_application_id(&application_id),
            "case {case:?}: the minted applicationID must be in the modelled shape, got \
             {application_id:?}"
        );

        let renamed_to = format!("{case} renamed");
        let (status, renamed) = mgn
            .call(
                "UpdateApplication",
                &json!({"applicationID": application_id.clone(), "name": renamed_to.clone()}),
            )
            .await;
        assert_eq!(
            (status, renamed["name"].as_str()),
            (200, Some(renamed_to.as_str())),
            "case {case:?}: UpdateApplication must answer the renamed application, got {status} \
             with {renamed:?}"
        );

        let (status, listed) = mgn
            .call(
                "ListApplications",
                &json!({"filters": {"applicationIDs": [application_id.clone()]}}),
            )
            .await;
        assert_eq!(
            (status, listed_ids(&listed, "applicationID").as_slice()),
            (200, [application_id.clone()].as_slice()),
            "case {case:?}: the update must be what the listing reports, got {status} with \
             {listed:?}"
        );

        let (status, deleted) = mgn
            .call(
                "DeleteApplication",
                &json!({"applicationID": application_id.clone()}),
            )
            .await;
        assert_eq!(
            status, 204,
            "case {case:?}: DeleteApplication expected 204, got {status} with {deleted:?}"
        );
        let (status, remaining) = mgn.call("ListApplications", &json!({})).await;
        assert!(
            !listed_ids(&remaining, "applicationID").contains(&application_id),
            "case {case:?}: the deleted application must be gone from the listing, got {status} \
             with {remaining:?}"
        );

        // A repeat of the onboarding is idempotent: it answers the modelled success and leaves
        // the plan served.
        mgn.initialize().await;
        let (status, second) = mgn
            .call("CreateApplication", &json!({"name": "after-the-repeat"}))
            .await;
        assert_eq!(
            status, 201,
            "case {case:?}: a repeat of the onboarding must leave the plan served, got {status} \
             with {second:?}"
        );
    }
}
