// SPDX-License-Identifier: CC0-1.0

//! The `FormatOptions` a dataset's data is interpreted with, as its record holds them.
//!
//! `FormatOptions` is "a set of options that define the structure of either comma-separated
//! value (CSV), Excel, or JSON input" (model: `FormatOptions` with a `Csv`, an `Excel` and a
//! `Json` branch), so the options that APPLY to a dataset are the branch for the format that
//! dataset's data is in — not merely whatever branch a write happened to carry. A write that
//! names a format and leaves its options (or some of their members) out is still read with
//! options: the ones the service settles for that format. Those are settled ONCE, here, at
//! every write, and held on the record, so every read of the dataset reports the options its
//! data is actually interpreted with and a client can round-trip a read into
//! `UpdateDataset` — a PUT that replaces every definition member — without dropping them.
//!
//! This is the same recording the stored outputs of a job go through
//! ([`super::job_execution::recorded_outputs`]): what a resource reports as its
//! configuration is what its reads and writes are performed with.

use super::job_execution::stated_input_format;
use super::tabular_data;
use crate::ops::types::{FormatOptions, Input, JsonOptions};

/// The `FormatOptions` a dataset whose definition carries `format`, `input` and
/// `carried` options is READ with, as the record holds them.
///
/// The branch for the format the record states ([`stated_input_format`]) is materialised:
/// the members the write carried are kept, and each member the service settles for that
/// format is filled in where the write left it out. The other branches stay exactly as the
/// write carried them — a dataset has one format, so only its own branch is settled — and a
/// dataset whose format `FormatOptions` has no branch for (`PARQUET`, `ORC`) or whose record
/// states no format at all gets nothing filled in. `None` where that leaves no option at
/// all: an absent member is what AWS answers for a dataset there are no options for.
pub fn effective_format_options(
    format: Option<&str>,
    input: &Input,
    carried: Option<FormatOptions>,
) -> Option<FormatOptions> {
    let mut options = carried.unwrap_or_default();
    let key = input
        .s3_input_definition
        .as_ref()
        .and_then(|location| location.key.as_deref());
    let stated = stated_input_format(format, key).unwrap_or_default();
    if stated.eq_ignore_ascii_case("CSV") {
        // "Options that define how CSV input is to be interpreted by DataBrew" (model:
        // `FormatOptions$Csv`): the delimiter the records are split on and whether the first
        // one is the header, both of which the read settles when the write names neither
        // ([`tabular_data::DEFAULT_DELIMITER`], [`tabular_data::DEFAULT_HEADER_ROW`]).
        let mut csv = options.csv.unwrap_or_default();
        if csv.delimiter.is_none() {
            csv.delimiter = Some(char::from(tabular_data::DEFAULT_DELIMITER).to_string());
        }
        if csv.header_row.is_none() {
            csv.header_row = Some(tabular_data::DEFAULT_HEADER_ROW);
        }
        options.csv = Some(csv);
    } else if stated.eq_ignore_ascii_case("JSON") {
        // "Options that define how JSON input is to be interpreted by DataBrew" (model:
        // `FormatOptions$Json`): whether the input carries embedded new lines, whose modelled
        // default is `false` (model: `JsonOptions$MultiLine` `@default false`) and which is
        // therefore reported rather than elided.
        options.json.get_or_insert_with(JsonOptions::default);
    }
    if options.csv.is_none() && options.excel.is_none() && options.json.is_none() {
        return None;
    }
    Some(options)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{CsvOptions, S3Location};

    /// An `Input` reading the Amazon S3 object `key`.
    fn s3_input(key: Option<&str>) -> Input {
        Input {
            s3_input_definition: Some(S3Location {
                bucket: "brew-bucket".to_string(),
                key: key.map(ToString::to_string),
                bucket_owner: None,
            }),
            ..Input::default()
        }
    }

    #[test]
    fn a_json_dataset_reports_the_modelled_multi_line_default() {
        let options = effective_format_options(Some("JSON"), &s3_input(Some("in/a.json")), None)
            .expect("a JSON dataset is read with options");
        assert_eq!(
            (
                options.json.map(|json| json.multi_line),
                options.csv.is_some(),
                options.excel.is_some()
            ),
            (Some(false), false, false),
            "case \"JSON, no options carried\": expected only the Json branch at its modelled \
             default"
        );
    }

    #[test]
    fn a_carried_member_is_kept_and_only_the_unset_one_is_settled() {
        let carried = FormatOptions {
            csv: Some(CsvOptions {
                delimiter: Some(";".to_string()),
                header_row: None,
            }),
            ..FormatOptions::default()
        };
        let options = effective_format_options(Some("CSV"), &s3_input(None), Some(carried))
            .and_then(|options| options.csv)
            .expect("a CSV dataset is read with options");
        assert_eq!(
            (options.delimiter.as_deref(), options.header_row),
            (Some(";"), Some(tabular_data::DEFAULT_HEADER_ROW)),
            "case \"CSV, delimiter carried\": expected the carried delimiter kept and the \
             header row settled, got {options:?}"
        );
    }

    #[test]
    fn a_format_with_no_branch_settles_nothing() {
        for format in ["PARQUET", "ORC"] {
            assert!(
                effective_format_options(Some(format), &s3_input(Some("in/a.parquet")), None)
                    .is_none(),
                "case {format:?}: FormatOptions has no branch for this format, so a dataset of \
                 it reports none"
            );
        }
    }
}
