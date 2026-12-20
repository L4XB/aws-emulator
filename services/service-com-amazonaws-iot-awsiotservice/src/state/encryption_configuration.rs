// SPDX-License-Identifier: CC0-1.0

//! The account's ENCRYPTION CONFIGURATION: the one record
//! `UpdateEncryptionConfiguration` writes and `DescribeEncryptionConfiguration`
//! reports.
//!
//! Neither operation names a resource — both are bound to `/encryption-configuration`
//! with no path label and the reader takes no input at all
//! (`smithy_query(query="operation",operation="DescribeEncryptionConfiguration,UpdateEncryptionConfiguration")`)
//! — so the account holds ONE such record rather than a map of them, and it is a plain
//! record and not an `Option`: "By default, Amazon Web Services IoT Core encrypts your
//! data at rest using Amazon Web Services owned keys"
//! (`smithy_query(query="doc",shape="UpdateEncryptionConfiguration")`), so an account
//! nobody has configured still HAS an encryption configuration — the Amazon Web
//! Services owned key — which is what keeps the reader a pure read instead of a call
//! that has to create the record it reports.
//!
//! The record holds exactly what the writer accepts and the reader reports: the
//! `EncryptionType` selected, the customer managed KMS key and the KMS access role that
//! type is used WITH, and when the selection was last written
//! (`DescribeEncryptionConfiguration$lastModifiedDate`, "The date when encryption
//! configuration is last updated") — so the reader hands back what the last update
//! recorded and the two cannot drift. `last_modified_date` is an `Option` because an
//! account nobody has updated has no such date: nothing has updated its configuration.

use std::time::SystemTime;

use crate::ops::types::ConfigurationDetails;

/// `EncryptionType`'s Amazon Web Services owned member, and the type an account that has
/// never written the configuration is encrypted under
/// (`smithy_query(query="shape",shape="EncryptionType")` lists
/// `AWS_OWNED_KMS_KEY | CUSTOMER_MANAGED_KMS_KEY`).
pub const ENCRYPTION_TYPE_AWS_OWNED: &str = "AWS_OWNED_KMS_KEY";

/// `EncryptionType`'s customer managed member — the one selected WITH a KMS key and the
/// role Amazon Web Services IoT Core calls KMS under.
pub const ENCRYPTION_TYPE_CUSTOMER_MANAGED: &str = "CUSTOMER_MANAGED_KMS_KEY";

/// `ConfigurationStatus`'s healthy member — "To use a customer managed KMS key, the
/// value of `configurationStatus` must be `HEALTHY`"
/// (`smithy_query(query="shape",shape="ConfigurationDetails")`).
pub const CONFIGURATION_STATUS_HEALTHY: &str = "HEALTHY";

/// `ConfigurationStatus`'s unhealthy member — "If either KMS key or KMS access role is
/// `UNHEALTHY`, the return value will be `UNHEALTHY`"
/// (`smithy_query(query="shape",shape="ConfigurationDetails")`).
pub const CONFIGURATION_STATUS_UNHEALTHY: &str = "UNHEALTHY";

/// The `errorCode` that reports the KMS KEY half as the unhealthy one
/// (`ConfigurationDetails$errorCode`, "Valid values: `KMS_KEY_VALIDATION_ERROR` and
/// `ROLE_VALIDATION_ERROR`").
pub const ERROR_CODE_KMS_KEY_VALIDATION: &str = "KMS_KEY_VALIDATION_ERROR";

/// The `errorCode` that reports the KMS ACCESS ROLE half as the unhealthy one
/// (`ConfigurationDetails$errorCode`, same value list).
pub const ERROR_CODE_ROLE_VALIDATION: &str = "ROLE_VALIDATION_ERROR";

/// The account's encryption configuration, as this service persists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EncryptionConfiguration {
    /// The `EncryptionType` in force.
    pub encryption_type: String,
    /// The customer managed KMS key the selected type uses, where it uses one.
    pub kms_key_arn: Option<String>,
    /// The IAM role Amazon Web Services IoT Core assumes "to call KMS on behalf of the
    /// customer" (`UpdateEncryptionConfiguration$kmsAccessRoleArn`), where the selected
    /// type uses one.
    pub kms_access_role_arn: Option<String>,
    /// When the configuration last became what it is — the date every reader reports
    /// (`DescribeEncryptionConfiguration$lastModifiedDate`).
    ///
    /// Not an `Option`: the account's configuration is dated whether or not a caller has
    /// ever changed it, because the account HAS one from the moment its store does. An
    /// account nobody has updated carries the instant that record came into being, which
    /// is read once, when the store is created — so every reader of an unchanged
    /// configuration sees the same instant and a read leaves nothing changed.
    pub last_modified_date: SystemTime,
}

