// SPDX-License-Identifier: CC0-1.0

//! AWS Key Management Service's published default-quota catalog.

use super::*;

/// The name AWS KMS rejects throttled requests under, which is also the `AWS/Usage` display
/// name its call counts are published under.
const KMS_USAGE_SERVICE: &str = "KMS";

/// One AWS KMS API REQUEST-RATE quota: `<api> request rate`, the most requests to that
/// one operation KMS serves per second.
///
/// KMS publishes a rate quota for each of its API operations, and every member of such
/// a row but the operation's own name, its value and (for one row the service publishes as
/// fixed) its adjustability is the same across the class: the
/// `QuotaName` is the operation's name followed by `request rate`, the window is one
/// second, the usage metric is that operation's `AWS/Usage` `CallCount`
/// ([`call_count_metric`]) under the `KMS` service dimension, and the `Description` is
/// the sentence KMS publishes for the class with the operation it throttles named in
/// it. Those are the quota's PUBLISHED members, so one constructor fills them and two
/// rows of the class cannot drift apart.
///
/// SOURCE: AWS KMS's published request quotas (the per-operation request-quota table of
/// the KMS Developer Guide, which is what the service's default-quota listing reports),
/// and the recorded default-quota listing of `kms` for the wording and for which
/// `QuotaCode` names which operation's rate.
fn kms_request_rate(api_name: &str, requests_per_second: f64) -> QuotaRow {
    quota(format!("{api_name} request rate"), requests_per_second)
        .period(1, "SECOND")
        .metric(call_count_metric(KMS_USAGE_SERVICE, api_name))
        .describe(&interval_rate_description(KMS_USAGE_SERVICE, api_name))
}

/// One AWS KMS data-key-pair rate that is SHARED by `GenerateDataKeyPair` and
/// `GenerateDataKeyPairWithoutPlaintext` for one key spec: the most requests of either
/// operation KMS serves per second for pairs of that spec together.
///
/// It is published as a rate like [`kms_request_rate`] — the one-second window and the
/// `AWS/Usage` `CallCount` under the `KMS` service dimension — but its three identifying
/// members name the KEY SPEC rather than one operation, and each in its own form: the
/// `QuotaName` parenthesises the spec, the usage series joins it to the operation with a
/// HYPHEN, and the sentence states that the quota is shared between the two operations and
/// so applies to requests of this TYPE rather than to one operation.
///
/// SOURCE: the recorded default-quota listing of `kms`, whose RSA_3072 data-key-pair row
/// carries those three forms, and the "Shared quotas for cryptographic operations" table of
/// the KMS Developer Guide's "Quotas" chapter for the class.
fn kms_shared_data_key_pair_rate(key_spec: &str, requests_per_second: f64) -> QuotaRow {
    quota(
        format!("GenerateDataKeyPair ({key_spec}) request rate"),
        requests_per_second,
    )
    .period(1, "SECOND")
    .metric(call_count_metric(
        KMS_USAGE_SERVICE,
        &format!("GenerateDataKeyPair-{key_spec}"),
    ))
    .describe(&format!(
        "Maximum requests per second to generate {key_spec} data key pairs. This shared \
         quota applies to GenerateDataKeyPair and GenerateDataKeyPairWithoutPlaintext \
         requests for {key_spec} data key pairs. When you reach this quota, \
         {KMS_USAGE_SERVICE} rejects this type of request for the remainder of the interval."
    ))
}

/// A SHARED cryptographic-operation rate of AWS KMS: the most cryptographic operations per
/// second KMS serves across every request that uses a key of one kind.
///
/// It is published as a rate like [`kms_request_rate`] — the one-second window its name's
/// `request rate` states — but it is not the rate of ONE operation: its name parenthesises
/// the KEY KIND the quota is shared across, and the sentence KMS publishes for a shared quota
/// names the operations the quota is shared BY and states that it applies to requests of this
/// TYPE rather than to one operation, the form its sourced sibling
/// ([`kms_shared_data_key_pair_rate`]) carries.
///
/// `key_kind` is the kind as the quota's own name states it, `series_kind` the same kind as
/// the `AWS/Usage` series joins it to the operations it covers, and `shared_by` the
/// operations the sentence names, for a row whose sentence a source available here states;
/// a row whose own sentence no source states passes `None` and publishes none, because the
/// operations such a sentence names are the one part of it no other row can supply — the
/// operations a key kind admits are the kind's own.
///
/// SOURCE: the recorded default-quota listing of `kms` for each row's name, limit and usage
/// series and for the operations the RSA row's sentence names, and the "Shared quotas for
/// cryptographic operations" table of the KMS Developer Guide's "Quotas" chapter for the
/// class itself.
fn kms_shared_cryptographic_rate(
    key_kind: &str,
    series_kind: &str,
    shared_by: Option<&str>,
    requests_per_second: f64,
) -> QuotaRow {
    let row = quota(
        format!("Cryptographic operations ({key_kind}) request rate"),
        requests_per_second,
    )
    .period(1, "SECOND")
    .metric(call_count_metric(
        KMS_USAGE_SERVICE,
        &format!("CryptographicOperations{series_kind}"),
    ));
    match shared_by {
        Some(shared_by) => row.describe(&format!(
            "Maximum requests per second for cryptographic operations with {key_kind} KMS \
             keys. This shared quota applies to {shared_by} requests with {key_kind} KMS \
             keys. When you reach this quota, {KMS_USAGE_SERVICE} rejects this type of \
             request for the remainder of the interval."
        )),
        None => row,
    }
}

