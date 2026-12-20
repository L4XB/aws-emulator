// SPDX-License-Identifier: CC0-1.0

//! The license-asset-ruleset slice of this service's state: the resource
//! `CreateLicenseAssetRuleset` mints, `UpdateLicenseAssetRuleset` replaces the body
//! of, `GetLicenseAssetRuleset` reports and `DeleteLicenseAssetRuleset` removes.
//!
//! A **license asset ruleset** is a named, caller-supplied list of rules. It is
//! stored exactly once, keyed by its ARN, beside the `ClientToken` the request that
//! minted it carried, so a repeat of that request reports the same ruleset instead of
//! minting a second one — the same shape the license, the grant and the license
//! configuration are held in.
//!
//! A created ruleset is usable at once, so it owes the clock no transition and the
//! read shape the service reports for it carries no status at all
//! (`smithy_query(query="shape",shape="LicenseAssetRuleset")`): what a create or an
//! update stored is what the next read answers. The one thing the store does not take
//! verbatim is the operator spelling of a rule's matching statements, which it
//! canonicalizes on the way in ([`canonical_rules`]), so every read of a ruleset
//! reports the operator rather than the rendering of it a request happened to use.

use crate::ops::types::{
    AndRuleStatement, InstanceRuleStatement, LicenseAssetRule, LicenseAssetRuleset,
    LicenseConfigurationRuleStatement, LicenseRuleStatement, MatchingRuleStatement,
    OrRuleStatement, RuleStatement, ScriptRuleStatement, Tag,
};

use super::{
    list_rejection, tag_list_rejection, text_rejection,
    ComAmazonawsLicensemanagerAwslicensemanagerState, ARN_SERVICE, MAX_COLLECTION_ENTRIES,
};

/// The resource portion a license-asset-ruleset ARN carries before its id, so a
/// generated ARN reads
/// `arn:aws:license-manager:<region>:<account>:license-asset-ruleset:<32 hex>` — the
/// ruleset's own resource word before the UNPREFIXED id a license-asset resource is
/// identified by ([`super::ASSET_ID_HEX_LEN`]).
pub const ASSET_RULESET_ARN_RESOURCE_PREFIX: &str = "license-asset-ruleset:";

/// How `GetLicenseAssetRuleset` and `UpdateLicenseAssetRuleset` refuse a
/// `LicenseAssetRulesetArn` that resolves to no stored ruleset — one that was deleted,
/// or never created.
///
/// Fully fixed text: the sentence interpolates nothing, so it names neither the ARN
/// the request carried nor the ruleset's own name. `DeleteLicenseAssetRuleset` words
/// its own refusal differently
/// ([`super::invalid_asset_ruleset_arn_message`]), as its recorded refusal of a
/// ruleset ARN it will not act on shows.
pub const INVALID_ASSET_RULESET_ARN_MESSAGE: &str = "Invalid LicenseAssetRuleset Arn.";

/// How many license asset rulesets this emulator holds at once, matching the bound on
/// the other resources this store keeps: every map in it is finite, so no sequence of
/// accepted requests can grow one without end.
pub const MAX_ASSET_RULESETS: usize = 500;

/// The most rules one ruleset may carry.
///
/// `LicenseAssetRuleList` publishes no `@length`
/// (`smithy_query(query="shape",shape="LicenseAssetRuleList")`), so the bound is
/// service-side and lives here: License Manager accepts a ruleset of at most five
/// rules and refuses a sixth.
pub const MAX_RULES_PER_RULESET: usize = 5;

/// The resource type a ruleset refusal of this service names, the spelling License
/// Manager uses in its own sentences about one
/// ([`super::ASSET_RULESET_GROUPED_MESSAGE`] states the other).
pub const ASSET_RULESET_RESOURCE_TYPE: &str = "LicenseAssetRuleset";

/// How License Manager refuses a ruleset carrying more rules than
/// [`MAX_RULES_PER_RULESET`].
///
/// The cap is the SERVICE's, not a bound the model publishes for `LicenseAssetRuleList`,
/// so the refusal is not a constraint report about the wire member: it is the service's
/// own sentence about the resource, naming the resource type and the cap and nothing
/// else — no member name, no value the request carried and no trailing period.
pub fn too_many_rules_message() -> String {
    format!("{ASSET_RULESET_RESOURCE_TYPE} cannot have more than {MAX_RULES_PER_RULESET} rules")
}