impl Default for EncryptionConfiguration {
    /// The configuration an account nobody has written has: the Amazon Web Services
    /// owned key, with no key and no role of the customer's own, dated when the account's
    /// record came into being.
    fn default() -> Self {
        Self {
            encryption_type: ENCRYPTION_TYPE_AWS_OWNED.to_string(),
            kms_key_arn: None,
            kms_access_role_arn: None,
            last_modified_date: SystemTime::now(),
        }
    }
}

impl EncryptionConfiguration {
    /// Record `encryption_type` (with the key and the role it is used with) as the
    /// account's encryption configuration, written at `now`.
    ///
    /// The whole record is REPLACED rather than patched: `encryptionType` is the
    /// request's one required member, so every update states the selection in full and
    /// one naming the Amazon Web Services owned key drops the customer managed key and
    /// the access role a previous update selected — otherwise the reader would report a
    /// key for a configuration that does not use one.
    pub fn record(
        &mut self,
        encryption_type: &str,
        kms_key_arn: Option<String>,
        kms_access_role_arn: Option<String>,
        now: SystemTime,
    ) {
        *self = Self {
            encryption_type: encryption_type.to_string(),
            kms_key_arn,
            kms_access_role_arn,
            last_modified_date: now,
        };
    }

    /// The `configurationDetails` a reader of this record reports — or `None` where the
    /// record describes nothing such a block could report on.
    ///
    /// The member is "the status information of the Key Management Service (KMS) key and
    /// the KMS access role", whose `configurationStatus` is "the health status of KMS key
    /// and KMS access role" and whose `errorCode` reports "either the KMS key or the KMS
    /// access role" as the unhealthy one
    /// (`smithy_query(query="shape",shape="ConfigurationDetails")`) — so the block is
    /// ABOUT the customer managed key and the role this service reaches it through. A
    /// configuration encrypted under the Amazon Web Services owned key holds neither, so
    /// there is no key and no role whose health could be reported and the member is left
    /// out rather than filled with a status for nothing.
    ///
    /// Where the block IS reported, its status is read off the key and the role the
    /// record holds, against the same pairing every writer of the record is held to:
    /// both halves present and each naming the resource its member documents is
    /// [`CONFIGURATION_STATUS_HEALTHY`], and a half that is missing or names something
    /// else is [`CONFIGURATION_STATUS_UNHEALTHY`] under the `errorCode` for that half.
    pub fn configuration_details(&self) -> Option<ConfigurationDetails> {
        if self.encryption_type != ENCRYPTION_TYPE_CUSTOMER_MANAGED {
            return None;
        }
        Some(match self.unhealthy_half() {
            None => ConfigurationDetails {
                configuration_status: Some(CONFIGURATION_STATUS_HEALTHY.to_string()),
                error_code: None,
                error_message: None,
            },
            Some((error_code, error_message)) => ConfigurationDetails {
                configuration_status: Some(CONFIGURATION_STATUS_UNHEALTHY.to_string()),
                error_code: Some(error_code.to_string()),
                error_message: Some(error_message),
            },
        })
    }

    /// The half of the customer managed pairing this record does NOT hold — the
    /// `errorCode` naming it and the message saying what is wrong with it — or `None`
    /// when the record holds both halves.
    ///
    /// The key is read first: "if either KMS key or KMS access role is `UNHEALTHY`, the
    /// return value will be `UNHEALTHY`", so one unhealthy half settles the status and
    /// the code reports which half it was.
    fn unhealthy_half(&self) -> Option<(&'static str, String)> {
        let halves: [(&'static str, &'static str, &str, Option<&str>, bool); 2] = [
            (
                ERROR_CODE_KMS_KEY_VALIDATION,
                "kmsKeyArn",
                "the ARN of a customer managed KMS key",
                supplied_arn(self.kms_key_arn.as_deref()),
                supplied_arn(self.kms_key_arn.as_deref()).is_some_and(names_kms_key),
            ),
            (
                ERROR_CODE_ROLE_VALIDATION,
                "kmsAccessRoleArn",
                "the ARN of an IAM role",
                supplied_arn(self.kms_access_role_arn.as_deref()),
                supplied_arn(self.kms_access_role_arn.as_deref())
                    .is_some_and(|role| ::service_common::arn::IAM_ROLE.admits(role)),
            ),
        ];
        halves
            .into_iter()
            .find(|(_, _, _, _, healthy)| !healthy)
            .map(|(error_code, member, names, supplied, _)| {
                let message = match supplied {
                    Some(value) => format!("{member} is not {names}: {value}"),
                    None => format!(
                        "{member} is required when encryptionType is \
                         {ENCRYPTION_TYPE_CUSTOMER_MANAGED}"
                    ),
                };
                (error_code, message)
            })
    }
}

