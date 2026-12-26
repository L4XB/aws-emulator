// SPDX-License-Identifier: CC0-1.0

//! One organization Config rule deployed from this account, and the projection the
//! organization Config rule read paths report it through.
//!
//! An organization Config rule is the ORGANIZATION-level record of a Config rule
//! deployment: it is held by the account that deployed it — "The
//! DescribeOrganizationConfigRules and DescribeOrganizationConformancePacks APIs can only
//! see and interact with the organization-related resource that were deployed from within
//! the account calling those APIs" — and it carries the rule metadata the deployment named
//! (managed, Custom Lambda or Custom Policy) and the accounts excluded from it. The Config
//! rules it DEPLOYS live in the organization's member accounts, which one engine's store
//! (ONE account in ONE Region) does not hold, so nothing here reports a member account's
//! own rules.

use super::*;

use crate::ops::types::{
    OrganizationConfigRule, OrganizationCustomPolicyRuleMetadata,
    OrganizationCustomPolicyRuleMetadataNoPolicy, OrganizationCustomRuleMetadata,
    OrganizationManagedRuleMetadata,
};

/// The most organization Config rules one account can hold, after which
/// `PutOrganizationConfigRule` refuses a NEW one with
/// `MaxNumberOfOrganizationConfigRulesExceededException` ("You have reached the limit of the
/// number of organization Config rules you can create. For more information, see see Service
/// Limits in the Config Developer Guide").
///
/// 150 is the number of Config rules the Config Developer Guide's "Service Limits"
/// publishes per account per Region, the same bound this emulator enforces on the account's
/// own rules ([`CONFIG_RULES_QUOTA`]) — an organization Config rule creates one Config rule
/// in each account it applies to, so the organization-level record is bounded by the same
/// published number. One engine's store stands for ONE account, so the limit is enforced
/// over the whole store, and it is also what bounds how many rules
/// [`ComAmazonawsConfigserviceStarlingdoveserviceState::organization_config_rules`] can
/// hold.
pub const ORGANIZATION_CONFIG_RULES_QUOTA: usize = CONFIG_RULES_QUOTA;

/// How many organization Config rules one `DescribeOrganizationConfigRules` page carries
/// when the request does not ask for a page size — `Limit` defaults to 0, which is
/// "unspecified" rather than "no results": "The maximum number of organization Config rules
/// returned on each page. If you do no specify a number, Config uses the default. The
/// default is 100" (`DescribeOrganizationConfigRulesRequest$Limit`), which is also that
/// member's own maximum (`CosmosPageLimit`, range 0..100).
pub const DESCRIBE_ORGANIZATION_CONFIG_RULES_PAGE_SIZE: usize = 100;

/// The ARN resource type of an organization Config rule, as Config spells it in the ARNs it
/// mints (`arn:aws:config:<region>:<account>:organization-config-rule/<name>/<id>`), the way
/// an organization conformance pack's is spelled
/// ([`ORGANIZATION_CONFORMANCE_PACK_ARN_RESOURCE_TYPE`]).
pub const ORGANIZATION_CONFIG_RULE_ARN_RESOURCE_TYPE: &str = "organization-config-rule";

/// The ARN of an organization Config rule: both the rule's name and the id Config assigned
/// it are part of the ARN, the way an organization conformance pack's are
/// ([`organization_conformance_pack_arn`]).
pub fn organization_config_rule_arn(region: &str, name: &str, id: &str) -> String {
    ::emulator_server::emulator_arn(
        ARN_SERVICE,
        region,
        &format!("{ORGANIZATION_CONFIG_RULE_ARN_RESOURCE_TYPE}/{name}/{id}"),
    )
}

/// How many opaque characters the id Config assigns an organization Config rule carries
/// after its prefix, for the same reason an organization conformance pack's id is written
/// short: the whole ARN it is the last segment of has to stay inside the 1..256 length
/// `OrganizationConfigRule$OrganizationConfigRuleArn` (`StringWithCharLimit256`) allows,
/// beside a name of up to 64 characters.
const ORGANIZATION_CONFIG_RULE_ID_CHARS: usize = 9;

/// The id Config assigns an organization Config rule created in this emulator: the resource
/// type the ARN names it under and [`ORGANIZATION_CONFIG_RULE_ID_CHARS`] opaque base-36
/// characters.
///
/// DRAWN ([`opaque_id`]) rather than derived from how many rules have been created: the
/// model declares no member that reports this id on its own, so the one place a caller reads
/// it is the last segment of the rule's ARN ([`organization_config_rule_arn`]).
pub fn mint_organization_config_rule_id() -> String {
    format!(
        "{ORGANIZATION_CONFIG_RULE_ARN_RESOURCE_TYPE}-{}",
        opaque_id(ORGANIZATION_CONFIG_RULE_ID_CHARS)
    )
}

/// How Config words `NoSuchOrganizationConfigRuleException` for the `missing` names of a
/// request that named organization Config rules this account does not hold.
///
/// Worded as this service words the same refusal for the organization conformance packs
/// ([`no_such_organization_conformance_pack_message`]), naming the organization CONFIG RULE
/// the request asked about: the fixed sentence states the class of failure, and what follows
/// it is BUILT FROM THE REQUEST — the names the caller sent that resolved to no rule, in the
/// order they were sent, rendered as the list the request carried them as.
pub fn no_such_organization_config_rule_message(missing: &[String]) -> String {
    format!(
        "No such organization config rule exists. Organization Config Rule(s): [{}]",
        missing.join(", ")
    )
}

