// SPDX-License-Identifier: CC0-1.0

//! The QUIC connection ID encryption of a target group: which target groups may have it, the
//! Amazon Web Services Secrets Manager secret this service MANAGES for one that does, and what
//! a read of the target group reports about that secret.
//!
//! `CreateTargetGroupInput$QuicCidEncryptionEnabled` is "specifies whether to enable QUIC
//! connection ID encryption for the target group. You can enable it only if the protocol is
//! `QUIC` or `TCP_QUIC` and the IP address type is `ipv4`. The default is `false`. … If you
//! enable it, Elastic Load Balancing creates a secret in your Amazon Web Services account that
//! it manages for you in Amazon Web Services Secrets Manager (Secrets Manager) … Your targets
//! read their keys from the secret and use them to encrypt the server ID and the nonce in the
//! connection IDs that they generate. You can't enable or disable QUIC connection ID encryption
//! after you create the target group."
//!
//! So three facts follow from one member, and all three live here:
//!
//! 1. WHICH target groups may carry it, which the model declares nothing about
//!    ([`check_quic_cid_encryption`]);
//! 2. the SECRET the keys live in: a real secret of the emulated Secrets Manager
//!    ([`mint_quic_cid_encryption_secret`]), so the ARN a read of the target group reports is
//!    the one that service allocated and `GetSecretValue` on it answers with those keys — never
//!    an ARN this crate built, because a handle a client reads has to resolve where the client
//!    would look it up. It goes with the target group
//!    ([`release_quic_cid_encryption_secret`]), so nothing is left holding keys nothing can
//!    reach;
//! 3. what the target group REPORTS about it ([`QuicCidEncryptionRecord`]), which is
//!    `TargetGroup$QuicCidEncryption`.
//!
//! Every call on the secret is made as this service's OWN service principal acting for the
//! target group ([`super::ServicePrincipalCall`]): that is what lets the secret be named under
//! the reserved prefix no caller can mint ([`MANAGED_SECRET_NAME_PREFIX`]) and be reported with
//! `OwningService`. A call that cannot be made that way cannot create that secret AT ALL, so it
//! is reported as this emulator failing rather than quietly creating an ordinary secret of the
//! account — or, worse, reporting an ARN nothing holds.
//!
//! Secrets Manager is reached the way the rest of this crate reaches another service: the AWS
//! SDK driven over the emulator's own in-process transport, through the operation callback
//! ([`smithy_server_runtime::OperationContext::callback`]), so no socket is opened and no
//! request leaves the process.

use super::Refusal;

/// The protocols a target group may have QUIC connection ID encryption on: "you can enable it
/// only if the protocol is `QUIC` or `TCP_QUIC`", from `ProtocolEnum`'s own values.
pub const QUIC_PROTOCOLS: [&str; 2] = ["QUIC", "TCP_QUIC"];

/// `QuicCidEncryption$SecretStatus` for a secret in service: "`active` – The secret is available
/// for normal use and rotation" (`QuicCidEncryptionSecretStatusEnum`: `active`, `impaired`).
///
/// A secret this emulator created is one Secrets Manager holds and this service can read, which
/// is what `active` states; the other value is for a secret the load balancer can no longer
/// rotate ("the reason that the secret status is `impaired`", `QuicCidEncryption$Reason`), a
/// condition no secret here is in.
pub const SECRET_STATUS_ACTIVE: &str = "active";

/// The prefix every secret THIS service manages is named under: the service's own id and the
/// character AWS reserves for a secret an Amazon Web Services service owns.
///
/// A secret in this form is not a caller's to create — the mark is not one of the characters a
/// secret name may carry, so a caller's `CreateSecret` cannot name one at all — which is what
/// makes the name itself say the secret is this service's. It is accepted from the service whose
/// own principal is making the create.
pub const MANAGED_SECRET_NAME_PREFIX: &str = "elasticloadbalancing!";

/// How many bytes of key material one connection ID encryption key carries.
///
/// A target encrypts the server ID and the nonce of the connection IDs it generates with it, so
/// it is a symmetric key of the width this emulator mints every symmetric secret at: 256 bits.
const ENCRYPTION_KEY_BYTES: usize = 32;

