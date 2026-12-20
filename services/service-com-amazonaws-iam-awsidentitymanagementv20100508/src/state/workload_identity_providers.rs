// SPDX-License-Identifier: CC0-1.0

//! The workload identity providers a collection holds: "a provider is the issuer and the
//! trust boundary for every workload identifier minted under it"
//! (`CreateWorkloadIdentityProvider`).
//!
//! A provider is created in the collection its `ResourceScope` names — the ACCOUNT the call
//! is made in, or the ORGANIZATION that account belongs to — and inside that collection two
//! things identify it: its NAME, which "must be unique within the collection it is created
//! in" and "becomes the resource name segment of the provider's ARN"
//! (`CreateWorkloadIdentityProviderRequest$ProviderName`), and the DOMAIN it claims, which
//! "roots the identifiers minted under the provider"
//! (`CreateWorkloadIdentityProviderRequest$WorkloadIdentityDomain`) and so can root the
//! identifiers of only one issuer. Both readings live here beside the record they are taken
//! over, so a create and a read cannot disagree about which provider a name or a domain
//! names.
//!
//! The provider's ID is minted from the account's own counter and never from its name, since
//! it "does not change for the life of the provider"
//! (`CreateWorkloadIdentityProviderResponse$ProviderId`): a provider is the thing the id
//! names, so a name that is created, given up and created again names a NEW provider with a
//! new id.

#[allow(unused_imports)]
use super::*;
use crate::ops::types::{
    WorkloadIdentityJwtOutboundSignerDetail, WorkloadIdentityJwtSignerConfiguration,
    WorkloadIdentityOutboundSigners,
};

/// The resource type a workload identity provider's ARN carries:
/// "arn:aws:iam::111122223333:workload-identity-provider/PaymentsProd"
/// (`CreateWorkloadIdentityProviderResponse$Arn`).
pub const WORKLOAD_IDENTITY_PROVIDER_RESOURCE_TYPE: &str = "workload-identity-provider";

/// The `workloadIdentityProviderScopeType` value that creates the provider in the CALLING
/// ACCOUNT: "ACCOUNT creates the provider in your account … If you do not include this
/// parameter, it defaults to ACCOUNT" (`CreateWorkloadIdentityProviderRequest$ResourceScope`).
/// One of the two values the enum declares, which
/// `ops::types::WORKLOAD_IDENTITY_PROVIDER_SCOPE_TYPE_VALUES` records.
pub const WORKLOAD_IDENTITY_SCOPE_ACCOUNT: &str = "ACCOUNT";

/// The `workloadIdentityProviderScopeType` value that creates the provider in the account's
/// ORGANIZATION: "ORGANIZATION creates it in your organization". See
/// [`WORKLOAD_IDENTITY_SCOPE_ACCOUNT`].
pub const WORKLOAD_IDENTITY_SCOPE_ORGANIZATION: &str = "ORGANIZATION";

/// The `workloadIdentityProviderSchemeType` value that renders an identifier "in the form
/// defined by SPIFFE … rooted at the provider's WorkloadIdentityDomain"
/// (`CreateWorkloadIdentityProviderRequest$Scheme`). One of the two values the enum declares,
/// which `ops::types::WORKLOAD_IDENTITY_PROVIDER_SCHEME_TYPE_VALUES` records.
pub const WORKLOAD_IDENTITY_SCHEME_SPIFFE: &str = "SPIFFE";

/// The `workloadIdentityProviderSchemeType` value that renders "the path alone, with neither
/// the spiffe:// prefix nor the domain". See [`WORKLOAD_IDENTITY_SCHEME_SPIFFE`].
pub const WORKLOAD_IDENTITY_SCHEME_NONE: &str = "NONE";

/// The `FeatureType` value naming the capability an organization has to opt in to before it
/// owns IAM resources: "creating organization-level resources is an opt-in capability. Your
/// organization cannot create organization-level resources until the management account
/// enables the capability … The organization-level resources that this capability governs
/// include workload identity providers … that you create with a ResourceScope of
/// ORGANIZATION" (`EnableOrganizationLevelResources`). One of the three values the enum
/// declares, which [`crate::ops::types::FEATURE_TYPE_VALUES`] records.
pub const FEATURE_ORGANIZATION_IAM_RESOURCES: &str = "OrganizationIamResources";

