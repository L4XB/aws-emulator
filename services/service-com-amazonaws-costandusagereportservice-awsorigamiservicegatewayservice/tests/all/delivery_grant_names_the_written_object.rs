// SPDX-License-Identifier: CC0-1.0

//! WHICH RESOURCE the destination bucket's delivery grant is judged on, driven over the
//! awsJson1_1 wire with Amazon S3 beside this service on ONE engine.
//!
//! The rule under test: a resource-policy precondition is evaluated on the exact resource ARN
//! of the request it protects, so the grant a report definition is accepted under is asked
//! about the very object key the delivery's own `PutObject` writes — never about a path above
//! it. In a policy document the `Resource` element is the PATTERN and the request's resource
//! is the VALUE matched against it, so judging a directory above the object would both refuse
//! a policy that names the report's own delivery path and admit one that names only a path
//! the write never reaches.
//!
//! The rows differ along what the rule generalises over: how far the granted pattern reaches
//! (the written key itself, a wildcard over its file name, the report's own path, the
//! delivery prefix, every object of the bucket) and which near-miss paths it stops at (the
//! prefix directory the definition names, the directory holding the written object, another
//! report's path, a different file of this same report), across a prefix of one segment, of
//! several segments and of none at all.
//!
//! Every served row is carried through to the delivery itself: the span the first delivery is
//! owed after is crossed on the emulator's own clock, and the object the policy was judged for
//! is then read back out of Amazon S3 at that same key — so the path the grant is judged on is
//! shown to be the path the delivery writes, rather than asserted to be.

use serde_json::{json, Value};

use service_com_amazonaws_costandusagereportservice_awsorigamiservicegatewayservice as cur;

use super::recorded_report_delivery::{assert_delivered, Emulator};
use super::report_definition_lifecycle::{error_code, error_message_text};

/// The Region every definition here states for its destination bucket.
const REGION: &str = "us-east-1";

/// The destination one row names: the bucket, the report delivered into it and the prefix the
/// definition states.
struct Destination<'a> {
    bucket: &'a str,
    report: &'a str,
    prefix: &'a str,
}

impl Destination<'_> {
    /// The definition's prefix as a path segment: normalised the way the service normalises
    /// it, and empty for a definition that states none.
    fn prefix_path(&self) -> String {
        match self.prefix.trim_matches('/') {
            "" => String::new(),
            prefix => format!("{prefix}/"),
        }
    }

    /// The key a delivery of this report writes its manifest at:
    /// `<S3Prefix>/<ReportName>/<ReportName>-Manifest.json`.
    fn written_key(&self) -> String {
        format!(
            "{}{}/{}-Manifest.json",
            self.prefix_path(),
            self.report,
            self.report
        )
    }

    /// The ARN of one object of this row's bucket.
    fn object_arn(&self, key: &str) -> String {
        format!("arn:aws:s3:::{}/{key}", self.bucket)
    }
}

/// One statement of a bucket policy.
fn statement(actions: Value, resources: Value) -> Value {
    json!({
        "Effect": "Allow",
        "Principal": { "Service": cur::state::DELIVERY_SERVICE_PRINCIPAL },
        "Action": actions,
        "Resource": resources,
    })
}

/// The delivery grant for `destination`, with its OBJECT statement scoped to `objects` and
/// its bucket statement as the published grant writes it: every row differs only in how far
/// the object statement reaches.
fn grant_scoped_to(destination: &Destination<'_>, objects: &str) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [
            statement(
                json!(cur::state::BUCKET_DELIVERY_ACTIONS),
                json!(format!("arn:aws:s3:::{}", destination.bucket)),
            ),
            statement(json!(cur::state::OBJECT_DELIVERY_ACTION), json!(objects)),
        ],
    })
}

/// The definition a row submits.
fn definition(destination: &Destination<'_>) -> Value {
    json!({
        "ReportName": destination.report,
        "TimeUnit": "DAILY",
        "Format": "textORcsv",
        "Compression": "GZIP",
        "AdditionalSchemaElements": ["RESOURCES"],
        "S3Bucket": destination.bucket,
        "S3Prefix": destination.prefix,
        "S3Region": REGION,
    })
}