/// How many bytes the id of one such key carries, which is what a target names the key it used
/// by.
const ENCRYPTION_KEY_ID_BYTES: usize = 8;

/// The secret this service manages for the target group `target_group_arn` names, as the secret
/// is NAMED in Secrets Manager: `elasticloadbalancing!quic-cid-<id>`.
///
/// AWS names a secret of its own under the reserved prefix every such secret carries
/// ([`MANAGED_SECRET_NAME_PREFIX`]), then what the secret is for, then an opaque id of the
/// account's own. That id is derived from the target group's own ARN — being a digest, it
/// carries nothing of the ARN it came from — so two target groups can never be given one name
/// and the secret of a target group is still that target group's secret for as long as it
/// lives. It is also not what the secret is addressed by: every later call reads the ARN Secrets
/// Manager allocated, which the target group's record stores.
#[must_use]
pub fn quic_cid_encryption_secret_name(target_group_arn: &str) -> String {
    use ::sha2::Digest as _;
    let digest = ::sha2::Sha256::digest(
        format!("quic-cid-encryption-secret:{target_group_arn}").as_bytes(),
    );
    format!(
        "{MANAGED_SECRET_NAME_PREFIX}quic-cid-{}",
        ::hex::encode(&digest[..ENCRYPTION_KEY_ID_BYTES])
    )
}

/// The QUIC connection ID encryption of one target group, as that target group stores it.
///
/// The ARN is the identity Secrets Manager gave the secret, so it is stored as that service
/// answered it. The STATUS is not stored: a secret this service holds the handle of is one
/// Secrets Manager holds, which is [`SECRET_STATUS_ACTIVE`], and the enum declares no
/// transient value for one being created — so no read of the target group has to decide it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuicCidEncryptionRecord {
    /// `QuicCidEncryption$SecretArn`: "the Amazon Resource Name (ARN) of the secret that Elastic
    /// Load Balancing manages for you in Secrets Manager", as that service allocated it.
    pub secret_arn: String,
}

impl QuicCidEncryptionRecord {
    /// Project the stored record onto the modelled shape — the one way a target group reports
    /// its QUIC connection ID encryption.
    #[must_use]
    pub fn to_shape(&self) -> crate::ops::types::QuicCidEncryption {
        crate::ops::types::QuicCidEncryption {
            secret_arn: Some(self.secret_arn.clone()),
            secret_status: Some(SECRET_STATUS_ACTIVE.to_string()),
            // "The reason that the secret status is `impaired`" — a secret in service has
            // none.
            reason: None,
        }
    }
}

/// Whether the target group a request asks for may have QUIC connection ID encryption, and —
/// when it may not — the rule it broke.
///
/// `protocol` and `ip_address_type` are the EFFECTIVE values of the target group the request
/// asks for: what it states, else the default the member documents, so a request that asks for
/// the encryption and names no IP address type is judged against the `ipv4` it would get.
///
/// A request that does not ask for the encryption is judged by neither rule: what makes the
/// pairing impossible is having it ON a target group of another shape. Both refusals are
/// combinations of members no target group can hold rather than bad values — each value is a
/// perfectly good one on its own — so they are the modelled "the requested configuration is not
/// valid" ([`Refusal::Configuration`]).
pub fn check_quic_cid_encryption(
    enabled: bool,
    protocol: Option<&str>,
    ip_address_type: Option<&str>,
) -> Result<(), Refusal> {
    if !enabled {
        return Ok(());
    }
    if !protocol.is_some_and(|protocol| QUIC_PROTOCOLS.contains(&protocol)) {
        return Err(Refusal::Configuration(format!(
            "QUIC connection ID encryption can only be enabled for target groups with the {} or \
             {} protocol",
            QUIC_PROTOCOLS[0], QUIC_PROTOCOLS[1]
        )));
    }
    if ip_address_type.is_some_and(|kind| kind != super::IPV4_ADDRESS_TYPE) {
        return Err(Refusal::Configuration(format!(
            "QUIC connection ID encryption can only be enabled for target groups with the {} IP \
             address type",
            super::IPV4_ADDRESS_TYPE
        )));
    }
    Ok(())
}

