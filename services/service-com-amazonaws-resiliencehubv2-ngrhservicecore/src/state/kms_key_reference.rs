// SPDX-License-Identifier: CC0-1.0

//! Whether the KMS key a resource would be encrypted under is one the key service resolves at
//! all — the lookup every create that takes a `kmsKeyId` runs BEFORE the resource is stored.
//!
//! # The rule
//!
//! `KmsKeyId` is a "KMS key identifier — accepts key ID, key ARN, alias name, or alias ARN"
//! (`smithy_query(query="shape", shape="KmsKeyId")`), and all the model declares about it is
//! an `@length` of 1..2048 — no pattern, and nothing that could say whether a key it names is
//! HELD. So a value that passes this service's own field-format check
//! (`crate::service::body_refusal`) is then RESOLVED against the service that owns keys, and a
//! value that resolves to no key is refused with the modelled `ValidationException` (HTTP 400)
//! before anything is written: a policy, a service or a system created regardless would claim
//! to be encrypted under a key nothing can resolve, and the caller would never learn the
//! identifier was wrong.
//!
//! NOTHING IS DECIDED HERE. The reading of the identifier, the in-process call and the
//! judgement of its answer are the tree's one reading of a caller-supplied key identifier
//! ([`::service_common::kms_key::key_lookup_refusal`]), which resolves an ARN in the Region
//! that ARN names, treats a key of another account as none of this emulator's to hold, and
//! reports only the answers that are about the KEY — so a fault, a throttle or an emulator
//! with no key service mounted refuses nothing. This module says WHICH member this service
//! asks about and how the answer is WORDED, so the creates that take one cannot judge the same
//! value differently.
//!
//! NO CONNECTION IS OPENED BY ANY OF THIS and nothing of the host is read: the question
//! travels over the emulator's own in-process callback
//! ([`smithy_server_runtime::OperationContext::callback`]), exactly as
//! [`super::eks_input_sources`] asks Amazon EKS about a cluster.
//!
//! # What it states
//!
//! This service's backend resolves the identifier with a client of its own, so the sentence a
//! refused create carries is the answer THAT call came back with: the identifier of the
//! answer, then the sentence the key service worded about the key the request named
//! ([`relayed_key_failure`]). Every value in it comes from that answer — the request id is the
//! one the answer carried (per call, never derived from the request), and the key id inside
//! the sentence is the key service's own echo of the identifier — so nothing of this service's
//! wording and nothing synthesised appears in it.

/// How the relayed answer's own identifier is introduced, and what separates it from the
/// sentence the key service worded.
///
/// RECORDED behaviour: the refusal of a `kmsKeyId` that is within `KmsKeyId`'s `@length` and
/// names no key reads `KMS RequestId: <that call's id> - <the key service's sentence>`. Both
/// parts are fixed text for this class; the id and the sentence are the answer's.
const REQUEST_ID_PREFIX: &str = "KMS RequestId: ";
const REASON_SEPARATOR: &str = " - ";

/// The sentence a create is refused with when the key service does not resolve the key
/// `kms_key_id` names, and `None` when nothing it answered says the key is not there —
/// including a request that names no key at all, which is a resource encrypted under no
/// customer managed key and has nothing to ask about.
///
/// `request_region` is the Region the call was signed for, which is where a key named by an id
/// or an alias — an identifier carrying no Region of its own — lives.
///
/// A READ: it asks the emulator's own key service and judges the answer, and changes nothing
/// anywhere.
pub async fn kms_key_refusal(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    request_region: &str,
    kms_key_id: Option<&str>,
) -> Option<crate::ops::types::ValidationException> {
    let identifier = kms_key_id.filter(|value| !value.is_empty())?;
    let refused =
        ::service_common::kms_key::key_lookup_refusal(ctx, request_region, identifier).await?;
    Some(crate::ops::types::ValidationException {
        message: relayed_key_failure(&refused),
        // `reason` classifies the VALUE of a field (invalid, duplicated, missing) and
        // `fieldList` carries a per-field sentence; this refusal is the answer ANOTHER
        // service gave about the key, which neither member states.
        reason: None,
        field_list: None,
    })
}

