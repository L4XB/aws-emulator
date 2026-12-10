// SPDX-License-Identifier: CC0-1.0

//! WHOSE permissions decide a Firehose stream's retrieval from its Kinesis source.
//!
//! The rule under test: a stream fed by a Kinesis data stream retrieves its records under the
//! role its `KinesisStreamSourceConfiguration` names — "the ARN of the role that provides
//! access to the source Kinesis data stream"
//! (`smithy_query(query="shape",shape="KinesisStreamSourceConfiguration")`, member `RoleARN`)
//! — so the retrieval is authorized against the permissions in force on THAT role and on no
//! other role the stream's configuration names. A destination's own `RoleARN` is the role the
//! DELIVERY is made under, so what it may read of the source neither permits a retrieval the
//! source role may not make nor refuses one it may: an attempt the source role may not make
//! takes nothing out of the source whatever the destination role is allowed to do, and is
//! reported as one event carrying `errorCode` `Kinesis.AccessDenied` naming the withheld call,
//! the source stream and the role the SOURCE configuration names.
//!
//! What this adds to the suites beside it: [`crate::kinesis_source_read_refusal`] spans WHICH
//! call the role withholds and HOW the permissions withhold it, and
//! [`crate::source_refusal_report_channel`] spans the CHANNEL the refusal is reported through —
//! both over streams whose source and destination name ONE role, which cannot tell the member
//! the decision is read from. The rows here differ along what the rule generalises over: which
//! of the two roles a stream names carries the records read, over every combination of the two,
//! so the retrieval's verdict is read against a destination role that may read everything and
//! against one that may read nothing. The second case asks it the sharpest way round: the
//! withheld call granted IN PLACE to the destination's role restores nothing, and the same
//! grant on the source's role delivers the record no attempt could take.
//!
//! Five services are mounted on ONE shared engine, exactly as the router mounts them: the roles
//! and their policies are IAM's and each decision is IAM's, the source stream and the records
//! published to it are Kinesis Data Streams', the delivered objects are Amazon S3's, and the
//! reports are read back through CloudWatch Logs' own `GetLogEvents`.
//!
//! Nothing here waits for a fixed time: every beat polls for the condition it needs until a
//! generous deadline passes.

use serde_json::json;

use crate::kinesis_source_read_refusal::{
    document, statement, wait_until, whole_read_set, Aws, BUCKET, KINESIS_STREAM_AS_SOURCE,
    LOG_GROUP, READ_ACTIONS, SOURCE, SOURCE_ACCESS_DENIED,
};

/// The record every case publishes to the shared source once its streams are serving.
const RECORD: &[u8] = b"source-role-decides\n";

/// The call the rows that are refused withhold from the role their source configuration names:
/// the records read, the last of the calls a retrieval is made of.
const WITHHELD: &str = READ_ACTIONS[2];

/// One row: what the role the SOURCE configuration names may do with the source, and what the
/// role the DESTINATION names may do with it.
struct Row {
    case: &'static str,
    /// The infix of this row's stream, roles, prefix and log stream, so each row stands alone.
    key: &'static str,
    /// Whether the source configuration's role is granted the records read.
    source_role_reads_records: bool,
    /// Whether the destination's role is granted the records read.
    destination_role_reads_records: bool,
}

impl Row {
    /// The Firehose stream this row creates.
    fn stream(&self) -> String {
        format!("source-role-{}", self.key)
    }

    /// The destination prefix this row's retrieved records would be delivered under.
    fn prefix(&self) -> String {
        format!("{}/", self.key)
    }

    /// The log stream this row's `CloudWatchLoggingOptions` name.
    fn log_stream(&self) -> String {
        format!("{}-DestinationDelivery", self.key)
    }

    /// The role this row's source configuration names.
    fn source_role(&self) -> String {
        format!("source-role-{}-source", self.key)
    }

    /// The role this row's destination names.
    fn destination_role(&self) -> String {
        format!("source-role-{}-destination", self.key)
    }

    /// Whether this row's retrieval may be made at all, which is what the source role decides.
    fn retrieves(&self) -> bool {
        self.source_role_reads_records
    }
}