/// The prefix IAM gives an ACCOUNT-scoped provider's id: "IAM prefixes it with AWPA for an
/// account-scoped provider" (`CreateWorkloadIdentityProviderResponse$ProviderId`). `ProviderId`
/// is modelled as `idType` (len 16..128, pattern `^[\w]+$`), which this prefix plus the shared
/// id suffix satisfies.
const ACCOUNT_PROVIDER_ID_PREFIX: &str = "AWPA";

/// The prefix IAM gives an ORGANIZATION-scoped provider's id: "and AWPO for an
/// organization-scoped provider". See [`ACCOUNT_PROVIDER_ID_PREFIX`].
const ORGANIZATION_PROVIDER_ID_PREFIX: &str = "AWPO";

/// How many workload identity providers one collection may hold.
///
/// AWS's "IAM and STS quotas" page publishes no figure for a workload identity provider, so
/// this bound is the emulator's own: it is what stops the provider map growing without end on
/// repeated creates, and it sits far above any onboarding a caller does by hand. A create past
/// it is refused with the modelled `LimitExceededException`, whose documentation says "the
/// error message describes the limit exceeded", exactly as a create past any other of this
/// service's bounds is.
pub const MAX_WORKLOAD_IDENTITY_PROVIDERS: usize = 100;

/// The JWT outbound signers IAM creates WITH a provider: "IAM creates one JSON Web Token
/// (JWT) outbound signer for each supported signing algorithm along with the provider"
/// (`CreateWorkloadIdentityProvider`).
///
/// Each row is the pair one signer reports — the JWS algorithm its key signs under, which
/// "matches both the alg header of the credentials this key issues and the alg of its JWKS
/// entry" (`WorkloadIdentityJwtOutboundSignerDetail$SigningAlgorithm`), and the algorithm of
/// the key itself (`WorkloadIdentityJwtSignerConfiguration$KeyAlgorithm`, documented "for
/// example ECC_NIST_P384"). `ES384` is the JWS algorithm of a NIST P-384 signing key (RFC
/// 7518, "ECDSA using P-384 and SHA-384"), so the pair is the model's own example read
/// through that register.
pub const WORKLOAD_IDENTITY_JWT_SIGNERS: &[WorkloadIdentityJwtSigner] =
    &[WorkloadIdentityJwtSigner {
        signing_algorithm: "ES384",
        key_algorithm: "ECC_NIST_P384",
    }];

/// One supported JWT signing algorithm, as [`WORKLOAD_IDENTITY_JWT_SIGNERS`] records it.
#[derive(Debug, Clone, Copy)]
pub struct WorkloadIdentityJwtSigner {
    /// The JWS `alg` the key signs under.
    pub signing_algorithm: &'static str,
    /// The algorithm of the key itself.
    pub key_algorithm: &'static str,
}

/// One persisted workload identity provider: what its create supplied, plus what IAM minted
/// for it.
///
/// Held under the provider's ARN in
/// [`ComAmazonawsIamAwsidentitymanagementv20100508State::workload_identity_providers`], so the
/// name (which the ARN is derived from) is the provider's handle within its collection.
#[derive(Debug, Clone)]
pub struct WorkloadIdentityProviderRecord {
    /// "The friendly name of the provider, as supplied on the request"
    /// (`$ProviderName`) — the case the creator chose, which the ARN carries too.
    pub provider_name: String,
    /// "The unique identifier of the provider, which does not change for the life of the
    /// provider" (`$ProviderId`), minted by
    /// [`ComAmazonawsIamAwsidentitymanagementv20100508State::next_workload_identity_provider_id`].
    pub provider_id: String,
    /// "The resolved scope of the provider, so ACCOUNT is reported when the request omitted
    /// it" (`$ResourceScope`), one of the values `workloadIdentityProviderScopeType` declares.
    pub resource_scope: String,
    /// "The naming scheme of the identifiers minted under the provider" (`$Scheme`), one of
    /// the values `workloadIdentityProviderSchemeType` declares.
    pub scheme: String,
    /// "A description of the provider. If you omit it, the provider carries no description
    /// and responses omit the Description element" (`$Description`), so `None` is a provider
    /// created without one.
    pub description: Option<String>,
    /// "The domain that roots the identifiers minted under the provider" (`$WorkloadIdentityDomain`),
    /// present only for a provider that claims one — which is every `SPIFFE` provider and no
    /// `NONE` provider.
    pub workload_identity_domain: Option<String>,
    /// "The date and time, in ISO 8601 date-time format, when the provider was created"
    /// (`$CreateDate`), which is also when its JWT signers started signing.
    pub create_date: ::aws_smithy_types::DateTime,
    /// The tags the provider carries, sorted by key, or `None` for a provider carrying none —
    /// "the tags attached to the provider. Present only when the provider carries tags"
    /// (`$Tags`).
    pub tags: Option<Vec<Tag>>,
}