/// Mint the secret that holds the connection ID encryption keys of the target group
/// `target_group_arn` names, and answer the ARN Secrets Manager allocated for it — the
/// `SecretArn` a read of the target group reports.
///
/// `Err` carries the sentence to report the failure with. Every failure here is a failure of
/// this EMULATOR to do what Elastic Load Balancing does — Secrets Manager not mounted beside
/// this service, or a store that would not take the secret — never anything the request
/// carried: what the request carries is judged by [`check_quic_cid_encryption`] before this is
/// called.
pub async fn mint_quic_cid_encryption_secret<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    target_group_arn: &str,
) -> Result<String, String> {
    let acting = super::ServicePrincipalCall::begin(engine, ctx, target_group_arn)
        .ok_or_else(|| unactable_principal("created", target_group_arn))?;
    let created = acting
        .secrets_manager_client(ctx, region)?
        .create_secret()
        .name(quic_cid_encryption_secret_name(target_group_arn))
        .secret_string(encryption_keys_document())
        .send()
        .await
        .map_err(|error| failed_call("created", &error))?;
    created.arn().map(str::to_string).ok_or_else(|| {
        "Amazon Web Services Secrets Manager created the QUIC connection ID encryption secret \
         without an ARN"
            .to_string()
    })
}

/// Release the secret a target group's connection ID encryption keys were held in: the target
/// group is gone, so the keys it handed its targets can no longer be read.
///
/// The delete goes through Secrets Manager's own `DeleteSecret`, which owns the secret's
/// lifecycle, made as this service's own principal acting for the target group for the reason
/// the create is: a caller's own `DeleteSecret` on such a secret is refused. It goes WITHOUT a
/// recovery window, because the secret is the service's own and nobody but the service could
/// take it back out of one — and its NAME is derived from the target group's, so a target group
/// created again under the same identity has to be able to mint it again.
pub async fn release_quic_cid_encryption_secret<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    target_group_arn: &str,
    secret_arn: &str,
) -> Result<(), String> {
    let acting = super::ServicePrincipalCall::begin(engine, ctx, target_group_arn)
        .ok_or_else(|| unactable_principal("deleted", target_group_arn))?;
    acting
        .secrets_manager_client(ctx, region)?
        .delete_secret()
        .secret_id(secret_arn)
        .force_delete_without_recovery(true)
        .send()
        .await
        .map_err(|error| failed_call("deleted", &error))?;
    Ok(())
}

/// Release a secret no target group reports any more, so nothing is left behind holding keys
/// nothing can reach.
///
/// Best effort by design: the answer to the caller is already decided — the target group is
/// gone — so a Secrets Manager call that fails here cannot change it. It is recorded and the
/// answer stands.
pub async fn release_orphaned_quic_cid_encryption_secret<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    target_group_arn: &str,
    secret_arn: &str,
) {
    if let Err(message) =
        release_quic_cid_encryption_secret(engine, ctx, region, target_group_arn, secret_arn).await
    {
        ::tracing::debug!(
            secret = secret_arn,
            %message,
            "the QUIC connection ID encryption secret of a target group no caller can reach any \
             more was not deleted"
        );
    }
}

/// The document one target group's secret holds: the connection ID encryption key its targets
/// read, and the id they name that key by.
///
/// The key material is generated here and goes into the secret alone — nothing of it is stored
/// on this service's records and nothing of it is ever reported, exactly as for any other
/// credential this emulator mints. AWS publishes no schema for the document, so it carries the
/// two values the member's own documentation names: the key, and an id for it.
fn encryption_keys_document() -> String {
    ::serde_json::json!({
        "KeyId": ::hex::encode(::rand::random::<[u8; ENCRYPTION_KEY_ID_BYTES]>()),
        "Key": ::hex::encode(::rand::random::<[u8; ENCRYPTION_KEY_BYTES]>()),
    })
    .to_string()
}

/// The sentence a managed-secret call reports when the request's signing scope names no Region
/// this emulator can ask a peer service in: a failure of this emulator to reach the service that
/// owns the secret, like the others here.
#[must_use]
pub fn unaskable_region_message() -> String {
    "the QUIC connection ID encryption secret could not be reached in Amazon Web Services \
     Secrets Manager: the request's signing scope names no Amazon Web Services Region"
        .to_string()
}