/// The value a request SUPPLIED for `kmsKeyArn` or `kmsAccessRoleArn`, or `None` where
/// it supplied none.
///
/// Both members are bounded by LENGTH alone, from ZERO — `KmsKeyArn` and
/// `KmsAccessRoleArn` are strings of length 0..2048 with no `@pattern`
/// (`smithy_query(query="operation",operation="UpdateEncryptionConfiguration")`) — so
/// the empty string, and a value of nothing but spaces, passes the request boundary and
/// reaches here. Neither names a key or a role, so both are read as the member the
/// request did not supply rather than stored as the ARN of something.
pub fn supplied_arn(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|named| !named.is_empty())
}

/// Why `encryption_type`, with the key and the access role supplied beside it, is not an
/// admissible encryption selection — or `None` when it is.
///
/// Amazon Web Services IoT Core "supports symmetric customer managed keys from Key
/// Management Service (KMS). With customer managed keys, you create, own, and manage the
/// KMS keys in your Amazon Web Services account. Before using this API, you must set up
/// permissions for Amazon Web Services IoT Core to access KMS"
/// (`smithy_query(query="doc",shape="UpdateEncryptionConfiguration")`), and
/// `kmsAccessRoleArn` is "the IAM role assumed by Amazon Web Services IoT Core to call
/// KMS on behalf of the customer" — so the customer managed type IS the pair of the key
/// it encrypts under and the role this service reaches that key through, and a selection
/// of it that names neither could encrypt nothing.
///
/// The two halves of the pairing:
///
/// * under [`ENCRYPTION_TYPE_CUSTOMER_MANAGED`] the key and the role are both REQUIRED;
/// * beside [`ENCRYPTION_TYPE_AWS_OWNED`] neither is admitted, because that type uses
///   no key and no role of the customer's: storing them would leave the reader either
///   reporting a key the configuration does not use or silently dropping a member the
///   caller set.
///
/// An ARN that is supplied has to name the resource its member documents — a KMS key for
/// `kmsKeyArn`, an IAM role for `kmsAccessRoleArn` — since the model constrains both by
/// length alone: a configuration stored under a value naming neither would be encrypted
/// under nothing.
pub fn encryption_selection_rejection(
    encryption_type: &str,
    kms_key_arn: Option<&str>,
    kms_access_role_arn: Option<&str>,
) -> Option<String> {
    let key = supplied_arn(kms_key_arn);
    let role = supplied_arn(kms_access_role_arn);

    if encryption_type == ENCRYPTION_TYPE_CUSTOMER_MANAGED {
        let missing: Vec<&str> = [("kmsKeyArn", key), ("kmsAccessRoleArn", role)]
            .into_iter()
            .filter_map(|(member, value)| value.is_none().then_some(member))
            .collect();
        if !missing.is_empty() {
            return Some(format!(
                "{} {} required when encryptionType is {ENCRYPTION_TYPE_CUSTOMER_MANAGED}",
                missing.join(" and "),
                if missing.len() == 1 { "is" } else { "are" }
            ));
        }
    } else {
        let set: Vec<&str> = [("kmsKeyArn", key), ("kmsAccessRoleArn", role)]
            .into_iter()
            .filter_map(|(member, value)| value.is_some().then_some(member))
            .collect();
        if !set.is_empty() {
            return Some(format!(
                "{} must be omitted when encryptionType is {encryption_type}",
                set.join(" and ")
            ));
        }
    }

    if let Some(key) = key.filter(|named| !names_kms_key(named)) {
        return Some(format!(
            "kmsKeyArn must be the ARN of a customer managed KMS key: {key}"
        ));
    }
    if let Some(role) = role.filter(|named| !::service_common::arn::IAM_ROLE.admits(named)) {
        return Some(format!(
            "kmsAccessRoleArn {}: {role}",
            ::service_common::arn::IAM_ROLE.phrase()
        ));
    }
    None
}

