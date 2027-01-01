// SPDX-License-Identifier: CC0-1.0

//! The RESULT ASSETS of an Automated Reasoning policy build workflow: the artifacts a
//! COMPLETED build has published, the catalogue that lists them, and the reading of a policy
//! definition's own quality that one of them is.
//!
//! One file per concern of this service's store: the record the assets are held on lives with
//! the rest of the build workflow family ([`super::automated_reasoning_policies`]), and what
//! each asset IS — how a build publishes it out of what it ran on — lives here, exactly as the
//! scenario set's own derivation does ([`super::policy_scenarios`]).

use crate::ops::types::{
    AutomatedReasoningPolicyBuildResultAssetManifest,
    AutomatedReasoningPolicyBuildResultAssetManifestEntry,
    AutomatedReasoningPolicyDefinitionQualityReport, AutomatedReasoningPolicyDefinitionRule,
    AutomatedReasoningPolicyDefinitionTypeValuePair, AutomatedReasoningPolicyDefinitionVariable,
    AutomatedReasoningPolicyDisjointRuleSet, AutomatedReasoningPolicySourceDocument,
};

use super::*;

/// `AutomatedReasoningPolicyBuildResultAssetType$BUILD_LOG` — the asset the record of what a
/// build did to the definition it ran on is published under
/// ([`AutomatedReasoningPolicyBuildWorkflowRecord::published_build_log`]).
pub const BUILD_RESULT_ASSET_BUILD_LOG: &str = "BUILD_LOG";

/// `AutomatedReasoningPolicyBuildResultAssetType$POLICY_DEFINITION` — the asset a build
/// publishes the policy definition it produced under
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyBuildResultAssetType")`).
pub const BUILD_RESULT_ASSET_POLICY_DEFINITION: &str = "POLICY_DEFINITION";

/// `AutomatedReasoningPolicyBuildResultAssetType$QUALITY_REPORT` — the asset the analysis of
/// that definition's own quality is published under ([`definition_quality_report`]).
pub const BUILD_RESULT_ASSET_QUALITY_REPORT: &str = "QUALITY_REPORT";

/// `AutomatedReasoningPolicyBuildResultAssetType$POLICY_SCENARIOS` — the asset the scenario set
/// a scenario-generating build produced is published under
/// ([`super::generated_policy_scenarios`]).
pub const BUILD_RESULT_ASSET_POLICY_SCENARIOS: &str = "POLICY_SCENARIOS";

/// `AutomatedReasoningPolicyBuildResultAssetType$SOURCE_DOCUMENT` — the asset each document the
/// build ran on is published under, addressed by the `assetId` that document's manifest entry
/// states.
pub const BUILD_RESULT_ASSET_SOURCE_DOCUMENT: &str = "SOURCE_DOCUMENT";

/// `AutomatedReasoningPolicyBuildResultAssetType$ASSET_MANIFEST` — the catalogue of the assets
/// a build published ([`build_result_asset_manifest`]).
pub const BUILD_RESULT_ASSET_MANIFEST: &str = "ASSET_MANIFEST";

/// What a read of a build workflow's result assets answers as its `ResourceNotFoundException`
/// message when a build whose status DOES serve assets published none of the type the request
/// named: a completed build that produced nothing of that kind.
///
/// A build whose status serves no asset at all is a different refusal — the request asks for an
/// asset of a build that never published one, which is a fault in the request rather than a
/// resource that is missing ([`build_result_asset_status_message`]).
///
/// A message with NO variable parts, like every other refusal of a resource addressed by this
/// policy's pair of identifiers: the sentence reports that the ASSET the request asked for was
/// not found and names neither the workflow nor the asset type the request carried.
pub const AUTOMATED_REASONING_POLICY_NO_BUILD_ASSETS: &str = "Build result asset was not found";

/// What a read of a `SOURCE_DOCUMENT` result asset that named no `assetId` is refused with as
/// its `ValidationException` message.
///
/// The requirement is the member's own: `assetId` "is required when retrieving SOURCE_DOCUMENT
/// assets, as multiple source documents may have been used in the workflow"
/// (`smithy_query(query="operation",operation="GetAutomatedReasoningPolicyBuildWorkflowResultAssets")`).
/// RECORDED behaviour, and wholly FIXED text: the sentence states that the request is invalid
/// and which asset type requires the member, and carries nothing of the workflow the request
/// addressed.
pub const BUILD_RESULT_ASSET_ID_REQUIRED: &str =
    "Invalid request. assetId must be specified for SOURCE_DOCUMENT asset type.";

