// SPDX-License-Identifier: CC0-1.0

//! The members a destination configuration cannot leave out once it turns a feature ON.
//!
//! The model declares each of these members optional and states the requirement in PROSE
//! instead, because the requirement is conditional: the member is required only when another
//! member of the same block says the feature is in use, which no `@required` trait can
//! express. So every one of them passes the request boundary, and it is the DESTINATION that
//! cannot be built from what was supplied:
//!
//! * "The CloudWatch group name for logging. This value is required if CloudWatch logging is
//!   enabled" (`CloudWatchLoggingOptions$LogGroupName`), and the same sentence for
//!   `LogStreamName` — a destination that reports into CloudWatch Logs has to say WHERE, so
//!   an enabled block naming no log group, or no log stream, describes a report channel
//!   Firehose has nowhere to open;
//! * "This parameter is required if `Enabled` is set to true" for each of
//!   `DataFormatConversionConfiguration`'s `SchemaConfiguration`, `InputFormatConfiguration`
//!   and `OutputFormatConfiguration` — conversion reads the column information from a Glue
//!   table, deserializes with the one and serializes with the other, so a conversion missing
//!   any of the three could never be performed.
//!
//! Firehose decides this while the configuration is being SUBMITTED, exactly as it decides
//! the cross-member rules beside it ([`super::destination_rules`]): the create that carries
//! such a configuration registers no stream and the update that carries one leaves the
//! destination it had. Asked as ONE question ([`incomplete_destination`]) by both paths that
//! write a destination configuration (`CreateDeliveryStream`, `UpdateDestination`), over the
//! configuration that ends up IN FORCE, and reported as the modelled
//! `InvalidArgumentException` both paths answer an argument fault with.

use crate::ops::types::{
    CloudWatchLoggingOptions, DataFormatConversionConfiguration, S3DestinationConfiguration,
};
use crate::state::DestinationConfigKind;

/// Which member a destination configuration leaves out that the feature it turns on cannot be
/// built without, worded as the refusal states it; `None` for a configuration Firehose builds.
///
/// The question is about the configuration as it is IN FORCE, which is what the delivery path
/// would act on: an update replaces a whole block of this kind — a supplied
/// `CloudWatchLoggingOptions` stands for the channel as a whole — so what is judged is the
/// block the destination ends up with.
#[must_use]
pub fn incomplete_destination(config: &DestinationConfigKind) -> Option<String> {
    unnamed_logging_target(config).or_else(|| incomplete_format_conversion(config))
}

/// The refusal for the first CloudWatch logging block of `config` that is enabled while naming
/// no log group or no log stream; `None` when every block it holds names both, and for one
/// that reports nothing.
fn unnamed_logging_target(config: &DestinationConfigKind) -> Option<String> {
    logging_blocks(config)
        .into_iter()
        .find_map(unnamed_logging_block)
}

/// The same question for ONE block.
///
/// A block whose `Enabled` is not `true` reports nothing — "Enables or disables CloudWatch
/// logging" (`CloudWatchLoggingOptions$Enabled`), which the model gives no default — so the
/// names it carries, or carries not, gate nothing: such a block is stored as it was supplied
/// and a later update can turn it on once it names both.
fn unnamed_logging_block(options: &CloudWatchLoggingOptions) -> Option<String> {
    if options.enabled != Some(true) {
        return None;
    }
    if names_nothing(options.log_group_name.as_deref()) {
        return Some(crate::service::CLOUDWATCH_LOG_GROUP_NAME_REQUIRED_MESSAGE.to_string());
    }
    if names_nothing(options.log_stream_name.as_deref()) {
        return Some(crate::service::CLOUDWATCH_LOG_STREAM_NAME_REQUIRED_MESSAGE.to_string());
    }
    None
}

/// Whether `value` names nothing: the member is absent, or carries a value that is no name at
/// all.
///
/// Both members' own modelled length starts at zero and their patterns admit a blank string,
/// so a request CAN carry one past the boundary — and a blank one names no log group and no
/// log stream, which is what the requirement is about.
fn names_nothing(value: Option<&str>) -> bool {
    value.is_none_or(|value| value.trim().is_empty())
}

