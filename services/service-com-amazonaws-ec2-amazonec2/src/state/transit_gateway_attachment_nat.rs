// SPDX-License-Identifier: CC0-1.0

//! The NAT configuration ONE transit gateway attachment carries: whether the gateway
//! translates addresses for it, whether it installs routes for the translated ranges, and the
//! rules it translates by.
//!
//! "With NAT gateway support enabled, the transit gateway translates addresses in each rule's
//! `MatchSourceCidr` range to the corresponding addresses in its `NatCidr` range"
//! (`ModifyTransitGatewayAttachmentNatConfiguration`), and "the transit gateway applies
//! changes asynchronously. To check the result, use
//! `GetTransitGatewayAttachmentNatConfiguration`" — so a modification leaves the
//! configuration in a TRANSIENT state the clock owes the terminal one, exactly as every other
//! transit gateway state move of this crate does.
//!
//! Split out of the [`crate::state`] module root so each file holds one concern, and
//! re-exported from it, so a handler reaches these as `crate::state::<item>` like every other
//! primitive there.

use super::*;
use crate::ops::types::{TransitGatewayNatRule, TransitGatewayNatRuleRequest};

/// `TransitGatewayAttachmentNatGatewaySupportState`'s `enabled` member: NAT gateway support
/// is in effect for the attachment
/// (`smithy_query(query="shape",shape="TransitGatewayAttachmentNatGatewaySupportState")`).
pub const NAT_GATEWAY_SUPPORT_STATE_ENABLED: &str = "enabled";

/// That enum's `disabled` member: NAT gateway support is not in effect, which is where an
/// attachment nobody has configured rests.
pub const NAT_GATEWAY_SUPPORT_STATE_DISABLED: &str = "disabled";

/// That enum's `enabling` member: the transient state a modification that turns NAT gateway
/// support on leaves the attachment in while the gateway applies the change.
pub const NAT_GATEWAY_SUPPORT_STATE_ENABLING: &str = "enabling";

/// That enum's `disabling` member: the transient state a modification that turns NAT gateway
/// support off leaves the attachment in.
pub const NAT_GATEWAY_SUPPORT_STATE_DISABLING: &str = "disabling";

/// `TransitGatewayAttachmentNatGatewaySupportValue`'s `enable` member: the value a request
/// names to turn NAT gateway support on
/// (`smithy_query(query="shape",shape="TransitGatewayAttachmentNatGatewaySupportValue")`).
///
/// Beside [`NAT_SYSTEM_ROUTE_SUPPORT_ENABLE`] rather than shared with it: the two members
/// belong to different catalogs, which happen to spell this word the same way, and a reader
/// that compares a value of one against a constant of the other ties the two together.
pub const NAT_GATEWAY_SUPPORT_VALUE_ENABLE: &str = "enable";

/// That enum's `disable` member.
pub const NAT_GATEWAY_SUPPORT_VALUE_DISABLE: &str = "disable";

/// `TransitGatewayAttachmentNatSystemRouteSupportValue`'s `enable` member — "for these
/// attachments, the default is enable"
/// (`ModifyTransitGatewayAttachmentNatConfigurationRequest$NatSystemRouteSupport`), and "for
/// VPC attachments, the transit gateway always installs these routes", so this is where an
/// attachment nobody has configured rests.
pub const NAT_SYSTEM_ROUTE_SUPPORT_ENABLE: &str = "enable";

/// That enum's `disable` member.
pub const NAT_SYSTEM_ROUTE_SUPPORT_DISABLE: &str = "disable";

/// `TransitGatewayNatRuleState`'s `pending` member — "the transit gateway is applying a change
/// to the rule" (`TransitGatewayNatRule$State`): the state a rule a modification has just
/// written sits in.
pub const TRANSIT_GATEWAY_NAT_RULE_STATE_PENDING: &str = "pending";

/// That enum's `activated` member — "the rule is in effect because NAT gateway support is
/// enabled for the attachment".
pub const TRANSIT_GATEWAY_NAT_RULE_STATE_ACTIVATED: &str = "activated";