/// AWS Key Management Service's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `kms` service code (what `aws
/// service-quotas list-aws-default-service-quotas --service-code kms` reports, which is
/// the "Quotas" chapter of the AWS Key Management Service Developer Guide), and the
/// recorded default-quota listing of that code for which `QuotaCode` names which quota.
///
/// KMS publishes two kinds of row: a REQUEST-RATE quota per API operation, all of one
/// shape ([`kms_request_rate`]), and quotas that COUNT a resource plane. Every row here
/// is published under the `L-` code the recorded listing of this service states for the
/// quota it names, with that quota's own published value, adjustability and sentence —
/// never a neighbouring row's. The rest of the service's published catalog names no code
/// this catalog can cite for the quota it names, so it is left to the default-quota-set
/// gap rather than published under a code this catalog would be pairing by guess. The
/// recorded listing reports further codes of the request-rate class without stating which
/// operation each throttles, and an operation is the one member of that class no other
/// member can be derived from, so those codes are left to the same gap: a row under them
/// would assert a binding between a code and an operation that no source available here
/// makes.
///
/// That listing states three further quotas of this service, each published below under its
/// own code: the `DeleteAlias` rate (`L-1F75ADD1`, at the limit it states), the
/// `ScheduleKeyDeletion` rate (`L-88313D4A`, at the limit it states) and the SHARED
/// cryptographic-operation rate of RSA keys (`L-2AC98190`, under the name, at the limit and
/// with the operations the sentence it states names), which is a class of its own
/// ([`kms_shared_cryptographic_rate`]).
///
/// It states two more: the SHARED cryptographic-operation rate of ECC and SM2 keys
/// (`L-DC14942D`, under the name, at the limit and over the window it states) and the
/// data-key-pair rate of the RSA_4096 key spec (`L-FCE4492D`), each published below under its
/// own code as the second row of its class.
pub(in crate::state) fn kms_quotas() -> Vec<QuotaRow> {
    vec![
        // The on-demand rotations one customer managed key may be given. KMS publishes
        // it as a COUNT (no window, no usage metric) and as NOT adjustable, as the
        // recorded listing of this service states for this code, at the limit that
        // listing publishes under it.
        quota("On-demand rotations per CMK", 25.0)
            .code("L-0E66C9C0")
            .fixed()
            .describe(
                "The maximum number of on-demand rotations permitted for each customer managed \
                 key. This quota does not apply to AWS managed keys.",
            ),
        // The per-operation request rates whose `QuotaCode`, throttled operation and
        // requests per second the recorded listing of this service states.
        kms_request_rate("ListKeyRotations", 100.0).code("L-171660E4"),
        kms_request_rate("ListKeys", 500.0).code("L-8A08DAEA"),
        kms_request_rate("ListResourceTags", 2000.0).code("L-FB6513A2"),
        kms_request_rate("GetParametersForImport", 1.0).code("L-515A0541"),
        kms_request_rate("GetPublicKey", 2000.0).code("L-E4FBCA5E"),
        kms_request_rate("GetKeyRotationStatus", 1000.0).code("L-D7711EF4"),
        kms_request_rate("ReplicateKey", 5.0).code("L-E1C93865"),
        kms_request_rate("EnableKey", 5.0).code("L-BD96F100"),
        // The recording states this code's throttled operation but not its value. SOURCE
        // for the 5: the "Request quotas for each AWS KMS API operation" table of the KMS
        // Developer Guide's "Quotas" chapter, whose row for `UntagResource` - like every
        // tagging operation's - publishes 5 requests per second.
        kms_request_rate("UntagResource", 5.0).code("L-6375F442"),
        // The DATA-KEY-PAIR rate of the RSA_3072 key spec, which the recording publishes
        // under this code, at the limit, with the usage series and with the sentence it
        // states for the row: one quota SHARED by `GenerateDataKeyPair` and
        // `GenerateDataKeyPairWithoutPlaintext`, which is its own class
        // ([`kms_shared_data_key_pair_rate`]) rather than one of the per-operation rates
        // above.
        kms_shared_data_key_pair_rate("RSA_3072", 4.0).code("L-AE57B391"),
        // The `ListRetirableGrants` rate, published under the code, at the limit and with
        // the adjustability the recorded listing states for it.
        kms_request_rate("ListRetirableGrants", 100.0).code("L-161E93A6"),
        // The recording states this code's throttled operation but not its value. SOURCE
        // for the 5: the "Request quotas for each AWS KMS API operation" table of the KMS
        // Developer Guide's "Quotas" chapter, whose row for `DisableKeyRotation` — like
        // every key-rotation management operation's — publishes 5 requests per second.
        kms_request_rate("DisableKeyRotation", 5.0).code("L-CE1DB614"),
        // The recording states this code's throttled operation but not its value, and
        // publishes the row as NOT adjustable — the one row of this rate class the service
        // publishes that way, so the row states it rather than taking the class's
        // adjustability. SOURCE for the 5: the "Request quotas for each AWS KMS API
        // operation" table of the KMS Developer Guide's "Quotas" chapter, whose row for
        // `RotateKeyOnDemand` publishes 5 requests per second.
        kms_request_rate("RotateKeyOnDemand", 5.0)
            .code("L-FB1A2EEA")
            .fixed(),
        // The recording states this code's name but not its value. SOURCE for the 5: the
        // "Request quotas for each AWS KMS API operation" table of the KMS Developer
        // Guide's "Quotas" chapter, whose row for `UpdateCustomKeyStore` — like every
        // custom-key-store operation's — publishes 5 requests per second.
        kms_request_rate("UpdateCustomKeyStore", 5.0).code("L-275D92F3"),
        // The `DeleteAlias` rate, published under the code, at the limit, over the window and
        // with the usage series and the sentence the recorded listing states for it.
        kms_request_rate("DeleteAlias", 15.0).code("L-1F75ADD1"),
        // The `ScheduleKeyDeletion` rate, published under the code, with the throttled
        // operation and at the limit the recorded listing states for it.
        kms_request_rate("ScheduleKeyDeletion", 15.0).code("L-88313D4A"),
        // The SHARED cryptographic-operation rate of RSA KMS keys, published under the code,
        // under the name, at the limit, with the usage series and with the operations the
        // sentence the recorded listing states for it names: its own class
        // ([`kms_shared_cryptographic_rate`]) rather than one of the per-operation rates
        // above, because the quota is shared by every request that uses a key of that kind.
        kms_shared_cryptographic_rate(
            "RSA",
            "Rsa",
            Some("Encrypt, Decrypt, ReEncrypt, Sign and Verify"),
            1000.0,
        )
        .code("L-2AC98190"),
        // The SHARED cryptographic-operation rate of ECC and SM2 KMS keys, published under
        // the code, under the name, at the limit and over the window the recorded listing
        // states for it: the second row of the class above, one quota shared across every
        // request that uses a key of either kind. That listing states neither the usage series
        // nor the sentence of the row. The series is the form this service publishes the CLASS
        // in — the one its sourced RSA sibling carries, with this row's kinds in it — and is
        // replaced the moment the row's own can be sourced; the row publishes NO sentence,
        // because the operations a shared sentence names are the key kind's own and no other
        // row supplies them.
        kms_shared_cryptographic_rate("ECC & SM2", "EccSm2", None, 1000.0).code("L-DC14942D"),
        // The DATA-KEY-PAIR rate of the RSA_4096 key spec, published under the code and for
        // the key spec the recorded listing states for it: the second row of the shared
        // data-key-pair class ([`kms_shared_data_key_pair_rate`]). That listing states no limit
        // for the row, so it carries the figure this service publishes for the CLASS — the
        // rate its sourced RSA_3072 sibling (`L-AE57B391`) is published at — rather than a
        // number chosen here, and is replaced the moment its own figure can be sourced.
        kms_shared_data_key_pair_rate("RSA_4096", 4.0).code("L-FCE4492D"),
    ]
}
