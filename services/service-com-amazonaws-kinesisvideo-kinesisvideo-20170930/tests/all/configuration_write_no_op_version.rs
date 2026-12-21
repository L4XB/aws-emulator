// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP coverage for the rule every REPLACING configuration writer of this
//! service applies to the record's optimistic-concurrency `Version`.
//!
//! RULE: a record's `Version` is re-minted only by a call that CHANGED the stored record,
//! so a configuration write asking for the state the record is already in — restating the
//! structure the record already holds, or carrying no structure against a record that
//! holds none — writes nothing and leaves the token exactly as it was, and the token a
//! caller read before that call still satisfies every `CurrentVersion`-guarded mutation of
//! the record.
//!
//! The rows span what the rule generalises over: which replacing writer carries the call
//! (the notification configuration and the image-generation configuration of a stream, and
//! the media-storage configuration of a signaling channel), which record kind holds what
//! is written, which form the call takes (storing a first configuration, restating the one
//! the record holds, rewriting it with a different value, clearing it, and asking for the
//! absence a record already reports), whether the restatement spells out a member the
//! service had materialised a documented default into, and which half of the stream's
//! identifier pair addresses the record.
//!
//! Each row ends at the record's own `CurrentVersion`-guarded writer, quoting the token
//! read BEFORE the configuration call, which is the difference a caller sees: it is served
//! when the call wrote nothing and refused as stale when the call really wrote. Rows that
//! DO write are rows of the same table, so the boundary the rule draws — and not merely one
//! side of it — is what is pinned.

use service_com_amazonaws_kinesisvideo_kinesisvideo_20170930 as kvs;
use smithy_server_runtime::MultiServiceRouter;

use crate::stream_configuration::{poll_until_active, poll_until_channel_active};
use crate::stream_data_retention::{call, error_code, harness};

/// `Version`'s modelled `@length` bounds, from
/// `smithy_query(query="shape", shape="Version")`.
const VERSION_MIN_LENGTH: usize = 1;
/// See [`VERSION_MIN_LENGTH`].
const VERSION_MAX_LENGTH: usize = 64;

/// The retention every stream below is created with, so the writes gated on the stream
/// retaining media are served.
const RETENTION_IN_HOURS: i32 = 24;

/// The `FormatConfig` key an image-generation configuration carries, and the value the
/// service applies when the call provided none: "The `FormatConfig` key is the
/// `JPEGQuality` … If no value is provided, the default value of the `JPEGQuality` key will
/// be set to 80" (`smithy_query(query="shape", shape="ImageGenerationConfiguration")`, the
/// `FormatConfig` member doc). Written out here so a row restating a configuration the
/// service completed is an oracle rather than a restatement of the service.
const JPEG_QUALITY_KEY: &str = "JPEGQuality";
/// See [`JPEG_QUALITY_KEY`].
const DEFAULT_JPEG_QUALITY: &str = "80";

/// A notification configuration, as a row names one. Its two members are the ones
/// `NotificationConfiguration` declares `@required`.
#[derive(Debug, Clone, Copy)]
struct Notification {
    /// A `ConfigurationStatus` value, from
    /// `smithy_query(query="shape", shape="ConfigurationStatus")`: `ENABLED` or `DISABLED`.
    status: &'static str,
    /// Where the notification is delivered, inside `DestinationUri`'s modelled `@pattern`.
    uri: &'static str,
}

/// An image-generation configuration, as a row names one: the members a row varies, over
/// the fixed `@required` remainder [`image_json`] supplies.
#[derive(Debug, Clone, Copy)]
struct Image {
    /// A `ConfigurationStatus` value, as on [`Notification::status`].
    status: &'static str,
    /// "The time interval in milliseconds (ms) at which the images need to be generated
    /// from the stream" (`ImageGenerationConfiguration$SamplingInterval`).
    sampling_interval: i64,
    /// The `JPEGQuality` the request spells out under `FormatConfig`, or `None` for a
    /// request that names no `FormatConfig` at all — which the service stores with
    /// [`DEFAULT_JPEG_QUALITY`] materialised into it.
    jpeg_quality: Option<&'static str>,
}