/// Why a ruleset body is not storable, as the modelled error the refusal is answered
/// on — the shape [`super::CheckoutRefusal`] states for a checkout.
///
/// A bound this emulator holds the STORE within is a parameter value the service will
/// not take, so it is stated on the parameter channel; the documented per-ruleset rule
/// cap is a rule about the RESOURCE, which License Manager refuses on the validation
/// channel.
#[derive(Debug, Clone)]
pub enum AssetRulesetRefusal {
    /// A member of the body carries a value this service will not store — the modelled
    /// `InvalidParameterValueException`.
    InvalidParameterValue(String),
    /// The body breaks a documented rule about the ruleset itself — the modelled
    /// `ValidationException`.
    Validation(String),
}

/// One license asset ruleset, as this service stores it.
///
/// Every member a create request carries is held here, plus the identity the service
/// mints for it, so a read answers from the record rather than from the request that
/// made it.
#[derive(Debug, Clone)]
pub struct StoredAssetRuleset {
    /// The minted 32-hex id, the last segment of [`Self::arn`].
    pub id: String,
    /// The ruleset's ARN: the key this record is stored under.
    pub arn: String,
    pub name: String,
    pub description: Option<String>,
    /// The rules the ruleset carries, in the order the request listed them: the list
    /// is ordered caller input, so a read reports it as it was stored.
    pub rules: Vec<LicenseAssetRule>,
    /// The `ClientToken` of the request that minted this ruleset, so a repeat of it
    /// mints nothing.
    pub client_token: String,
}

impl StoredAssetRuleset {
    /// This ruleset as the modelled read shape, member for member.
    pub fn wire(&self) -> LicenseAssetRuleset {
        LicenseAssetRuleset {
            name: self.name.clone(),
            description: self.description.clone(),
            rules: self.rules.clone(),
            license_asset_ruleset_arn: self.arn.clone(),
        }
    }
}

/// The ARN of the license asset ruleset `id` in `region`.
pub fn asset_ruleset_arn(region: &str, id: &str) -> String {
    ::engine::emulator_arn(
        ARN_SERVICE,
        region,
        &format!("{ASSET_RULESET_ARN_RESOURCE_PREFIX}{id}"),
    )
}

/// The canonical spelling of every logical operator a matching statement's
/// `Constraint` can name.
///
/// `Constraint` targets `String` with no `@enum`
/// (`smithy_query(query="shape",shape="MatchingRuleStatement")`), so the model
/// publishes no value list; what names the operators is `KeyToMatch`'s own
/// documentation, which lists the same two for every key it describes and no others
/// (`smithy_query(query="doc",shape="MatchingRuleStatement",member="KeyToMatch")`).
/// License Manager STORES and REPORTS each operator in one spelling, the PascalCase
/// form listed here, whatever spelling the request that wrote the rule used — the
/// documentation spells them in SCREAMING_SNAKE, and both are the same operator.
pub const CANONICAL_CONSTRAINTS: &[&str] = &["Equals", "NotEquals"];

/// `constraint` as this service stores it: the canonical spelling of the operator it
/// names ([`CANONICAL_CONSTRAINTS`]), or the text exactly as the request wrote it when
/// it names none of them.
///
/// Two spellings name the same operator when they agree letter for letter ignoring
/// case and whatever separators a rendering inserts, so `NOT_EQUALS`, `not-equals` and
/// `NotEquals` are one operator and all three are stored as `NotEquals`. Text that
/// names no operator this service knows is kept as it arrived: there is no canonical
/// spelling to rewrite it to.
pub fn canonical_constraint(constraint: &str) -> String {
    CANONICAL_CONSTRAINTS
        .iter()
        .find(|canonical| same_operator(canonical, constraint))
        .map_or_else(
            || constraint.to_string(),
            |canonical| (*canonical).to_string(),
        )
}

/// Whether two operator spellings name the same operator: the letters and digits of
/// each, lowercased, with every separator dropped.
fn same_operator(left: &str, right: &str) -> bool {
    fn letters(text: &str) -> Vec<u8> {
        text.bytes()
            .filter(u8::is_ascii_alphanumeric)
            .map(|byte| byte.to_ascii_lowercase())
            .collect()
    }
    letters(left) == letters(right)
}

/// `rules` as this service stores them: every matching statement's `Constraint` in its
/// canonical spelling, at any depth.
///
/// A matching statement is reachable three ways from one rule — directly, and inside
/// the `MatchingRuleStatements` list of an `And` or an `Or` statement — under each of
/// the resource branches a `RuleStatement` holds, so the walk below visits all of
/// them and nothing else about a rule is touched.
pub fn canonical_rules(mut rules: Vec<LicenseAssetRule>) -> Vec<LicenseAssetRule> {
    for rule in &mut rules {
        canonicalize_statement(&mut rule.rule_statement);
    }
    rules
}

