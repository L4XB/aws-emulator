// SPDX-License-Identifier: CC0-1.0

//! S3 record framing for the local emulator. Keep upstream separation by default.
//! The opt-in profile models a delimiter appended to each record, including the last.
//! It is a sensitivity experiment and makes no claim about the managed service.

/// Apply the processor to the ordered bytes of a single unconverted S3 object.
pub(crate) fn concatenate<'a>(
    records: impl IntoIterator<Item = &'a [u8]>,
    enabled: bool,
    delimiter: &[u8],
    profile: Option<&str>,
) -> Vec<u8> {
    let terminate = enabled && profile == Some("per-record");
    let mut body = Vec::new();
    for (position, data) in records.into_iter().enumerate() {
        if enabled && !terminate && position > 0 {
            body.extend_from_slice(delimiter);
        }
        body.extend_from_slice(data);
        if terminate {
            body.extend_from_slice(delimiter);
        }
    }
    body
}

#[cfg(test)]
mod tests {
    use super::concatenate;

    fn render(rows: &[&[u8]], enabled: bool, profile: Option<&str>) -> Vec<u8> {
        concatenate(rows.iter().copied(), enabled, b"\n", profile)
    }

    #[test]
    fn default_and_unknown_preserve_separation() {
        for profile in [None, Some(""), Some("separate"), Some("other")] {
            assert_eq!(render(&[b"a", b"b"], true, profile), b"a\nb");
            assert_eq!(render(&[b"a"], true, profile), b"a");
        }
    }

    #[test]
    fn no_processor_leaves_bytes_alone_in_both_profiles() {
        for profile in [None, Some("per-record")] {
            assert_eq!(render(&[b"x\n", b"y", b"z"], false, profile), b"x\nyz");
        }
    }

    #[test]
    fn per_record_appends_even_to_an_already_terminated_record() {
        let profile = Some("per-record");
        assert_eq!(render(&[b"one\n"], true, profile), b"one\n\n");
        assert_eq!(render(&[b"one", b"two"], true, profile), b"one\ntwo\n");
        assert_eq!(render(&[b"one"], true, profile), b"one\n");
    }

    #[test]
    fn empty_batch_and_binary_payloads_are_distinct() {
        let profile = Some("per-record");
        assert!(render(&[], true, profile).is_empty());
        assert_eq!(render(&[b"", b"\x00\xff"], true, profile), b"\n\x00\xff\n");
    }
}