/// What a media-storage configuration asks a signaling channel's record to become.
#[derive(Debug, Clone, Copy)]
enum Storage {
    /// `DISABLED`: "no data will be stored, and the `StreamARN` parameter will not be
    /// needed".
    Disabled,
    /// `ENABLED` against the row's own retaining stream: "the data will be stored in the
    /// `StreamARN` provided".
    Enabled,
}

/// One configuration write, over the writer that carries it.
#[derive(Debug, Clone, Copy)]
enum Write {
    /// `UpdateNotificationConfiguration` carrying this structure, or none — which "will be
    /// deleted from the stream".
    Notification(Option<Notification>),
    /// `UpdateImageGenerationConfiguration`, under the same rule.
    Image(Option<Image>),
    /// `UpdateMediaStorageConfiguration`, whose `MediaStorageConfiguration` is `@required`.
    Storage(Storage),
}

/// One row: a configuration write against a record in a known state, and whether it WROTE
/// that record at all.
#[derive(Debug, Clone, Copy)]
struct Case {
    /// What this row is, named in every assertion.
    case: &'static str,
    /// A write sent FIRST, so the call under test restates, rewrites or clears a
    /// configuration the record already carries rather than storing its first one.
    seed: Option<Write>,
    /// The call under test.
    write: Write,
    /// Whether the row names the stream by `StreamARN` rather than by `StreamName`, so the
    /// rule is exercised over both halves of the identifier pair these writes accept.
    by_arn: bool,
    /// Whether the call changed the stored record, which is what decides the token.
    wrote: bool,
}

/// An enabled notification configuration, the one several rows restate.
const SNS_NOTIFICATION: Notification = Notification {
    status: "ENABLED",
    uri: "arn:aws:sns:us-east-1:000000000000:kvs-fragment-notifications",
};

/// An enabled image-generation configuration spelling its `FormatConfig` out.
const SAMPLED_IMAGE: Image = Image {
    status: "ENABLED",
    sampling_interval: 3_000,
    jpeg_quality: Some("40"),
};

/// The same configuration with no `FormatConfig`, which the service stores carrying
/// [`DEFAULT_JPEG_QUALITY`].
const DEFAULTED_IMAGE: Image = Image {
    status: SAMPLED_IMAGE.status,
    sampling_interval: SAMPLED_IMAGE.sampling_interval,
    jpeg_quality: None,
};

/// [`DEFAULTED_IMAGE`] restated with the default the service materialised spelled out, which
/// is the stored configuration member for member.
const RESTATED_DEFAULT_IMAGE: Image = Image {
    status: DEFAULTED_IMAGE.status,
    sampling_interval: DEFAULTED_IMAGE.sampling_interval,
    jpeg_quality: Some(DEFAULT_JPEG_QUALITY),
};

/// [`SAMPLED_IMAGE`] with another `SamplingInterval` — "the minimum value that can be
/// provided is 200 ms" (`ImageGenerationConfiguration$SamplingInterval`).
const RESAMPLED_IMAGE: Image = Image {
    status: SAMPLED_IMAGE.status,
    sampling_interval: 200,
    jpeg_quality: SAMPLED_IMAGE.jpeg_quality,
};

/// [`SAMPLED_IMAGE`] with another `JPEGQuality` — "the `FormatConfig` value accepts ints
/// from 1 to 100" (its `FormatConfig` member doc), so this row sits at that band's top.
const REQUALIFIED_IMAGE: Image = Image {
    status: SAMPLED_IMAGE.status,
    sampling_interval: SAMPLED_IMAGE.sampling_interval,
    jpeg_quality: Some("100"),
};

/// [`SNS_NOTIFICATION`] with the other `ConfigurationStatus` value.
const DISABLED_NOTIFICATION: Notification = Notification {
    status: "DISABLED",
    uri: SNS_NOTIFICATION.uri,
};

/// [`SNS_NOTIFICATION`] delivering somewhere else.
const REDIRECTED_NOTIFICATION: Notification = Notification {
    status: SNS_NOTIFICATION.status,
    uri: "https://example.test/fragments",
};

