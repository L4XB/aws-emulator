// SPDX-License-Identifier: CC0-1.0

//! Whether the KMS key a vault create NAMES is one this service can encrypt a
//! vault under, asked of the service that owns keys.
//!
//! # The rule this module implements
//!
//! A vault is encrypted by asking its key for a data key and sealing the vault's
//! recovery points under it, so the key a create names has to be a key KMS would
//! perform that operation with: a SYMMETRIC ENCRYPTION key
//! ([`::service_common::kms_key::SYMMETRIC_ENCRYPTION_KEY_SPEC`]) in a key state
//! that admits cryptographic use. A create naming any other key is refused as
//! that member's value, with no vault written, so no later read reports a vault
//! whose key could never seal anything.
//!
//! The model types `EncryptionKeyArn` as `ARN` with no key-spec or key-state
//! constraint — the FORM is all the framework can hold a value to
//! ([`super::rejected_arn`]) — and which kind of key an ARN names, and which
//! state that key is in, are facts only KMS holds. So they are asked of this
//! emulator's own KMS, through the tree's one reading of a caller-supplied key
//! identifier ([`::service_common::kms_key::described_key`]), BEFORE this
//! service's store is reached.
//!
//! Nothing is refused on evidence this emulator does not have: an answer that is
//! not KMS stating a fact about the key — no KMS mounted beside this service, a
//! fault, a key of another account, which is not this emulator's to hold, an
//! answer that could not be read — leaves the create accepted on the value's
//! form, the same bar the approval team a vault is put under is held to
//! ([`super::rejected_approval_team`]).
//!
//! The two refusals a key earns are worded as the service refusing them words
//! them: one opening ([`INVALID_KEY_PREFIX`]) and then what is wrong with the
//! key — the key spec KMS reports, for a key of a kind no data key is generated
//! under, and KMS's own sentence about the key's state
//! ([`::service_common::kms_key::key_state_sentence`]) for a key whose state
//! admits no use. The kind is read FIRST: it is a fact of the key's metadata,
//! while the state is what stops the cryptographic call that follows it.
//!
//! Asked with NO store guard of this service held.

use ::service_common::kms_key::{DescribedKey, KeyAnswer};

use crate::ops::types::InvalidParameterValueException;

/// What every refusal of the key a vault create named opens with — fixed text,
/// stated before whatever makes that key one AWS Backup cannot use.
const INVALID_KEY_PREFIX: &str = "Invalid Key provided by the user. ";

/// The member every vault create names its key through, which is the member a
/// refusal of that key reports (`Context`).
const ENCRYPTION_KEY_ARN: &str = "EncryptionKeyArn";

/// The modelled refusal a vault create earns for naming a KMS key AWS Backup
/// cannot encrypt a vault under, or `None` when the key is one it can — and when
/// the create named no key at all, which is the optional member being absent.
///
/// The ONE check every vault create runs on the key it was handed, so two creates
/// cannot accept two different sets of keys. Call it with NO store of this
/// service held: it awaits the hop that asks KMS.
pub async fn rejected_encryption_key(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    encryption_key_arn: Option<&str>,
) -> Option<InvalidParameterValueException> {
    let identifier = encryption_key_arn?;
    let KeyAnswer::Described(key) =
        ::service_common::kms_key::described_key(ctx, region, identifier).await
    else {
        // KMS stated no fact about this key, so nothing about it is refused.
        return None;
    };
    let sentence = unusable_key_sentence(&key)?;
    Some(InvalidParameterValueException {
        code: Some(super::ERROR_CODE_INVALID_PARAMETER_VALUE.to_string()),
        message: Some(format!("{INVALID_KEY_PREFIX}{sentence}")),
        context: Some(ENCRYPTION_KEY_ARN.to_string()),
        ..Default::default()
    })
}

