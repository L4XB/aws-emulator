// SPDX-License-Identifier: CC0-1.0

//! The CROSS-MEMBER rules a destination configuration has to satisfy to be written onto a
//! stream — the ones no single member's constraint can state, because each is about two
//! members at once.
//!
//! The model constrains every member on its own (`BufferingHints$SizeInMBs` 1..128,
//! `BufferingHints$IntervalInSeconds` 0..900, `CompressionFormat` as an enumerated type), so
//! each of these combinations passes the request boundary: it is the DESTINATION that cannot
//! be built from them. Firehose decides that while the configuration is being submitted —
//! the delivery an unbuildable destination would make could never be performed — so the
//! create that carries one registers no stream and the update that carries one leaves the
//! destination it had.
//!
//! The rules, each over the configuration that ends up IN FORCE (every hint the request
//! supplied, and the one Firehose applies where it supplied none —
//! [`super::destination_defaults`]):
//!
//! * dynamic partitioning writes ONE object per partition key out of the buffer it assembles,
//!   so the buffer it assembles cannot be a small one: its size has a floor of its own
//!   ([`DYNAMIC_PARTITIONING_SIZE_FLOOR`]) above the one the member's own range states, and
//!   the interval it is held for cannot be the zero that means "write it through"
//!   ([`DYNAMIC_PARTITIONING_INTERVAL_FLOOR`]);
//! * converting the records to Parquet or ORC assembles the delivered object out of the whole
//!   buffer as well, and that object's own encoding is the serializer's — so Firehose does not
//!   also compress it, and a destination that asks for both names an object Firehose has no
//!   single way to write;
//! * the Amazon S3 location a destination BACKS UP records to is never written through, so
//!   its buffering interval has a floor of its own ([`S3_BACKUP_INTERVAL_FLOOR`]) above the
//!   zero the member's range admits.
//!
//! Asked as ONE question ([`unbuildable_destination`]) by both paths that write a destination
//! configuration (`CreateDeliveryStream`, `UpdateDestination`), exactly as the prefix grammar
//! beside it is ([`super::prefix_expression`]), and reported as the modelled
//! `InvalidArgumentException` both paths answer an argument fault with.

use crate::ops::types::{ExtendedS3DestinationConfiguration, S3DestinationConfiguration};
use crate::state::destination_defaults::{extended_s3_buffering_hints, DEFAULT_INTERVAL_IN_SECONDS, DEFAULT_SIZE_IN_MBS};
use crate::state::DestinationConfigKind;

/// The smallest `BufferingHints$SizeInMBs` a destination that partitions its objects
/// dynamically is buffered to, above the 1 MiB the member's own range admits.
///
/// A floor of the SERVICE and not of the model — no trait states it, and the refusal that
/// does is what this value comes from — so it is recorded behaviour, stated in the sentence
/// `crate::service::dynamic_partitioning_floor_message` words.
pub const DYNAMIC_PARTITIONING_SIZE_FLOOR: i32 = 64;

/// The smallest `BufferingHints$IntervalInSeconds` such a destination is buffered for: the
/// member's range admits a zero interval — a record written through as it arrives — and an
/// object assembled per partition key is never written through.
///
/// Recorded behaviour for the same reason as the size floor above, and stated in the same
/// sentence.
pub const DYNAMIC_PARTITIONING_INTERVAL_FLOOR: i32 = 60;

/// The compression format a destination whose records Firehose converts to Parquet or ORC
/// delivers its objects in: the serializer writes the object, so Firehose compresses nothing
/// on top of it. The one format the refusal for that pair names
/// (`crate::service::CONVERSION_COMPRESSION_MESSAGE`), and a value of the modelled
/// `CompressionFormat` type.
pub const CONVERTED_OBJECT_COMPRESSION_FORMAT: &str = "UNCOMPRESSED";

/// Why Firehose could not build the destination `config` describes, worded as the refusal
/// states it; `None` for a configuration it builds.
///
/// The question is about the configuration as it is IN FORCE, which is what the delivery path
/// would act on: a hint the request left out is the one Firehose applies for this destination,
/// so a create that names no buffering is judged by the buffer it really gets.
#[must_use]
pub fn unbuildable_destination(config: &DestinationConfigKind) -> Option<String> {
    // The buffering of the Amazon S3 location a destination BACKS UP to is bounded for every
    // destination kind, so it is asked before the two rules below, which are about members
    // only the extended Amazon S3 destination declares.
    if let Some(message) = unbufferable_s3_backup(config) {
        return Some(message);
    }
    // Dynamic partitioning and format conversion are members of the EXTENDED Amazon S3
    // destination alone — no other destination shape of the model declares either — so no
    // other destination can break one of these rules.
    let DestinationConfigKind::ExtendedS3(config) = config else {
        return None;
    };
    unbuffered_dynamic_partitioning(config).or_else(|| compressed_conversion(config))
}