/// The table: all three replacing writers, both record kinds, each in the forms the rule
/// generalises over, and on each the call whose state the record is already in beside the
/// one that really changes it.
const CASES: &[Case] = &[
    Case {
        case: "no notification configuration against a stream that carries none",
        seed: None,
        write: Write::Notification(None),
        by_arn: false,
        wrote: false,
    },
    Case {
        case: "a notification configuration restated on a stream that already holds it",
        seed: Some(Write::Notification(Some(SNS_NOTIFICATION))),
        write: Write::Notification(Some(SNS_NOTIFICATION)),
        by_arn: true,
        wrote: false,
    },
    Case {
        case: "a notification configuration stored on a stream that had none",
        seed: None,
        write: Write::Notification(Some(SNS_NOTIFICATION)),
        by_arn: true,
        wrote: true,
    },
    Case {
        case: "a notification configuration restated with a different Status",
        seed: Some(Write::Notification(Some(SNS_NOTIFICATION))),
        write: Write::Notification(Some(DISABLED_NOTIFICATION)),
        by_arn: false,
        wrote: true,
    },
    Case {
        case: "a notification configuration restated with a different destination",
        seed: Some(Write::Notification(Some(SNS_NOTIFICATION))),
        write: Write::Notification(Some(REDIRECTED_NOTIFICATION)),
        by_arn: true,
        wrote: true,
    },
    Case {
        case: "a notification configuration cleared from a stream that carries one",
        seed: Some(Write::Notification(Some(SNS_NOTIFICATION))),
        write: Write::Notification(None),
        by_arn: false,
        wrote: true,
    },
    Case {
        case: "no image-generation configuration against a stream that carries none",
        seed: None,
        write: Write::Image(None),
        by_arn: true,
        wrote: false,
    },
    Case {
        case: "an image-generation configuration restated on a stream that already holds it",
        seed: Some(Write::Image(Some(SAMPLED_IMAGE))),
        write: Write::Image(Some(SAMPLED_IMAGE)),
        by_arn: false,
        wrote: false,
    },
    Case {
        case: "an image-generation configuration restating the default the service materialised",
        seed: Some(Write::Image(Some(DEFAULTED_IMAGE))),
        write: Write::Image(Some(RESTATED_DEFAULT_IMAGE)),
        by_arn: true,
        wrote: false,
    },
    Case {
        case: "an image-generation configuration restated with a different SamplingInterval",
        seed: Some(Write::Image(Some(SAMPLED_IMAGE))),
        write: Write::Image(Some(RESAMPLED_IMAGE)),
        by_arn: false,
        wrote: true,
    },
    Case {
        case: "an image-generation configuration restated with a different JPEGQuality",
        seed: Some(Write::Image(Some(SAMPLED_IMAGE))),
        write: Write::Image(Some(REQUALIFIED_IMAGE)),
        by_arn: true,
        wrote: true,
    },
    Case {
        case: "an image-generation configuration cleared from a stream that carries one",
        seed: Some(Write::Image(Some(SAMPLED_IMAGE))),
        write: Write::Image(None),
        by_arn: false,
        wrote: true,
    },
    Case {
        case: "the media storage of a channel that stores none restated as disabled",
        seed: None,
        write: Write::Storage(Storage::Disabled),
        by_arn: false,
        wrote: false,
    },
    Case {
        case: "the media storage of a channel restated as enabled for the stream it names",
        seed: Some(Write::Storage(Storage::Enabled)),
        write: Write::Storage(Storage::Enabled),
        by_arn: false,
        wrote: false,
    },
    Case {
        case: "the media storage of a channel that stored none enabled for a stream",
        seed: None,
        write: Write::Storage(Storage::Enabled),
        by_arn: false,
        wrote: true,
    },
    Case {
        case: "the media storage of a channel that stored media disabled again",
        seed: Some(Write::Storage(Storage::Enabled)),
        write: Write::Storage(Storage::Disabled),
        by_arn: false,
        wrote: true,
    },
];

/// The records one row runs against: its own stream, and the signaling channel a row that
/// writes a media-storage configuration addresses.
#[derive(Debug)]
struct Records {
    /// The stream's `StreamName`.
    stream: String,
    /// The stream's minted `StreamARN`.
    stream_arn: String,
    /// The channel's `ChannelName` and minted `ChannelARN`, for a row that needs one.
    channel: Option<(String, String)>,
}