/// Whether `value` is the ARN of a KMS KEY: a well-formed resource ARN of the `kms`
/// vendor whose resource type is `key`
/// (`arn:aws:kms:<region>:<account>:key/<id>`), read with the one ARN parse every
/// service in this emulator reads an ARN with (`service_common::arn`), so no two planes
/// disagree about what the ARN of a key is.
fn names_kms_key(value: &str) -> bool {
    ::service_common::arn::parse_of(value, "kms")
        .is_some_and(|arn| arn.resource_type() == KMS_KEY_RESOURCE_TYPE)
}

/// The resource type field of a KMS key's ARN.
const KMS_KEY_RESOURCE_TYPE: &str = "key";

#[cfg(test)]
mod tests {
    use super::*;

    /// A KMS key ARN of this emulator's own account, the form a caller selects a
    /// customer managed key by.
    fn a_key() -> String {
        format!(
            "arn:aws:kms:us-east-1:{}:key/12345678-1234-1234-1234-123456789012",
            ::engine::emulator_account_id()
        )
    }

    /// An IAM role ARN of this emulator's own account, the form a caller names the KMS
    /// access role by.
    fn a_role(name: &str) -> String {
        format!(
            "arn:aws:iam::{}:role/{name}",
            ::engine::emulator_account_id()
        )
    }

    /// Both constants name members the modelled `EncryptionType` enum declares, and the
    /// status one names a `ConfigurationStatus` member, so no spelling here can drift
    /// from the model.
    #[test]
    fn the_named_members_are_the_modelled_ones() {
        for named in [ENCRYPTION_TYPE_AWS_OWNED, ENCRYPTION_TYPE_CUSTOMER_MANAGED] {
            assert!(
                crate::ops::types::ENCRYPTION_TYPE_VALUES.contains(&named),
                "case {named:?}: expected a modelled EncryptionType, got {:?}",
                crate::ops::types::ENCRYPTION_TYPE_VALUES
            );
        }
        for status in [CONFIGURATION_STATUS_HEALTHY, CONFIGURATION_STATUS_UNHEALTHY] {
            assert!(
                crate::ops::types::CONFIGURATION_STATUS_VALUES.contains(&status),
                "case {status:?}: expected a modelled ConfigurationStatus, got {:?}",
                crate::ops::types::CONFIGURATION_STATUS_VALUES
            );
        }
    }

    /// An account nobody has configured is encrypted under the Amazon Web Services
    /// owned key, names no key and no role, and is dated when its record came into
    /// being rather than left undated.
    #[test]
    fn an_unwritten_configuration_is_the_aws_owned_key() {
        let before = SystemTime::now();
        let configuration = EncryptionConfiguration::default();
        assert_eq!(
            configuration.encryption_type, ENCRYPTION_TYPE_AWS_OWNED,
            "case default: expected the AWS owned key, got {configuration:?}"
        );
        assert!(
            configuration.kms_key_arn.is_none() && configuration.kms_access_role_arn.is_none(),
            "case default: expected no key and no role, got {configuration:?}"
        );
        assert!(
            configuration.last_modified_date >= before,
            "case default: expected a date no earlier than the record, got {configuration:?}"
        );
        // The date is READ once, when the record is created, so every reader of an
        // unchanged configuration sees the same instant.
        assert_eq!(
            configuration.clone().last_modified_date,
            configuration.last_modified_date,
            "case default: expected a stable date, got {configuration:?}"
        );
    }

