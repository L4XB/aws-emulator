// SPDX-License-Identifier: CC0-1.0

//! What Config has of an account that holds NO configuration recorder — and what changes
//! once the account holds one.
//!
//! The rule pinned here: Config's discovered-resource inventory is Config's own discovery
//! of the account, so an account that holds no configuration recorder still has it — every
//! resource of a type Config records that the owning service reports is discovered, it has
//! a readable configuration history, and an id Config discovered nothing under is still
//! refused `ResourceNotDiscoveredException`, which is what makes that refusal about the
//! RESOURCE rather than about the type. A recorder the account DOES hold is what decides
//! from then on: one that is not recording, and one whose recording group leaves the type
//! out, admit nothing.
//!
//! The rows of the first test differ along the resource TYPE — the rule is one rule over
//! every type this emulator can observe, and it has to hold for each — and along the form
//! of the id a refusal is asked about. The rows of the second differ along what the
//! account's own recorder says: whether it is recording at all, and whether its recording
//! group covers the type.
//!
//! No row calls `PutResourceConfig`: every identifier and every configuration item read
//! here got into the inventory because Config discovered the resource in the service that
//! owns it. The harness, and the Lightsail resources the rows are read over, are the ones
//! `recorder_discovers_lightsail_resources` builds: Config and Lightsail mounted on ONE
//! engine, Config driven over the wire the way a client drives it.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::recorder_discovers_lightsail_resources::{
    await_identifier, history, identifiers, one_of_each, Emulator, Held,
};

/// The resource type Config records an Amazon Lightsail static IP under — an entry of
/// `com.amazonaws.configservice#ResourceType`, from `smithy_query(query="shape",
/// shape="ResourceType")`.
const STATIC_IP_RESOURCE_TYPE: &str = "AWS::Lightsail::StaticIp";

/// Another entry of that same enum, for the recording group that names a type other than
/// the static-IP one.
const BUCKET_RESOURCE_TYPE: &str = "AWS::Lightsail::Bucket";

/// The recorder the second test writes.
const RECORDER_NAME: &str = "the-recorder";

/// The account every emulated resource belongs to.
const ACCOUNT_ID: &str = "000000000000";

/// How long a row waits while asserting that nothing is admitted — several observations'
/// worth of time, so an admission that was going to happen would have happened.
const QUIET_BUDGET: Duration = Duration::from_millis(2_500);