impl Records {
    /// The `ChannelARN` of the row's channel.
    fn channel_arn(&self, case: &str) -> &str {
        let (_, arn) = self
            .channel
            .as_ref()
            .unwrap_or_else(|| panic!("case {case:?}: the row writes a channel, so it has one"));
        arn
    }
}

/// RULE: a configuration write that left the stored record exactly as it was wrote nothing,
/// so the record's `Version` is the token it already carried and a caller's earlier read of
/// it is still current; a configuration write that changed the record re-mints the token and
/// makes that earlier read stale.
#[tokio::test]
async fn a_configuration_write_remints_the_record_s_version_only_when_it_wrote() {
    let router = harness();

    // Every record is created before any is waited on, so the activation spans overlap
    // instead of running one after the other.
    let mut records: Vec<Records> = Vec::new();
    for (index, case) in CASES.iter().enumerate() {
        let stream = format!("no-op-config-{index}");
        let stream_arn = create_stream(&router, &stream).await;
        let channel = if matches!(case.write, Write::Storage(_)) {
            let name = format!("no-op-config-channel-{index}");
            let arn = create_channel(&router, &name).await;
            Some((name, arn))
        } else {
            None
        };
        records.push(Records {
            stream,
            stream_arn,
            channel,
        });
    }
    for record in &records {
        poll_until_active(&router, &record.stream).await;
        if let Some((name, _)) = record.channel.as_ref() {
            poll_until_channel_active(&router, name).await;
        }
    }

    for (case, record) in CASES.iter().zip(&records) {
        if let Some(seed) = case.seed {
            let (path, body) = request(seed, case, record);
            let (status, answer) = call(&router, path, body).await;
            assert_eq!(
                status, 200,
                "case {:?}: the seeding write expected HTTP 200, got {status} with {answer:?}",
                case.case
            );
        }

        let quoted = record_version(&router, case, record).await;

        let (path, body) = request(case.write, case, record);
        let (status, answer) = call(&router, path, body).await;
        assert_eq!(
            status, 200,
            "case {:?}: the configuration write expected HTTP 200, got {status} with {answer:?}",
            case.case
        );

        // What the record holds afterwards, read back through the configuration's own
        // reader: a row that asserts the token did not move first has to show the stored
        // configuration is the one the request asked for.
        assert_reads_back(&router, case, record).await;

        let after = record_version(&router, case, record).await;
        assert_modeled_version(case.case, &after);
        if case.wrote {
            assert_ne!(
                after, quoted,
                "case {:?}: a call that wrote the record must re-mint its token, still {after:?}",
                case.case
            );
        } else {
            assert_eq!(
                after, quoted,
                "case {:?}: a call that wrote nothing must leave the token {quoted:?}, got \
                 {after:?}",
                case.case
            );
        }

        // The difference a caller sees: the token read BEFORE the configuration write handed
        // back to the record's own `CurrentVersion`-guarded writer.
        let (status, answer) = guarded_update(&router, case, record, &quoted).await;
        if case.wrote {
            assert_eq!(
                (status, error_code(&answer).as_str()),
                (400, "VersionMismatchException"),
                "case {:?}: the token read before a call that wrote must be stale, got {status} \
                 with {answer:?}",
                case.case
            );
        } else {
            assert_eq!(
                status, 200,
                "case {:?}: the token read before a call that wrote nothing must still satisfy \
                 the guard, got {status} with {answer:?}",
                case.case
            );
        }
    }
}

/// The request one write is sent as: its path, and the body carrying the identifier the row
/// addresses the record by.
fn request(write: Write, case: &Case, record: &Records) -> (&'static str, serde_json::Value) {
    match write {
        Write::Notification(configuration) => (
            "/updateNotificationConfiguration",
            stream_request(
                case,
                record,
                "NotificationConfiguration",
                configuration.map(notification_json),
            ),
        ),
        Write::Image(configuration) => (
            "/updateImageGenerationConfiguration",
            stream_request(
                case,
                record,
                "ImageGenerationConfiguration",
                configuration.map(image_json),
            ),
        ),
        Write::Storage(storage) => (
            "/updateMediaStorageConfiguration",
            serde_json::json!({
                "ChannelARN": record.channel_arn(case.case),
                "MediaStorageConfiguration": storage_json(storage, &record.stream_arn),
            }),
        ),
    }
}