/// Canonicalize every matching statement under one rule's statement.
fn canonicalize_statement(statement: &mut RuleStatement) {
    if let Some(branch) = statement.license_configuration_rule_statement.as_mut() {
        canonicalize_branch(
            branch.and_rule_statement.as_mut(),
            branch.or_rule_statement.as_mut(),
            branch.matching_rule_statement.as_mut(),
        );
    }
    if let Some(branch) = statement.license_rule_statement.as_mut() {
        canonicalize_branch(
            branch.and_rule_statement.as_mut(),
            branch.or_rule_statement.as_mut(),
            branch.matching_rule_statement.as_mut(),
        );
    }
    if let Some(branch) = statement.instance_rule_statement.as_mut() {
        canonicalize_branch(
            branch.and_rule_statement.as_mut(),
            branch.or_rule_statement.as_mut(),
            branch.matching_rule_statement.as_mut(),
        );
    }
}

/// Canonicalize the matching statements one rule branch holds: the one for every
/// branch that holds this same set of statements.
fn canonicalize_branch(
    and_statement: Option<&mut AndRuleStatement>,
    or_statement: Option<&mut OrRuleStatement>,
    matching: Option<&mut MatchingRuleStatement>,
) {
    if let Some(and_statement) = and_statement {
        canonicalize_matching_list(and_statement.matching_rule_statements.as_mut());
    }
    if let Some(or_statement) = or_statement {
        canonicalize_matching_list(or_statement.matching_rule_statements.as_mut());
    }
    if let Some(matching) = matching {
        matching.constraint = canonical_constraint(&matching.constraint);
    }
}

/// Canonicalize every matching statement of one `And`/`Or` statement's list.
fn canonicalize_matching_list(statements: Option<&mut Vec<MatchingRuleStatement>>) {
    if let Some(statements) = statements {
        for matching in statements.iter_mut() {
            matching.constraint = canonical_constraint(&matching.constraint);
        }
    }
}

/// Whether `arn` is spelled like a license-asset-ruleset ARN this service mints: one
/// whose resource part is [`ASSET_RULESET_ARN_RESOURCE_PREFIX`] followed by the
/// unprefixed hex id a license-asset resource carries ([`super::is_asset_id`]).
///
/// It says nothing about whether the store HOLDS one — that is
/// [`ComAmazonawsLicensemanagerAwslicensemanagerState::asset_ruleset`]'s answer. What
/// it is for: text this service hands a caller and reads back, where only a complete
/// ARN can have come from here.
pub fn is_asset_ruleset_arn(arn: &str) -> bool {
    arn.starts_with("arn:")
        && arn
            .split_once(ASSET_RULESET_ARN_RESOURCE_PREFIX)
            .is_some_and(|(_, id)| super::is_asset_id(id))
}

/// The members a ruleset-writing request persists, borrowed for validation.
///
/// A create and an update carry the same ruleset body, so the rule that decides
/// whether that body is storable lives once, here. Pass `None` for a member the
/// request does not carry.
#[derive(Debug)]
pub struct AssetRulesetInput<'a> {
    pub name: Option<&'a str>,
    pub description: Option<&'a str>,
    pub rules: &'a [LicenseAssetRule],
    pub tags: Option<&'a [Tag]>,
}

/// Why the ruleset body `input` carries is unacceptable, or `None` when every member
/// of it fits the store.
///
/// The modelled constraints — the length of `Name` and `Description` — are refused
/// before any handler runs. What is left is this service's own: how many rules one
/// ruleset may carry, and the length of the strings and the size of the lists the
/// rules themselves hold, guarded here so nothing outside a bound can reach the store
/// whatever the centralized walk does.
///
/// The answer carries the error class the refusal belongs on
/// ([`AssetRulesetRefusal`]), so a create and an update refuse one body the same way.
pub fn asset_ruleset_input_rejection(
    input: &AssetRulesetInput<'_>,
) -> Option<AssetRulesetRefusal> {
    if let Some(why) = text_rejection("Name", input.name)
        .or_else(|| text_rejection("Description", input.description))
    {
        return Some(AssetRulesetRefusal::InvalidParameterValue(why));
    }
    // The per-ruleset rule cap is a documented rule about the resource rather than a
    // bound on the wire member, so it is refused on the validation channel in the
    // service's own sentence, whichever operation persists the body.
    if input.rules.len() > MAX_RULES_PER_RULESET {
        return Some(AssetRulesetRefusal::Validation(too_many_rules_message()));
    }
    input
        .rules
        .iter()
        .find_map(asset_rule_rejection)
        .or_else(|| input.tags.and_then(tag_list_rejection))
        .map(AssetRulesetRefusal::InvalidParameterValue)
}