/// That enum's `deactivated` member — "the rule isn't in effect because NAT gateway support is
/// disabled for the attachment".
pub const TRANSIT_GATEWAY_NAT_RULE_STATE_DEACTIVATED: &str = "deactivated";

/// That enum's `deleting` member: the state a rule a reset is taking away sits in until the
/// clock takes it off the attachment.
pub const TRANSIT_GATEWAY_NAT_RULE_STATE_DELETING: &str = "deleting";

/// How many NAT gateway rules one attachment may carry: the maximum of the modelled
/// `TransitGatewayNatRuleRequestList` / `TransitGatewayNatRuleList` `@length`, which is also
/// what the member documents — "you can specify up to 50 rules for an attachment"
/// (`ModifyTransitGatewayAttachmentNatConfigurationRequest$NatGatewayRules`).
pub const MAX_TRANSIT_GATEWAY_NAT_RULES: usize = 50;

/// The lowest rule number a NAT gateway rule may carry: "valid values are 1 to 32766"
/// (`TransitGatewayNatRuleRequest$RuleNumber`).
pub const MIN_TRANSIT_GATEWAY_NAT_RULE_NUMBER: i32 = 1;

/// The highest one, from the same sentence.
pub const MAX_TRANSIT_GATEWAY_NAT_RULE_NUMBER: i32 = 32766;

/// The multicast range a rule's source range may not meet: "the CIDR block can't overlap the
/// multicast range (224.0.0.0/4) or the link-local range (169.254.0.0/16)"
/// (`TransitGatewayNatRuleRequest$MatchSourceCidr`).
pub const MULTICAST_CIDR_BLOCK: &str = "224.0.0.0/4";

/// The link-local range, from the same sentence.
pub const LINK_LOCAL_CIDR_BLOCK: &str = "169.254.0.0/16";

/// The ranges a rule's translated range has to sit inside: "the CIDR block must be in a
/// private (RFC 1918) or shared address space (RFC 6598) range"
/// (`TransitGatewayNatRuleRequest$NatCidr`) — the three RFC 1918 blocks and the one RFC 6598
/// block, which is the whole of what those two documents set aside.
pub const PRIVATE_AND_SHARED_CIDR_BLOCKS: [&str; 4] = [
    "10.0.0.0/8",
    "172.16.0.0/12",
    "192.168.0.0/16",
    "100.64.0.0/10",
];

/// The NAT configuration one transit gateway attachment carries, as both operations of it
/// report it.
///
/// Held beside the attachment records rather than on them, the way
/// [`ComAmazonawsEc2Amazonec2State::transit_gateway_metering_policy_moves`] is: the modelled
/// attachment shapes carry no member for any of this, so an attachment that has never been
/// configured has no entry at all and is reported at the resting values
/// ([`Self::default`]).
#[derive(Debug, Clone)]
pub struct TransitGatewayAttachmentNatConfiguration {
    /// "The state of NAT gateway support for the attachment"
    /// (`GetTransitGatewayAttachmentNatConfigurationResult$NatGatewaySupport`), one of the
    /// four members of `TransitGatewayAttachmentNatGatewaySupportState` — the STATE catalog,
    /// which a request names its own value out of
    /// ([`NAT_GATEWAY_SUPPORT_VALUE_ENABLE`]).
    pub nat_gateway_support: String,
    /// "Specifies whether the transit gateway installs routes for the NAT CIDRs in the route
    /// tables to which the attachment propagates" (`$NatSystemRouteSupport`), one of the two
    /// members of `TransitGatewayAttachmentNatSystemRouteSupportValue`.
    pub nat_system_route_support: String,
    /// "The NAT gateway rules for the attachment" (`$NatGatewayRules`), in rule-number order —
    /// the order the rules are evaluated in and the order every report of them carries.
    pub rules: Vec<TransitGatewayNatRule>,
}

impl Default for TransitGatewayAttachmentNatConfiguration {
    /// Where an attachment nobody has configured rests: NAT gateway support off, system
    /// routes for the translated ranges on, and no rules — "if you omit this parameter, the
    /// existing rules don't change", so an attachment that was never given any has none.
    fn default() -> Self {
        Self {
            nat_gateway_support: NAT_GATEWAY_SUPPORT_STATE_DISABLED.to_string(),
            nat_system_route_support: NAT_SYSTEM_ROUTE_SUPPORT_ENABLE.to_string(),
            rules: Vec::new(),
        }
    }
}