/// A stream-addressed configuration request: the identifier half the row names the stream
/// by, plus `member` when the call carries a structure at all.
fn stream_request(
    case: &Case,
    record: &Records,
    member: &str,
    configuration: Option<serde_json::Value>,
) -> serde_json::Value {
    let mut body = serde_json::Map::new();
    if case.by_arn {
        body.insert(
            "StreamARN".to_string(),
            serde_json::json!(record.stream_arn.clone()),
        );
    } else {
        body.insert(
            "StreamName".to_string(),
            serde_json::json!(record.stream.clone()),
        );
    }
    if let Some(configuration) = configuration {
        body.insert(member.to_string(), configuration);
    }
    serde_json::Value::Object(body)
}

/// One notification configuration, on the wire.
fn notification_json(notification: Notification) -> serde_json::Value {
    serde_json::json!({
        "Status": notification.status,
        "DestinationConfig": { "Uri": notification.uri },
    })
}

/// One image-generation configuration, on the wire: the members a row varies over the fixed
/// `@required` remainder.
fn image_json(image: Image) -> serde_json::Value {
    let mut configuration = serde_json::json!({
        "Status": image.status,
        "ImageSelectorType": "SERVER_TIMESTAMP",
        "DestinationConfig": { "Uri": "s3://kvs-images/stream", "DestinationRegion": "us-east-1" },
        "SamplingInterval": image.sampling_interval,
        "Format": "JPEG",
    });
    if let Some(quality) = image.jpeg_quality {
        configuration[FORMAT_CONFIG_MEMBER] = serde_json::json!({ JPEG_QUALITY_KEY: quality });
    }
    configuration
}

/// The `ImageGenerationConfiguration` member a `JPEGQuality` is carried in.
const FORMAT_CONFIG_MEMBER: &str = "FormatConfig";

/// One media-storage configuration, on the wire: the enabling form names the stream its
/// media is stored in, the disabling form names none.
fn storage_json(storage: Storage, stream_arn: &str) -> serde_json::Value {
    match storage {
        Storage::Disabled => serde_json::json!({ "Status": kvs::state::MEDIA_STORAGE_DISABLED }),
        Storage::Enabled => serde_json::json!({
            "Status": kvs::state::MEDIA_STORAGE_ENABLED,
            "StreamARN": stream_arn,
        }),
    }
}

/// Assert the record reports the configuration the row's call asked it to hold.
async fn assert_reads_back(router: &MultiServiceRouter, case: &Case, record: &Records) {
    let (path, member, expected) = match case.write {
        Write::Notification(configuration) => (
            "/describeNotificationConfiguration",
            "NotificationConfiguration",
            configuration.map(notification_json),
        ),
        Write::Image(configuration) => (
            "/describeImageGenerationConfiguration",
            "ImageGenerationConfiguration",
            // A configuration stored without a `FormatConfig` reads back carrying the
            // documented default the service materialised into it.
            configuration.map(|image| {
                image_json(Image {
                    status: image.status,
                    sampling_interval: image.sampling_interval,
                    jpeg_quality: Some(image.jpeg_quality.unwrap_or(DEFAULT_JPEG_QUALITY)),
                })
            }),
        ),
        Write::Storage(storage) => (
            "/describeMediaStorageConfiguration",
            "MediaStorageConfiguration",
            Some(storage_json(storage, &record.stream_arn)),
        ),
    };
    let body = match case.write {
        Write::Storage(_) => serde_json::json!({ "ChannelARN": record.channel_arn(case.case) }),
        _ => serde_json::json!({ "StreamName": record.stream.clone() }),
    };
    let (status, answer) = call(router, path, body).await;
    assert_eq!(
        status, 200,
        "case {:?}: {path} expected HTTP 200, got {status} with {answer:?}",
        case.case
    );
    let reported = answer.get(member).cloned();
    match expected {
        Some(expected) => assert_eq!(
            reported,
            Some(expected.clone()),
            "case {:?}: expected {member} to read back as {expected:?}, got {answer:?}",
            case.case
        ),
        // A cleared configuration — one the call carried no structure for — reaches the wire
        // as null rather than as a structure.
        None => assert!(
            reported.is_none_or(|value| value.is_null()),
            "case {:?}: expected {member} to read back absent, got {answer:?}",
            case.case
        ),
    }
}

