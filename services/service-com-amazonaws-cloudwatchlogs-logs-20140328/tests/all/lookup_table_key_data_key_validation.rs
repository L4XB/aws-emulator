// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for how a LOOKUP TABLE's `kmsKeyId` is validated, and how a KMS refusal of
//! that validation is reported.
//!
//! The rule under test: **CloudWatch Logs validates the `kmsKeyId` a lookup table names by
//! asking KMS for the data key the table's content would be sealed under, so a refusal KMS
//! states for that call refuses the operation with `InvalidParameterException` and the message
//! `Failed to validate KMS key '<the kmsKeyId the request named>': ` followed by the sentence
//! KMS itself stated — creating no table, and changing none.**
//!
//! The reason is what the key is FOR: a lookup table's rows are sealed under a data key the CMK
//! wraps ("The ARN of the KMS key to use to encrypt the lookup table data",
//! `CreateLookupTable$kmsKeyId`), so the question put to KMS is the very call the encryption
//! needs rather than a reading of the key's metadata taken here — and whatever KMS answers it
//! with is what the caller is told, inside this service's own clause for a key it could not
//! validate.
//!
//! CloudWatch Logs and KMS are mounted on ONE shared engine — the same assembly `core/router`
//! performs — so every key a row names is a key KMS itself minted, in the state KMS itself
//! holds, and the sentence each row expects is asked of KMS (`GenerateDataKey`, the call being
//! relayed) rather than reworded here: a row cannot assert wording the two services do not
//! share. Every key carries a policy that lets CloudWatch Logs use it, so the KEY POLICY gate
//! (the subject of `tests/all/lookup_table_cmk_authorization.rs`) decides no row here.
//!
//! The rows span what the rule generalises over — the classes of key KMS refuses a data key
//! for: an asymmetric key pair for encryption (of two RSA sizes), one for signing, one for
//! deriving shared secrets, a symmetric key that performs MACs rather than
//! encryption, a symmetric encryption key KMS holds in a state it cannot be used in, and an
//! identifier of this Region's form KMS holds no key under. The symmetric encryption key, which
//! KMS DOES wrap a data key with, is the row that must still be accepted. Each row is driven
//! through both operations that name a key for a table — `CreateLookupTable` and
//! `UpdateLookupTable` — and each is proved through the read that reports the table back,
//! `GetLookupTable`.
//!
//! The `SM2` key pair is no row: KMS offers that spec "in China Regions only"
//! (`smithy_query(query="doc",shape="CreateKeyRequest",member="KeySpec")`), so no key of it
//! exists at the endpoint this suite signs for — the key pairs above cover the same kind of
//! key.

use serde_json::{json, Value};

use service_com_amazonaws_cloudwatchlogs_logs_20140328::state::lookup_table_arn;

use crate::cmk_key_policy_scope::{key_policy, Emulator, REGION};

/// The code a `kmsKeyId` CloudWatch Logs could not validate is refused with, which both
/// operations model ("A parameter is specified incorrectly").
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The code a read of a table the account does not hold is refused with.
const NOT_FOUND: &str = "ResourceNotFoundException";

/// The CSV body a table is created with, and the body an update would replace it by.
const ORIGINAL_BODY: &str = "user\nalice\n";
const REPLACEMENT_BODY: &str = "user\nbob\ncarol\n";

/// The sentence KMS states for a key whose material cannot wrap a data key at all: "You must
/// use a symmetric encryption KMS key to encrypt data keys. You cannot use an asymmetric KMS key
/// or a key in a custom key store"
/// (`smithy_query(query="doc",shape="GenerateDataKey")`, on the KMS model). Named here only so
/// the asymmetric rows pin the sentence the relay has to carry; every row still takes the
/// sentence from KMS itself.
const ASYMMETRIC_SENTENCE: &str = "You cannot generate a data key with an asymmetric CMK";