/// The key service's refusal as this service's backend relays it: the identifier of the answer
/// that refusal came in, then the sentence the key service worded about the key.
///
/// The fixed text is the relay's ([`REQUEST_ID_PREFIX`], [`REASON_SEPARATOR`]); the variable
/// parts are the request id and the sentence of the in-process call that was actually made, so
/// nothing outside this emulator can appear in it.
fn relayed_key_failure(refused: &::service_common::kms_key::RefusedKeyLookup) -> String {
    let ::service_common::kms_key::RefusedKeyLookup {
        message,
        request_id,
        ..
    } = refused;
    format!("{REQUEST_ID_PREFIX}{request_id}{REASON_SEPARATOR}{message}")
}

#[cfg(test)]
mod tests {
    use super::relayed_key_failure;
    use ::service_common::kms_key::RefusedKeyLookup;

    /// RULE: the relayed sentence states the identifier of the answer and then the key
    /// service's own sentence about the key, with nothing of this service's wording around it
    /// and nothing of the request in it beyond what the key service echoed.
    ///
    /// The rows differ along what the rule generalises over: the error class the answer came
    /// under, the FORM of identifier its sentence names (a value that is no key identifier at
    /// all, a key id this endpoint never issued, an alias, an ARN), its length, and the
    /// identifier of the answer.
    #[test]
    fn a_refused_key_lookup_states_the_answers_id_and_the_key_services_sentence() {
        let at_the_length_maximum = "q".repeat(2048);
        let rows: &[(&str, RefusedKeyLookup, String)] = &[
            (
                "a value that is no key identifier at all",
                RefusedKeyLookup {
                    code: "NotFoundException".to_string(),
                    message: "Invalid keyId 'not-a-key'".to_string(),
                    status: 404,
                    request_id: "11111111-2222-4333-8444-555555555555".to_string(),
                },
                "KMS RequestId: 11111111-2222-4333-8444-555555555555 - Invalid keyId \
                 'not-a-key'"
                    .to_string(),
            ),
            (
                "a value at the member's length maximum",
                RefusedKeyLookup {
                    code: "NotFoundException".to_string(),
                    message: format!("Invalid keyId '{at_the_length_maximum}'"),
                    status: 404,
                    request_id: "aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee".to_string(),
                },
                format!(
                    "KMS RequestId: aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee - Invalid keyId \
                     '{at_the_length_maximum}'"
                ),
            ),
            (
                "a key id of the right form that names no key",
                RefusedKeyLookup {
                    code: "NotFoundException".to_string(),
                    message: "Key 'arn:aws:kms:us-east-1:000000000000:key/\
                              00000000-0000-0000-0000-000000000000' does not exist"
                        .to_string(),
                    status: 404,
                    request_id: "99999999-8888-4777-8666-555555555555".to_string(),
                },
                "KMS RequestId: 99999999-8888-4777-8666-555555555555 - Key \
                 'arn:aws:kms:us-east-1:000000000000:key/00000000-0000-0000-0000-000000000000' \
                 does not exist"
                    .to_string(),
            ),
            (
                "an identifier that is no ARN the key service can read",
                RefusedKeyLookup {
                    code: "InvalidArnException".to_string(),
                    message: "Invalid arn arn:aws:kms:us-east-1".to_string(),
                    status: 400,
                    request_id: "0a1b2c3d-4e5f-4061-8233-445566778899".to_string(),
                },
                "KMS RequestId: 0a1b2c3d-4e5f-4061-8233-445566778899 - Invalid arn \
                 arn:aws:kms:us-east-1"
                    .to_string(),
            ),
        ];
        for (case, refused, expected) in rows {
            let relayed = relayed_key_failure(refused);
            assert_eq!(
                relayed, *expected,
                "case {case:?}: expected {expected:?}, got {relayed:?}"
            );
        }
    }
}
