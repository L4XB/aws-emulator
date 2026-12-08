// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for ONE rule: a stored delivery source has ONE rendering, so the write that
//! created or overwrote it and every read of it afterwards answer the same `DeliverySource`
//! member for member.
//!
//! `PutDeliverySource$deliverySource`, `GetDeliverySource$deliverySource` and
//! `DescribeDeliverySources$deliverySources[]` all target the same `DeliverySource` structure
//! (`smithy_query(query="shape",shape="DeliverySource")`), populated from the same stored record,
//! so a member the service decides about a stored source — `status`, "the status of the delivery
//! source. A delivery source can have the status `ACTIVE` or `INACTIVE`" — is carried by the
//! create/update answer exactly as it is by the reads. A client that keeps the structure the put
//! answered and compares it against a later read of the same source must see no difference.
//!
//! Every case drives the service the way a client does — `POST /` with
//! `X-Amz-Target: Logs_20140328.<Operation>` through the router that mounts it — so a member a
//! handler does not actually project from the store cannot pass.
//!
//! The table spans what the rule generalises over rather than one request: sending resources of
//! five services (regional, global and account-less ARNs, and a wildcard one), log types each of
//! those services sends, configuration maps of zero / one / several entries, tag sets of zero /
//! one / several entries, and two Regions — each compared across the put, the single-source read
//! and the enumeration, and again after a put that OVERWRITES the source.

use serde_json::{json, Value};

use crate::harness::{
    described_delivery_source, reported_delivery_source, Logs, DELIVERY_SOURCE_READ_STATUS, REGION,
};

/// The operations under test.
const PUT: &str = "PutDeliverySource";
const GET: &str = "GetDeliverySource";
const DESCRIBE: &str = "DescribeDeliverySources";

/// One delivery source to create, then overwrite: a sending resource, a log type its own service
/// sends, and the optional parameters the put names.
///
/// Each log type is one the sending resource's own service sends. Source: the `logType` member of
/// `PutDeliverySourceRequest`
/// (`smithy_query(query="doc",shape="PutDeliverySourceRequest",member="logType")`).
#[derive(Debug)]
struct Case {
    label: &'static str,
    /// The Region the put is made in — a delivery source is a regional resource, so it is read
    /// back through the same endpoint.
    region: &'static str,
    name: &'static str,
    resource_arn: String,
    log_type: &'static str,
    /// `deliverySourceConfiguration`, zero / one / several entries.
    configuration: &'static [(&'static str, &'static str)],
    /// `tags`, zero / one / several entries.
    tags: &'static [(&'static str, &'static str)],
}

/// Five sources of five services, across the shapes a put's optional members take.
fn cases() -> Vec<Case> {
    vec![
        Case {
            label: "an agent runtime, no configuration and no tags",
            region: REGION,
            name: "agentcore-application-logs",
            resource_arn: format!("arn:aws:bedrock-agentcore:{REGION}:123456789012:runtime/abcd1234"),
            log_type: "APPLICATION_LOGS",
            configuration: &[],
            tags: &[],
        },
        Case {
            label: "an agent runtime sending usage logs, several tags",
            region: REGION,
            name: "agentcore_usage_logs",
            resource_arn: format!("arn:aws:bedrock-agentcore:{REGION}:123456789012:runtime/abcd1234"),
            log_type: "USAGE_LOGS",
            configuration: &[],
            tags: &[("env", "prod"), ("owner", "obs")],
        },
        Case {
            label: "an account-less bucket ARN, one configuration entry",
            region: REGION,
            name: "s3-access-logs",
            resource_arn: "arn:aws:s3:::vended-logs-source".to_string(),
            log_type: "S3_SERVER_ACCESS_LOGS",
            configuration: &[("samplingRate", "50")],
            tags: &[("team", "platform")],
        },
        Case {
            label: "a wildcard log-group ARN, several configuration entries",
            region: REGION,
            name: "insights-query-logs",
            resource_arn: format!("arn:aws:logs:{REGION}:123456789012:log-group:*"),
            log_type: "INSIGHTS_QUERY_LOGS",
            configuration: &[("samplingRate", "100"), ("includeHeaders", "true")],
            tags: &[],
        },
        // A resource of a GLOBAL service, which is reached only through its partition's global
        // endpoint Region — so this row is put there.
        Case {
            label: "a global distribution ARN in another Region",
            region: "us-east-1",
            name: "cloudfront-access-logs",
            resource_arn: "arn:aws:cloudfront::123456789012:distribution/E1EXAMPLE1EXAMPLE"
                .to_string(),
            log_type: "ACCESS_LOGS",
            configuration: &[("recordFields", "timestamp")],
            tags: &[("team", "edge")],
        },
    ]
}