/// One row: a key of one kind KMS can mint, in one state KMS can hold it in, and whether KMS
/// wraps a data key with it.
struct Row {
    /// What the row varies, named in every assertion.
    case: &'static str,
    /// The `KeySpec` the key is minted with.
    key_spec: &'static str,
    /// The `KeyUsage` the key is minted with.
    key_usage: &'static str,
    /// Whether the key is disabled after it is minted, which is a state no key encrypts in.
    disabled: bool,
    /// Whether the key names an identifier KMS holds NO key under, rather than a key it minted.
    absent: bool,
    /// Whether KMS wraps a data key with it, which is what lets a table name it.
    usable: bool,
}

impl Row {
    /// A row naming a key KMS mints and holds enabled.
    const fn minted(
        case: &'static str,
        key_spec: &'static str,
        key_usage: &'static str,
        usable: bool,
    ) -> Self {
        Self {
            case,
            key_spec,
            key_usage,
            disabled: false,
            absent: false,
            usable,
        }
    }
}

/// The rows, in the order they are driven.
///
/// The specs and usages are the values the KMS model declares —
/// `smithy_query(query="shape",shape="KeySpec,KeyUsageType")` on
/// `services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json`
/// — so a row names a kind of key KMS really mints rather than a string this suite invented.
fn rows() -> Vec<Row> {
    vec![
        Row::minted(
            "a symmetric encryption key",
            "SYMMETRIC_DEFAULT",
            "ENCRYPT_DECRYPT",
            true,
        ),
        Row::minted(
            "an RSA key pair for encryption and decryption",
            "RSA_2048",
            "ENCRYPT_DECRYPT",
            false,
        ),
        Row::minted(
            "a larger RSA key pair for encryption and decryption",
            "RSA_4096",
            "ENCRYPT_DECRYPT",
            false,
        ),
        Row::minted(
            "an elliptic curve key pair for signing and verification",
            "ECC_NIST_P256",
            "SIGN_VERIFY",
            false,
        ),
        Row::minted(
            "an elliptic curve key pair for deriving shared secrets",
            "ECC_NIST_P384",
            "KEY_AGREEMENT",
            false,
        ),
        Row::minted(
            "an HMAC key, which is symmetric but performs MACs",
            "HMAC_256",
            "GENERATE_VERIFY_MAC",
            false,
        ),
        Row {
            case: "a symmetric encryption key KMS holds disabled",
            key_spec: "SYMMETRIC_DEFAULT",
            key_usage: "ENCRYPT_DECRYPT",
            disabled: true,
            absent: false,
            usable: false,
        },
        Row {
            case: "a key ARN of this Region KMS holds no key under",
            key_spec: "SYMMETRIC_DEFAULT",
            key_usage: "ENCRYPT_DECRYPT",
            disabled: false,
            absent: true,
            usable: false,
        },
    ]
}

/// The identifier a row names: a key KMS minted of that spec and usage — disabled afterwards
/// when the row says so — or, for the absent row, a key ARN of this Region's form KMS holds no
/// key under.
async fn key_of(emulator: &Emulator, row: &Row) -> String {
    if row.absent {
        return ::engine::emulator_arn(
            "kms",
            REGION,
            "key/4b2f1a60-1f2a-4f26-8a3a-1f4d9f0b61c2",
        );
    }
    let (status, parsed) = emulator
        .call(
            "kms",
            "TrentService",
            "CreateKey",
            &json!({
                "Policy": key_policy("logs.amazonaws.com", None),
                "BypassPolicyLockoutSafetyCheck": true,
                "KeySpec": row.key_spec,
                "KeyUsage": row.key_usage,
            }),
        )
        .await;
    assert_eq!(
        status,
        200,
        "case {:?}: CreateKey of a {}/{} key must succeed, got {status} {parsed}",
        row.case,
        row.key_spec,
        row.key_usage
    );
    let key = parsed["KeyMetadata"]["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {:?}: a created key carries an Arn, got {parsed}", row.case))
        .to_string();
    if row.disabled {
        let (status, parsed) = emulator
            .call("kms", "TrentService", "DisableKey", &json!({"KeyId": key}))
            .await;
        assert_eq!(
            status, 200,
            "case {:?}: DisableKey must succeed, got {status} {parsed}",
            row.case
        );
    }
    key
}