/// The sentence reported when Secrets Manager refused the call, carrying that service's own
/// diagnostic. `action` is what could not be done to the secret ("created", "deleted").
fn failed_call<Error: std::error::Error>(action: &str, error: &Error) -> String {
    format!(
        "the QUIC connection ID encryption secret could not be {action} in Amazon Web Services \
         Secrets Manager: {}",
        ::aws_smithy_types::error::display::DisplayErrorContext(error)
    )
}

/// The sentence reported when this emulator could not make the call AS this service's own
/// service principal acting for `target_group_arn` ([`super::ServicePrincipalCall::begin`]).
///
/// Such a secret is the service's own — its name is not a caller's to write, and neither its
/// value nor its lifecycle is a caller's to change — so a call that cannot be made that way
/// does nothing.
fn unactable_principal(action: &str, target_group_arn: &str) -> String {
    format!(
        "the QUIC connection ID encryption secret could not be {action} in Amazon Web Services \
         Secrets Manager: this emulator could not make the call as the Elastic Load Balancing \
         service principal acting for {target_group_arn}, which is the identity that owns the \
         secret"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the encryption is admitted on a target group whose protocol is one of the QUIC
    /// protocols and whose IP address type is `ipv4`, and on no other; a target group that does
    /// not ask for it is admitted whatever its shape.
    ///
    /// The rows span what the rule generalises over: each admitting protocol, a protocol of
    /// every other family (TCP, HTTP, GENEVE), a request that names no protocol at all, each IP
    /// address type `TargetGroupIpAddressTypeEnum` declares, and the member left unasked on a
    /// shape that could not carry it.
    #[test]
    fn the_encryption_is_admitted_on_an_ipv4_quic_target_group_alone() {
        for (case, enabled, protocol, ip_address_type, admitted) in [
            ("QUIC over ipv4", true, Some("QUIC"), Some("ipv4"), true),
            (
                "TCP_QUIC over ipv4",
                true,
                Some("TCP_QUIC"),
                Some("ipv4"),
                true,
            ),
            (
                "QUIC with no IP address type stated",
                true,
                Some("QUIC"),
                None,
                true,
            ),
            ("QUIC over ipv6", true, Some("QUIC"), Some("ipv6"), false),
            (
                "TCP_QUIC over ipv6",
                true,
                Some("TCP_QUIC"),
                Some("ipv6"),
                false,
            ),
            ("TCP over ipv4", true, Some("TCP"), Some("ipv4"), false),
            ("HTTP over ipv4", true, Some("HTTP"), Some("ipv4"), false),
            ("GENEVE over ipv4", true, Some("GENEVE"), Some("ipv4"), false),
            ("no protocol at all", true, None, Some("ipv4"), false),
            ("not asked for, on TCP", false, Some("TCP"), Some("ipv4"), true),
            ("not asked for, on ipv6", false, Some("QUIC"), Some("ipv6"), true),
            ("not asked for, on nothing", false, None, None, true),
        ] {
            let checked = check_quic_cid_encryption(enabled, protocol, ip_address_type);
            assert_eq!(
                checked.is_ok(),
                admitted,
                "case {case:?}: expected admitted={admitted}, got {checked:?}"
            );
        }
    }

    /// Each refusal is the modelled "the requested configuration is not valid" and states the
    /// rule the request broke — the protocols that admit the encryption, or the one IP address
    /// type that does.
    #[test]
    fn each_refusal_states_the_rule_it_broke() {
        for (case, protocol, ip_address_type, expected) in [
            (
                "a protocol that does not admit it",
                Some("TCP"),
                Some("ipv4"),
                "QUIC connection ID encryption can only be enabled for target groups with the \
                 QUIC or TCP_QUIC protocol",
            ),
            (
                "an IP address type that does not admit it",
                Some("QUIC"),
                Some("ipv6"),
                "QUIC connection ID encryption can only be enabled for target groups with the \
                 ipv4 IP address type",
            ),
        ] {
            let refusal = check_quic_cid_encryption(true, protocol, ip_address_type)
                .expect_err("the pairing is refused");
            assert_eq!(
                refusal,
                Refusal::Configuration(expected.to_string()),
                "case {case:?}: expected {expected:?}, got {refusal:?}"
            );
        }
    }

    /// The secret's NAME is in the reserved form, carries nothing of the ARN it was derived
    /// from, and is one name per target group: the rows differ along the target group the secret
    /// belongs to.
    #[test]
    fn the_secret_is_named_under_the_reserved_prefix_per_target_group() {
        let arns = [
            "arn:aws:elasticloadbalancing:us-west-2:000000000000:targetgroup/one/0123456789abcdef",
            "arn:aws:elasticloadbalancing:us-west-2:000000000000:targetgroup/two/0123456789abcdef",
            "arn:aws:elasticloadbalancing:eu-west-1:000000000000:targetgroup/one/fedcba9876543210",
        ];
        let mut seen: Vec<String> = Vec::new();
        for arn in arns {
            let name = quic_cid_encryption_secret_name(arn);
            let Some(rest) = name.strip_prefix(MANAGED_SECRET_NAME_PREFIX) else {
                panic!("case {arn:?}: expected the reserved prefix, got {name:?}");
            };
            assert!(
                rest.starts_with("quic-cid-")
                    && rest.len() == "quic-cid-".len() + ENCRYPTION_KEY_ID_BYTES * 2
                    && rest["quic-cid-".len()..].chars().all(|c| c.is_ascii_hexdigit()),
                "case {arn:?}: expected an opaque hexadecimal id, got {name:?}"
            );
            assert!(
                !name.contains("targetgroup") && !name.contains("0123456789abcdef"),
                "case {arn:?}: expected nothing of the ARN in the name, got {name:?}"
            );
            assert!(
                !seen.contains(&name),
                "case {arn:?}: expected a name of its own, got {name:?} again"
            );
            // Derived, so the same target group reads the same name on every later call.
            assert_eq!(
                name,
                quic_cid_encryption_secret_name(arn),
                "case {arn:?}: expected the same name twice"
            );
            seen.push(name);
        }
    }

    /// The document the secret holds carries a key and an id for it, each of the published
    /// width, and two documents never carry one key.
    #[test]
    fn the_document_carries_key_material_of_its_own() {
        let first: ::serde_json::Value = ::serde_json::from_str(&encryption_keys_document())
            .expect("the document is JSON");
        let second: ::serde_json::Value = ::serde_json::from_str(&encryption_keys_document())
            .expect("the document is JSON");
        for (case, document) in [("the first", &first), ("the second", &second)] {
            for (member, bytes) in [
                ("KeyId", ENCRYPTION_KEY_ID_BYTES),
                ("Key", ENCRYPTION_KEY_BYTES),
            ] {
                let value = document[member].as_str().unwrap_or_default();
                assert!(
                    value.len() == bytes * 2 && value.chars().all(|c| c.is_ascii_hexdigit()),
                    "case {case:?}: expected {member} of {bytes} hexadecimal bytes, got \
                     {value:?}"
                );
            }
        }
        assert_ne!(
            first["Key"], second["Key"],
            "case \"two documents\": expected key material of its own in each, got {first:?} and \
             {second:?}"
        );
    }

    /// The record reports the ARN Secrets Manager allocated, at the one status a secret in
    /// service carries, and no reason.
    #[test]
    fn the_record_reports_the_allocated_arn_as_active() {
        let arn = "arn:aws:secretsmanager:us-west-2:000000000000:secret:\
                   elasticloadbalancing!quic-cid-0123456789abcdef-AbCdEf";
        let shape = QuicCidEncryptionRecord {
            secret_arn: arn.to_string(),
        }
        .to_shape();
        assert_eq!(
            (
                shape.secret_arn.as_deref(),
                shape.secret_status.as_deref(),
                shape.reason.as_deref()
            ),
            (Some(arn), Some(SECRET_STATUS_ACTIVE), None),
            "expected the allocated ARN reported as {SECRET_STATUS_ACTIVE} with no reason, got \
             {shape:?}"
        );
    }
}
