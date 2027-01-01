// SPDX-License-Identifier: CC0-1.0

//! What a request may ASK FOR given the security configuration the cluster carries.
//!
//! # The rule this module implements
//!
//! A security configuration is "stored in the service and can be specified when a cluster is
//! created" (`CreateSecurityConfiguration` doc), and it is what SWITCHES ON the cluster
//! features whose settings other members carry. A member that sets such a feature's details
//! therefore has to arrive with the configuration that enables it, and a feature that is
//! enabled has to arrive with the details it needs:
//!
//! * Kerberos attributes are "attributes for Kerberos configuration when Kerberos
//!   authentication is enabled using a security configuration"
//!   (`RunJobFlow$KerberosAttributes` doc), so a launch carrying them needs a security
//!   configuration, and one carrying a KERBEROS security configuration needs the attributes
//!   its KDC is configured from ([`launch_kerberos_refusal`]);
//! * a step's runtime role is the identity a step runs under on a cluster whose security
//!   configuration enables runtime roles
//!   ([`super::ComAmazonawsEmrElasticmapreduceState::is_runtime_role_enabled_cluster`]), so a
//!   submission naming one to a cluster that has none is refused rather than queued to run
//!   under the instance profile instead ([`step_runtime_role_refusal`]).
//!
//! Both are read off the request and the state the account already holds, so they are
//! answered before anything is minted or appended: no cluster is launched for a Kerberos
//! request that configures no KDC, and no step is queued for a runtime role the cluster
//! cannot assume.
//!
//! The sentences are recorded behavior — `RunJobFlow` and `AddJobFlowSteps` model only
//! `InternalServerError` (`smithy_query(query="operation",
//! operation="RunJobFlow,AddJobFlowSteps")`) — so these refusals travel under the
//! request-validation envelope [`crate::scaffolded::Scaffolded::validation`] builds. Each
//! sentence below is WHOLLY fixed: none of them carries a name, an id or a value of the
//! request.

use super::*;

/// The document section that configures how a cluster AUTHENTICATES, and the Kerberos
/// configuration inside it, as the security-configuration document spells them (Amazon EMR
/// Management Guide, the security-configuration JSON reference — the same two names
/// `CreateSecurityConfiguration` judges a submitted document by).
const AUTHENTICATION_CONFIGURATION: &str = "AuthenticationConfiguration";
const KERBEROS_CONFIGURATION: &str = "KerberosConfiguration";

/// How Amazon EMR refuses a launch that sets Kerberos attributes while naming no security
/// configuration at all.
pub const KERBEROS_ATTRIBUTES_WITHOUT_A_SECURITY_CONFIGURATION_MESSAGE: &str =
    "Security configuration is required to set Kerberos attributes.";

/// How it refuses a launch that sets them beside a security configuration that configures no
/// Kerberos: the same sentence, naming what the configuration has to carry.
pub const KERBEROS_ATTRIBUTES_WITHOUT_A_KERBEROS_CONFIGURATION_MESSAGE: &str =
    "Security configuration with Kerberos configuration is required to set Kerberos \
     attributes.";

/// How it refuses the other half of the pair: a launch naming a Kerberos security
/// configuration and none of the attributes its KDC is configured from.
pub const KERBEROS_CONFIGURATION_WITHOUT_ATTRIBUTES_MESSAGE: &str =
    "Enabling Kerberos requires Kerberos attributes.";

/// How `AddJobFlowSteps` refuses a step that names a runtime role on a cluster whose security
/// configuration does not enable runtime roles: a wholly fixed sentence naming the member the
/// caller has to remove.
pub const RUNTIME_ROLES_UNSUPPORTED_MESSAGE: &str =
    "Runtime roles are not supported on this cluster. Please remove the ExecutionRoleArn \
     parameter and re-run the request.";

impl ComAmazonawsEmrElasticmapreduceState {
    /// The security-configuration document stored under `name`, parsed — `None` for a name
    /// this account holds no configuration under, and for a document that is not JSON.
    ///
    /// The document is held VERBATIM ([`SecurityConfigurationRecord`]), so this is a read of
    /// exactly what `CreateSecurityConfiguration` stored; every reading of a configuration's
    /// document goes through it, including the one that resolves a CLUSTER's configuration
    /// first ([`Self::cluster_security_configuration`]).
    #[must_use]
    pub fn security_configuration_document(&self, name: &str) -> Option<::serde_json::Value> {
        let record = self.security_configurations.get(name)?;
        ::serde_json::from_str::<::serde_json::Value>(&record.security_configuration).ok()
    }

    /// Whether the security configuration stored under `name` configures KERBEROS: its
    /// `AuthenticationConfiguration` carries a `KerberosConfiguration`.
    ///
    /// A name this account holds no configuration under configures nothing, the same way a
    /// document that leaves the section out does.
    #[must_use]
    pub fn configures_kerberos(&self, name: &str) -> bool {
        self.security_configuration_document(name)
            .and_then(|document| {
                Some(
                    document
                        .get(AUTHENTICATION_CONFIGURATION)?
                        .get(KERBEROS_CONFIGURATION)?
                        .is_object(),
                )
            })
            .unwrap_or(false)
    }
}