/// The sentence KMS itself states when asked for the data key a lookup table's content would be
/// sealed under: the `GenerateDataKey` call CloudWatch Logs relays, put to KMS directly, so a
/// row asserts the wording the two services share rather than one this suite wrote.
async fn stated_by_kms(emulator: &Emulator, case: &str, key: &str) -> String {
    let (status, parsed) = emulator
        .call(
            "kms",
            "TrentService",
            "GenerateDataKey",
            &json!({"KeyId": key, "KeySpec": "AES_256"}),
        )
        .await;
    assert_eq!(
        status, 400,
        "case {case:?}: KMS must refuse the data key for this key, got {status} {parsed}"
    );
    parsed
        .get("message")
        .or_else(|| parsed.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: KMS's refusal carries a message, got {parsed}"))
        .to_string()
}

/// The whole refusal sentence: this service's clause naming the key it could not validate, then
/// the sentence KMS stated.
fn failed_to_validate(key: &str, stated: &str) -> String {
    format!("Failed to validate KMS key '{key}': {stated}")
}

/// Assert that `parsed` is the refusal this rule states for `key`, answered with `status`.
fn assert_relayed(case: &str, status: u16, parsed: &Value, key: &str, stated: &str) {
    assert_eq!(
        status, 400,
        "case {case:?}: expected the call to be refused, got {status} {parsed}"
    );
    assert_eq!(
        crate::harness::error_code(parsed),
        INVALID_PARAMETER,
        "case {case:?}: expected {INVALID_PARAMETER}, got {parsed}"
    );
    let expected = failed_to_validate(key, stated);
    assert_eq!(
        parsed.get("message").and_then(Value::as_str),
        Some(expected.as_str()),
        "case {case:?}: expected {expected:?}, got {parsed}"
    );
}

/// The table stored under `name`, as `GetLookupTable` reports it, or `None` once the read
/// answers that the account holds no such table — asserted to be the refusal stated for one.
async fn read_table(emulator: &Emulator, case: &str, name: &str) -> Option<Value> {
    let (status, parsed) = emulator
        .logs(
            "GetLookupTable",
            &json!({"lookupTableArn": lookup_table_arn(REGION, name)}),
        )
        .await;
    if status == 200 {
        return Some(parsed);
    }
    assert_eq!(
        crate::harness::error_code(&parsed),
        NOT_FOUND,
        "case {case:?}: expected {NOT_FOUND} for a table the account does not hold, got {status} \
         {parsed}"
    );
    let expected = format!(
        "Lookup table '{name}' not found in account '{}'",
        ::engine::emulator_account_id()
    );
    assert_eq!(
        parsed.get("message").and_then(Value::as_str),
        Some(expected.as_str()),
        "case {case:?}: expected {expected:?}, got {parsed}"
    );
    None
}

/// One string member of a `GetLookupTable` answer, or `None` when it reports none.
fn member(body: &Value, key: &str) -> Option<String> {
    body.get(key).and_then(Value::as_str).map(str::to_string)
}

/// `CreateLookupTable` stores the table only under a key KMS wraps a data key with, and a key it
/// refuses is reported in KMS's own words, leaving the account holding no table of that name.
#[tokio::test]
async fn create_lookup_table_relays_the_kms_refusal_of_the_key_it_names() {
    let emulator = Emulator::new();
    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let key = key_of(&emulator, &row).await;
        let name = format!("validated_create_{index}");

        let (status, parsed) = emulator
            .logs(
                "CreateLookupTable",
                &json!({
                    "lookupTableName": name,
                    "tableBody": ORIGINAL_BODY,
                    "kmsKeyId": key,
                }),
            )
            .await;

        if row.usable {
            assert_eq!(
                status, 200,
                "case {case:?}: KMS wraps a data key with this key, got {status} {parsed}"
            );
            let read = read_table(&emulator, case, &name)
                .await
                .unwrap_or_else(|| panic!("case {case:?}: the created table is readable"));
            assert_eq!(
                member(&read, "kmsKeyId").as_deref(),
                Some(key.as_str()),
                "case {case:?}: the table reports the key it was created with, got {read}"
            );
            continue;
        }

        let stated = stated_by_kms(&emulator, case, &key).await;
        assert_relayed(case, status, &parsed, &key, &stated);
        assert!(
            read_table(&emulator, case, &name).await.is_none(),
            "case {case:?}: a refused create leaves no lookup table behind"
        );
    }
}

