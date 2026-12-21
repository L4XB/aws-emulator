// SPDX-License-Identifier: CC0-1.0

//! The association plane of one agent space: what a stored service association is, which
//! IAM roles the configuration it carries names this service will ASSUME, and how a
//! configuration naming a role this service could not assume is refused.
//!
//! An association "defin[es] how the agent interacts with external services"
//! (`Association`), and for an AWS account that interaction is made UNDER a role of the
//! customer's: `assumableRoleArn` is the "Role ARN to be assumed by AIDevOps to operate on
//! behalf of customer" and `agentElevatedRoleArn` the "IAM role ARN to be assumed by
//! AIDevOps for elevated directed actions on behalf of the customer"
//! (`AWSConfiguration` / `SourceAwsConfiguration` member docs). A role whose trust policy
//! does not let this service make that assume FOR THIS AGENT SPACE is a role the
//! association could never work under, so the write is refused rather than stored — which
//! is why every role a configuration names is resolved against the account's IAM records
//! ([`unassumable_role_refusal`]) before anything is persisted.
//!
//! The reading of one role's trust relationship is the tree's one reading of it
//! (`service_common::iam_role`), so the document that decides it is the one a client's
//! `CreateRole` or `UpdateAssumeRolePolicy` left on the role. It is the HELD reading: a
//! role this account's IAM holds nothing under is no evidence about the role the caller
//! named — a service role is routinely provisioned out of band — so only a stored trust
//! document that itself withholds the assume is refused.

use std::collections::HashMap;
use std::time::SystemTime;

use super::{agent_space_arn, caller_account_id, to_date_time};
use crate::ops::types::{
    Association, CapabilityConfiguration, NetworkAccessConfiguration, NotificationPolicy,
    ServiceConfiguration,
};

/// This service's own service principal, the one a role it assumes has to trust.
///
/// Cited: `SourceAwsConfiguration$assumableRoleArn`'s own documentation names it — the
/// `iam:PassRole` grant that member requires carries "the condition iam:PassedToService set
/// to aidevops.amazonaws.com".
pub const SERVICE_PRINCIPAL: &str = "aidevops.amazonaws.com";

/// The condition key naming the RESOURCE a cross-service assume is made for: the agent
/// space whose association the role would be assumed for.
pub const SOURCE_ARN_CONDITION_KEY: &str = "aws:SourceArn";

/// The condition key naming the ACCOUNT that agent space belongs to.
pub const SOURCE_ACCOUNT_CONDITION_KEY: &str = "aws:SourceAccount";

/// The condition key an `externalId` the configuration carries is presented under.
///
/// `SourceAwsConfiguration$externalId` is the "External ID for additional security when
/// assuming the role", so the assume carries it and a trust statement conditioned on it is
/// satisfied by the configuration that names the same value.
pub const EXTERNAL_ID_CONDITION_KEY: &str = "sts:ExternalId";

/// The STS action a session that carries the identity it acts FOR performs on the role it
/// is opened against, beside the assume itself.
pub const SET_SOURCE_IDENTITY_ACTION: &str = "sts:SetSourceIdentity";

/// The STS action a session that carries the caller's tags performs on the role it is
/// opened against. This service does not require it — a trust that withholds it is still a
/// role the elevated path can be taken under — but a session it IS granted on is the one
/// whose work is attributable in the monitored account's trail, which is why the refusal
/// below recommends it.
const TAG_SESSION_ACTION: &str = "sts:TagSession";

/// The STS actions this service performs on a role an association names it assumes to
/// OPERATE for the association: the assume itself and nothing more.
pub const OPERATING_ROLE_ACTIONS: &[&str] =
    &[::service_common::iam_trust_policy::ASSUME_ROLE_ACTION];

/// The STS actions this service performs on the ELEVATED role of an association.
///
/// An elevated role is assumed "for elevated directed actions on behalf of the customer"
/// (`AWSConfiguration$agentElevatedRoleArn`), which are the mutating operations an agent
/// takes for a named human once they are approved — so the session it takes them under
/// carries the identity it acts for (`sts:SetSourceIdentity`) beside the assume itself,
/// which is what makes the action attributable to that human in the monitored account. A
/// trust policy that admits the bare assume alone is therefore not a role the elevated path
/// can be taken under, which is what makes these two the actions the grant is read against.
pub const ELEVATED_ROLE_ACTIONS: &[&str] = &[
    ::service_common::iam_trust_policy::ASSUME_ROLE_ACTION,
    SET_SOURCE_IDENTITY_ACTION,
];