/// Every `CloudWatchLoggingOptions` block the configuration `config` holds: the destination's
/// own, and the one on each nested Amazon S3 location it delivers or backs up through.
///
/// Each is the same modelled shape with the same meaning — "the Amazon CloudWatch logging
/// options for your Firehose stream" — so one rule answers for all of them, whichever member
/// of whichever destination kind carried the block.
fn logging_blocks(config: &DestinationConfigKind) -> Vec<&CloudWatchLoggingOptions> {
    config
        .cloud_watch_logging_options()
        .into_iter()
        .chain(
            nested_s3_locations(config)
                .into_iter()
                .filter_map(|nested| nested.cloud_watch_logging_options.as_ref()),
        )
        .collect()
}

/// Every nested Amazon S3 location `config` carries, in the order the destination's own shape
/// declares them: the intermediate or backup location a destination of another kind delivers
/// through (`S3Configuration`), and the `S3BackupConfiguration` an extended Amazon S3 or
/// Amazon Redshift destination backs its records up to beside its own location.
fn nested_s3_locations(config: &DestinationConfigKind) -> Vec<&S3DestinationConfiguration> {
    match config {
        // A plain Amazon S3 destination IS the location, so it nests none.
        DestinationConfigKind::S3(_) => Vec::new(),
        DestinationConfigKind::ExtendedS3(config) => {
            config.s3_backup_configuration.as_ref().into_iter().collect()
        }
        DestinationConfigKind::Redshift(config) => ::std::iter::once(&config.s3_configuration)
            .chain(config.s3_backup_configuration.as_ref())
            .collect(),
        DestinationConfigKind::Elasticsearch(config) => vec![&config.s3_configuration],
        DestinationConfigKind::AmazonOpenSearchService(config) => vec![&config.s3_configuration],
        DestinationConfigKind::Splunk(config) => vec![&config.s3_configuration],
        DestinationConfigKind::HttpEndpoint(config) => vec![&config.s3_configuration],
        DestinationConfigKind::Snowflake(config) => vec![&config.s3_configuration],
        DestinationConfigKind::AmazonOpenSearchServerless(config) => vec![&config.s3_configuration],
        DestinationConfigKind::Iceberg(config) => vec![&config.s3_configuration],
    }
}

/// The refusal for a destination whose format conversion is in force while one of the members
/// it cannot run without is absent; `None` for a destination that converts nothing, or that
/// carries all three.
///
/// Format conversion is a member of the EXTENDED Amazon S3 destination alone — no other
/// destination shape of the model declares it — so no other destination can break this rule.
fn incomplete_format_conversion(config: &DestinationConfigKind) -> Option<String> {
    let DestinationConfigKind::ExtendedS3(config) = config else {
        return None;
    };
    let conversion = config.data_format_conversion_configuration.as_ref()?;
    // "Defaults to `true`. Set it to `false` if you want to disable format conversion while
    // preserving the configuration details" (`DataFormatConversionConfiguration$Enabled`), so
    // carrying the block is asking for conversion unless `Enabled` says otherwise — read the
    // same way every other reader of this block reads it
    // ([`super::destination_defaults::extended_s3_default_size_in_mbs`]). A block switched OFF
    // keeps whatever details it holds, which is what that sentence preserves them for.
    if conversion.enabled == Some(false) {
        return None;
    }
    absent_conversion_member(conversion)
}

/// Which member conversion cannot run without the conversion `conversion` does not carry, as
/// the refusal names it.
///
/// The three the model states the requirement for, each spelled as it declares it and in the
/// order the shape declares them (`smithy_query(query="shape",
/// shape="DataFormatConversionConfiguration")`): the Glue table the column information comes
/// from, the deserializer the records are read with and the serializer the object is written
/// with.
fn absent_conversion_member(conversion: &DataFormatConversionConfiguration) -> Option<String> {
    let carried: [(&str, bool); 3] = [
        (
            "SchemaConfiguration",
            conversion.schema_configuration.is_some(),
        ),
        (
            "InputFormatConfiguration",
            conversion.input_format_configuration.is_some(),
        ),
        (
            "OutputFormatConfiguration",
            conversion.output_format_configuration.is_some(),
        ),
    ];
    carried
        .into_iter()
        .find(|(_, carried)| !carried)
        .map(|(member, _)| crate::service::absent_required_member_message(member))
}