/// What a read of a build workflow's result assets is refused with as its `ValidationException`
/// message when the build's own status serves no asset at all.
///
/// Assets are "the resulting assets from a COMPLETED Automated Reasoning policy build workflow"
/// (`smithy_query(query="operation",operation="GetAutomatedReasoningPolicyBuildWorkflowResultAssets")`),
/// so a build that has not reached [`super::BUILD_WORKFLOW_STATUS_COMPLETED`] — one still
/// working through its progression, and one that wound down cancelled or failed — has published
/// nothing, and asking it for an asset is a request the caller must change rather than retry
/// against another id. The workflow record EXISTS, so the refusal is not the absence of a
/// resource.
///
/// RECORDED behaviour: the fixed text `Workflow execution status `,
/// ` does not allow retrieving asset `, `. Policy: ` and `, execution ID: ` around the build's
/// CURRENT status, the `assetType` the request named and the two identifiers the request
/// addressed, so a caller learns which status refused it and which asset of which build it
/// asked for. The same shape of refusal as the one a request to test a build that never built
/// the policy is answered with ([`super::BUILD_WORKFLOW_STATUS_COMPLETED`] gating
/// `StartAutomatedReasoningPolicyTestWorkflow`).
#[must_use]
pub fn build_result_asset_status_message(
    status: &str,
    asset_type: &str,
    policy_arn: &str,
    build_workflow_id: &str,
) -> String {
    format!(
        "Workflow execution status {status} does not allow retrieving asset {asset_type}. \
         Policy: {policy_arn}, execution ID: {build_workflow_id}"
    )
}

/// One source document a build workflow ran on, held with the `assetId` its own result asset is
/// addressed by.
///
/// The bytes are kept because a completed build PUBLISHES them: a `SOURCE_DOCUMENT` asset is
/// "a source document that was used as input during the build workflow", which "allows you to
/// retrieve the original documents that were processed to generate the policy"
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyBuildResultAssets")`), so what a
/// read of that asset answers with is the document the start carried rather than a rendering of
/// it. The hash is NOT held beside them: it is a function of the content alone
/// ([`Self::document_hash`]), so deriving it on each read is what keeps the two from ever
/// disagreeing.
#[derive(Debug, Clone)]
pub struct AutomatedReasoningPolicyBuildDocumentRecord {
    /// `AutomatedReasoningPolicyBuildResultAssetId` — minted by
    /// [`ComAmazonawsBedrockAmazonbedrockcontrolplaneserviceState::mint_build_result_asset_id`],
    /// and what a read of this document as a result asset addresses it by.
    pub asset_id: String,
    /// `documentName`, as the start's `sourceContent` carried it.
    pub name: String,
    /// `documentContentType` of that same document.
    pub content_type: String,
    /// `documentDescription` of that same document, absent when it carried none.
    pub description: Option<String>,
    /// The document's own bytes, as the start carried them
    /// (`AutomatedReasoningPolicyBuildDocumentBlob`, `@length(1, 5000000)`).
    pub content: Vec<u8>,
}

impl AutomatedReasoningPolicyBuildDocumentRecord {
    /// `documentHash` — "a SHA-256 hash of the document content, used for verification and
    /// integrity checking", `@length(64, 64)`, so the digest is rendered as the 64 hexadecimal
    /// characters of a SHA-256
    /// (`smithy_query(query="shape",shape="AutomatedReasoningPolicySourceDocument")`).
    ///
    /// A function of the CONTENT alone, which is what makes it the integrity check the member
    /// documents: the same bytes hash to the same value whatever the document was named.
    #[must_use]
    pub fn document_hash(&self) -> String {
        use ::sha2::{Digest, Sha256};

        ::hex::encode(Sha256::digest(&self.content))
    }

    /// This document as the `SOURCE_DOCUMENT` result asset a read of it answers with.
    #[must_use]
    pub fn published(&self) -> AutomatedReasoningPolicySourceDocument {
        AutomatedReasoningPolicySourceDocument {
            document: self.content.clone(),
            document_content_type: self.content_type.clone(),
            document_name: self.name.clone(),
            document_description: self.description.clone(),
            document_hash: self.document_hash(),
        }
    }
}