/// What one `ModifyTransitGatewayAttachmentNatConfiguration` asks for, as the handler has
/// already read every member of it.
///
/// A spec rather than separate arguments, so the one writer below takes the whole change at
/// once: a member the request left out is `None` here, which is what leaves the stored value
/// as it was — "if you omit this parameter, the current value doesn't change".
#[derive(Debug, Clone, Default)]
pub struct TransitGatewayAttachmentNatModification {
    /// The `TransitGatewayAttachmentId` the change is for.
    pub transit_gateway_attachment_id: String,
    /// `NatGatewaySupport` as the request named it ([`NAT_GATEWAY_SUPPORT_VALUE_ENABLE`] /
    /// [`NAT_GATEWAY_SUPPORT_VALUE_DISABLE`]), or `None` when it named none.
    pub nat_gateway_support: Option<String>,
    /// `NatSystemRouteSupport` as the request named it, or `None` when it named none.
    pub nat_system_route_support: Option<String>,
    /// The rules the request asks to replace every existing rule with, already read into the
    /// shape they are stored and reported in
    /// ([`transit_gateway_nat_rules_from_requests`]) — `None` when the request named none.
    pub rules: Option<Vec<TransitGatewayNatRule>>,
    /// Whether the request asks to "remove all NAT gateway rules from the attachment"
    /// (`$ResetNatGatewayRules`).
    pub reset_rules: bool,
}

/// The caller-chosen bytes one stored NAT configuration holds: the address ranges of its
/// rules, which are the only part of it a request chooses the length of. Everything else is a
/// word out of a modelled catalog or a number the model bounds, which is what
/// [`STORED_RECORD_OVERHEAD_BYTES`] stands for.
pub fn transit_gateway_attachment_nat_payload_bytes(
    configuration: &TransitGatewayAttachmentNatConfiguration,
) -> usize {
    configuration
        .rules
        .iter()
        .map(|rule| {
            STORED_RECORD_OVERHEAD_BYTES
                .saturating_add(rule.match_source_cidr.as_deref().unwrap_or_default().len())
                .saturating_add(rule.nat_cidr.as_deref().unwrap_or_default().len())
        })
        .sum()
}

/// Whether `block` sits entirely inside one of the ranges RFC 1918 and RFC 6598 set aside
/// ([`PRIVATE_AND_SHARED_CIDR_BLOCKS`]).
///
/// A READ ONLY, and the one definition this crate has of "is this a private or shared
/// address range": a block that straddles the boundary of one of them is not inside it, so a
/// range covering public addresses is refused however little of it is public.
pub fn is_private_or_shared_ipv4_cidr(block: &str) -> bool {
    PRIVATE_AND_SHARED_CIDR_BLOCKS
        .iter()
        .any(|reserved| ipv4_cidr_block_contains(reserved, block))
}

