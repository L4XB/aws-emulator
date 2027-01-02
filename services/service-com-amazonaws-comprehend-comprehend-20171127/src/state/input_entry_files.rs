// SPDX-License-Identifier: CC0-1.0

//! The NAME a run gives one input object it read: the file an analysis job's output
//! entry points back at, and the name a dataset ingestion stores the object under.
//!
//! An `InputDataConfig$S3Uri` is a PREFIX, matched by Amazon S3 byte for byte rather
//! than by path component, so a prefix may stop part-way through an object's own name
//! ("reports/memo-" selects "reports/memo-north.txt"). The name of the object is every
//! byte of its last key component, so only WHOLE key components of the prefix are
//! removed when a run names the object: a client joining a job's output back to the
//! objects it submitted looks the names up as Amazon S3 holds them.
//!
//! [`output_entry_file`] is the ONE place that name is decided, so an entry an analysis
//! job writes, the per-input-file output object it is written to and the copy a dataset
//! ingestion stores cannot disagree about which object a name means.

use super::*;

/// The file an output entry names for the object `key` read under the prefix `input`:
/// the object's key relative to the DIRECTORY the prefix sits in, so an entry points
/// back at the document it was produced from under the name Amazon S3 holds it by.
///
/// A prefix is a byte prefix of a key, not a path, so it is removed only where it ends
/// at a component boundary — the prefix ends with the delimiter, or the rest of the key
/// starts with one. A prefix that stops INSIDE an object's name selects objects by a
/// leading part of their names, and that part belongs to the name, so what is removed
/// is the prefix's own directory component and the name is reported whole.
///
/// An input URI that names ONE file — "if the prefix is a single file, Amazon
/// Comprehend uses that file as input" (`InputDataConfig$S3Uri`) — leaves nothing under
/// the prefix, so the entry names that object.
pub fn output_entry_file<'a>(input: &S3Location, key: &'a str) -> &'a str {
    let prefix = input.key.as_str();
    let rest = key.strip_prefix(prefix);
    let directory_bytes = if prefix.is_empty() || prefix.ends_with('/') {
        // The prefix already names a directory: everything under it is relative to it.
        prefix.len()
    } else if rest.is_some_and(|rest| rest.starts_with('/')) {
        // A directory written without its trailing delimiter, plus that delimiter.
        prefix.len() + 1
    } else {
        // The prefix names the object itself, or stops inside an object's name: what it
        // accounts for is the directory it sits in, up to and including its last
        // delimiter.
        prefix.rfind('/').map_or(0, |slash| slash + 1)
    };
    key.get(directory_bytes.min(key.len())..).unwrap_or(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One row: the submitted input prefix, an object Amazon S3 lists under it, and the
    /// file a run names that object by.
    struct Row {
        case: &'static str,
        prefix: &'static str,
        key: &'static str,
        file: &'static str,
    }

    /// RULE: the file a run names an input object by is the object's key with only
    /// WHOLE components of the submitted prefix removed, so the object's own name is
    /// never shortened.
    ///
    /// The rows differ along what the rule generalises over: where the prefix ends
    /// (at the delimiter, inside a name, at the object itself, at the bucket root) and
    /// how deep the object sits under it.
    const ROWS: &[Row] = &[
        Row {
            case: "a prefix ending at the delimiter",
            prefix: "corpus/",
            key: "corpus/report.txt",
            file: "report.txt",
        },
        Row {
            case: "an object nested under the prefix",
            prefix: "corpus/",
            key: "corpus/2026/04/report.txt",
            file: "2026/04/report.txt",
        },
        Row {
            case: "a prefix stopping inside the object's name",
            prefix: "corpus/memo-",
            key: "corpus/memo-north.txt",
            file: "memo-north.txt",
        },
        Row {
            case: "a prefix that is a leading part of the name at the bucket root",
            prefix: "memo-",
            key: "memo-south.txt",
            file: "memo-south.txt",
        },
        Row {
            case: "a prefix stopping inside a nested object's name",
            prefix: "corpus/2026/inv",
            key: "corpus/2026/invoice.txt",
            file: "invoice.txt",
        },
        Row {
            case: "a directory written without its trailing delimiter",
            prefix: "corpus",
            key: "corpus/report.txt",
            file: "report.txt",
        },
        Row {
            case: "a prefix naming one object",
            prefix: "corpus/report.txt",
            key: "corpus/report.txt",
            file: "report.txt",
        },
        Row {
            case: "a prefix naming one object at the bucket root",
            prefix: "report.txt",
            key: "report.txt",
            file: "report.txt",
        },
        Row {
            case: "the bucket root",
            prefix: "",
            key: "corpus/report.txt",
            file: "corpus/report.txt",
        },
        Row {
            case: "a name that repeats the prefix inside itself",
            prefix: "in/",
            key: "in/in/in.txt",
            file: "in/in.txt",
        },
    ];

    #[test]
    fn an_input_object_is_named_by_its_whole_key_component() {
        for row in ROWS {
            let case = row.case;
            let input = S3Location {
                bucket: "comprehend-bucket".to_string(),
                key: row.prefix.to_string(),
            };
            let file = output_entry_file(&input, row.key);
            assert_eq!(
                file, row.file,
                "case {case:?}: expected the object {:?} under the prefix {:?} to be named \
                 {:?}, got {file:?}",
                row.key, row.prefix, row.file,
            );
        }
    }

    /// RULE, as an invariant over the same rows: the name a run gives an object is a
    /// whole suffix of the key made of whole key components, so the object's last
    /// component survives intact.
    #[test]
    fn a_named_input_object_keeps_its_last_key_component() {
        for row in ROWS {
            let case = row.case;
            let input = S3Location {
                bucket: "comprehend-bucket".to_string(),
                key: row.prefix.to_string(),
            };
            let file = output_entry_file(&input, row.key);
            let name = row.key.split('/').next_back().unwrap_or(row.key);
            assert!(
                file == name || file.ends_with(&format!("/{name}")),
                "case {case:?}: expected the name {name:?} of {:?} to survive whole, got \
                 {file:?}",
                row.key,
            );
            assert!(
                row.key == file || row.key.ends_with(&format!("/{file}")),
                "case {case:?}: expected {file:?} to be whole components of {:?}",
                row.key,
            );
        }
    }
}