/// Why one rule of a ruleset is unacceptable, or `None` when all of it fits.
fn asset_rule_rejection(rule: &LicenseAssetRule) -> Option<String> {
    rule_statement_rejection(&rule.rule_statement)
}

/// Why the statement of one rule is unacceptable, or `None` when all of it fits.
///
/// `RuleStatement` holds one optional statement per resource the rule can be about,
/// and each of those holds the same `And`/`Or`/`Matching` statements, so every branch
/// ends at the same two leaf statements below.
fn rule_statement_rejection(statement: &RuleStatement) -> Option<String> {
    statement
        .license_configuration_rule_statement
        .as_ref()
        .and_then(configuration_statement_rejection)
        .or_else(|| {
            statement
                .license_rule_statement
                .as_ref()
                .and_then(license_statement_rejection)
        })
        .or_else(|| {
            statement
                .instance_rule_statement
                .as_ref()
                .and_then(instance_statement_rejection)
        })
}

/// Why a rule statement about a license configuration is unacceptable.
fn configuration_statement_rejection(
    statement: &LicenseConfigurationRuleStatement,
) -> Option<String> {
    composite_rejection(
        statement.and_rule_statement.as_ref(),
        statement.or_rule_statement.as_ref(),
        statement.matching_rule_statement.as_ref(),
        None,
    )
}

/// Why a rule statement about a license is unacceptable.
fn license_statement_rejection(statement: &LicenseRuleStatement) -> Option<String> {
    composite_rejection(
        statement.and_rule_statement.as_ref(),
        statement.or_rule_statement.as_ref(),
        statement.matching_rule_statement.as_ref(),
        None,
    )
}

/// Why a rule statement about an instance is unacceptable. Only this one can carry a
/// script statement of its own.
fn instance_statement_rejection(statement: &InstanceRuleStatement) -> Option<String> {
    composite_rejection(
        statement.and_rule_statement.as_ref(),
        statement.or_rule_statement.as_ref(),
        statement.matching_rule_statement.as_ref(),
        statement.script_rule_statement.as_ref(),
    )
}

/// Why the statements one rule branch holds are unacceptable, or `None` when all of
/// them fit: the one rule for every branch that holds this same set of statements.
fn composite_rejection(
    and_statement: Option<&AndRuleStatement>,
    or_statement: Option<&OrRuleStatement>,
    matching: Option<&MatchingRuleStatement>,
    script: Option<&ScriptRuleStatement>,
) -> Option<String> {
    and_statement
        .and_then(|and_statement| {
            statement_lists_rejection(
                and_statement.matching_rule_statements.as_deref(),
                and_statement.script_rule_statements.as_deref(),
            )
        })
        .or_else(|| {
            or_statement.and_then(|or_statement| {
                statement_lists_rejection(
                    or_statement.matching_rule_statements.as_deref(),
                    or_statement.script_rule_statements.as_deref(),
                )
            })
        })
        .or_else(|| matching.and_then(matching_rejection))
        .or_else(|| script.and_then(script_rejection))
}

/// Why the statement lists an `And` or an `Or` statement holds are unacceptable, or
/// `None` when every entry of both fits.
fn statement_lists_rejection(
    matching: Option<&[MatchingRuleStatement]>,
    script: Option<&[ScriptRuleStatement]>,
) -> Option<String> {
    let matching = matching.unwrap_or_default();
    let script = script.unwrap_or_default();
    list_rejection(
        "MatchingRuleStatements",
        matching.len(),
        MAX_COLLECTION_ENTRIES,
    )
    .or_else(|| list_rejection("ScriptRuleStatements", script.len(), MAX_COLLECTION_ENTRIES))
    .or_else(|| matching.iter().find_map(matching_rejection))
    .or_else(|| script.iter().find_map(script_rejection))
}

/// Why one matching statement is unacceptable, or `None` when every string and list
/// it holds fits the store.
fn matching_rejection(matching: &MatchingRuleStatement) -> Option<String> {
    text_rejection(
        "a MatchingRuleStatement's KeyToMatch",
        Some(&matching.key_to_match),
    )
    .or_else(|| {
        text_rejection(
            "a MatchingRuleStatement's Constraint",
            Some(&matching.constraint),
        )
    })
    .or_else(|| {
        list_rejection(
            "a MatchingRuleStatement's ValueToMatch",
            matching.value_to_match.len(),
            MAX_COLLECTION_ENTRIES,
        )
    })
    .or_else(|| {
        matching.value_to_match.iter().find_map(|value| {
            text_rejection("a MatchingRuleStatement's ValueToMatch entry", Some(value))
        })
    })
}