/// How Config words `ValidationException` for a `PutOrganizationConfigRule` that names no
/// rule metadata at all, or more than one kind of it: "Make sure to specify one of either
/// OrganizationCustomPolicyRuleMetadata for Custom Policy rules,
/// OrganizationCustomRuleMetadata for Custom Lambda rules, or OrganizationManagedRuleMetadata
/// for managed rules" (`PutOrganizationConfigRule`).
///
/// The three members are optional on their own, so the request walk cannot refuse a request
/// that carries none or several of them; the sentence states which one of the three the
/// request has to carry, and carries no part of the request, because WHICH of them the
/// caller sent is what the sentence already enumerates.
pub const ONE_ORGANIZATION_RULE_METADATA_MESSAGE: &str =
    "Make sure to specify one of either OrganizationCustomPolicyRuleMetadata for Custom Policy \
     rules, OrganizationCustomRuleMetadata for Custom Lambda rules, or \
     OrganizationManagedRuleMetadata for managed rules.";

/// WHICH kind of rule an organization Config rule deploys, with the metadata the deployment
/// named it with: "There are two types of rules: Config Managed Rules and Config Custom
/// Rules... Config custom rules created with Lambda are called Config Custom Lambda Rules
/// and Config custom rules created with Guard are called Config Custom Policy Rules"
/// (`PutOrganizationConfigRule`).
///
/// Exactly ONE of the three is held, because exactly one of the three metadata members is
/// what a deployment may carry ([`ONE_ORGANIZATION_RULE_METADATA_MESSAGE`]), and a
/// deployment of a rule this account already holds REPLACES it — a rule that was managed and
/// is deployed again as a Custom Policy rule is a Custom Policy rule.
#[derive(Debug, Clone)]
pub enum OrganizationConfigRuleMetadata {
    /// "If you are adding an Config managed rule, you must specify the rule's identifier for
    /// the RuleIdentifier key."
    Managed(OrganizationManagedRuleMetadata),
    /// "When you use PutOrganizationConfigRule to add a Custom Lambda rule to Config, you
    /// must specify the Amazon Resource Name (ARN) that Lambda assigns to the function."
    CustomLambda(OrganizationCustomRuleMetadata),
    /// The Custom Policy rule's metadata, including the Guard policy the deployment carried.
    CustomPolicy(OrganizationCustomPolicyRuleMetadata),
}

/// One organization Config rule deployed from this account.
///
/// The entry is the rule's stored CONFIGURATION — what the deployment was last requested
/// with — which is what `DescribeOrganizationConfigRules` reports it back as.
#[derive(Debug, Clone)]
pub struct OrganizationConfigRuleEntry {
    /// `OrganizationConfigRuleName`, which is unique per account and is what every
    /// organization Config rule operation names the rule by.
    pub name: String,
    pub arn: String,
    /// The metadata of the ONE kind of rule this deployment named, replaced by a later
    /// `PutOrganizationConfigRule` for the same name.
    pub metadata: OrganizationConfigRuleMetadata,
    /// "A comma-separated list of accounts excluded from organization Config rule"
    /// (`OrganizationConfigRule$ExcludedAccounts`), as the deployment named them.
    pub excluded_accounts: Vec<String>,
    /// "The timestamp of the last update" (`OrganizationConfigRule$LastUpdateTime`) — the
    /// instant of the call that last deployed this rule.
    pub last_update_requested_at: SystemTime,
    /// Tags are taken at creation, the way an organization conformance pack's are, and
    /// reached through [`ComAmazonawsConfigserviceStarlingdoveserviceState::tags_of`].
    pub tags: TagSet,
}

impl OrganizationConfigRuleEntry {
    /// The modelled `OrganizationConfigRule`, read back out of state: every member comes
    /// from what the rule was last deployed with, never from the request asking for it.
    ///
    /// A Custom Policy rule reports `OrganizationCustomPolicyRuleMetadataNoPolicy` — the
    /// same metadata WITHOUT the policy text, which `GetOrganizationCustomRulePolicy` is the
    /// read of — so this read never hands back the Guard policy the deployment carried.
    pub fn to_organization_config_rule(&self) -> OrganizationConfigRule {
        let (managed, custom_lambda, custom_policy) = match &self.metadata {
            OrganizationConfigRuleMetadata::Managed(managed) => {
                (Some(managed.clone()), None, None)
            }
            OrganizationConfigRuleMetadata::CustomLambda(custom) => {
                (None, Some(custom.clone()), None)
            }
            OrganizationConfigRuleMetadata::CustomPolicy(policy) => (
                None,
                None,
                Some(OrganizationCustomPolicyRuleMetadataNoPolicy {
                    description: policy.description.clone(),
                    organization_config_rule_trigger_types: policy
                        .organization_config_rule_trigger_types
                        .clone(),
                    input_parameters: policy.input_parameters.clone(),
                    maximum_execution_frequency: policy.maximum_execution_frequency.clone(),
                    resource_types_scope: policy.resource_types_scope.clone(),
                    resource_id_scope: policy.resource_id_scope.clone(),
                    tag_key_scope: policy.tag_key_scope.clone(),
                    tag_value_scope: policy.tag_value_scope.clone(),
                    policy_runtime: Some(policy.policy_runtime.clone()),
                    debug_log_delivery_accounts: policy.debug_log_delivery_accounts.clone(),
                }),
            ),
        };
        OrganizationConfigRule {
            organization_config_rule_name: self.name.clone(),
            organization_config_rule_arn: self.arn.clone(),
            organization_managed_rule_metadata: managed,
            organization_custom_rule_metadata: custom_lambda,
            excluded_accounts: Some(self.excluded_accounts.clone()),
            last_update_time: Some(timestamp(self.last_update_requested_at)),
            organization_custom_policy_rule_metadata: custom_policy,
        }
    }
}