/// The smallest `BufferingHints$IntervalInSeconds` the Amazon S3 location a destination backs
/// its records up to is buffered for, and the largest.
///
/// The member's own range admits a zero interval — a record written through as it arrives —
/// but a BACKUP location is not written through: Firehose holds its buffer for at least a
/// minute. A floor of the service and not of the model, so recorded behaviour, stated in the
/// sentence `crate::service::S3_BACKUP_BUFFERING_MESSAGE` words together with the bounds the
/// member's own range already carries.
pub const S3_BACKUP_INTERVAL_FLOOR: i32 = 60;
/// See [`S3_BACKUP_INTERVAL_FLOOR`]: the longest interval, which is the ceiling of the
/// member's own modelled range (0..900).
pub const S3_BACKUP_INTERVAL_CEILING: i32 = 900;
/// The buffer sizes such a location is buffered to, the bounds of `BufferingHints$SizeInMBs`'
/// own modelled range (1..128) — stated by the same sentence, so they are read from here.
pub const S3_BACKUP_SIZE_FLOOR: i32 = 1;
/// See [`S3_BACKUP_SIZE_FLOOR`].
pub const S3_BACKUP_SIZE_CEILING: i32 = 128;

/// The refusal a destination whose Amazon S3 BACKUP location is buffered outside the bounds
/// Firehose supports for one earns; `None` when it backs records up to no Amazon S3 location,
/// or buffers that location inside them.
///
/// Judged over the hints IN FORCE on that location, like every rule in this module: a backup
/// location that named none is buffered by what Firehose applies for it
/// ([`DEFAULT_INTERVAL_IN_SECONDS`] / [`DEFAULT_SIZE_IN_MBS`]), which is inside the bounds.
fn unbufferable_s3_backup(config: &DestinationConfigKind) -> Option<String> {
    let outside = |value: Option<i32>, floor: i32, ceiling: i32, default: i32| {
        let value = value.unwrap_or(default);
        value < floor || value > ceiling
    };
    s3_backup_locations(config).into_iter().find_map(|backup| {
        let hints = backup.buffering_hints.as_ref();
        let refused = outside(
            hints.and_then(|hints| hints.interval_in_seconds),
            S3_BACKUP_INTERVAL_FLOOR,
            S3_BACKUP_INTERVAL_CEILING,
            DEFAULT_INTERVAL_IN_SECONDS,
        ) || outside(
            hints.and_then(|hints| hints.size_in_m_bs),
            S3_BACKUP_SIZE_FLOOR,
            S3_BACKUP_SIZE_CEILING,
            DEFAULT_SIZE_IN_MBS,
        );
        refused.then(|| crate::service::S3_BACKUP_BUFFERING_MESSAGE.to_string())
    })
}

/// Every Amazon S3 location `config` BACKS UP records to, in the order the destination's own
/// shape declares them.
///
/// A destination whose own target is not Amazon S3 backs its records up to the location its
/// required `S3Configuration` names ("The configuration for the backup Amazon S3 location"),
/// and an extended Amazon S3 or Amazon Redshift destination backs them up to the
/// `S3BackupConfiguration` beside its own location. The locations a destination WRITES its
/// records to — a plain or extended Amazon S3 destination's own, the intermediate location an
/// Amazon Redshift destination's `COPY` reads from, and the Apache Iceberg tables' data
/// location — are not backups and keep their members' own ranges.
fn s3_backup_locations(config: &DestinationConfigKind) -> Vec<&S3DestinationConfiguration> {
    match config {
        DestinationConfigKind::S3(_) => Vec::new(),
        DestinationConfigKind::ExtendedS3(config) => {
            config.s3_backup_configuration.as_ref().into_iter().collect()
        }
        DestinationConfigKind::Redshift(config) => {
            config.s3_backup_configuration.as_ref().into_iter().collect()
        }
        DestinationConfigKind::Elasticsearch(config) => vec![&config.s3_configuration],
        DestinationConfigKind::AmazonOpenSearchService(config) => vec![&config.s3_configuration],
        DestinationConfigKind::Splunk(config) => vec![&config.s3_configuration],
        DestinationConfigKind::HttpEndpoint(config) => vec![&config.s3_configuration],
        DestinationConfigKind::Snowflake(config) => vec![&config.s3_configuration],
        DestinationConfigKind::AmazonOpenSearchServerless(config) => vec![&config.s3_configuration],
        DestinationConfigKind::Iceberg(_) => Vec::new(),
    }
}