impl Case {
    /// The body this case puts.
    fn body(&self) -> Value {
        let mut body = json!({
            "name": self.name,
            "resourceArn": self.resource_arn,
            "logType": self.log_type,
        });
        if !self.configuration.is_empty() {
            body["deliverySourceConfiguration"] = map_value(self.configuration);
        }
        if !self.tags.is_empty() {
            body["tags"] = map_value(self.tags);
        }
        body
    }

    /// The body the OVERWRITING put makes: the same name and resource, with the configuration
    /// map the other way round, so the record the second put stores differs from the first.
    fn overwrite_body(&self) -> Value {
        let mut body = json!({
            "name": self.name,
            "resourceArn": self.resource_arn,
            "logType": self.log_type,
        });
        if self.configuration.is_empty() {
            body["deliverySourceConfiguration"] = map_value(&[("samplingRate", "25")]);
        }
        body
    }
}

/// A string map as the wire carries one.
fn map_value(entries: &[(&str, &str)]) -> Value {
    Value::Object(
        entries
            .iter()
            .map(|(key, value)| ((*key).to_string(), json!(value)))
            .collect(),
    )
}

/// The put's answer, the single-source read and the enumeration's entry are one structure, and
/// each of them carries the status the service decides for the stored source.
async fn assert_one_rendering(logs: &Logs, case: &Case, label: &str, put_reported: &Value) {
    assert_eq!(
        put_reported.get("status").and_then(Value::as_str),
        Some(DELIVERY_SOURCE_READ_STATUS),
        "case {label:?}: {PUT} reports the stored source's status \
         {DELIVERY_SOURCE_READ_STATUS}, got {put_reported}"
    );

    let read = reported_delivery_source(
        label,
        GET,
        &logs
            .ok_in_region(case.region, GET, &json!({"name": case.name}))
            .await,
    );
    assert_eq!(
        &read, put_reported,
        "case {label:?}: expected {GET} to report what {PUT} reported ({put_reported}), got {read}"
    );

    let listed = described_delivery_source(logs, label, case.region, case.name).await;
    assert_eq!(
        &listed, put_reported,
        "case {label:?}: expected {DESCRIBE} to report what {PUT} reported ({put_reported}), got \
         {listed}"
    );
}

/// A source a put has just created reads back as the put answered it, through the single-source
/// read and through the enumeration alike — and so does one a later put has overwritten.
#[tokio::test]
async fn a_put_delivery_source_answers_what_every_read_of_it_answers() {
    let logs = Logs::new();
    let cases = cases();

    for case in &cases {
        let label = case.label;
        let put_reported = reported_delivery_source(
            label,
            PUT,
            &logs.ok_in_region(case.region, PUT, &case.body()).await,
        );
        assert_one_rendering(&logs, case, label, &put_reported).await;

        // "all the current delivery source parameters are overwritten with the new parameter
        // values that you specify": the UPDATE answer is the same rendering of the record it
        // stored, so it too agrees with the reads that follow it.
        let overwritten = reported_delivery_source(
            label,
            PUT,
            &logs
                .ok_in_region(case.region, PUT, &case.overwrite_body())
                .await,
        );
        assert_one_rendering(&logs, case, label, &overwritten).await;
    }

    // Every source put above still reads as the LAST put of it answered: one put does not
    // disturb another name's record, and the agreement holds after every other write.
    for case in &cases {
        let label = case.label;
        let read = reported_delivery_source(
            label,
            GET,
            &logs
                .ok_in_region(case.region, GET, &json!({"name": case.name}))
                .await,
        );
        let listed = described_delivery_source(&logs, label, case.region, case.name).await;
        assert_eq!(
            listed, read,
            "case {label:?}: after every other put, {DESCRIBE} must report what {GET} reports \
             ({read}), got {listed}"
        );
        assert_eq!(
            read.get("status").and_then(Value::as_str),
            Some(DELIVERY_SOURCE_READ_STATUS),
            "case {label:?}: a source this account holds is {DELIVERY_SOURCE_READ_STATUS}, got \
             {read}"
        );
    }
}