/// Why one script statement is unacceptable, or `None` when both strings it holds fit
/// the store.
fn script_rejection(script: &ScriptRuleStatement) -> Option<String> {
    text_rejection(
        "a ScriptRuleStatement's KeyToMatch",
        Some(&script.key_to_match),
    )
    .or_else(|| text_rejection("a ScriptRuleStatement's Script", Some(&script.script)))
}

impl ComAmazonawsLicensemanagerAwslicensemanagerState {
    /// The license asset ruleset `arn` names, for a reporting operation.
    pub fn asset_ruleset(&self, arn: &str) -> Option<&StoredAssetRuleset> {
        self.asset_rulesets.get(arn)
    }

    /// The ruleset the request carrying `client_token` minted, or `None` when no
    /// accepted `CreateLicenseAssetRuleset` has carried it. This is what makes the
    /// repeat of a create idempotent: the second call reports this record and mints
    /// nothing.
    pub fn asset_ruleset_for_client_token(
        &self,
        client_token: &str,
    ) -> Option<&StoredAssetRuleset> {
        let arn = self.asset_ruleset_client_tokens.get(client_token)?;
        self.asset_rulesets.get(arn)
    }

    /// Store a newly minted ruleset, with the `ClientToken` it was minted under,
    /// refusing it — and changing nothing — when the store already holds
    /// [`MAX_ASSET_RULESETS`] or already holds a ruleset under this ARN.
    ///
    /// The bound is enforced HERE, at the growth site, like every other store bound
    /// in this module, so no handler can grow the store past it by forgetting a
    /// pre-check, and an ARN collision can never silently replace a stored ruleset.
    /// `false` means nothing was stored.
    ///
    /// The rules are stored in their canonical spelling ([`canonical_rules`]), so no
    /// handler can write a constraint spelling a read would report back.
    #[must_use]
    pub fn insert_asset_ruleset(&mut self, mut ruleset: StoredAssetRuleset) -> bool {
        if self.asset_rulesets.len() >= MAX_ASSET_RULESETS
            || self.asset_rulesets.contains_key(&ruleset.arn)
        {
            return false;
        }
        // The token map is written only here, so it can never name an ARN the store
        // does not hold.
        if !ruleset.client_token.is_empty() {
            self.asset_ruleset_client_tokens
                .insert(ruleset.client_token.clone(), ruleset.arn.clone());
        }
        ruleset.rules = canonical_rules(ruleset.rules);
        self.asset_rulesets.insert(ruleset.arn.clone(), ruleset);
        true
    }

    /// Replace what the stored ruleset `arn` names carries: `rules` wholesale, and
    /// `name` and `description` where the request carried them. `false` when no
    /// stored ruleset is held under that ARN, in which case nothing changed.
    ///
    /// The identity stays exactly as the create minted it — the ARN this record is
    /// keyed by, its id, and the `ClientToken` it was minted under — so every handle a
    /// client holds keeps naming this ruleset. A member the request omits keeps its
    /// stored value; the rule list is `@required` on the update
    /// (`smithy_query(query="operation",operation="UpdateLicenseAssetRuleset")`), so it
    /// always arrives complete and always replaces the stored one.
    #[must_use]
    pub fn update_asset_ruleset(
        &mut self,
        arn: &str,
        name: Option<String>,
        description: Option<String>,
        rules: Vec<LicenseAssetRule>,
    ) -> bool {
        let Some(ruleset) = self.asset_rulesets.get_mut(arn) else {
            return false;
        };
        if let Some(name) = name {
            ruleset.name = name;
        }
        if let Some(description) = description {
            ruleset.description = Some(description);
        }
        ruleset.rules = canonical_rules(rules);
        true
    }

    /// Remove the ruleset `arn` names, with its tags and the client token it was
    /// minted under. `None` when nothing matched.
    pub fn remove_asset_ruleset(&mut self, arn: &str) -> Option<StoredAssetRuleset> {
        let ruleset = self.asset_rulesets.remove(arn)?;
        self.tags.remove(arn);
        self.asset_ruleset_client_tokens
            .retain(|_, minted| minted != arn);
        Some(ruleset)
    }

    /// An unprefixed 32-hex id ([`super::is_asset_id`]) no stored ruleset is using.
    pub fn fresh_asset_ruleset_id(&mut self) -> String {
        let rulesets = &self.asset_rulesets;
        super::fresh_asset_id(&mut self.id_counter, rulesets.len(), |candidate| {
            rulesets.keys().any(|arn| arn.ends_with(candidate))
        })
    }
}