impl WorkloadIdentityProviderRecord {
    /// The provider's outbound signing material, as a create or a read of it reports: "the
    /// JWT signers only, one for each supported signing algorithm, plus the publishing
    /// endpoints. The X509 list is empty, because you attach a certificate authority after
    /// the provider exists" (`$OutboundSigners`).
    ///
    /// The signers are the supported algorithms ([`WORKLOAD_IDENTITY_JWT_SIGNERS`]), each
    /// signing since the provider was created, and the publishing endpoints are addresses of
    /// THIS emulator under the provider ([`workload_identity_oidc_issuer_uri`],
    /// [`workload_identity_bundle_endpoint_url`]), so a client reads back a location it can
    /// reach rather than one of the real service's. `endpoint` is the address this request was
    /// served at (`ctx.endpoint()`).
    ///
    /// The X.509 list is reported EMPTY rather than omitted, because "a format with no signer
    /// reports an empty list" (`WorkloadIdentityOutboundSigners`), and nothing attaches a
    /// certificate authority to a provider yet.
    #[must_use]
    pub fn reported_outbound_signers(&self, endpoint: &str) -> WorkloadIdentityOutboundSigners {
        let issuer = workload_identity_oidc_issuer_uri(endpoint, &self.provider_id);
        WorkloadIdentityOutboundSigners {
            x509: Some(Vec::new()),
            jwt: Some(
                WORKLOAD_IDENTITY_JWT_SIGNERS
                    .iter()
                    .map(|signer| WorkloadIdentityJwtOutboundSignerDetail {
                        signing_algorithm: Some(signer.signing_algorithm.to_string()),
                        configuration: Some(WorkloadIdentityJwtSignerConfiguration {
                            key_algorithm: signer.key_algorithm.to_string(),
                        }),
                        start_signing_time: Some(self.create_date),
                    })
                    .collect(),
            ),
            bundle_endpoint_url: Some(workload_identity_bundle_endpoint_url(&issuer)),
            oidc_issuer_uri: Some(issuer),
        }
    }
}

/// The ARN of a workload identity provider named `provider_name` in the collection
/// `collection`: `arn:aws:iam::<collection>:workload-identity-provider/<name>`.
///
/// The name "becomes the resource name segment of the provider's ARN" (`$ProviderName`), and
/// the collection fills the ARN's account segment — the account id for an account-scoped
/// provider, and the organization id for an organization-scoped one, the form the sibling
/// resource publishes ("arn:aws:iam::o-abc123def4:workload-identity-template/PaymentsFleet",
/// `CreateWorkloadIdentityTemplateResponse$Arn`). IAM is a global service, so the region
/// segment is empty, exactly as it is for [`user_arn`].
#[must_use]
pub fn workload_identity_provider_arn(collection: &str, provider_name: &str) -> String {
    format!("arn:aws:iam::{collection}:{WORKLOAD_IDENTITY_PROVIDER_RESOURCE_TYPE}/{provider_name}")
}

/// The provider's issuer URI: "it matches the iss claim of the JWT SPIFFE Verifiable
/// Identity Document (SVID) credentials that the provider issues, and it is the OpenID
/// Connect (OIDC) discovery root for the provider's JSON Web Key Set (JWKS)"
/// (`WorkloadIdentityOutboundSigners$OidcIssuerUri`).
///
/// An address of THIS emulator, rooted at the endpoint the request was served at, under the
/// provider's own id — which is what a caller resolving the JWKS has to be able to reach. The
/// id rather than the name, because the id "does not change for the life of the provider"
/// (`$ProviderId`).
#[must_use]
pub fn workload_identity_oidc_issuer_uri(endpoint: &str, provider_id: &str) -> String {
    format!(
        "{}/{WORKLOAD_IDENTITY_PROVIDER_RESOURCE_TYPE}/{provider_id}",
        endpoint.trim_end_matches('/')
    )
}