    /// An update states the selection in FULL: one naming the Amazon Web Services owned
    /// key drops the key and the role a previous update selected.
    #[test]
    fn recording_a_selection_replaces_the_whole_record() {
        let key = a_key();
        let role = a_role("iot-kms-access");
        let mut configuration = EncryptionConfiguration::default();
        let first = SystemTime::UNIX_EPOCH + ::std::time::Duration::from_secs(1_700_000_000);
        configuration.record(
            ENCRYPTION_TYPE_CUSTOMER_MANAGED,
            Some(key.clone()),
            Some(role.clone()),
            first,
        );
        assert_eq!(
            (
                configuration.encryption_type.as_str(),
                configuration.kms_key_arn.as_deref(),
                configuration.kms_access_role_arn.as_deref(),
                configuration.last_modified_date
            ),
            (
                ENCRYPTION_TYPE_CUSTOMER_MANAGED,
                Some(key.as_str()),
                Some(role.as_str()),
                first
            ),
            "case customer managed: expected the selection recorded, got {configuration:?}"
        );

        let later = first + ::std::time::Duration::from_secs(60);
        configuration.record(ENCRYPTION_TYPE_AWS_OWNED, None, None, later);
        assert_eq!(
            (
                configuration.encryption_type.as_str(),
                configuration.kms_key_arn.as_deref(),
                configuration.kms_access_role_arn.as_deref(),
                configuration.last_modified_date
            ),
            (ENCRYPTION_TYPE_AWS_OWNED, None, None, later),
            "case back to the AWS owned key: expected the key and role dropped, got \
             {configuration:?}"
        );
    }

