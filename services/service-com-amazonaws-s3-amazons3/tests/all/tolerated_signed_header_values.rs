// SPDX-License-Identifier: CC0-1.0

//! The boundary of the rule [`super::signed_request_bytes_as_sent`] pins: WHICH readings of a
//! signed header's value a signed request may be verified under, and which ones it may not.
//!
//! SigV4 states each signed header's value "trimmed of excess white space before and after,
//! with sequential spaces converted into a single space" (AWS General Reference, *Create a
//! canonical request*), over the bytes the request put on the wire. Two readings of a value
//! are therefore not this request's canonical form, and a signature taken over either of
//! them is not this request's signature:
//!
//! * one that folds only the SPACE byte, leaving a horizontal tab inside the value where it
//!   stands: the white space the fold is about is every white space byte a field value may
//!   carry;
//! * one that re-encodes the value's bytes as the UTF-8 spelling of the ISO-8859-1 characters
//!   they are, where the canonical request is hashed over the bytes as RECEIVED.
//!
//! Each is refused 403 `SignatureDoesNotMatch` in AWS's own words, and the write it carried
//! stores nothing.
//!
//! Pinned beside the positive rule because the two together are the rule: a service that
//! tolerated every reading of a value would verify a signature no sender of this request
//! computed, and one that tolerated only the sender's own reading refuses the senders this
//! suite's sibling admits.

use super::signature_refusal_wording::SIGNATURE_MISMATCH_MESSAGE;
use super::signed_request_bytes_as_sent::{
    emulator_holding, keys_in, send, Reading, Signed, ISO_8859_1_DISPOSITION,
};

/// A user-metadata value whose bytes are ISO-8859-1 and not UTF-8: a name carrying accented
/// letters, as a client whose locale is that encoding spells it.
const ISO_8859_1_METADATA: &[u8] = b"Jos\xe9 N\xfa\xf1ez";

/// One row: the case, the header the value travels in, the value as sent, the reading its
/// signer took, and whether that reading differs from this request's canonical form, i.e.
/// whether the signature it computed is the wrong one.
type Row<'a> = (&'a str, &'a str, &'a [u8], Reading, bool);

/// RULE: a signature taken over a reading of a signed value SigV4 does not state is not this
/// request's signature, so the request is refused and nothing is stored.
///
/// The rows differ along what decides whether the sender's reading changed anything: the
/// white space the value carries (an interior tab, a tab among single spaces, a run of
/// spaces which both folds treat alike), the bytes it carries (ISO-8859-1 bytes, whose text
/// reading is another string, and plain ASCII, whose text reading is the same string), and
/// the header it travels in (a user-metadata one and a modelled one).
#[tokio::test]
async fn a_signature_over_a_reading_sigv4_does_not_state_is_refused() {
    let bucket = "uncanonical-header-bytes";
    let mut emulator = emulator_holding(bucket).await;

    let rows: [Row<'_>; 6] = [
        (
            "an interior tab, left unfolded",
            "x-amz-meta-note",
            b"left\tright",
            Reading::SpacesOnly,
            true,
        ),
        (
            "a tab among spaces, left unfolded",
            "x-amz-meta-note",
            b"left \t right",
            Reading::SpacesOnly,
            true,
        ),
        (
            "a run of spaces, which both folds treat alike",
            "x-amz-meta-note",
            b"left   right",
            Reading::SpacesOnly,
            false,
        ),
        (
            "ISO-8859-1 metadata bytes signed as the text they spell",
            "x-amz-meta-note",
            ISO_8859_1_METADATA,
            Reading::CanonicalText,
            true,
        ),
        (
            "a modelled header's ISO-8859-1 bytes signed as that text",
            "content-disposition",
            ISO_8859_1_DISPOSITION,
            Reading::CanonicalText,
            true,
        ),
        (
            "a plain ASCII value, the same string under either reading",
            "x-amz-meta-note",
            b"left right",
            Reading::CanonicalText,
            false,
        ),
    ];

    let mut admitted: Vec<String> = Vec::new();
    for (index, (case, header, value, reading, refused)) in rows.into_iter().enumerate() {
        let key = format!("misread-{index}.txt");
        let answer = send(
            &emulator,
            &Signed {
                method: "PUT",
                path: &format!("/{bucket}/{key}"),
                query: "",
                signs: &[(header, value.to_vec())],
                body: b"the signed bytes",
                declares: None,
                reading,
            },
        )
        .await;
        match refused {
            true => assert_eq!(
                (answer.status, answer.error_code(), answer.error_message()),
                (
                    403,
                    "SignatureDoesNotMatch".to_string(),
                    SIGNATURE_MISMATCH_MESSAGE.to_string()
                ),
                "case {case:?}: expected AWS's signature-mismatch refusal, got {} with body \
                 {:?}",
                answer.status,
                String::from_utf8_lossy(&answer.body)
            ),
            false => {
                assert_eq!(
                    answer.status, 200,
                    "case {case:?}: the two readings agree on this value, so the signature is \
                     this request's, got {} with body {:?}",
                    answer.status,
                    String::from_utf8_lossy(&answer.body)
                );
                admitted.push(key);
            }
        }
    }

    // And the refused writes stored nothing: the bucket holds only the keys the admitted
    // writes made.
    let held = keys_in(&mut emulator, bucket).await;
    assert_eq!(
        held, admitted,
        "a refused write must store nothing, got {held:?}"
    );
}