/// Why the key KMS described is one no vault can be encrypted under, as the
/// sentence that follows [`INVALID_KEY_PREFIX`] — and `None` for a key KMS
/// reported as a usable symmetric encryption key.
fn unusable_key_sentence(key: &DescribedKey) -> Option<String> {
    let symmetric = ::service_common::kms_key::SYMMETRIC_ENCRYPTION_KEY_SPEC;
    // The kind of key the metadata reports: anything but the symmetric
    // encryption spec — an asymmetric key, whose material is a key pair, and a
    // MAC key, which authenticates rather than encrypts — generates no data key,
    // so the spec is named as KMS reports it beside the one spec that is
    // supported. A spec KMS stated none of decides nothing.
    if let Some(spec) = key.key_spec.as_deref() {
        if spec != symmetric {
            return Some(format!(
                "CustomerMasterKeySpec of type {spec} is not supported. Please use type of \
                 {symmetric}."
            ));
        }
    }
    // Then the state: a key of the right kind still performs nothing while its
    // state admits no cryptographic use, and the sentence for that is KMS's own
    // — the key's ARN and the state as prose — so a state this emulator has no
    // case for is still worded the same way.
    let state = key.state_that_admits_no_use()?;
    Some(::service_common::kms_key::key_state_sentence(
        &key.key_arn,
        state,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A `DescribedKey` as KMS would report one, for the facts a case varies.
    fn described(key_spec: Option<&str>, key_state: Option<&str>) -> DescribedKey {
        DescribedKey {
            key_arn: "arn:aws:kms:us-west-2:000000000000:key/\
                      11111111-2222-3333-4444-555555555555"
                .to_string(),
            key_state: key_state.map(str::to_string),
            key_spec: key_spec.map(str::to_string),
            key_usage: None,
            key_manager: None,
        }
    }

    /// The sentence each class of key earns: the key spec is named for every
    /// spec that is not the symmetric encryption one (the rows span the
    /// asymmetric specs `::service_common::kms_key::ASYMMETRIC_KEY_SPECS` lists
    /// and an HMAC spec, which is symmetric but encrypts nothing), the state is
    /// worded as KMS words it for every state that admits no use
    /// (`::service_common::kms_key::STATES_THAT_ADMIT_NO_USE`), and a usable
    /// symmetric key earns none.
    #[test]
    fn a_key_is_refused_for_its_kind_before_its_state() {
        let arn = described(None, None).key_arn;
        /// One case: what it is, the key spec and key state KMS reports for the
        /// key, and the sentence that key earns.
        struct Row {
            case: &'static str,
            key_spec: Option<&'static str>,
            key_state: Option<&'static str>,
            sentence: Option<String>,
        }

        /// One row of the table, written positionally.
        fn row(
            case: &'static str,
            key_spec: Option<&'static str>,
            key_state: Option<&'static str>,
            sentence: Option<String>,
        ) -> Row {
            Row {
                case,
                key_spec,
                key_state,
                sentence,
            }
        }

        let rows = vec![
            row(
                "a symmetric encryption key, enabled",
                Some("SYMMETRIC_DEFAULT"),
                Some("Enabled"),
                None,
            ),
            row("a key KMS stated nothing about", None, None, None),
            row(
                "an RSA key pair",
                Some("RSA_2048"),
                Some("Enabled"),
                Some(
                    "CustomerMasterKeySpec of type RSA_2048 is not supported. Please use type of \
                     SYMMETRIC_DEFAULT."
                        .to_string(),
                ),
            ),
            row(
                "an elliptic-curve key pair",
                Some("ECC_NIST_P521"),
                Some("Enabled"),
                Some(
                    "CustomerMasterKeySpec of type ECC_NIST_P521 is not supported. Please use \
                     type of SYMMETRIC_DEFAULT."
                        .to_string(),
                ),
            ),
            row(
                "a MAC key",
                Some("HMAC_384"),
                Some("Enabled"),
                Some(
                    "CustomerMasterKeySpec of type HMAC_384 is not supported. Please use type of \
                     SYMMETRIC_DEFAULT."
                        .to_string(),
                ),
            ),
            row(
                "a disabled symmetric key",
                Some("SYMMETRIC_DEFAULT"),
                Some("Disabled"),
                Some(format!("{arn} is disabled.")),
            ),
            row(
                "a symmetric key whose deletion is scheduled",
                Some("SYMMETRIC_DEFAULT"),
                Some("PendingDeletion"),
                Some(format!("{arn} is pending deletion.")),
            ),
            row(
                "a symmetric key waiting for imported material",
                Some("SYMMETRIC_DEFAULT"),
                Some("PendingImport"),
                Some(format!("{arn} is pending import.")),
            ),
            row(
                // Both wrong at once: the kind is what the refusal names, since
                // it is read before the state.
                "a disabled RSA key pair",
                Some("RSA_4096"),
                Some("Disabled"),
                Some(
                    "CustomerMasterKeySpec of type RSA_4096 is not supported. Please use type of \
                     SYMMETRIC_DEFAULT."
                        .to_string(),
                ),
            ),
            row(
                "a state this emulator has no case for",
                Some("SYMMETRIC_DEFAULT"),
                Some("SomethingElse"),
                None,
            ),
        ];

        for Row {
            case,
            key_spec,
            key_state,
            sentence,
        } in rows
        {
            let actual = unusable_key_sentence(&described(key_spec, key_state));
            assert_eq!(
                actual, sentence,
                "case {case:?}: expected the sentence {sentence:?}, got {actual:?}"
            );
        }
    }
}