/// The provider's "SPIFFE trust bundle endpoint for the provider's trust domain"
/// (`WorkloadIdentityOutboundSigners$BundleEndpointUrl`): the bundle published under the
/// provider's own issuer root ([`workload_identity_oidc_issuer_uri`]), so it too is an
/// address of this emulator.
#[must_use]
pub fn workload_identity_bundle_endpoint_url(issuer_uri: &str) -> String {
    format!("{issuer_uri}/{WORKLOAD_IDENTITY_BUNDLE_PATH_SEGMENT}")
}

/// The segment [`workload_identity_bundle_endpoint_url`] publishes the trust bundle under.
/// SPIFFE names the document a trust bundle, and the endpoint serving it sits beside the
/// issuer's discovery root rather than at it, so the two addresses the provider reports are
/// distinct.
const WORKLOAD_IDENTITY_BUNDLE_PATH_SEGMENT: &str = "trust-bundle";

/// The message a create naming a provider name its collection already holds is refused with —
/// the `EntityAlreadyExistsException` message: "the provider's name must be unique within the
/// collection it is created in. A name conflict returns EntityAlreadyExistsException"
/// (`CreateWorkloadIdentityProvider`).
///
/// The sentence names the identity the request supplied, in the fixed text of IAM's
/// entity-already-exists family for a provider (`Provider with name ` … ` already exists.`,
/// which `CreateSAMLProvider` words its name conflict with).
#[must_use]
pub fn workload_identity_provider_name_taken(provider_name: &str) -> String {
    format!("Provider with name {provider_name} already exists.")
}

/// The message a create claiming a domain another provider of the collection already roots
/// its identifiers at is refused with — the `EntityAlreadyExistsException` message.
///
/// Worded like the name conflict above over the attribute that collided, which is the shape
/// this service's provider family states such a conflict in: `CreateSAMLProvider` answers
/// `Provider with name ` … ` already exists.` and `CreateOpenIDConnectProvider` answers
/// `Provider with url ` … ` already exists.`, each naming the attribute that identifies one of
/// those providers and the value the request supplied.
#[must_use]
pub fn workload_identity_domain_taken(domain: &str) -> String {
    format!("Provider with workload identity domain {domain} already exists.")
}

/// The message a create asking for the ORGANIZATION scope is refused with while the
/// account's organization has not opted in to owning IAM resources: "your organization
/// cannot create organization-level resources until the management account enables the
/// capability" (`EnableOrganizationLevelResources`), so the scope names a collection the
/// account has none of — "an invalid or out-of-range value … supplied for an input parameter"
/// (`InvalidInputException`).
pub const ORGANIZATION_LEVEL_RESOURCES_NOT_ENABLED: &str =
    "The request was rejected because your organization has not enabled organization-level \
     resources.";

/// The message a read addressing an ARN the collection holds no workload identity provider
/// under is refused with — the `NoSuchEntityException` message, whose fixed text closes on the
/// ARN the request carried, as this service's other provider readers word theirs
/// (`OpenIDConnect Provider not found for arn ` …).
#[must_use]
pub fn workload_identity_provider_not_found(arn: &str) -> String {
    format!("Workload identity provider not found for arn {arn}")
}

/// Why a create cannot be served the `WorkloadIdentityDomain` it did or did not carry, or
/// `None` when the pair of `scheme` and `domain` is one IAM mints identifiers from.
///
/// "This parameter is required when Scheme is SPIFFE, because the domain is the naming root
/// rendered into every identifier. Do not include it when Scheme is NONE"
/// (`CreateWorkloadIdentityProviderRequest$WorkloadIdentityDomain`) — so each scheme admits
/// exactly one of the two shapes, and the other is "an invalid or out-of-range value …
/// supplied for an input parameter" (`InvalidInputException`). The ONE reading of that pair,
/// so every write that sets a provider's naming scheme refuses the same combinations with the
/// same sentence.
#[must_use]
pub fn workload_identity_domain_refusal(scheme: &str, domain: Option<&str>) -> Option<String> {
    match (scheme, domain) {
        (WORKLOAD_IDENTITY_SCHEME_SPIFFE, None) => Some(format!(
            "WorkloadIdentityDomain is required when Scheme is {WORKLOAD_IDENTITY_SCHEME_SPIFFE}."
        )),
        (WORKLOAD_IDENTITY_SCHEME_NONE, Some(_)) => Some(format!(
            "WorkloadIdentityDomain must not be specified when Scheme is \
             {WORKLOAD_IDENTITY_SCHEME_NONE}."
        )),
        _ => None,
    }
}