/// The manifest of `workflow`: one entry per ARTIFACT that build has published, each carrying the
/// name of the file the artifact is published as, so the catalogue lists exactly the assets a
/// read of this workflow's assets answers with.
///
/// The manifest is "a catalog of all assets that can be retrieved, including their types, names,
/// and identifiers"
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyBuildResultAssets")`), and an
/// entry "describ[es] one artifact produced by the build workflow" with `assetName` "a
/// human-readable name for the asset … [which] helps identify specific documents or reports
/// within the workflow results" and `assetId` the identifier to "use … when requesting specific
/// assets through the API"
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyBuildResultAssetManifestEntry")`).
/// So every entry names the artifact's own file ([`asset_file_name`]) and an artifact a workflow
/// may hold SEVERAL of also states the id that addresses it, while an artifact there is only one
/// of needs none — a read of it is addressed by its type alone.
///
/// An asset this build produced none of is an asset the catalogue does not name: a build still
/// running has published nothing at all, and what a completed one published follows from the work
/// its own `buildWorkflowType` names — a build that BUILT the policy publishes the log of the
/// mutations it made, the definition it produced, the analysis of that definition's quality and
/// each document it ran on, while the one type whose work is to GENERATE SCENARIOS publishes the
/// definition it ran on and the scenario set it generated
/// ([`AutomatedReasoningPolicyBuildWorkflowRecord::published_build_log`],
/// [`AutomatedReasoningPolicyBuildWorkflowRecord::analysed_definition`]). RECORDED behaviour: the
/// entries are stated in `assetName` order, so one catalogue reads the same however its artifacts
/// were produced.
#[must_use]
pub fn build_result_asset_manifest(
    workflow: &AutomatedReasoningPolicyBuildWorkflowRecord,
) -> AutomatedReasoningPolicyBuildResultAssetManifest {
    let mut entries: Vec<AutomatedReasoningPolicyBuildResultAssetManifestEntry> = Vec::new();
    if workflow.published_build_log().is_some() {
        entries.push(asset_entry(BUILD_RESULT_ASSET_BUILD_LOG));
    }
    if workflow.built_definition().is_some() {
        entries.push(asset_entry(BUILD_RESULT_ASSET_POLICY_DEFINITION));
    }
    if workflow.analysed_definition().is_some() {
        entries.push(asset_entry(BUILD_RESULT_ASSET_QUALITY_REPORT));
    }
    if !workflow.generated_scenarios().is_empty() {
        entries.push(asset_entry(BUILD_RESULT_ASSET_POLICY_SCENARIOS));
    }
    if workflow.has_result_assets() {
        for document in &workflow.documents {
            entries.push(AutomatedReasoningPolicyBuildResultAssetManifestEntry {
                asset_type: BUILD_RESULT_ASSET_SOURCE_DOCUMENT.to_string(),
                // A source document is published under its own name, which is what tells the
                // several documents one workflow may hold apart, beside the `assetId` that
                // addresses each of them.
                asset_name: Some(document.name.clone()),
                asset_id: Some(document.asset_id.clone()),
            });
        }
    }
    // Stable, so two artifacts published under one name keep the order the build produced them
    // in.
    entries.sort_by(|left, right| left.asset_name.cmp(&right.asset_name));
    AutomatedReasoningPolicyBuildResultAssetManifest { entries }
}

/// A manifest entry for an asset type a workflow holds ONE of: the artifact's own file name, and
/// no `assetId` — the id is what tells several assets of one type apart, so an asset there is
/// only one of states none (both members are optional, "if applicable").
fn asset_entry(asset_type: &str) -> AutomatedReasoningPolicyBuildResultAssetManifestEntry {
    AutomatedReasoningPolicyBuildResultAssetManifestEntry {
        asset_type: asset_type.to_string(),
        asset_name: asset_file_name(asset_type).map(str::to_string),
        asset_id: None,
    }
}

/// The file an artifact of `asset_type` is published as, as the manifest names it.
///
/// RECORDED behaviour: each artifact a build produces is published as a JSON document named for
/// what it holds — the build log as the log of the mutations the build made, the policy
/// definition as the policy, the quality report as the report, and the scenario set as the
/// scenarios. An asset type a workflow may hold several of is named by the artifact itself rather
/// than from here (a source document by its own `documentName`), and an asset type no build of
/// this emulator publishes has no file at all.
#[must_use]
pub fn asset_file_name(asset_type: &str) -> Option<&'static str> {
    match asset_type {
        BUILD_RESULT_ASSET_BUILD_LOG => Some("mutation_log.json"),
        BUILD_RESULT_ASSET_POLICY_DEFINITION => Some("policy.json"),
        BUILD_RESULT_ASSET_QUALITY_REPORT => Some("quality_report.json"),
        BUILD_RESULT_ASSET_POLICY_SCENARIOS => Some("scenarios.json"),
        _ => None,
    }
}