/// Why a cluster launch cannot be accepted for how it pairs Kerberos attributes with a
/// security configuration, if it cannot.
///
/// `configures_kerberos` is whether the configuration the launch NAMED carries a Kerberos
/// configuration, read off the account's stored documents
/// ([`ComAmazonawsEmrElasticmapreduceState::configures_kerberos`]); a launch naming none
/// names no document to read.
#[must_use]
pub fn launch_kerberos_refusal(
    kerberos_attributes: Option<&KerberosAttributes>,
    security_configuration: Option<&str>,
    configures_kerberos: bool,
) -> Option<&'static str> {
    let named_configuration = security_configuration.is_some_and(|name| !name.is_empty());
    match (kerberos_attributes.is_some(), named_configuration) {
        (true, false) => Some(KERBEROS_ATTRIBUTES_WITHOUT_A_SECURITY_CONFIGURATION_MESSAGE),
        (true, true) if !configures_kerberos => {
            Some(KERBEROS_ATTRIBUTES_WITHOUT_A_KERBEROS_CONFIGURATION_MESSAGE)
        }
        (false, true) if configures_kerberos => {
            Some(KERBEROS_CONFIGURATION_WITHOUT_ATTRIBUTES_MESSAGE)
        }
        _ => None,
    }
}

/// Why a step submission that names a runtime role cannot be accepted, if it cannot: the
/// cluster it is submitted to does not enable runtime roles.
///
/// A submission that names none asks for no runtime role, so nothing of the cluster's
/// security configuration is answered for it.
#[must_use]
pub fn step_runtime_role_refusal(
    execution_role_arn: Option<&str>,
    runtime_roles_enabled: bool,
) -> Option<&'static str> {
    let names_a_runtime_role = execution_role_arn.is_some_and(|arn| !arn.is_empty());
    (names_a_runtime_role && !runtime_roles_enabled).then_some(RUNTIME_ROLES_UNSUPPORTED_MESSAGE)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The attributes a Kerberized launch carries: the realm its nodes belong to and the
    /// password of the KDC's admin service, both `@required` of the shape.
    fn kerberos_attributes() -> KerberosAttributes {
        KerberosAttributes {
            realm: "EC2.INTERNAL".to_string(),
            kdc_admin_password: "not-a-real-password".to_string(),
            ..KerberosAttributes::default()
        }
    }

    /// RULE: Kerberos attributes and a Kerberos security configuration are a PAIR — either
    /// both or neither — and which half is missing is what the sentence states.
    ///
    /// The rows span every combination of the two halves, a configuration that carries
    /// Kerberos and one that does not, and a named configuration spelled as the empty string,
    /// which names none.
    #[test]
    fn kerberos_attributes_and_a_kerberos_configuration_arrive_together() {
        let attributes = kerberos_attributes();
        /// One row: the case, whether the launch sets Kerberos attributes, the configuration it
        /// names, whether that configuration carries Kerberos, and the sentence it earns.
        type Row<'a> = (&'a str, bool, Option<&'a str>, bool, Option<&'static str>);
        let rows: Vec<Row<'_>> = vec![
            ("neither half", false, None, false, None),
            (
                "attributes and no security configuration",
                true,
                None,
                false,
                Some(KERBEROS_ATTRIBUTES_WITHOUT_A_SECURITY_CONFIGURATION_MESSAGE),
            ),
            (
                "attributes and an empty security configuration name",
                true,
                Some(""),
                false,
                Some(KERBEROS_ATTRIBUTES_WITHOUT_A_SECURITY_CONFIGURATION_MESSAGE),
            ),
            (
                "attributes beside an encryption-only configuration",
                true,
                Some("encryption-only"),
                false,
                Some(KERBEROS_ATTRIBUTES_WITHOUT_A_KERBEROS_CONFIGURATION_MESSAGE),
            ),
            (
                "attributes beside a Kerberos configuration",
                true,
                Some("kerberized"),
                true,
                None,
            ),
            (
                "a Kerberos configuration and no attributes",
                false,
                Some("kerberized"),
                true,
                Some(KERBEROS_CONFIGURATION_WITHOUT_ATTRIBUTES_MESSAGE),
            ),
            (
                "an encryption-only configuration and no attributes",
                false,
                Some("encryption-only"),
                false,
                None,
            ),
        ];

        for (case, carries, named, configures_kerberos, expected) in rows {
            let actual = launch_kerberos_refusal(
                carries.then_some(&attributes),
                named,
                configures_kerberos,
            );
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a step naming a runtime role is refused exactly when its cluster does not enable
    /// runtime roles; a step naming none is never answered for the cluster's configuration.
    #[test]
    fn a_runtime_role_needs_a_cluster_that_enables_runtime_roles() {
        let arn = "arn:aws:iam::000000000000:role/StepRuntime";
        // (case, the role the step names, whether the cluster enables runtime roles, expected)
        let rows: [(&str, Option<&str>, bool, Option<&'static str>); 5] = [
            ("no runtime role on a plain cluster", None, false, None),
            (
                "no runtime role on a runtime-role cluster",
                None,
                true,
                None,
            ),
            (
                "a runtime role on a plain cluster",
                Some(arn),
                false,
                Some(RUNTIME_ROLES_UNSUPPORTED_MESSAGE),
            ),
            (
                "an empty runtime role names none",
                Some(""),
                false,
                None,
            ),
            (
                "a runtime role on a runtime-role cluster",
                Some(arn),
                true,
                None,
            ),
        ];

        for (case, execution_role_arn, enabled, expected) in rows {
            let actual = step_runtime_role_refusal(execution_role_arn, enabled);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