impl ComAmazonawsIamAwsidentitymanagementv20100508State {
    /// The id the NEXT workload identity provider created at `resource_scope` carries: the
    /// account's counter, spelled with the prefix that scope's providers carry
    /// ([`ACCOUNT_PROVIDER_ID_PREFIX`], [`ORGANIZATION_PROVIDER_ID_PREFIX`]).
    ///
    /// ONE counter for both scopes, so no two providers the account ever creates share an id,
    /// and the counter is never wound back: a provider deleted and created again under the
    /// same name is a new provider with a new id, which is what "does not change for the life
    /// of the provider" (`$ProviderId`) leaves room for.
    pub fn next_workload_identity_provider_id(&mut self, resource_scope: &str) -> String {
        self.workload_identity_provider_id_seq += 1;
        let prefix = if resource_scope == WORKLOAD_IDENTITY_SCOPE_ORGANIZATION {
            ORGANIZATION_PROVIDER_ID_PREFIX
        } else {
            ACCOUNT_PROVIDER_ID_PREFIX
        };
        unique_id(prefix, self.workload_identity_provider_id_seq)
    }

    /// The provider that already roots its identifiers at `domain`, or `None` when no provider
    /// this store holds claims it.
    ///
    /// A domain "roots the identifiers minted under the provider"
    /// (`$WorkloadIdentityDomain`), and an identifier rooted at a domain names ONE issuer, so a
    /// domain is claimed by at most one provider whichever collection that provider was created
    /// in: this is the reading a create takes before it claims one. The comparison is over the
    /// stored value as the pattern admits it — lowercase only ("use lowercase characters
    /// only") — so there is no case to fold.
    ///
    /// A READ: nothing is written whichever way it answers.
    #[must_use]
    pub fn workload_identity_provider_claiming(
        &self,
        domain: &str,
    ) -> Option<&WorkloadIdentityProviderRecord> {
        self.workload_identity_providers
            .values()
            .find(|provider| provider.workload_identity_domain.as_deref() == Some(domain))
    }