/// The NAT gateway rules `requested` asks for, in the shape they are stored and reported in —
/// or the refusal the request earns.
///
/// Every rule of a request is read here and nowhere else, so the create of a configuration and
/// a later replacement of its rules cannot hold one request to different rules. In order:
///
/// * every member a rule has to carry is there, and each range is an IPv4 CIDR block;
/// * "valid values are 1 to 32766. Each rule number must be unique within the request"
///   (`$RuleNumber`);
/// * the translated range "must have the same prefix length as `MatchSourceCidr`" (`$NatCidr`),
///   which is what makes a rule a one-to-one translation;
/// * it "must be in a private (RFC 1918) or shared address space (RFC 6598) range";
/// * the source range "can't overlap the multicast range … or the link-local range"
///   (`$MatchSourceCidr`);
/// * "the CIDR blocks in the rules for an attachment can't overlap each other" (`$NatCidr`).
///
/// The rules come back in RULE-NUMBER order, which is the order they are evaluated in and the
/// order every report of them carries, so two requests that name the same rules in different
/// orders leave the same configuration behind.
pub fn transit_gateway_nat_rules_from_requests<E>(
    requested: &[TransitGatewayNatRuleRequest],
) -> Result<Vec<TransitGatewayNatRule>, Scaffolded<E>> {
    if requested.len() > MAX_TRANSIT_GATEWAY_NAT_RULES {
        return Err(invalid_parameter_value(format!(
            "NatGatewayRules carries {supplied} rules, above the maximum of \
             {MAX_TRANSIT_GATEWAY_NAT_RULES}",
            supplied = requested.len(),
        )));
    }
    let mut rules: Vec<TransitGatewayNatRule> = Vec::with_capacity(requested.len());
    for rule in requested {
        let Some(rule_number) = rule.rule_number else {
            return Err(missing_parameter(
                "Each NAT gateway rule must have a rule number",
            ));
        };
        if !(MIN_TRANSIT_GATEWAY_NAT_RULE_NUMBER..=MAX_TRANSIT_GATEWAY_NAT_RULE_NUMBER)
            .contains(&rule_number)
        {
            return Err(invalid_parameter_value(format!(
                "Value ({rule_number}) for parameter RuleNumber is invalid. Valid values are \
                 {MIN_TRANSIT_GATEWAY_NAT_RULE_NUMBER} to \
                 {MAX_TRANSIT_GATEWAY_NAT_RULE_NUMBER}."
            )));
        }
        if rules
            .iter()
            .any(|held| held.rule_number == Some(rule_number))
        {
            return Err(invalid_parameter_value(format!(
                "Value ({rule_number}) for parameter RuleNumber is invalid. Each rule number \
                 must be unique within the request."
            )));
        }
        let match_source_cidr = required_nat_rule_cidr(rule.match_source_cidr.as_deref(), "MatchSourceCidr")?;
        let nat_cidr = required_nat_rule_cidr(rule.nat_cidr.as_deref(), "NatCidr")?;
        // Both ranges are read as prefix lengths off the canonical blocks above, so a request
        // that wrote host bits into either range is held to the SAME rule as one that did not.
        let (_, match_prefix) = split_ipv4_cidr(&match_source_cidr).unwrap_or_default();
        let (_, nat_prefix) = split_ipv4_cidr(&nat_cidr).unwrap_or_default();
        if match_prefix != nat_prefix {
            return Err(invalid_parameter_value(format!(
                "MatchSourceCidr and NatCidr must have the same prefix length, got \
                 /{match_prefix} and /{nat_prefix}"
            )));
        }
        if !is_private_or_shared_ipv4_cidr(&nat_cidr) {
            return Err(invalid_parameter_value(format!(
                "NatCidr '{echoed}' must be a private (RFC 1918) or CGNAT (RFC 6598) CIDR",
                echoed = echoed_resource_id(rule.nat_cidr.as_deref().unwrap_or_default()),
            )));
        }
        for reserved in [MULTICAST_CIDR_BLOCK, LINK_LOCAL_CIDR_BLOCK] {
            if ipv4_cidr_blocks_overlap(reserved, &match_source_cidr) {
                return Err(invalid_parameter_value(format!(
                    "MatchSourceCidr '{echoed}' can't overlap the multicast range \
                     ({MULTICAST_CIDR_BLOCK}) or the link-local range \
                     ({LINK_LOCAL_CIDR_BLOCK})",
                    echoed = echoed_resource_id(
                        rule.match_source_cidr.as_deref().unwrap_or_default()
                    ),
                )));
            }
        }
        if let Some(held) = rules.iter().find(|held| {
            held.nat_cidr
                .as_deref()
                .is_some_and(|held| ipv4_cidr_blocks_overlap(held, &nat_cidr))
        }) {
            return Err(invalid_parameter_value(format!(
                "NatCidr '{echoed}' overlaps with NatCidr '{held}'",
                echoed = echoed_resource_id(rule.nat_cidr.as_deref().unwrap_or_default()),
                held = held.nat_cidr.as_deref().unwrap_or_default(),
            )));
        }
        rules.push(TransitGatewayNatRule {
            rule_number: Some(rule_number),
            match_source_cidr: Some(match_source_cidr),
            nat_cidr: Some(nat_cidr),
            // The state is the STORE's: a rule a modification has just written is one the
            // transit gateway is still applying, which the writer below records.
            state: Some(TRANSIT_GATEWAY_NAT_RULE_STATE_PENDING.to_string()),
        });
    }
    rules.sort_by_key(|rule| rule.rule_number.unwrap_or_default());
    Ok(rules)
}