/// The `Version` the record a row addresses reports through its own read.
async fn record_version(router: &MultiServiceRouter, case: &Case, record: &Records) -> String {
    let (path, body, projection) = match case.write {
        Write::Storage(_) => (
            "/describeSignalingChannel",
            serde_json::json!({ "ChannelARN": record.channel_arn(case.case) }),
            "ChannelInfo",
        ),
        _ => (
            "/describeStream",
            serde_json::json!({ "StreamName": record.stream.clone() }),
            "StreamInfo",
        ),
    };
    let (status, answer) = call(router, path, body).await;
    assert_eq!(
        status, 200,
        "case {:?}: {path} expected HTTP 200, got {status} with {answer:?}",
        case.case
    );
    let info = answer
        .get(projection)
        .cloned()
        .unwrap_or_else(|| panic!("case {:?}: {path} returned no {projection}: {answer:?}", case.case));
    member(case.case, &info, "Version")
}

/// The record's own `CurrentVersion`-guarded mutation, quoting `version`.
async fn guarded_update(
    router: &MultiServiceRouter,
    case: &Case,
    record: &Records,
    version: &str,
) -> (u16, serde_json::Value) {
    let (path, body) = match case.write {
        Write::Storage(_) => (
            "/updateSignalingChannel",
            serde_json::json!({
                "ChannelARN": record.channel_arn(case.case),
                "CurrentVersion": version,
                // Inside `MessageTtlSeconds`' modelled `@range` 5..120.
                "SingleMasterConfiguration": { "MessageTtlSeconds": 45 },
            }),
        ),
        _ => (
            "/updateStream",
            serde_json::json!({
                "StreamName": record.stream.clone(),
                "CurrentVersion": version,
                "DeviceName": "cam",
            }),
        ),
    };
    call(router, path, body).await
}

/// Create the stream `name`, retaining media, and return its `StreamARN`.
async fn create_stream(router: &MultiServiceRouter, name: &str) -> String {
    let (status, body) = call(
        router,
        "/createStream",
        serde_json::json!({ "StreamName": name, "DataRetentionInHours": RETENTION_IN_HOURS }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case create stream {name:?}: expected HTTP 200, got {status} with {body:?}"
    );
    member(&format!("create stream {name}"), &body, "StreamARN")
}

/// Create the signaling channel `name` and return its `ChannelARN`.
async fn create_channel(router: &MultiServiceRouter, name: &str) -> String {
    let (status, body) = call(
        router,
        "/createSignalingChannel",
        serde_json::json!({ "ChannelName": name }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case create channel {name:?}: expected HTTP 200, got {status} with {body:?}"
    );
    member(&format!("create channel {name}"), &body, "ChannelARN")
}

/// The string member `name` of `value`.
fn member(case: &str, value: &serde_json::Value, name: &str) -> String {
    value
        .get(name)
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: no string {name:?} in {value:?}"))
        .to_string()
}

/// Assert a token still satisfies the modelled `Version` shape — `@length` 1..64 over
/// `@pattern` `^[a-zA-Z0-9]+$` — so what a record reports is a token the next caller can
/// quote, whether or not this call re-minted it.
fn assert_modeled_version(case: &str, token: &str) {
    assert!(
        token.chars().all(|symbol| symbol.is_ascii_alphanumeric()),
        "case {case:?}: a token must satisfy ^[a-zA-Z0-9]+$, got {token:?}"
    );
    let length = token.chars().count();
    assert!(
        (VERSION_MIN_LENGTH..=VERSION_MAX_LENGTH).contains(&length),
        "case {case:?}: expected a length within {VERSION_MIN_LENGTH}..={VERSION_MAX_LENGTH}, got \
         {length} in {token:?}"
    );
}