/// The rows: every combination of what the two roles a stream names may read of its source.
///
/// Each row's roles allow the destination's own Amazon S3 write and the calls a retrieval
/// DISCOVERS the source with, so the one thing that varies is which of them is granted the
/// records read — and the pair that withholds it from the source role while granting it to the
/// destination role is the one no sibling suite can state.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "both roles may read the records",
            key: "both-read",
            source_role_reads_records: true,
            destination_role_reads_records: true,
        },
        Row {
            case: "only the role the source names may read the records",
            key: "source-reads",
            source_role_reads_records: true,
            destination_role_reads_records: false,
        },
        Row {
            case: "only the role the destination names may read the records",
            key: "destination-reads",
            source_role_reads_records: false,
            destination_role_reads_records: true,
        },
        Row {
            case: "neither role may read the records",
            key: "neither-reads",
            source_role_reads_records: false,
            destination_role_reads_records: false,
        },
    ]
}

/// RULE: the retrieval is authorized against the role the `KinesisStreamSourceConfiguration`
/// names, so a stream delivers the source's records exactly where THAT role may read them —
/// whatever the role its destination names may read — and reports `Kinesis.AccessDenied` naming
/// that role where it may not.
#[tokio::test]
async fn the_retrieval_follows_the_role_the_source_configuration_names() {
    let aws = Aws::new();
    aws.create_bucket(BUCKET).await;
    let source_arn = aws.create_source(SOURCE).await;

    let rows = rows();
    let mut role_arns = Vec::with_capacity(rows.len());
    for row in &rows {
        let source_role_arn = aws
            .create_role(
                &row.source_role(),
                &read_grant(row.source_role_reads_records, &source_arn),
            )
            .await;
        let destination_role_arn = aws
            .create_role(
                &row.destination_role(),
                &read_grant(row.destination_role_reads_records, &source_arn),
            )
            .await;
        create_stream(
            &aws,
            row,
            &source_arn,
            &source_role_arn,
            &destination_role_arn,
        )
        .await;
        role_arns.push((source_role_arn, destination_role_arn));
    }
    // Every stream is serving before anything is published, so the record falls inside each
    // stream's own retrieval window rather than before it.
    for row in &rows {
        aws.await_active(&row.stream()).await;
    }
    aws.put_to_source(RECORD).await;

    for (row, (source_role_arn, destination_role_arn)) in rows.iter().zip(&role_arns) {
        let case = row.case;
        let prefix = row.prefix();
        let log_stream = row.log_stream();
        if row.retrieves() {
            wait_until(case, "the published record must be delivered", || async {
                aws.delivered_under(&prefix, RECORD).await
            })
            .await;
            let events = aws.reported_events(&log_stream).await;
            assert!(
                events.is_empty(),
                "case {case:?}: a retrieval the source role may make reports no error, got \
                 {events:?}"
            );
            continue;
        }
        wait_until(case, "the refused retrieval must be reported", || async {
            !aws.reported_events(&log_stream).await.is_empty()
        })
        .await;
        for event in aws.reported_events(&log_stream).await {
            let code = event["errorCode"].as_str().unwrap_or_default();
            assert_eq!(
                code, SOURCE_ACCESS_DENIED,
                "case {case:?}: expected the reported errorCode {SOURCE_ACCESS_DENIED:?}, got \
                 {code:?} in {event}"
            );
            let message = event["message"].as_str().unwrap_or_default();
            for named in [WITHHELD, source_arn.as_str(), source_role_arn.as_str()] {
                assert!(
                    message.contains(named),
                    "case {case:?}: expected the message to name {named:?}, got {message:?}"
                );
            }
            // The retrieval is not the destination role's to make, so a report of a refused one
            // states the role it WAS attempted under and not that one.
            assert!(
                !message.contains(destination_role_arn.as_str()),
                "case {case:?}: expected the message to name the role the source configuration \
                 names rather than {destination_role_arn:?}, got {message:?}"
            );
        }
        // The refused read took nothing out of the source, so the destination holds none of its
        // records — read once the refusal is reported, so the window is the one that report
        // closes rather than a wait.
        assert!(
            !aws.delivered_under(&prefix, RECORD).await,
            "case {case:?}: a record the source role may not read reaches no object under \
             {prefix:?}, got the keys {:?}",
            aws.keys_under(&prefix).await
        );
    }
}

