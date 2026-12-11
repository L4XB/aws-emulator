// SPDX-License-Identifier: CC0-1.0

//! Probe: the OpenSearch Service node-maintenance flow a polling client drives, against the
//! emulator a customer STARTS — the built binary, on its own port, over HTTPS, with every
//! call signed as an SDK signs it.
//!
//! The sequence is the one an AWS-targeting client runs: create a three-data-node domain,
//! wait for it to report itself settled, read its node census, start a maintenance action on
//! a data node it published, poll the action's status until it is terminal, and read the
//! listing back. The status read is the one call of the flow that carries a QUERY STRING, so
//! this is also where the started emulator's front door is exercised with one.
//!
//! The emulator itself is started by the harness every suite of this kind shares
//! ([`crate::started_emulator`]); what is this probe's own is the call shape below and the
//! flow it drives.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::started_emulator::{Started, LOOK_INTERVAL};

/// The Region every call below is signed for, and OpenSearch Service's signing name.
const REGION: &str = "us-west-2";
const SIGNING_NAME: &str = "es";
const PREFIX: &str = "/2021-01-01";

/// How long the probe waits for a condition of the flow to hold. Generous: what is asserted
/// is that the condition holds at all, never how fast the host runs. How long it waits for the
/// emulator to come up, and how often it looks meanwhile, are the shared harness's.
const SETTLE_DEADLINE: Duration = Duration::from_secs(120);

/// This probe's own call shape over the shared harness: one signed JSON call on the started
/// emulator's front door, answered with its status and body.
trait Calls {
    fn call(&self, method: &str, path: &str, body: Option<&Value>) -> (u16, Value);
}

impl Calls for Started {
    fn call(&self, method: &str, path: &str, body: Option<&Value>) -> (u16, Value) {
        let host = format!("{SIGNING_NAME}.{REGION}.amazonaws.com");
        let authority = format!("127.0.0.1:{}", self.port());
        let payload = body
            .map(|value| value.to_string().into_bytes())
            .unwrap_or_default();
        let mut request = http::Request::builder()
            .method(method)
            .uri(format!("https://{authority}{path}"))
            .header("host", host.as_str());
        if body.is_some() {
            request = request.header("content-type", "application/json");
        }
        let digest = hex::encode(<sha2::Sha256 as sha2::Digest>::digest(&payload));
        request = request.header("x-amz-content-sha256", digest);
        let request = request.body(payload).expect("a well-formed request");
        let signed = self.signed(request, SIGNING_NAME, REGION);
        let response = self
            .client()
            .execute(signed.try_into().expect("a request reqwest can send"))
            .expect("the emulator answers");
        let status = response.status().as_u16();
        let text = response.text().unwrap_or_default();
        let parsed = if text.is_empty() {
            Value::Null
        } else {
            serde_json::from_str(&text).unwrap_or(Value::String(text))
        };
        (status, parsed)
    }
}