/// The refusal a destination whose policy does not grant the delivery is answered with.
fn verification_failed(bucket: &str) -> String {
    format!(
        "Failed to verify customer bucket permission. accountId= {}, bucket name: {bucket}, \
         bucket region: {REGION}",
        engine::emulator_account_id()
    )
}

/// One row: the prefix the report is delivered under, how far the object statement's pattern
/// reaches, and whether the definition is accepted.
struct Row {
    case: &'static str,
    /// The `S3Prefix` the definition states.
    prefix: &'static str,
    /// The `Resource` of the policy's object statement, built from the destination.
    objects: fn(&Destination<'_>) -> String,
    /// Whether the definition is accepted, which is whether that pattern covers the key the
    /// delivery writes.
    served: bool,
}

fn rows() -> Vec<Row> {
    vec![
        // The pattern IS the written key: the narrowest grant that still permits the write.
        Row {
            case: "exactly the key the delivery writes",
            prefix: "cur-grant-prefix",
            objects: |destination| destination.object_arn(&destination.written_key()),
            served: true,
        },
        // The report's own delivery path — the grant a client scopes to one report, and the
        // reading this suite exists for.
        Row {
            case: "the report's own delivery path",
            prefix: "cur-grant-prefix",
            objects: |destination| {
                let prefix = destination.prefix_path();
                destination.object_arn(&format!("{prefix}{}/*", destination.report))
            },
            served: true,
        },
        // A wildcard over the file name alone, under the report's own path.
        Row {
            case: "the files of this report under its own path",
            prefix: "cur-grant-prefix",
            objects: |destination| {
                destination.object_arn(&format!(
                    "{}{}/{}-*",
                    destination.prefix_path(),
                    destination.report,
                    destination.report
                ))
            },
            served: true,
        },
        // The delivery prefix as a whole: wider than the report's path, so it covers it.
        Row {
            case: "every object under the delivery prefix",
            prefix: "cur-grant-prefix",
            objects: |destination| {
                destination.object_arn(&format!("{}*", destination.prefix_path()))
            },
            served: true,
        },
        // Every object of the bucket, which the published grant writes.
        Row {
            case: "every object of the bucket",
            prefix: "cur-grant-prefix",
            objects: |destination| destination.object_arn("*"),
            served: true,
        },
        // A nested prefix, scoped to the report's own path under it.
        Row {
            case: "a nested prefix, the report's own path under it",
            prefix: "teams/finance/cur",
            objects: |destination| {
                let prefix = destination.prefix_path();
                destination.object_arn(&format!("{prefix}{}/*", destination.report))
            },
            served: true,
        },
        // NO prefix at all: the report's path then starts at the root of the bucket.
        Row {
            case: "no prefix, the report's own path at the root of the bucket",
            prefix: "",
            objects: |destination| destination.object_arn(&format!("{}/*", destination.report)),
            served: true,
        },
        // A prefix written with separators around it names the same place as one without.
        Row {
            case: "a prefix written with separators, the written key itself",
            prefix: "/cur-grant-prefix/",
            objects: |destination| destination.object_arn(&destination.written_key()),
            served: true,
        },
        // The prefix DIRECTORY the definition names, and nothing under it: no object is
        // written there, so this grants the delivery nothing.
        Row {
            case: "the delivery prefix directory alone",
            prefix: "cur-grant-prefix",
            objects: |destination| destination.object_arn(&destination.prefix_path()),
            served: false,
        },
        // The same near miss for a definition that states no prefix: the bucket's object ARN
        // with an empty key names no object the delivery writes either.
        Row {
            case: "no prefix, an object ARN with an empty key",
            prefix: "",
            objects: |destination| destination.object_arn(""),
            served: false,
        },
        // The directory the written object sits in, without a wildcard: a key never matches a
        // pattern that stops above it.
        Row {
            case: "the directory holding the written object",
            prefix: "cur-grant-prefix",
            objects: |destination| {
                let prefix = destination.prefix_path();
                destination.object_arn(&format!("{prefix}{}/", destination.report))
            },
            served: false,
        },
        // ANOTHER report's path under the same prefix.
        Row {
            case: "another report's path under the same prefix",
            prefix: "cur-grant-prefix",
            objects: |destination| {
                destination.object_arn(&format!(
                    "{}other-{}/*",
                    destination.prefix_path(),
                    destination.report
                ))
            },
            served: false,
        },
        // A different file of this very report: the write the delivery performs is not that
        // object.
        Row {
            case: "a different file of this report",
            prefix: "cur-grant-prefix",
            objects: |destination| {
                destination.object_arn(&format!(
                    "{}{}/{}-00001.csv.gz",
                    destination.prefix_path(),
                    destination.report,
                    destination.report
                ))
            },
            served: false,
        },
    ]
}

/// RULE: the definition is accepted exactly where the destination's policy grants the write
/// of the key the delivery writes, and every accepted one is delivered to that same key.
#[tokio::test]
async fn the_grant_is_judged_on_the_object_the_delivery_writes() {
    for (index, row) in rows().into_iter().enumerate() {
        // One emulator per row, so no row depends on what another stored, and with its clock
        // stopped, so the delivery span is crossed only where this test crosses it.
        let emulator = Emulator::new();
        let case = row.case;
        let bucket = format!("cur-written-object-{index}");
        let report = format!("cur-written-object-report-{index}");
        let destination = Destination {
            bucket: &bucket,
            report: &report,
            prefix: row.prefix,
        };
        let objects = (row.objects)(&destination);
        emulator
            .bucket_with(case, &bucket, Some(&grant_scoped_to(&destination, &objects)))
            .await;

        let (status, body) = emulator
            .call(
                "PutReportDefinition",
                &json!({ "ReportDefinition": definition(&destination) }),
            )
            .await;

        if !row.served {
            assert_eq!(
                (status, error_code(&body)),
                (400, "ValidationException"),
                "case {case:?}: the grant {objects:?} reaches no object the delivery writes \
                 ({:?}), so the definition must be refused, got {status} with {body:?}",
                destination.written_key()
            );
            assert_eq!(
                error_message_text(&body),
                verification_failed(&bucket),
                "case {case:?}: expected the bucket-permission refusal, got {body:?}"
            );
            let (described, listing) = emulator.call("DescribeReportDefinitions", &json!({})).await;
            assert_eq!(
                (described, listing["ReportDefinitions"].clone()),
                (200, json!([])),
                "case {case:?}: a refused create must leave no definition behind, got {listing:?}"
            );
            continue;
        }

        assert_eq!(
            status, 200,
            "case {case:?}: the grant {objects:?} covers the key the delivery writes ({:?}), so \
             the definition must be accepted, got {status} with {body:?}",
            destination.written_key()
        );
        let listed = emulator.described_as(case, &report).await;
        assert_eq!(
            listed["S3Prefix"],
            json!(row.prefix),
            "case {case:?}: the stored S3Prefix must be the one submitted, got {listed:?}"
        );

        // The delivery the clock owes this report writes the very object the grant was judged
        // for: the report reports it as delivered, and Amazon S3 serves it at that key.
        emulator.cross_the_delivery_span();
        let reported = emulator.report_status(case, &report).await;
        assert_delivered(case, &reported, "SUCCESS");

        let key = destination.written_key();
        let (served, manifest) = emulator.object(&bucket, &key).await;
        assert_eq!(
            served,
            200,
            "case {case:?}: Amazon S3 must serve the delivered manifest at {key:?}, got {served} \
             with {:?}",
            String::from_utf8_lossy(&manifest)
        );
        let document: Value = serde_json::from_slice(&manifest).unwrap_or(Value::Null);
        assert_eq!(
            (document["reportName"].clone(), document["bucket"].clone()),
            (json!(report), json!(bucket)),
            "case {case:?}: the object at {key:?} must be this report's manifest, got \
             {document:?}"
        );
    }
}