/// The name of the session this service opens to VERIFY the elevated role of a monitor
/// account configuration, which the refusal of a role that verification could not be made
/// against names.
///
/// A verification is a FIXED thing this service does, not one per request, so the session it
/// is attempted under is a constant: a caller writes its trust policy's condition keys
/// against that name, and tooling tells this check apart from the other role checks this
/// service makes by it.
pub const ELEVATED_ROLE_VERIFICATION_SESSION: &str = "monitorElevatedRoleVerificationSession";

/// The name of the session this service opens to verify a role an association is OPERATED
/// under (`assumableRoleArn` and the runtime roles the other configurations name).
///
/// CHOSEN, the model stating none: a constant naming the verification, formed as
/// [`ELEVATED_ROLE_VERIFICATION_SESSION`] is. What it may NOT be is a value derived from the
/// request — a verification a caller cannot write a trust policy against, and a refusal that
/// looks unique on every call, is no verification a client can act on.
pub const OPERATING_ROLE_VERIFICATION_SESSION: &str = "assumableRoleVerificationSession";

/// The `ValidationStatus` value a validation that has SUCCEEDED carries.
///
/// Source: the value set of the model's `ValidationStatus` enum, as the generated type
/// module renders it (`crate::ops::types::VALIDATION_STATUS_VALUES`), whose other values
/// are the outcome of a validation that failed and one still in progress — neither of which
/// a STORED association carries, every role it names having been resolved before it was
/// written.
pub const VALIDATION_STATUS_VALID: &str = "valid";

/// The `ValidationStatus` value a validation that has FAILED carries: "The association has
/// failed validation and requires attention", from the same enum's value set.
///
/// What `ValidateAwsAssociations` sets on an association whose configuration names a role this
/// service can no longer assume — a trust policy rewritten after the association was written.
pub const VALIDATION_STATUS_INVALID: &str = "invalid";

/// Whether `configuration` configures an AWS ACCOUNT source — the configurations
/// `ValidateAwsAssociations` is about.
///
/// The three are the union members that configure Amazon Web Services accounts rather than a
/// third-party service: the monitor account (`aws`), the single source account (`sourceAws`)
/// and the Organization source (`sourceAwsOrg`), named by the member each carries
/// ([`configuration_service_type`]).
#[must_use]
pub fn is_aws_configuration(configuration: &ServiceConfiguration) -> bool {
    matches!(
        configuration,
        ServiceConfiguration::Aws(_)
            | ServiceConfiguration::sourceAws(_)
            | ServiceConfiguration::sourceAwsOrg(_)
    )
}

/// What the digest of an association identifier is taken over, so a draw for an
/// association cannot coincide with a draw of the same namespace and number for any other
/// kind of resource.
pub(super) const ASSOCIATION_IDENTIFIER_CONTEXT: &str = "devopsagent/association-identifier";

/// The most service associations one AgentSpace holds before `AssociateService` answers
/// `ServiceQuotaExceededException`.
///
/// CHOSEN, like this service's other per-space bounds: the model states no association
/// quota, and the `serviceId` an association is keyed by is the caller's own value, so this
/// is what keeps one space's association map bounded however many creates arrive.
pub const MAX_ASSOCIATIONS_PER_AGENT_SPACE: usize = 1_000;

/// The refusal message a create that would take an agent space past
/// [`MAX_ASSOCIATIONS_PER_AGENT_SPACE`] carries: the quota and the space it was met in,
/// worded as this service words its other per-space quota refusals.
#[must_use]
pub fn association_quota_message(agent_space_id: &str) -> String {
    format!(
        "The request would exceed the maximum number of associations \
         ({MAX_ASSOCIATIONS_PER_AGENT_SPACE}) for agent space {agent_space_id}"
    )
}

/// A persisted service association of one agent space.
///
/// The configuration is held AS THE CALLER SUPPLIED IT, so what a read reports is what the
/// association was created or updated with; the one value reported rather than stored is the
/// elevated role's validation status, which follows from the role having been resolved
/// before the association was written ([`AssociationRecord::reported_configuration`]).
#[derive(Debug, Clone)]
pub struct AssociationRecord {
    pub association_id: String,
    pub agent_space_id: String,
    pub service_id: String,
    pub configuration: ServiceConfiguration,
    pub capabilities: Option<HashMap<String, CapabilityConfiguration>>,
    pub notification_policy: Option<NotificationPolicy>,
    /// The association's own validation status.
    pub status: String,
    pub created_at: SystemTime,
    pub updated_at: SystemTime,
}