    /// The organization an organization-level IAM resource of this account is created in —
    /// the collection its ARN names — or the sentence a create asking for that scope is
    /// refused with.
    ///
    /// "Creating organization-level resources is an opt-in capability. Your organization
    /// cannot create organization-level resources until the management account enables the
    /// capability" (`EnableOrganizationLevelResources`), so there are two ways a request can
    /// name a collection this account has none of: it belongs to no organization at all, or
    /// its organization has not opted in ([`FEATURE_ORGANIZATION_IAM_RESOURCES`]). Each is
    /// answered with the sentence AWS states for that condition — the first with the one its
    /// own modelled error words ([`RootAccessPrecondition::OrganizationNotFound`]), the second
    /// with [`ORGANIZATION_LEVEL_RESOURCES_NOT_ENABLED`].
    ///
    /// A READ: nothing is written whichever way it answers.
    pub fn organization_level_resources_collection(&self) -> Result<&str, &'static str> {
        let Some(organization) = self.organization.as_ref() else {
            return Err(RootAccessPrecondition::OrganizationNotFound.message());
        };
        if !organization
            .enabled_root_access_features
            .contains(FEATURE_ORGANIZATION_IAM_RESOURCES)
        {
            return Err(ORGANIZATION_LEVEL_RESOURCES_NOT_ENABLED);
        }
        Ok(&organization.organization_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a provider's id is minted from the account's counter and carries the prefix of
    /// the scope it was created at, so two creates — of two names, or of one name given up
    /// and taken again — never share an id.
    #[test]
    fn every_provider_is_minted_its_own_id() {
        let mut account = ComAmazonawsIamAwsidentitymanagementv20100508State::default();
        // The rows span what the rule generalises over: both scopes, interleaved, and the
        // same scope asked for twice.
        let rows = [
            ("the first account-scoped provider", WORKLOAD_IDENTITY_SCOPE_ACCOUNT, "AWPA"),
            ("an organization-scoped provider", WORKLOAD_IDENTITY_SCOPE_ORGANIZATION, "AWPO"),
            ("another account-scoped provider", WORKLOAD_IDENTITY_SCOPE_ACCOUNT, "AWPA"),
            ("another organization-scoped provider", WORKLOAD_IDENTITY_SCOPE_ORGANIZATION, "AWPO"),
        ];
        let mut minted: Vec<String> = Vec::new();
        for (case, scope, prefix) in rows {
            let id = account.next_workload_identity_provider_id(scope);
            assert!(
                id.starts_with(prefix),
                "case {case:?}: expected an id prefixed {prefix}, got {id:?}"
            );
            // `idType` is modelled len 16..128, pattern `^[\w]+$`.
            assert!(
                (16..=128).contains(&id.len())
                    && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'),
                "case {case:?}: expected an id matching idType, got {id:?}"
            );
            assert!(
                !minted.contains(&id),
                "case {case:?}: expected a fresh id, got the held {id:?}"
            );
            minted.push(id);
        }
    }

    /// RULE: each naming scheme admits exactly one shape of `WorkloadIdentityDomain` —
    /// `SPIFFE` requires one, `NONE` forbids one — and every other combination is refused.
    #[test]
    fn a_scheme_admits_only_its_own_domain_shape() {
        let rows = [
            ("SPIFFE with a domain", WORKLOAD_IDENTITY_SCHEME_SPIFFE, Some("example.com"), false),
            ("SPIFFE with none", WORKLOAD_IDENTITY_SCHEME_SPIFFE, None, true),
            ("NONE with no domain", WORKLOAD_IDENTITY_SCHEME_NONE, None, false),
            ("NONE with a domain", WORKLOAD_IDENTITY_SCHEME_NONE, Some("example.com"), true),
            (
                "SPIFFE with a nested domain",
                WORKLOAD_IDENTITY_SCHEME_SPIFFE,
                Some("prod.payments.example.com"),
                false,
            ),
        ];
        for (case, scheme, domain, refused) in rows {
            let refusal = workload_identity_domain_refusal(scheme, domain);
            assert_eq!(
                refusal.is_some(),
                refused,
                "case {case:?}: expected refused={refused}, got {refusal:?}"
            );
        }
    }

    /// RULE: a domain roots the identifiers of at most one provider, so the account answers
    /// which provider claims a domain and nothing for one no provider claims.
    #[test]
    fn a_domain_is_claimed_by_at_most_one_provider() {
        let mut account = ComAmazonawsIamAwsidentitymanagementv20100508State::default();
        let claimed = "payments.example.com";
        let arn = workload_identity_provider_arn(::engine::emulator_account_id(), "Payments");
        let provider_id =
            account.next_workload_identity_provider_id(WORKLOAD_IDENTITY_SCOPE_ACCOUNT);
        account.workload_identity_providers.insert(
            arn.clone(),
            WorkloadIdentityProviderRecord {
                provider_name: "Payments".to_string(),
                provider_id,
                resource_scope: WORKLOAD_IDENTITY_SCOPE_ACCOUNT.to_string(),
                scheme: WORKLOAD_IDENTITY_SCHEME_SPIFFE.to_string(),
                description: None,
                workload_identity_domain: Some(claimed.to_string()),
                create_date: now(),
                tags: None,
            },
        );
        // The rows span what the rule generalises over: the claimed domain, a domain nothing
        // claims, and a longer domain the claimed one is a suffix of.
        let rows = [
            ("the claimed domain", claimed, true),
            ("an unclaimed domain", "ledger.example.com", false),
            ("a domain the claimed one roots", "a.payments.example.com", false),
        ];
        for (case, domain, expected) in rows {
            let holder = account.workload_identity_provider_claiming(domain);
            assert_eq!(
                holder.is_some(),
                expected,
                "case {case:?}: expected claimed={expected}, got {:?}",
                holder.map(|provider| provider.provider_name.clone())
            );
        }
    }
}