/// One range of a NAT gateway rule, in the canonical form it is stored and reported in — or
/// the refusal a missing or unreadable value earns, naming the member that carried it.
fn required_nat_rule_cidr<E>(
    cidr_block: Option<&str>,
    member: &str,
) -> Result<String, Scaffolded<E>> {
    let Some(cidr_block) = cidr_block.filter(|block| !block.is_empty()) else {
        return Err(missing_parameter(format!(
            "Each NAT gateway rule must have a {member}"
        )));
    };
    canonical_ipv4_cidr(cidr_block).map_err(|_| {
        invalid_parameter_value(format!(
            "Value ({echoed}) for parameter {member} is invalid. This is not a valid CIDR \
             block.",
            echoed = echoed_resource_id(cidr_block),
        ))
    })
}

impl ComAmazonawsEc2Amazonec2State {
    /// The NAT configuration the transit gateway attachment `attachment_id` carries.
    ///
    /// A READ ONLY, and the one reading of it: an attachment nobody has configured has no
    /// entry at all and is reported at the resting values
    /// ([`TransitGatewayAttachmentNatConfiguration::default`]), so the get of a configuration
    /// nobody has written and the get of one that has been reset to it answer the same thing.
    pub fn transit_gateway_attachment_nat_configuration(
        &self,
        attachment_id: &str,
    ) -> TransitGatewayAttachmentNatConfiguration {
        self.transit_gateway_attachment_nat_configurations
            .get(attachment_id)
            .cloned()
            .unwrap_or_default()
    }

    /// The configuration `modification` would leave behind, WITHOUT writing it.
    ///
    /// What the byte budget is asked about and what the write below stores, from the one
    /// definition of what a modification does — so the figure a handler weighs and the record
    /// it ends up storing cannot drift.
    pub fn transit_gateway_attachment_nat_after(
        &self,
        modification: &TransitGatewayAttachmentNatModification,
    ) -> TransitGatewayAttachmentNatConfiguration {
        let held =
            self.transit_gateway_attachment_nat_configuration(&modification.transit_gateway_attachment_id);
        let mut after = held.clone();
        // "Specifies whether to enable or disable NAT gateway support for the attachment …
        // if you omit this parameter, the current value doesn't change": a request that asks
        // for the state the attachment is ALREADY in asks for no move, so it is left where it
        // is rather than sent round the transient state again.
        if let Some(asked) = modification.nat_gateway_support.as_deref() {
            let target = if asked == NAT_GATEWAY_SUPPORT_VALUE_ENABLE {
                NAT_GATEWAY_SUPPORT_STATE_ENABLED
            } else {
                NAT_GATEWAY_SUPPORT_STATE_DISABLED
            };
            if held.nat_gateway_support != target {
                after.nat_gateway_support = if target == NAT_GATEWAY_SUPPORT_STATE_ENABLED {
                    NAT_GATEWAY_SUPPORT_STATE_ENABLING.to_string()
                } else {
                    NAT_GATEWAY_SUPPORT_STATE_DISABLING.to_string()
                };
            }
        }
        // "Specifies whether the transit gateway installs routes for the NAT CIDRs": a
        // `TransitGatewayAttachmentNatSystemRouteSupportValue` rather than a state, so there
        // is no transient value for it to pass through.
        if let Some(asked) = modification.nat_system_route_support.as_deref() {
            after.nat_system_route_support = asked.to_string();
        }
        // "The rules that you specify replace all existing NAT gateway rules for the
        // attachment", and a reset "removes all NAT gateway rules from the attachment" — the
        // rules it takes away sit in `deleting` until the clock takes them off, the way every
        // other removal this store owes is answered.
        if let Some(rules) = modification.rules.as_deref() {
            after.rules = rules.to_vec();
        } else if modification.reset_rules {
            for rule in &mut after.rules {
                rule.state = Some(TRANSIT_GATEWAY_NAT_RULE_STATE_DELETING.to_string());
            }
        }
        after
    }