impl AssociationRecord {
    /// The modelled `Association` for this record.
    pub fn to_api(&self) -> Association {
        Association {
            agent_space_id: self.agent_space_id.clone(),
            created_at: to_date_time(self.created_at),
            updated_at: to_date_time(self.updated_at),
            status: Some(self.status.clone()),
            association_id: self.association_id.clone(),
            service_id: self.service_id.clone(),
            configuration: self.reported_configuration(),
            capabilities: self.capabilities.clone(),
            notification_policy: self.notification_policy.clone(),
        }
    }

    /// The stored configuration with the elevated role's validation status on it: the ONE
    /// place that status is rendered, so every read of one association reports the same
    /// thing about it.
    ///
    /// The status follows from the write: an association is stored only once every role its
    /// configuration names has been resolved against the account's IAM records, so the
    /// elevated role of a STORED association is one this service validated — and a
    /// configuration that names none reports no such status at all.
    fn reported_configuration(&self) -> ServiceConfiguration {
        let mut configuration = self.configuration.clone();
        match &mut configuration {
            ServiceConfiguration::Aws(aws) => {
                aws.agent_elevated_role_arn_status = aws
                    .agent_elevated_role_arn
                    .as_ref()
                    .map(|_| VALIDATION_STATUS_VALID.to_string());
            }
            ServiceConfiguration::sourceAws(source) => {
                source.agent_elevated_role_arn_status = source
                    .agent_elevated_role_arn
                    .as_ref()
                    .map(|_| VALIDATION_STATUS_VALID.to_string());
            }
            // Every other configuration names no elevated role, so there is no such status
            // to report for it.
            _ => {}
        }
        configuration
    }
}

/// One IAM role a configuration names, the STS actions this service performs on it, and the
/// session the verification of it is attempted under.
#[derive(Debug, Clone)]
pub struct ConfiguredRole {
    pub role_arn: String,
    pub actions: &'static [&'static str],
    pub verification_session: &'static str,
}

/// Every IAM role the configuration `configuration` names, with the actions this service
/// performs on each.
///
/// The ONE place that reading lives, so the write path that validates the roles and any
/// later reader of them cannot disagree about which members name a role.
#[must_use]
pub fn configured_roles(configuration: &ServiceConfiguration) -> Vec<ConfiguredRole> {
    let mut roles: Vec<ConfiguredRole> = Vec::new();
    let mut operating = |role_arn: Option<&String>| {
        if let Some(role_arn) = role_arn.filter(|value| !value.is_empty()) {
            roles.push(ConfiguredRole {
                role_arn: role_arn.clone(),
                actions: OPERATING_ROLE_ACTIONS,
                verification_session: OPERATING_ROLE_VERIFICATION_SESSION,
            });
        }
    };
    match configuration {
        ServiceConfiguration::Aws(aws) => {
            operating(Some(&aws.assumable_role_arn));
            operating(aws.service_management_role_arn.as_ref());
        }
        ServiceConfiguration::sourceAws(source) => operating(Some(&source.assumable_role_arn)),
        ServiceConfiguration::Github(github) => operating(github.runtime_role_arn.as_ref()),
        ServiceConfiguration::Gitlab(gitlab) => operating(gitlab.runtime_role_arn.as_ref()),
        ServiceConfiguration::Slack(slack) => operating(
            slack
                .bidirectional
                .as_ref()
                .map(|bidirectional| &bidirectional.role_arn),
        ),
        ServiceConfiguration::Msteams(teams) => operating(
            teams
                .bidirectional
                .as_ref()
                .map(|bidirectional| &bidirectional.role_arn),
        ),
        ServiceConfiguration::releaseManagement(release) => {
            let NetworkAccessConfiguration::privateAccess(access) = &release.network_access;
            operating(Some(&access.runtime_role_arn));
        }
        _ => {}
    }
    // The elevated role is assumed for more than the plain assume, so it is collected with
    // its own action set rather than beside the operating roles above.
    if let Some(role_arn) = elevated_role_arn(configuration).filter(|value| !value.is_empty()) {
        roles.push(ConfiguredRole {
            role_arn: role_arn.to_string(),
            actions: ELEVATED_ROLE_ACTIONS,
            verification_session: ELEVATED_ROLE_VERIFICATION_SESSION,
        });
    }
    roles
}