/// RULE: the permissions in force are re-read at every attempt and the attempt is the source
/// role's, so the withheld call granted in place to the role the DESTINATION names leaves the
/// retrieval refused, while the same grant on the role the SOURCE configuration names delivers
/// the records the refused attempts never took — with nothing recreated either time.
#[tokio::test]
async fn a_grant_restores_the_retrieval_only_on_the_role_the_source_names() {
    let case = "the records read granted to each of the two roles in turn";
    let aws = Aws::new();
    aws.create_bucket(BUCKET).await;
    let source_arn = aws.create_source(SOURCE).await;

    // Neither role may read the records, so the stream is created, becomes usable and reports
    // the refusal instead of delivering.
    let row = Row {
        case,
        key: "grant-order",
        source_role_reads_records: false,
        destination_role_reads_records: false,
    };
    let withholding = read_grant(false, &source_arn);
    let source_role_arn = aws.create_role(&row.source_role(), &withholding).await;
    let destination_role_arn = aws.create_role(&row.destination_role(), &withholding).await;
    create_stream(
        &aws,
        &row,
        &source_arn,
        &source_role_arn,
        &destination_role_arn,
    )
    .await;
    let stream = row.stream();
    let prefix = row.prefix();
    let log_stream = row.log_stream();
    aws.await_active(&stream).await;

    aws.put_to_source(RECORD).await;
    wait_until(case, "the refused retrieval must be reported", || async {
        !aws.reported_events(&log_stream).await.is_empty()
    })
    .await;

    // ---- The withheld call granted IN PLACE to the role the DESTINATION names, which the
    // retrieval is not made under. The attempts that follow are refused exactly as before,
    // which is read off the report the next of them makes rather than off any wait. ----
    aws.put_role_policy(&row.destination_role(), &whole_read_set(&source_arn))
        .await;
    let reported = aws.reported_events(&log_stream).await.len();
    wait_until(
        case,
        "a further attempt must be reported under the grant on the destination's role",
        || async { aws.reported_events(&log_stream).await.len() > reported },
    )
    .await;
    assert!(
        !aws.delivered_under(&prefix, RECORD).await,
        "case {case:?}: a grant on the role the destination names leaves the retrieval refused, \
         got the keys {:?}",
        aws.keys_under(&prefix).await
    );

    // ---- And the same grant on the role the SOURCE configuration names delivers the record
    // the refused attempts never took: the same role under the same name, the same stream, and
    // no Firehose call at all. ----
    aws.put_role_policy(&row.source_role(), &whole_read_set(&source_arn))
        .await;
    wait_until(
        case,
        "the record no refused attempt could take must be delivered",
        || async { aws.delivered_under(&prefix, RECORD).await },
    )
    .await;
}

/// The identity policy a role of these rows carries: the destination's own Amazon S3 write (which
/// [`document`] states for every row) and the calls a retrieval is made of, up to and including
/// the records read where `records` says so.
///
/// A role short of the records read still allows the source's DISCOVERY, which is the one call
/// `CreateDeliveryStream` makes under the source role while it is being served, so every row's
/// stream is created and becomes usable whatever its verdict is.
fn read_grant(records: bool, source_arn: &str) -> serde_json::Value {
    let granted = if records {
        &READ_ACTIONS[..]
    } else {
        &READ_ACTIONS[..2]
    };
    document(vec![statement("Allow", granted, source_arn)])
}

/// `CreateDeliveryStream` of `row`'s `KinesisStreamAsSource` stream: it reads `source_arn` under
/// the role its source configuration names, and delivers under a prefix of the shared bucket as
/// the DIFFERENT role its destination names.
async fn create_stream(
    aws: &Aws,
    row: &Row,
    source_arn: &str,
    source_role_arn: &str,
    destination_role_arn: &str,
) {
    let name = row.stream();
    let (status, answered) = aws
        .firehose(
            "CreateDeliveryStream",
            json!({
                "DeliveryStreamName": name,
                "DeliveryStreamType": KINESIS_STREAM_AS_SOURCE,
                "KinesisStreamSourceConfiguration": {
                    "KinesisStreamARN": source_arn,
                    "RoleARN": source_role_arn,
                },
                "S3DestinationConfiguration": {
                    "RoleARN": destination_role_arn,
                    "BucketARN": format!("arn:aws:s3:::{BUCKET}"),
                    "Prefix": row.prefix(),
                    // The shortest wait `IntervalInSeconds` admits with the smallest
                    // `SizeInMBs`: these rows are about WHETHER a record is retrieved, not
                    // about a window they would wait out.
                    "BufferingHints": { "SizeInMBs": 1, "IntervalInSeconds": 0 },
                    "CloudWatchLoggingOptions": {
                        "Enabled": true,
                        "LogGroupName": LOG_GROUP,
                        "LogStreamName": row.log_stream(),
                    },
                },
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {:?}: expected HTTP 200 from CreateDeliveryStream for {name}, got {status} with \
         {answered}",
        row.case
    );
}