/// How long a poll waits between two reads.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// The `resourceId` of every identifier `ListDiscoveredResources` reported for
/// `resource_type`, narrowed to `resource_name`.
async fn discovered_ids(emulator: &Emulator, resource_type: &str, resource_name: &str) -> Vec<String> {
    identifiers(emulator, resource_type, Some(resource_name), true)
        .await
        .iter()
        .map(|identifier| {
            identifier["resourceId"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// Put a recorder with `group` as its recording group, and the delivery channel a
/// recorder needs, starting it only where `start` says so.
async fn recorder_with_group(emulator: &Emulator, group: &Value, start: bool) {
    emulator
        .config(
            "PutConfigurationRecorder",
            &json!({
                "ConfigurationRecorder": {
                    "name": RECORDER_NAME,
                    "roleARN": format!("arn:aws:iam::{ACCOUNT_ID}:role/config-role"),
                    "recordingGroup": group,
                }
            }),
        )
        .await;
    emulator
        .config(
            "PutDeliveryChannel",
            &json!({ "DeliveryChannel": { "s3BucketName": "config-delivery" } }),
        )
        .await;
    if start {
        emulator
            .config(
                "StartConfigurationRecorder",
                &json!({ "ConfigurationRecorderName": RECORDER_NAME }),
            )
            .await;
    }
}

/// Assert that the listing of `resource_type` narrowed to `resource_name` reports nothing
/// for as long as [`QUIET_BUDGET`].
async fn stays_empty(case: &str, emulator: &Emulator, resource_type: &str, resource_name: &str) {
    let deadline = Instant::now() + QUIET_BUDGET;
    loop {
        let reported = discovered_ids(emulator, resource_type, resource_name).await;
        assert!(
            reported.is_empty(),
            "case {case:?}: nothing must be admitted to the inventory, got {reported:?}"
        );
        if Instant::now() >= deadline {
            return;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

#[tokio::test]
async fn an_account_holding_no_recorder_still_has_configs_discovery_of_what_it_holds() {
    // Nothing is configured on this account: no configuration recorder, no delivery
    // channel, and no Config write of any kind.
    let emulator = Emulator::new();

    // The rows differ along the resource type, and so along the listing Config discovers
    // the resource from and the configuration it records.
    for held in one_of_each(&emulator).await {
        let case = held.case;
        let identifier = await_identifier(&emulator, &held, true).await;
        assert_eq!(
            (
                identifier["resourceType"].as_str(),
                identifier["resourceId"].as_str(),
                identifier["resourceName"].as_str(),
            ),
            (
                Some(held.resource_type),
                Some(held.arn.as_str()),
                Some(held.name.as_str()),
            ),
            "case {case:?}: expected the resource the account holds discovered under its \
             own ARN, got {identifier}"
        );

        // The discovered resource has a readable history, and every item in it is about
        // THAT resource — which is the control the refusal below is only meaningful
        // against.
        let items = history(&emulator, held.resource_type, &held.arn).await;
        let names: Vec<&str> = items
            .iter()
            .map(|item| item["resourceName"].as_str().unwrap_or_default())
            .collect();
        assert!(
            !names.is_empty() && names.iter().all(|name| *name == held.name),
            "case {case:?}: expected the history of {:?} to name that resource alone, got \
             {names:?}",
            held.name
        );

        // A resource of the type the account does NOT hold: absent from the listing by
        // omission at HTTP 200, and refused by the history read with the message Config
        // words that refusal by — so a client can tell the resource it asked about from a
        // type nothing is recorded under.
        let absent = format!("{}-absent", held.name);
        let reported = discovered_ids(&emulator, held.resource_type, &absent).await;
        assert!(
            reported.is_empty(),
            "case {case:?}: a resource nothing holds is absent by omission, got {reported:?}"
        );
        let (status, code, message) = emulator
            .refusal(
                "GetResourceConfigHistory",
                &json!({ "resourceType": held.resource_type, "resourceId": absent }),
            )
            .await;
        let expected = format!(
            "Resource {absent} of resourceType:{} is unknown or has not been discovered",
            held.resource_type
        );
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (400, "ResourceNotDiscoveredException", expected.as_str()),
            "case {case:?}: expected the undiscovered-resource refusal, got {status} with \
             {code} and {message:?}"
        );
    }
}

#[tokio::test]
async fn a_recorder_the_account_holds_is_what_decides_from_then_on() {
    // The rows differ along what the account's own recorder says about the type: a group
    // of all supported types while it is recording, a group naming another type only, a
    // group excluding this type, and a recorder that was never started at all.
    let cases: [(&str, Value, bool, bool); 4] = [
        (
            "a recording recorder covering every supported type",
            json!({ "allSupported": true }),
            true,
            true,
        ),
        (
            "a recording recorder naming another type only",
            json!({ "resourceTypes": [BUCKET_RESOURCE_TYPE] }),
            true,
            false,
        ),
        (
            "a recording recorder excluding this type",
            json!({ "exclusionByResourceTypes": { "resourceTypes": [STATIC_IP_RESOURCE_TYPE] } }),
            true,
            false,
        ),
        (
            "a recorder that was never started",
            json!({ "allSupported": true }),
            false,
            false,
        ),
    ];

    for (case, group, recording, admitted) in cases {
        let emulator = Emulator::new();
        recorder_with_group(&emulator, &group, recording).await;
        let name = "decided-address";
        let arn = emulator.allocate_static_ip(name).await;

        if admitted {
            let held = Held {
                case,
                resource_type: STATIC_IP_RESOURCE_TYPE,
                name: name.to_string(),
                arn: arn.clone(),
            };
            let identifier = await_identifier(&emulator, &held, true).await;
            assert_eq!(
                identifier["resourceId"].as_str(),
                Some(arn.as_str()),
                "case {case:?}: expected the static IP discovered under its own ARN, got \
                 {identifier}"
            );
        } else {
            stays_empty(case, &emulator, STATIC_IP_RESOURCE_TYPE, name).await;
        }
    }
}