/// The TYPE of service an association's configuration configures: the name of the
/// `ServiceConfiguration` member it carries.
///
/// Source: the member names of the model's `ServiceConfiguration` union, which is what a
/// request naming service types to filter a listing by names them by.
#[must_use]
pub fn configuration_service_type(configuration: &ServiceConfiguration) -> &'static str {
    match configuration {
        ServiceConfiguration::sourceAws(_) => "sourceAws",
        ServiceConfiguration::sourceAwsOrg(_) => "sourceAwsOrg",
        ServiceConfiguration::Aws(_) => "aws",
        ServiceConfiguration::Github(_) => "github",
        ServiceConfiguration::Slack(_) => "slack",
        ServiceConfiguration::Dynatrace(_) => "dynatrace",
        ServiceConfiguration::Servicenow(_) => "servicenow",
        ServiceConfiguration::Mcpservernewrelic(_) => "mcpservernewrelic",
        ServiceConfiguration::Mcpserverdatadog(_) => "mcpserverdatadog",
        ServiceConfiguration::Mcpserver(_) => "mcpserver",
        ServiceConfiguration::Gitlab(_) => "gitlab",
        ServiceConfiguration::Mcpserversplunk(_) => "mcpserversplunk",
        ServiceConfiguration::eventChannel(_) => "eventChannel",
        ServiceConfiguration::Azure(_) => "azure",
        ServiceConfiguration::Azuredevops(_) => "azuredevops",
        ServiceConfiguration::Mcpservergrafana(_) => "mcpservergrafana",
        ServiceConfiguration::Pagerduty(_) => "pagerduty",
        ServiceConfiguration::Mcpserversigv4(_) => "mcpserversigv4",
        ServiceConfiguration::Remoteagent(_) => "remoteagent",
        ServiceConfiguration::Remoteagentsigv4(_) => "remoteagentsigv4",
        ServiceConfiguration::Msteams(_) => "msteams",
        ServiceConfiguration::Agentspace(_) => "agentspace",
        ServiceConfiguration::releaseManagement(_) => "releaseManagement",
    }
}

/// The elevated role `configuration` names, for the two configurations that carry one.
#[must_use]
pub fn elevated_role_arn(configuration: &ServiceConfiguration) -> Option<&str> {
    match configuration {
        ServiceConfiguration::Aws(aws) => aws.agent_elevated_role_arn.as_deref(),
        ServiceConfiguration::sourceAws(source) => source.agent_elevated_role_arn.as_deref(),
        _ => None,
    }
}

/// The `externalId` `configuration` presents when this service assumes its role, for the
/// configuration that carries one.
#[must_use]
fn external_id(configuration: &ServiceConfiguration) -> Option<&str> {
    match configuration {
        ServiceConfiguration::sourceAws(source) => source.external_id.as_deref(),
        _ => None,
    }
}

/// The condition keys the assume of a role for the association of `agent_space_id`
/// carries: the agent space the work is for, the account it belongs to, and the external id
/// the configuration presents.
///
/// A key the request carries no value for is left out rather than guessed at: a clause over
/// such a key is one the assume cannot be shown to satisfy, which is the fail-closed
/// reading the shared evaluation takes of it.
#[must_use]
pub fn assume_context(
    region: &str,
    agent_space_id: &str,
    configuration: &ServiceConfiguration,
) -> Vec<(String, String)> {
    let mut context = vec![
        (
            SOURCE_ARN_CONDITION_KEY.to_string(),
            agent_space_arn(region, agent_space_id),
        ),
        (
            SOURCE_ACCOUNT_CONDITION_KEY.to_string(),
            caller_account_id().to_string(),
        ),
    ];
    if let Some(external_id) = external_id(configuration).filter(|value| !value.is_empty()) {
        context.push((
            EXTERNAL_ID_CONDITION_KEY.to_string(),
            external_id.to_string(),
        ));
    }
    context
}

/// The refusal message a configuration naming a role this service could not assume carries.
///
/// The fixed text is "Invalid STS role configuration for session " + ". Verify the role's
/// trust policy."; the single variable part is the session the verification was attempted
/// under, which is the constant naming that verification
/// ([`ELEVATED_ROLE_VERIFICATION_SESSION`], [`OPERATING_ROLE_VERIFICATION_SESSION`]).
/// Neither the role nor the member that named it is echoed: the sentence tells the caller
/// which verification failed and what to inspect.
#[must_use]
pub fn invalid_sts_role_message(session_name: &str) -> String {
    format!(
        "Invalid STS role configuration for session {session_name}. \
         Verify the role's trust policy."
    )
}