/// The policy definition a completed build PUBLISHES as its `POLICY_DEFINITION` asset: the
/// definition it ran on, in the form every read of a definition publishes one in
/// ([`super::policy_definition_content`]), with each rule stating its logic BOTH ways the shape
/// states it.
///
/// A rule's `expression` is "the formal logic expression of the rule" and its
/// `alternateExpression` "the human-readable form of the rule expression, often in natural
/// language or simplified notation"
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyDefinitionRule")`), so a published
/// rule states two DIFFERENT renderings of one condition rather than one text twice: the formal
/// expression laid out over the lines its nesting has, and the sentence that condition reads as
/// ([`super::policy_rendering`]). The human-readable form a rule's WRITER spelled stands as
/// written — it is that rule's own — and one the writer left out is rendered from the rule's
/// logic, since a build publishes one for each of its rules. A rule whose text this service does
/// not read as formal logic is published exactly as written, in both members, and one whose logic
/// is read but which this rendering has no words for states its laid-out expression in both: a
/// sentence about logic nothing read would be a reading nothing performed.
///
/// What the SCENARIOS of that same build state is a different thing — one world each rule admits,
/// rendered in formal logic and in words ([`super::generated_policy_scenarios`]) — so neither
/// reading is taken from the other.
///
/// This is the published ASSET rather than the stored definition: the definition a read of the
/// policy's own revision exports is the one it was written with, since that document is what its
/// `definitionHash` is taken over ([`super::policy_definition_hash`]).
#[must_use]
pub fn published_build_definition(
    definition: &AutomatedReasoningPolicyDefinition,
) -> AutomatedReasoningPolicyDefinition {
    let mut published = policy_definition_content(Some(definition));
    for rule in published.rules.iter_mut().flatten() {
        // The formal layout first, so a rule that states no human-readable form of its own and
        // whose condition this service has no words for states the one text in both members.
        if let Some(laid_out) = super::rule_expression_layout(&rule.expression) {
            rule.expression = laid_out;
        }
        if rule.alternate_expression.is_none() {
            rule.alternate_expression = Some(
                super::rule_expression_in_words(&rule.expression)
                    .unwrap_or_else(|| rule.expression.clone()),
            );
        }
    }
    published
}