/// The refusal a destination that partitions dynamically out of a buffer too small, or held
/// for no time at all, earns; `None` when it does not partition dynamically, or when the
/// buffer it assembles is one it can write a partition's object out of.
fn unbuffered_dynamic_partitioning(
    config: &ExtendedS3DestinationConfiguration,
) -> Option<String> {
    if !partitions_dynamically(config) {
        return None;
    }
    let hints = extended_s3_buffering_hints(config);
    if hints
        .size_in_m_bs
        .is_some_and(|size| size < DYNAMIC_PARTITIONING_SIZE_FLOOR)
    {
        return Some(crate::service::dynamic_partitioning_floor_message(
            SIZE_IN_MBS_MEMBER,
            &DYNAMIC_PARTITIONING_SIZE_FLOOR.to_string(),
        ));
    }
    if hints
        .interval_in_seconds
        .is_some_and(|interval| interval < DYNAMIC_PARTITIONING_INTERVAL_FLOOR)
    {
        return Some(crate::service::dynamic_partitioning_floor_message(
            INTERVAL_IN_SECONDS_MEMBER,
            &format!("{DYNAMIC_PARTITIONING_INTERVAL_FLOOR} {INTERVAL_UNIT}"),
        ));
    }
    None
}

/// The refusal a destination that converts its records AND compresses the object earns;
/// `None` when it converts nothing, or leaves the object uncompressed.
fn compressed_conversion(config: &ExtendedS3DestinationConfiguration) -> Option<String> {
    if !converts_records(config) {
        return None;
    }
    let compression = config.compression_format.as_deref()?;
    (compression != CONVERTED_OBJECT_COMPRESSION_FORMAT)
        .then(|| crate::service::CONVERSION_COMPRESSION_MESSAGE.to_string())
}

/// Whether `config` partitions its objects dynamically: the member says so only when it is
/// carried AND enabled ("Specifies that the dynamic partitioning is enabled for this Firehose
/// stream").
fn partitions_dynamically(config: &ExtendedS3DestinationConfiguration) -> bool {
    config
        .dynamic_partitioning_configuration
        .as_ref()
        .is_some_and(|partitioning| partitioning.enabled == Some(true))
}

/// Whether `config` converts its records to Parquet or ORC: the configuration "Defaults to
/// `true`", so carrying it is enough unless `Enabled` says otherwise — read through the one
/// reading of that default ([`super::destination_defaults::conversion_enabled`]).
fn converts_records(config: &ExtendedS3DestinationConfiguration) -> bool {
    config
        .data_format_conversion_configuration
        .as_ref()
        .is_some_and(super::destination_defaults::conversion_enabled)
}

/// The `BufferingHints` members the dynamic-partitioning floors are stated over, spelled as
/// the model declares them: a refusal names the member the way a request writes it.
const SIZE_IN_MBS_MEMBER: &str = "BufferingHints.SizeInMBs";
/// See [`SIZE_IN_MBS_MEMBER`].
const INTERVAL_IN_SECONDS_MEMBER: &str = "BufferingHints.IntervalInSeconds";