/// `UpdateLookupTable` re-keys the table only to a key KMS wraps a data key with, reports a key
/// it refuses in the same words, and leaves the table on the key and the rows it already had.
#[tokio::test]
async fn update_lookup_table_relays_the_kms_refusal_of_the_key_it_names() {
    let emulator = Emulator::new();
    let original_key = key_of(
        &emulator,
        &Row::minted(
            "setup",
            "SYMMETRIC_DEFAULT",
            "ENCRYPT_DECRYPT",
            true,
        ),
    )
    .await;

    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let name = format!("validated_update_{index}");
        // The table starts out on a key KMS DOES wrap a data key with, so a refused re-key has
        // something to leave alone.
        emulator
            .logs_ok(
                case,
                "CreateLookupTable",
                &json!({
                    "lookupTableName": name,
                    "tableBody": ORIGINAL_BODY,
                    "kmsKeyId": original_key,
                }),
            )
            .await;

        let key = key_of(&emulator, &row).await;
        let (status, parsed) = emulator
            .logs(
                "UpdateLookupTable",
                &json!({
                    "lookupTableArn": lookup_table_arn(REGION, &name),
                    "tableBody": REPLACEMENT_BODY,
                    "kmsKeyId": key,
                }),
            )
            .await;

        let read = read_table(&emulator, case, &name)
            .await
            .unwrap_or_else(|| panic!("case {case:?}: the table the update named is still held"));

        if row.usable {
            assert_eq!(
                status, 200,
                "case {case:?}: KMS wraps a data key with this key, got {status} {parsed}"
            );
            assert_eq!(
                member(&read, "kmsKeyId").as_deref(),
                Some(key.as_str()),
                "case {case:?}: the table reports the key it was re-keyed to, got {read}"
            );
            continue;
        }

        let stated = stated_by_kms(&emulator, case, &key).await;
        assert_relayed(case, status, &parsed, &key, &stated);
        assert_eq!(
            member(&read, "kmsKeyId").as_deref(),
            Some(original_key.as_str()),
            "case {case:?}: a refused re-key leaves the table on the key it had, got {read}"
        );
        assert_eq!(
            member(&read, "tableBody").as_deref(),
            Some(ORIGINAL_BODY),
            "case {case:?}: a refused re-key leaves the table's rows as they were, got {read}"
        );
    }
}

/// The sentence an ASYMMETRIC key is refused with is the one KMS words for a key that cannot
/// wrap a data key at all, carried whole by the relay — the key the request named, then that
/// sentence — for every asymmetric key spec KMS mints, whatever its key usage.
#[tokio::test]
async fn an_asymmetric_key_is_refused_with_the_data_key_sentence_and_the_key_it_names() {
    let emulator = Emulator::new();
    for (index, row) in rows()
        .into_iter()
        .filter(|row| !row.usable && !row.disabled && !row.absent)
        .enumerate()
    {
        let case = row.case;
        let key = key_of(&emulator, &row).await;
        let name = format!("asymmetric_{index}");
        let (status, parsed) = emulator
            .logs(
                "CreateLookupTable",
                &json!({
                    "lookupTableName": name,
                    "tableBody": ORIGINAL_BODY,
                    "kmsKeyId": key,
                }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the create to be refused, got {status} {parsed}"
        );
        let message = parsed
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: the refusal carries a message, got {parsed}"));
        assert!(
            message.starts_with(&format!("Failed to validate KMS key '{key}': ")),
            "case {case:?}: expected the clause naming the key {key:?}, got {message:?}"
        );
        // An asymmetric key pair is refused for its MATERIAL, which is the sentence the KMS doc
        // states; a key whose USAGE is another cryptography is refused for that usage, and KMS
        // names the usage and the operation in it. Either way the sentence is KMS's own, which
        // the relay carries whole.
        assert!(
            message.ends_with(ASYMMETRIC_SENTENCE)
                || message.contains("which is not valid for GenerateDataKey"),
            "case {case:?}: expected the sentence KMS states for a key that wraps no data key, \
             got {message:?}"
        );
    }
}