/// The quality of `definition`, as the `QUALITY_REPORT` asset reports it: "a comprehensive
/// analysis of the quality and completeness of an Automated Reasoning policy definition,
/// highlighting potential issues and optimization opportunities"
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyDefinitionQualityReport")`).
///
/// Every member is read off the definition's own text, which is the only evidence a definition
/// carries:
///
/// * the three counts are the sizes of its three lists;
/// * a custom type is UNUSED where no variable is declared of it and no rule names it, a
///   variable is unused where no rule names it, and a type value is unused where no rule names
///   it — "defined but not referenced by any variables or rules" — each read with
///   [`super::expression_references`], the same word-level reading of a rule's text that
///   decides whether the rule names a concept the definition declares at all;
/// * the DISJOINT rule sets are the groups the rules fall into once those that share a variable
///   are put together ([`disjoint_rule_sets`]).
///
/// `conflictingRules` are the rules that "may conflict with each other, potentially leading to
/// inconsistent policy behavior": whether two constraints can hold at once is a question about
/// what the logic MEANS rather than about the text it is written in, so this analysis
/// establishes none and the list it reports is empty — a report naming rules it has not shown to
/// conflict would be a finding nothing established.
#[must_use]
pub fn definition_quality_report(
    definition: &AutomatedReasoningPolicyDefinition,
) -> AutomatedReasoningPolicyDefinitionQualityReport {
    // Read through the published form of a definition, so an absent list is the empty list and
    // the report of a definition that states no types reads like the report of one that states
    // an empty list of them.
    let content = policy_definition_content(Some(definition));
    let types = content.types.unwrap_or_default();
    let variables = content.variables.unwrap_or_default();
    let rules = content.rules.unwrap_or_default();

    let mut references: BTreeSet<String> = BTreeSet::new();
    for rule in &rules {
        references.extend(expression_references(&rule.expression));
    }

    let unused_types: Vec<String> = types
        .iter()
        .filter(|declared| {
            !variables
                .iter()
                .any(|variable| variable.r#type == declared.name)
                && !is_referenced(&declared.name, &references)
        })
        .map(|declared| declared.name.clone())
        .collect();
    let unused_type_values: Vec<AutomatedReasoningPolicyDefinitionTypeValuePair> = types
        .iter()
        // A type already reported in `unusedTypes` is reported ONCE, by name: the two members
        // PARTITION the finding, so the values of a type nothing uses are not listed again one by
        // one. `unusedTypes` is the "custom types that are defined but not referenced by any
        // variables or rules" and `unusedTypeValues` the "type values that are defined but never
        // used in any rules"
        // (`smithy_query(query="shape",shape="AutomatedReasoningPolicyDefinitionQualityReport")`),
        // so what the value list names is the unused values of the types that ARE in use — which
        // is what a client cleaning a definition up acts on: it drops an unused type whole and
        // re-authors only the values of the types it keeps.
        .filter(|declared| !unused_types.contains(&declared.name))
        .flat_map(|declared| {
            declared
                .values
                .iter()
                .filter(|value| !is_referenced(&value.value, &references))
                .map(|value| AutomatedReasoningPolicyDefinitionTypeValuePair {
                    type_name: declared.name.clone(),
                    value_name: value.value.clone(),
                })
        })
        .collect();
    let unused_variables: Vec<String> = variables
        .iter()
        .filter(|variable| !is_referenced(&variable.name, &references))
        .map(|variable| variable.name.clone())
        .collect();

    AutomatedReasoningPolicyDefinitionQualityReport {
        type_count: count_of(types.len()),
        variable_count: count_of(variables.len()),
        rule_count: count_of(rules.len()),
        unused_types,
        unused_type_values,
        unused_variables,
        conflicting_rules: Vec::new(),
        disjoint_rule_sets: disjoint_rule_sets(&rules, &variables),
    }
}

/// A count of a definition's elements as the report states it: the three counts are `Integer`
/// members, and every list a definition states is bounded far below that type's range
/// (`@length(max: 150)` types, `@length(max: 600)` variables, `@length(max: 1500)` rules), so
/// the conversion cannot lose a count this service admits.
fn count_of(held: usize) -> i32 {
    i32::try_from(held).unwrap_or(i32::MAX)
}

/// The groups `rules` fall into once every two rules that share a variable are put together:
/// "groups of rules that operate on completely separate sets of variables, indicating the
/// policy may be addressing multiple unrelated concerns"
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyDefinitionQualityReport")`).
///
/// Each group states the variables its rules are written over and the ids of those rules, both in
/// the order the DEFINITION states them, so the report reads in the order the definition does
/// rather than in the order the grouping merged them. A rule that names no variable the
/// definition declares is in no group: it operates on no variable, so it makes no set of them
/// separate from another.
///
/// EVERY group is reported, the single group of a policy whose rules are all connected included:
/// a group is a set of rules "all operating on the same set of variables"
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyDisjointRuleSet")`), which is a
/// reading of the policy a report states whether or not there is a second one to contrast it
/// with.
fn disjoint_rule_sets(
    rules: &[AutomatedReasoningPolicyDefinitionRule],
    variables: &[AutomatedReasoningPolicyDefinitionVariable],
) -> Vec<AutomatedReasoningPolicyDisjointRuleSet> {
    let mut groups: Vec<(BTreeSet<String>, BTreeSet<String>)> = Vec::new();
    for rule in rules {
        let references = expression_references(&rule.expression);
        let named: BTreeSet<String> = variables
            .iter()
            .filter(|variable| is_referenced(&variable.name, &references))
            .map(|variable| variable.name.clone())
            .collect();
        if named.is_empty() {
            continue;
        }
        // Every group this rule shares a variable with becomes one group with it: a rule is
        // what connects the variables it is written over, so two sets a rule straddles are not
        // separate sets at all.
        let mut merged_variables = named;
        let mut merged_rules: BTreeSet<String> = [rule.id.clone()].into_iter().collect();
        let mut separate: Vec<(BTreeSet<String>, BTreeSet<String>)> = Vec::new();
        for (group_variables, group_rules) in groups.drain(..) {
            if group_variables.is_disjoint(&merged_variables) {
                separate.push((group_variables, group_rules));
            } else {
                merged_variables.extend(group_variables);
                merged_rules.extend(group_rules);
            }
        }
        separate.push((merged_variables, merged_rules));
        groups = separate;
    }
    // The groups in the order the DEFINITION states their first rule, so the report reads in the
    // order the definition does rather than in the order the grouping merged them.
    groups.sort_by_key(|(_, group_rules)| {
        rules
            .iter()
            .position(|rule| group_rules.contains(&rule.id))
            .unwrap_or(usize::MAX)
    });
    groups
        .into_iter()
        .map(|(group_variables, group_rules)| AutomatedReasoningPolicyDisjointRuleSet {
            // The variables of a group in the order the DEFINITION declares them, as its rules
            // are stated in the order the definition states them.
            variables: variables
                .iter()
                .filter(|variable| group_variables.contains(&variable.name))
                .map(|variable| variable.name.clone())
                .collect(),
            rules: rules
                .iter()
                .filter(|rule| group_rules.contains(&rule.id))
                .map(|rule| rule.id.clone())
                .collect(),
        })
        .collect()
}