/// The unit an interval's floor is stated in. A size's is not stated: the member's own name
/// (`SizeInMBs`) carries it, where the interval's floor is a quantity of time the sentence
/// names.
const INTERVAL_UNIT: &str = "seconds";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{BufferingHints, DataFormatConversionConfiguration, DynamicPartitioningConfiguration};

    /// One row of the buffering table: the case, the hints the request supplied, whether
    /// dynamic partitioning is enabled, and the refusal the configuration earns.
    type BufferingRow = (
        &'static str,
        Option<BufferingHints>,
        Option<bool>,
        Option<String>,
    );

    /// One row of the compression table: the case, the conversion the request carries,
    /// the compression format it names, and whether the pair is refused.
    type CompressionRow = (
        &'static str,
        Option<Option<bool>>,
        Option<&'static str>,
        bool,
    );

    /// One extended Amazon S3 destination, with the two members these rules read.
    fn extended_s3(
        hints: Option<BufferingHints>,
        partitioning: Option<bool>,
        conversion: Option<Option<bool>>,
        compression: Option<&str>,
    ) -> DestinationConfigKind {
        DestinationConfigKind::ExtendedS3(Box::new(ExtendedS3DestinationConfiguration {
            role_arn: "arn:aws:iam::000000000000:role/r".to_string(),
            bucket_arn: "arn:aws:s3:::b".to_string(),
            buffering_hints: hints,
            compression_format: compression.map(str::to_string),
            data_format_conversion_configuration: conversion.map(|enabled| {
                DataFormatConversionConfiguration {
                    enabled,
                    ..DataFormatConversionConfiguration::default()
                }
            }),
            dynamic_partitioning_configuration: partitioning.map(|enabled| {
                DynamicPartitioningConfiguration {
                    enabled: Some(enabled),
                    ..DynamicPartitioningConfiguration::default()
                }
            }),
            ..ExtendedS3DestinationConfiguration::default()
        }))
    }

    /// The hints a case supplies.
    fn hints(size: Option<i32>, interval: Option<i32>) -> Option<BufferingHints> {
        Some(BufferingHints {
            size_in_m_bs: size,
            interval_in_seconds: interval,
        })
    }

    /// RULE: a destination that partitions dynamically is buffered to at least the floor
    /// dynamic partitioning raises each hint to, and the buffer Firehose applies where the
    /// request named none already is.
    #[test]
    fn dynamic_partitioning_raises_both_buffering_floors() {
        // (case, the supplied hints, whether partitioning is enabled, the refusal)
        let rows: &[BufferingRow] = &[
            (
                "the smallest size the member admits, with no partitioning",
                hints(Some(1), Some(60)),
                None,
                None,
            ),
            (
                "that size with partitioning carried but disabled",
                hints(Some(1), Some(60)),
                Some(false),
                None,
            ),
            (
                "one below the floor",
                hints(Some(63), Some(60)),
                Some(true),
                Some(
                    "BufferingHints.SizeInMBs must be at least 64 when Dynamic Partitioning is \
                     enabled."
                        .to_string(),
                ),
            ),
            (
                "the floor itself",
                hints(Some(64), Some(60)),
                Some(true),
                None,
            ),
            (
                "the largest size the member admits",
                hints(Some(128), Some(900)),
                Some(true),
                None,
            ),
            (
                "no hints at all, so the buffer Firehose applies",
                None,
                Some(true),
                None,
            ),
            (
                "a zero interval, which is a record written through",
                hints(Some(64), Some(0)),
                Some(true),
                Some(
                    "BufferingHints.IntervalInSeconds must be at least 60 seconds when Dynamic \
                     Partitioning is enabled."
                        .to_string(),
                ),
            ),
            (
                "an interval below the floor",
                hints(Some(64), Some(59)),
                Some(true),
                Some(
                    "BufferingHints.IntervalInSeconds must be at least 60 seconds when Dynamic \
                     Partitioning is enabled."
                        .to_string(),
                ),
            ),
            (
                "a zero interval with no partitioning, which is admitted",
                hints(Some(5), Some(0)),
                None,
                None,
            ),
        ];
        for (case, supplied, partitioning, expected) in rows {
            let config = extended_s3(supplied.clone(), *partitioning, None, None);
            let actual = unbuildable_destination(&config);
            assert_eq!(
                actual.as_deref(),
                expected.as_deref(),
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a destination whose records Firehose converts delivers the object the serializer
    /// wrote, so it is delivered uncompressed — whichever compression format the request
    /// names instead.
    #[test]
    fn a_converting_destination_compresses_nothing_on_top() {
        // (case, the conversion the request carries, the compression format, the refusal)
        let rows: &[CompressionRow] = &[
            ("no conversion and no compression", None, None, false),
            ("compression with no conversion", None, Some("GZIP"), false),
            ("conversion with no compression named", Some(None), None, false),
            (
                "conversion and the format a converted object is delivered in",
                Some(None),
                Some("UNCOMPRESSED"),
                false,
            ),
            ("conversion and GZIP", Some(None), Some("GZIP"), true),
            ("conversion and ZIP", Some(None), Some("ZIP"), true),
            ("conversion and Snappy", Some(None), Some("Snappy"), true),
            (
                "conversion and Hadoop's Snappy",
                Some(None),
                Some("HADOOP_SNAPPY"),
                true,
            ),
            // `ZSTD` is admitted by this service beyond the model's snapshot
            // (`smithy-model/local-additions.json`), and is a compression like any other.
            ("conversion and ZSTD", Some(None), Some("ZSTD"), true),
            (
                "conversion carried but disabled, beside GZIP",
                Some(Some(false)),
                Some("GZIP"),
                false,
            ),
            (
                "conversion stated as enabled, beside GZIP",
                Some(Some(true)),
                Some("GZIP"),
                true,
            ),
        ];
        for (case, conversion, compression, refused) in rows {
            let config = extended_s3(
                hints(Some(64), Some(60)),
                None,
                *conversion,
                *compression,
            );
            let actual = unbuildable_destination(&config);
            assert_eq!(
                actual.is_some(),
                *refused,
                "case {case:?}: expected refused={refused:?}, got {actual:?}"
            );
            if *refused {
                let stated = actual.unwrap_or_default();
                assert_eq!(
                    stated,
                    crate::service::CONVERSION_COMPRESSION_MESSAGE,
                    "case {case:?}: expected the sentence this rule states, got {stated:?}"
                );
            }
        }
    }

    /// RULE: the dynamic-partitioning and compression rules are about members only the
    /// extended Amazon S3 destination declares, so no destination of another type is refused
    /// by them.
    #[test]
    fn no_other_destination_type_is_judged_by_these_rules() {
        let plain = DestinationConfigKind::S3(Box::new(crate::ops::types::S3DestinationConfiguration {
            role_arn: "arn:aws:iam::000000000000:role/r".to_string(),
            bucket_arn: "arn:aws:s3:::b".to_string(),
            buffering_hints: hints(Some(1), Some(0)),
            compression_format: Some("GZIP".to_string()),
            ..crate::ops::types::S3DestinationConfiguration::default()
        }));
        let actual = unbuildable_destination(&plain);
        assert!(
            actual.is_none(),
            "case \"a plain Amazon S3 destination\": expected no refusal, got {actual:?}"
        );
    }

    /// One plain Amazon S3 location, buffered by `hints`.
    fn s3_location(hints: Option<BufferingHints>) -> crate::ops::types::S3DestinationConfiguration {
        crate::ops::types::S3DestinationConfiguration {
            role_arn: "arn:aws:iam::000000000000:role/r".to_string(),
            bucket_arn: "arn:aws:s3:::b".to_string(),
            buffering_hints: hints,
            ..crate::ops::types::S3DestinationConfiguration::default()
        }
    }

    /// Every destination kind that BACKS UP to an Amazon S3 location, each holding one
    /// buffered by `hints`: the member the backup travels in differs per kind, the rule does
    /// not.
    fn destinations_backing_up_to(hints: Option<BufferingHints>) -> Vec<(&'static str, DestinationConfigKind)> {
        let backup = s3_location(hints);
        vec![
            (
                "an extended Amazon S3 destination's S3BackupConfiguration",
                DestinationConfigKind::ExtendedS3(Box::new(ExtendedS3DestinationConfiguration {
                    role_arn: "arn:aws:iam::000000000000:role/r".to_string(),
                    bucket_arn: "arn:aws:s3:::b".to_string(),
                    s3_backup_configuration: Some(backup.clone()),
                    ..ExtendedS3DestinationConfiguration::default()
                })),
            ),
            (
                "an Amazon Redshift destination's S3BackupConfiguration",
                DestinationConfigKind::Redshift(Box::new(
                    crate::ops::types::RedshiftDestinationConfiguration {
                        s3_configuration: s3_location(None),
                        s3_backup_configuration: Some(backup.clone()),
                        ..crate::ops::types::RedshiftDestinationConfiguration::default()
                    },
                )),
            ),
            (
                "a Splunk destination's S3Configuration",
                DestinationConfigKind::Splunk(Box::new(
                    crate::ops::types::SplunkDestinationConfiguration {
                        s3_configuration: backup.clone(),
                        ..crate::ops::types::SplunkDestinationConfiguration::default()
                    },
                )),
            ),
            (
                "an Amazon OpenSearch Service destination's S3Configuration",
                DestinationConfigKind::AmazonOpenSearchService(Box::new(
                    crate::ops::types::AmazonopensearchserviceDestinationConfiguration {
                        s3_configuration: backup.clone(),
                        ..crate::ops::types::AmazonopensearchserviceDestinationConfiguration::default()
                    },
                )),
            ),
            (
                "an HTTP endpoint destination's S3Configuration",
                DestinationConfigKind::HttpEndpoint(Box::new(
                    crate::ops::types::HttpEndpointDestinationConfiguration {
                        s3_configuration: backup.clone(),
                        ..crate::ops::types::HttpEndpointDestinationConfiguration::default()
                    },
                )),
            ),
        ]
    }

    /// RULE: the Amazon S3 location a destination backs its records up to is buffered inside
    /// the bounds Firehose supports for a backup — an interval of 60 to 900 seconds and a
    /// size of 1 to 128 MiB — whichever member of whichever destination kind carries it, and
    /// the buffer Firehose applies where the request named none already is.
    #[test]
    fn an_s3_backup_is_buffered_inside_the_bounds_a_backup_supports() {
        // (case, the hints the backup location supplies, whether it is refused). The rows
        // differ along the value: each published bound, one past it, the zero the member's
        // own range admits, and nothing supplied at all.
        let rows: &[(&str, Option<BufferingHints>, bool)] = &[
            ("no hints at all, so the buffer Firehose applies", None, false),
            ("the interval floor itself", hints(Some(5), Some(60)), false),
            ("one second below the floor", hints(Some(5), Some(59)), true),
            (
                "the zero interval the member's own range admits",
                hints(Some(5), Some(0)),
                true,
            ),
            ("the interval ceiling itself", hints(Some(5), Some(900)), false),
            ("one second past the ceiling", hints(Some(5), Some(901)), true),
            ("the size floor itself", hints(Some(1), Some(60)), false),
            ("one MiB below the size floor", hints(Some(0), Some(60)), true),
            ("the size ceiling itself", hints(Some(128), Some(900)), false),
            ("one MiB past the size ceiling", hints(Some(129), Some(60)), true),
            (
                "only the size supplied, so the interval Firehose applies",
                hints(Some(1), None),
                false,
            ),
            (
                "only a sub-floor interval supplied",
                hints(None, Some(30)),
                true,
            ),
        ];
        for (value_case, supplied, refused) in rows {
            for (kind, config) in destinations_backing_up_to(supplied.clone()) {
                let case = format!("{kind} with {value_case}");
                let actual = unbuildable_destination(&config);
                assert_eq!(
                    actual.is_some(),
                    *refused,
                    "case {case:?}: expected refused={refused:?}, got {actual:?}"
                );
                if *refused {
                    let stated = actual.unwrap_or_default();
                    assert_eq!(
                        stated,
                        crate::service::S3_BACKUP_BUFFERING_MESSAGE,
                        "case {case:?}: expected the sentence this rule states, got {stated:?}"
                    );
                }
            }
        }
    }

    /// RULE: the bound is on the location a destination BACKS UP to; the locations it writes
    /// its records to keep their members' own ranges, a zero interval included.
    #[test]
    fn a_location_a_destination_writes_to_keeps_its_own_range() {
        let sub_floor = hints(Some(1), Some(0));
        let rows: Vec<(&str, DestinationConfigKind)> = vec![
            (
                "a plain Amazon S3 destination's own location",
                DestinationConfigKind::S3(Box::new(s3_location(sub_floor.clone()))),
            ),
            (
                "an extended Amazon S3 destination's own location",
                DestinationConfigKind::ExtendedS3(Box::new(ExtendedS3DestinationConfiguration {
                    role_arn: "arn:aws:iam::000000000000:role/r".to_string(),
                    bucket_arn: "arn:aws:s3:::b".to_string(),
                    buffering_hints: sub_floor.clone(),
                    ..ExtendedS3DestinationConfiguration::default()
                })),
            ),
            (
                "the intermediate location an Amazon Redshift COPY reads from",
                DestinationConfigKind::Redshift(Box::new(
                    crate::ops::types::RedshiftDestinationConfiguration {
                        s3_configuration: s3_location(sub_floor.clone()),
                        ..crate::ops::types::RedshiftDestinationConfiguration::default()
                    },
                )),
            ),
            (
                "the data location of an Apache Iceberg Tables destination",
                DestinationConfigKind::Iceberg(Box::new(
                    crate::ops::types::IcebergDestinationConfiguration {
                        s3_configuration: s3_location(sub_floor.clone()),
                        ..crate::ops::types::IcebergDestinationConfiguration::default()
                    },
                )),
            ),
        ];
        for (case, config) in rows {
            let actual = unbuildable_destination(&config);
            assert!(
                actual.is_none(),
                "case {case:?}: expected no refusal, got {actual:?}"
            );
        }
    }
}