/// RULE: on the emulator a customer starts, a node maintenance action a client starts on a
/// published data node becomes terminal on the status reads that client makes, and the
/// listing reports the same action under the same terminal status.
#[test]
fn an_accepted_maintenance_action_becomes_terminal_on_a_started_emulator() {
    let started = Started::start("emulator-maintenance-probe");
    let name = "probe-maintained-domain";

    let (status, body) = started.call(
        "POST",
        &format!("{PREFIX}/opensearch/domain"),
        Some(&json!({
            "DomainName": name,
            "ClusterConfig": { "InstanceType": "t3.small.search", "InstanceCount": 3 },
            "EBSOptions": { "EBSEnabled": true, "VolumeType": "gp3", "VolumeSize": 10 },
            "AccessPolicies": "{\"Version\":\"2012-10-17\",\"Statement\":[{\"Effect\":\"Allow\",\"Principal\":{\"AWS\":\"arn:aws:iam::123456789012:root\"},\"Action\":\"es:*\",\"Resource\":\"arn:aws:es:us-west-2:123456789012:domain/probe-maintained-domain/*\"}]}",
        })),
    );
    assert_eq!(
        status, 200,
        "CreateDomain: expected 200, got {status} with {body}; the log:\n{}",
        started.log()
    );

    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, body) =
            started.call("GET", &format!("{PREFIX}/opensearch/domain/{name}"), None);
        assert_eq!(
            status, 200,
            "DescribeDomain: expected 200, got {status} with {body}"
        );
        if body["DomainStatus"]["Processing"].as_bool() == Some(false)
            && body["DomainStatus"]["Created"].as_bool() == Some(true)
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "DescribeDomain: the domain never reported itself settled, last read {body}"
        );
        std::thread::sleep(LOOK_INTERVAL);
    }

    let deadline = Instant::now() + SETTLE_DEADLINE;
    let node_id = loop {
        let (status, body) = started.call(
            "GET",
            &format!("{PREFIX}/opensearch/domain/{name}/nodes"),
            None,
        );
        let found = body["DomainNodesStatusList"]
            .as_array()
            .and_then(|nodes| nodes.first())
            .and_then(|node| node["NodeId"].as_str())
            .map(str::to_string);
        if let Some(found) = found.filter(|_| status == 200) {
            break found;
        }
        assert!(
            Instant::now() < deadline,
            "DescribeDomainNodes: no node id was ever published, last answer {status} with {body}"
        );
        std::thread::sleep(LOOK_INTERVAL);
    };

    let (status, body) = started.call(
        "POST",
        &format!("{PREFIX}/opensearch/domain/{name}/domainMaintenance"),
        Some(&json!({ "Action": "RESTART_SEARCH_PROCESS", "NodeId": node_id })),
    );
    assert_eq!(
        status, 200,
        "StartDomainMaintenance({node_id}): expected 200, got {status} with {body}"
    );
    let maintenance_id = body["MaintenanceId"]
        .as_str()
        .unwrap_or_else(|| panic!("StartDomainMaintenance: expected a MaintenanceId, got {body}"))
        .to_string();

    // The read that follows the call that started the action reports it under a status the
    // action is still under way in: the clock owes it its run.
    let (status, body) = started.call(
        "GET",
        &format!(
            "{PREFIX}/opensearch/domain/{name}/domainMaintenance?maintenanceId={maintenance_id}"
        ),
        None,
    );
    assert_eq!(
        status, 200,
        "GetDomainMaintenanceStatus: expected 200 from the read after the start, got {status} \
         with {body}"
    );
    assert!(
        matches!(body["Status"].as_str(), Some("PENDING" | "IN_PROGRESS")),
        "GetDomainMaintenanceStatus: expected the action to be read running, got {body}"
    );

    let deadline = Instant::now() + SETTLE_DEADLINE;
    let terminal = loop {
        let (status, body) = started.call(
            "GET",
            &format!(
                "{PREFIX}/opensearch/domain/{name}/domainMaintenance?maintenanceId={maintenance_id}"
            ),
            None,
        );
        assert_eq!(
            status, 200,
            "GetDomainMaintenanceStatus: expected 200 from every poll, got {status} with {body}"
        );
        let reported = body["Status"].as_str().unwrap_or_default().to_string();
        if !matches!(reported.as_str(), "PENDING" | "IN_PROGRESS") {
            break reported;
        }
        assert!(
            Instant::now() < deadline,
            "GetDomainMaintenanceStatus: the action never reached a terminal status, last {body}"
        );
        std::thread::sleep(LOOK_INTERVAL);
    };
    assert_eq!(
        terminal, "SUCCESS",
        "GetDomainMaintenanceStatus: expected the terminal status a finished action reports"
    );

    let (status, body) = started.call(
        "GET",
        &format!("{PREFIX}/opensearch/domain/{name}/domainMaintenances"),
        None,
    );
    assert_eq!(
        status, 200,
        "ListDomainMaintenances: expected 200, got {status} with {body}"
    );
    let listed = body["DomainMaintenances"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert!(
        listed.iter().any(|row| {
            row["MaintenanceId"].as_str() == Some(maintenance_id.as_str())
                && row["Status"].as_str() == Some("SUCCESS")
        }),
        "ListDomainMaintenances: expected the started action listed as finished, got {listed:?}"
    );
}