/// The refusal message an ELEVATED role whose trust admits the bare assume but withholds the
/// source-identity stamp carries — the one class of trust failure that has a remediation to
/// state, so it states it rather than asking the caller to inspect the document.
///
/// The variable parts are the role the configuration named and this service's own principal
/// ([`SERVICE_PRINCIPAL`]), the one the grant has to be written for; everything else is fixed
/// text. The grant it asks for is the one the elevated session is opened under
/// ([`ELEVATED_ROLE_ACTIONS`]) plus the tagging this service does not require.
#[must_use]
pub fn elevated_role_without_source_identity_message(role_arn: &str) -> String {
    let assume = ::service_common::iam_trust_policy::ASSUME_ROLE_ACTION;
    let set_source_identity = SET_SOURCE_IDENTITY_ACTION;
    let tag_session = TAG_SESSION_ACTION;
    format!(
        "Elevated role trust policy validation failed for {role_arn}: the role allows \
         {assume} but rejects the SourceIdentity-stamped assumption the agent-actions \
         credential flow performs \u{2014} the trust policy is missing {set_source_identity}. \
         Grant the {SERVICE_PRINCIPAL} service principal {assume}, {set_source_identity}, \
         {tag_session} ({tag_session} is optional but recommended for CloudTrail \
         attribution)."
    )
}

/// The refusal message an operation addressed to one association answers with when the
/// `associationId` it was given names none in the agent space it resolved.
///
/// The form every refusal of a resource INSIDE a space this service words takes (see
/// [`super::chat_not_found_message`]): the kind of resource the operation resolved and the
/// identifier the request carried, taken verbatim from it; the containing space is already
/// known to the caller, so it is not repeated.
#[must_use]
pub fn association_not_found_message(association_id: &str) -> String {
    format!("Association not found: {association_id}")
}

/// The refusal a write of `configuration` into the agent space `agent_space_id` answers
/// when it names a role this service could not assume for that space, or `None` when every
/// role it names is one this service could assume.
///
/// The refusal is CLASSIFIED rather than uniform: a trust document that admits the bare
/// assume but withholds one of the further STS actions the use of that role performs says
/// exactly which action is missing and what grant to write
/// ([`elevated_role_without_source_identity_message`]), while a document that withholds the
/// assume itself — an untrusted principal, an explicit deny, a `Condition` narrowed to
/// another resource or account — is the verification's generic sentence
/// ([`invalid_sts_role_message`]), there being no one action to name.
///
/// Call it with NO store guard held: it asks IAM over the in-process callback.
pub async fn unassumable_role_refusal(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    agent_space_id: &str,
    configuration: &ServiceConfiguration,
) -> Option<String> {
    let context = assume_context(region, agent_space_id, configuration);
    for role in configured_roles(configuration) {
        let unauthorized = assume_is_unauthorized(ctx, region, &role, &context, role.actions).await;
        if !unauthorized {
            continue;
        }
        // The role is one this service could not take on. WHICH part of the assume the
        // document withheld is what the sentence then turns on: when the role performs more
        // than the bare assume, the assume alone is asked about again, and a document that
        // grants it withholds only the session action this service would have performed
        // beside it.
        let session_actions: Vec<&str> = role
            .actions
            .iter()
            .copied()
            .filter(|action| *action != ::service_common::iam_trust_policy::ASSUME_ROLE_ACTION)
            .collect();
        if session_actions == [SET_SOURCE_IDENTITY_ACTION]
            && !assume_is_unauthorized(
                ctx,
                region,
                &role,
                &context,
                &[::service_common::iam_trust_policy::ASSUME_ROLE_ACTION],
            )
            .await
        {
            return Some(elevated_role_without_source_identity_message(&role.role_arn));
        }
        return Some(invalid_sts_role_message(role.verification_session));
    }
    None
}

/// Whether IAM answered that the stored trust policy of `role` withholds `actions` from this
/// service for the assume `context` describes: the ONE hop the classification above takes,
/// so both questions it asks of one document are asked the same way.
async fn assume_is_unauthorized(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    role: &ConfiguredRole,
    context: &[(String, String)],
    actions: &[&str],
) -> bool {
    ::service_common::iam_role::held_role_assume_of_actions_is_unauthorized(
        ctx,
        region,
        &role.role_arn,
        SERVICE_PRINCIPAL,
        context,
        actions,
    )
    .await
}