    /// `configurationDetails` reports the health of the CUSTOMER MANAGED key and the
    /// access role, so it is reported only by a record that holds them, and its status is
    /// read off those two rather than fixed: over both encryption types, with the key and
    /// the role present, absent, blank, and naming another kind of resource.
    #[test]
    fn the_details_report_the_health_of_the_configured_key_and_role() {
        let key = a_key();
        let role = a_role("iot-kms-access");
        let user = format!(
            "arn:aws:iam::{}:user/someone",
            ::engine::emulator_account_id()
        );
        // One row: what the case is, the stored `encryptionType`, `kmsKeyArn` and
        // `kmsAccessRoleArn`, and the `configurationStatus` / `errorCode` the details
        // must carry — `None` for a record that reports no details at all.
        type Row<'a> = (
            &'a str,
            &'a str,
            Option<&'a str>,
            Option<&'a str>,
            Option<(&'a str, Option<&'a str>)>,
        );
        let cases: Vec<Row<'_>> = vec![
            (
                "the AWS owned key, which holds no key and no role",
                ENCRYPTION_TYPE_AWS_OWNED,
                None,
                None,
                None,
            ),
            (
                "the AWS owned key with a key and a role somehow stored beside it",
                ENCRYPTION_TYPE_AWS_OWNED,
                Some(key.as_str()),
                Some(role.as_str()),
                None,
            ),
            (
                "a customer managed key with its access role",
                ENCRYPTION_TYPE_CUSTOMER_MANAGED,
                Some(key.as_str()),
                Some(role.as_str()),
                Some((CONFIGURATION_STATUS_HEALTHY, None)),
            ),
            (
                "a customer managed selection holding no key",
                ENCRYPTION_TYPE_CUSTOMER_MANAGED,
                None,
                Some(role.as_str()),
                Some((
                    CONFIGURATION_STATUS_UNHEALTHY,
                    Some(ERROR_CODE_KMS_KEY_VALIDATION),
                )),
            ),
            (
                "a customer managed selection holding a blank key, which holds none",
                ENCRYPTION_TYPE_CUSTOMER_MANAGED,
                Some("   "),
                Some(role.as_str()),
                Some((
                    CONFIGURATION_STATUS_UNHEALTHY,
                    Some(ERROR_CODE_KMS_KEY_VALIDATION),
                )),
            ),
            (
                "a customer managed selection under a value naming no key",
                ENCRYPTION_TYPE_CUSTOMER_MANAGED,
                Some("my-favourite-key"),
                Some(role.as_str()),
                Some((
                    CONFIGURATION_STATUS_UNHEALTHY,
                    Some(ERROR_CODE_KMS_KEY_VALIDATION),
                )),
            ),
            (
                "a customer managed selection holding no role",
                ENCRYPTION_TYPE_CUSTOMER_MANAGED,
                Some(key.as_str()),
                None,
                Some((
                    CONFIGURATION_STATUS_UNHEALTHY,
                    Some(ERROR_CODE_ROLE_VALIDATION),
                )),
            ),
            (
                "a customer managed selection whose role is an IAM user",
                ENCRYPTION_TYPE_CUSTOMER_MANAGED,
                Some(key.as_str()),
                Some(user.as_str()),
                Some((
                    CONFIGURATION_STATUS_UNHEALTHY,
                    Some(ERROR_CODE_ROLE_VALIDATION),
                )),
            ),
        ];

        for (case, encryption_type, stored_key, stored_role, expected) in cases {
            let mut configuration = EncryptionConfiguration::default();
            configuration.record(
                encryption_type,
                stored_key.map(str::to_string),
                stored_role.map(str::to_string),
                SystemTime::UNIX_EPOCH,
            );
            let details = configuration.configuration_details();
            let reported = details.as_ref().map(|details| {
                (
                    details.configuration_status.as_deref().unwrap_or_default(),
                    details.error_code.as_deref(),
                )
            });
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {expected:?}, got {details:?}"
            );
            // An unhealthy half says WHICH member it is, and a healthy one has nothing to
            // report.
            match details.as_ref().and_then(|details| {
                details
                    .configuration_status
                    .as_deref()
                    .filter(|status| *status == CONFIGURATION_STATUS_UNHEALTHY)
                    .map(|_| details)
            }) {
                Some(details) => assert!(
                    details
                        .error_message
                        .as_deref()
                        .is_some_and(|message| !message.is_empty()),
                    "case {case:?}: an unhealthy half must say what is wrong, got {details:?}"
                ),
                None => assert!(
                    details
                        .as_ref()
                        .is_none_or(|details| details.error_message.is_none()),
                    "case {case:?}: a configuration in force reports no error, got {details:?}"
                ),
            }
        }
    }

    /// The pairing rule, over every combination of the two types with the key and the
    /// role present, blank or absent, and over values that name neither resource.
    #[test]
    fn the_pairing_of_the_type_with_its_key_and_role_is_refused_both_ways() {
        let key = a_key();
        let role = a_role("iot-kms-access");
        let user = format!(
            "arn:aws:iam::{}:user/someone",
            ::engine::emulator_account_id()
        );
        // One row: what the case is, the `encryptionType`, the `kmsKeyArn` and the
        // `kmsAccessRoleArn` supplied beside it, and whether the selection is refused.
        type Row<'a> = (&'a str, &'a str, Option<&'a str>, Option<&'a str>, bool);
        let cases: Vec<Row<'_>> = vec![
            (
                "the AWS owned key alone",
                ENCRYPTION_TYPE_AWS_OWNED,
                None,
                None,
                false,
            ),
            (
                "the AWS owned key with a key",
                ENCRYPTION_TYPE_AWS_OWNED,
                Some(key.as_str()),
                None,
                true,
            ),
            (
                "the AWS owned key with a role",
                ENCRYPTION_TYPE_AWS_OWNED,
                None,
                Some(role.as_str()),
                true,
            ),
            (
                "the AWS owned key with both",
                ENCRYPTION_TYPE_AWS_OWNED,
                Some(key.as_str()),
                Some(role.as_str()),
                true,
            ),
            (
                "the AWS owned key with blank members, which supply nothing",
                ENCRYPTION_TYPE_AWS_OWNED,
                Some(""),
                Some("   "),
                false,
            ),
            (
                "customer managed with both",
                ENCRYPTION_TYPE_CUSTOMER_MANAGED,
                Some(key.as_str()),
                Some(role.as_str()),
                false,
            ),
            (
                "customer managed with neither",
                ENCRYPTION_TYPE_CUSTOMER_MANAGED,
                None,
                None,
                true,
            ),
            (
                "customer managed without the role",
                ENCRYPTION_TYPE_CUSTOMER_MANAGED,
                Some(key.as_str()),
                None,
                true,
            ),
            (
                "customer managed without the key",
                ENCRYPTION_TYPE_CUSTOMER_MANAGED,
                None,
                Some(role.as_str()),
                true,
            ),
            (
                "customer managed with an empty key",
                ENCRYPTION_TYPE_CUSTOMER_MANAGED,
                Some(""),
                Some(role.as_str()),
                true,
            ),
            (
                "customer managed under a value naming no key",
                ENCRYPTION_TYPE_CUSTOMER_MANAGED,
                Some("my-favourite-key"),
                Some(role.as_str()),
                true,
            ),
            (
                "customer managed under the ARN of something else",
                ENCRYPTION_TYPE_CUSTOMER_MANAGED,
                Some(key.as_str()),
                Some(user.as_str()),
                true,
            ),
        ];

        for (case, encryption_type, supplied_key, supplied_role, refused) in cases {
            let rejection =
                encryption_selection_rejection(encryption_type, supplied_key, supplied_role);
            assert_eq!(
                rejection.is_some(),
                refused,
                "case {case:?}: expected refused={refused}, got {rejection:?}"
            );
        }
    }
}