    /// Apply `modification` and answer the configuration as it now stands.
    ///
    /// The ONE writer of a transit gateway attachment's NAT configuration. "The transit
    /// gateway applies changes asynchronously. To check the result, use
    /// `GetTransitGatewayAttachmentNatConfiguration`": what this stores is the TRANSIENT state
    /// the change starts in, and the clock owes the terminal one
    /// ([`Self::settle_due_transit_gateway_attachment_nat_configurations`]) one
    /// [`TRANSITION_DELAY`] later — so a caller reading the configuration straight after the
    /// call still sees the change being applied, and never has to be slept for.
    pub fn modify_transit_gateway_attachment_nat_configuration(
        &mut self,
        modification: &TransitGatewayAttachmentNatModification,
    ) -> TransitGatewayAttachmentNatConfiguration {
        let after = self.transit_gateway_attachment_nat_after(modification);
        let attachment_id = modification.transit_gateway_attachment_id.clone();
        self.transit_gateway_attachment_nat_configurations
            .insert(attachment_id.clone(), after.clone());
        self.transit_gateway_attachment_nat_settle_at
            .insert(attachment_id, Instant::now() + TRANSITION_DELAY);
        after
    }

    /// Apply every NAT-configuration change the clock has made due.
    ///
    /// Called by [`Self::materialize_due_transitions`], like every other clock-owed move:
    /// `enabling` reaches `enabled` and `disabling` reaches `disabled`, each rule a reset left
    /// `deleting` leaves the attachment, and every rule that stays takes the state that
    /// follows from the support the attachment ends up with — "the rule is in effect because
    /// NAT gateway support is enabled for the attachment" against "the rule isn't in effect
    /// because NAT gateway support is disabled" (`TransitGatewayNatRule$State`). A
    /// configuration whose instant has not come yet is left exactly as it is.
    ///
    /// The bytes of a rule this removes go back to the store's budget, the way every other
    /// removal of caller-chosen text does: a reset's rules were charged when the modification
    /// stored them in `deleting`, so a store that never gave them back would hold a charge for
    /// rules no attachment carries.
    pub(super) fn settle_due_transit_gateway_attachment_nat_configurations(
        &mut self,
        now: Instant,
    ) {
        let configurations = &mut self.transit_gateway_attachment_nat_configurations;
        // What this sweep REMOVED, counted by the same formula the modification charged, and
        // released once the walk over the configurations is over.
        let mut released = 0_usize;
        self.transit_gateway_attachment_nat_settle_at
            .retain(|attachment_id, due_at| {
                if now < *due_at {
                    return true;
                }
                if let Some(configuration) = configurations.get_mut(attachment_id) {
                    configuration.nat_gateway_support =
                        match configuration.nat_gateway_support.as_str() {
                            NAT_GATEWAY_SUPPORT_STATE_ENABLING => {
                                NAT_GATEWAY_SUPPORT_STATE_ENABLED.to_string()
                            }
                            NAT_GATEWAY_SUPPORT_STATE_DISABLING => {
                                NAT_GATEWAY_SUPPORT_STATE_DISABLED.to_string()
                            }
                            settled => settled.to_string(),
                        };
                    let before = transit_gateway_attachment_nat_payload_bytes(configuration);
                    configuration.rules.retain(|rule| {
                        rule.state.as_deref() != Some(TRANSIT_GATEWAY_NAT_RULE_STATE_DELETING)
                    });
                    released = released.saturating_add(before.saturating_sub(
                        transit_gateway_attachment_nat_payload_bytes(configuration),
                    ));
                    let in_effect = configuration.nat_gateway_support
                        == NAT_GATEWAY_SUPPORT_STATE_ENABLED;
                    for rule in &mut configuration.rules {
                        rule.state = Some(
                            if in_effect {
                                TRANSIT_GATEWAY_NAT_RULE_STATE_ACTIVATED
                            } else {
                                TRANSIT_GATEWAY_NAT_RULE_STATE_DEACTIVATED
                            }
                            .to_string(),
                        );
                    }
                }
                // The move is applied once; nothing is owed on this attachment any more.
                false
            });
        self.release_stored_bytes(released);
    }
}
