// SPDX-License-Identifier: CC0-1.0

//! The constraints a Kubernetes label KEY carries, and the refusal a label map carrying a key
//! outside them is answered with.
//!
//! # Why a handler applies them
//!
//! A map's KEY is the one part of a shape the generated schemas do not carry — codegen
//! captures a collection's VALUE constraints only — so the validating walk that runs in front
//! of every handler judges a `matchLabels` entry against the value shape alone and reports
//! nothing about the key it arrived under. The handler therefore applies the key shape's own
//! constraints ([`eks_label_key_rejection`]), before anything is resolved against the cluster
//! and before anything is written, exactly as [`super::parameter_keys`] applies the key shape
//! of a test's `parameters` map.
//!
//! # What it states
//!
//! The refusal is the framework's own envelope and clause over the MAP member, listing what a
//! key has to satisfy — `service_common::validation_message::map_key_refusal`, the tree's one
//! statement of it, so a key refused inside a handler reads exactly like a member the walk
//! itself refused. It is stated at the member's whole PATH, the one place a value inside this
//! service's `resourceConfiguration` union is reported by its position rather than by the
//! union's own choice verdict (`crate::service::body_refusal`): a key is no instance of an
//! alternative, it is the name an entry of one arrived under.
//!
//! The bounds and the expression are the MODEL's
//! (`smithy_query(query="shape", shape="EksLabelMap")`), with the expression quoted the way
//! AWS quotes one — without the anchors a whole-value expression wraps it in
//! (`service_common::validation::unanchored`).
//!
//! The KEY itself is judged by the framework's own constraint walk, over a restated member
//! schema carrying those constraints ([`EKS_LABEL_KEY_SCHEMA`]) — one regex engine and one
//! length comparison for the whole tree — rather than by a character walk written beside it.

use ::std::collections::HashMap;
use ::std::sync::LazyLock;

use crate::ops::types::{ResourceConfiguration, ValidationException};

/// The member a label map arrives on, as the API spells it, at the whole path a clause about
/// one of its keys names it by (`CreateInputSource$resourceConfiguration` ->
/// `EksSource$labelSelector` -> `EksLabelSelector$matchLabels`).
const MATCH_LABELS_MEMBER: &str = "resourceConfiguration.eks.labelSelector.matchLabels";

/// The shortest a label key is, from the key shape's own `@length`
/// (`smithy_query(query="shape", shape="EksLabelKey")`).
const EKS_LABEL_KEY_MIN_LENGTH: i64 = 1;

/// The longest one is, from that same `@length`: a DNS subdomain prefix of up to 253
/// characters, the separating slash, and a name of up to 63.
const EKS_LABEL_KEY_MAX_LENGTH: i64 = 317;

/// The expression a label key has to match, as that shape's `@pattern` writes it — an optional
/// lowercase DNS-subdomain prefix followed by the label name.
const EKS_LABEL_KEY_PATTERN: &str = r"^([a-z0-9]([-a-z0-9.]*[a-z0-9])?/)?[A-Za-z0-9]([-A-Za-z0-9_.]*[A-Za-z0-9])?$";

/// [`EKS_LABEL_KEY_MIN_LENGTH`], [`EKS_LABEL_KEY_MAX_LENGTH`] and [`EKS_LABEL_KEY_PATTERN`] as
/// the framework's constraint walk reads them.
static EKS_LABEL_KEY_TRAITS: LazyLock<::aws_smithy_schema::TraitMap> = LazyLock::new(|| {
    let mut traits = ::aws_smithy_schema::TraitMap::new();
    traits.insert(Box::new(
        ::aws_smithy_schema_server::constraints::PatternTrait::new(EKS_LABEL_KEY_PATTERN),
    ));
    traits.insert(Box::new(
        ::aws_smithy_schema_server::constraints::LengthTrait::new(
            Some(EKS_LABEL_KEY_MIN_LENGTH),
            Some(EKS_LABEL_KEY_MAX_LENGTH),
        ),
    ));
    traits
});

/// The key leaf of an `EksLabelMap`, as a string member carrying that shape's own constraints —
/// what the framework's constraint walk judges one key against.
static EKS_LABEL_KEY_SCHEMA: LazyLock<::aws_smithy_schema::Schema> = LazyLock::new(|| {
    ::aws_smithy_schema::Schema::new_member(
        ::aws_smithy_schema::ShapeId::from_static(
            "com.amazonaws.resiliencehubv2#EksLabelMap$key",
            "com.amazonaws.resiliencehubv2",
            "matchLabels",
        ),
        ::aws_smithy_schema::ShapeType::String,
        "matchLabels",
        0,
    )
    .with_traits(&EKS_LABEL_KEY_TRAITS)
});

/// The refusal a `resourceConfiguration` whose EKS label selector carries a key outside the key
/// shape's own constraints is answered with, or `None` when every key it carries is within them.
///
/// `configuration` is the union as the request stated it: a configuration naming no cluster
/// carries no label selector, and a selector stating no `matchLabels` carries no key to judge.
pub fn eks_label_key_rejection(
    configuration: &ResourceConfiguration,
) -> Option<ValidationException> {
    match_labels(configuration)
        .into_iter()
        .flat_map(HashMap::keys)
        .find(|key| !is_eks_label_key(key))
        .map(|_| ValidationException {
            // One clause names the MAP and what a key of it has to satisfy, so the first key
            // outside those constraints refuses the request and a second one adds nothing.
            message: eks_label_key_refusal_message(),
            // `reason` classifies the VALUE of a field and `fieldList` carries a per-field
            // sentence; this report is the constraint the KEY broke, which neither states.
            reason: None,
            field_list: None,
        })
}

/// The `matchLabels` map `configuration` carries, for the one union member that can carry one.
///
/// The union carries exactly one member ("Provide exactly one field"), and only `eks` holds a
/// label selector — the same reading of that member [`super::discovered_cluster_arn`] takes to
/// name the cluster.
fn match_labels(configuration: &ResourceConfiguration) -> Option<&HashMap<String, String>> {
    match configuration {
        ResourceConfiguration::Eks(source) => {
            source.label_selector.as_ref()?.match_labels.as_ref()
        }
        _ => None,
    }
}

/// Whether `key` satisfies every constraint the key shape declares, judged by the framework's
/// own constraint walk.
fn is_eks_label_key(key: &str) -> bool {
    use ::aws_smithy_schema::serde::ShapeSerializer as _;

    let mut validator = ::aws_smithy_schema_server::constraints::ValidatingSerializer::new();
    // Infallible: the validator accumulates violations instead of failing.
    let _ = validator.write_string(&EKS_LABEL_KEY_SCHEMA, key);
    validator.into_violations().is_empty()
}

/// The message such a refusal states: the counted envelope over one clause naming the map
/// member and, inside it, each requirement a key of that map has to satisfy.
fn eks_label_key_refusal_message() -> String {
    ::service_common::validation_message::map_key_refusal(
        MATCH_LABELS_MEMBER,
        EKS_LABEL_KEY_MIN_LENGTH,
        EKS_LABEL_KEY_MAX_LENGTH,
        &::service_common::validation::unanchored(EKS_LABEL_KEY_PATTERN),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{EksLabelSelector, EksSource, ResourceTag};

    /// A label selector carrying `labels`, inside the union member that holds one.
    fn eks_configuration(labels: Option<HashMap<String, String>>) -> ResourceConfiguration {
        ResourceConfiguration::Eks(EksSource {
            cluster_arn: "arn:aws:eks:us-east-1:000000000000:cluster/storefront".to_string(),
            namespaces: vec!["storefront".to_string()],
            label_selector: Some(EksLabelSelector {
                match_labels: labels,
                match_expressions: None,
            }),
        })
    }

    /// One label map, as a request states it.
    fn labels(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect()
    }

    /// RULE: a label key is accepted exactly when it satisfies the key shape's own `@length`
    /// and `@pattern` — the rows span each published bound, one character past it, and the
    /// characters the expression does and does not admit in each of its two segments.
    #[test]
    fn a_label_key_is_judged_by_its_modelled_shape() {
        let max = EKS_LABEL_KEY_MAX_LENGTH as usize;
        let longest = format!("{}/{}", "a".repeat(max - 64), "b".repeat(63));
        let over_long = format!("{}/{}", "a".repeat(max - 63), "b".repeat(63));
        // (case, the key a request carried, whether the shape admits it)
        let rows: [(&str, String, bool); 16] = [
            ("a bare name", "tier".to_string(), true),
            ("a name holding every admitted class", "A-b_1.2Z".to_string(), true),
            ("a single character", "a".to_string(), true),
            (
                "a lowercase DNS subdomain prefix",
                "example.com/tier".to_string(),
                true,
            ),
            (
                "a prefix holding digits and hyphens",
                "my-app-1.example.com/tier".to_string(),
                true,
            ),
            ("a key at the length maximum", longest, true),
            ("a key one character past it", over_long, false),
            ("a key below the length minimum", String::new(), false),
            (
                "an uppercase letter in the prefix",
                "Example.com/tier".to_string(),
                false,
            ),
            (
                "an underscore in the prefix",
                "example_com/tier".to_string(),
                false,
            ),
            ("a prefix ending in a dot", "example./tier".to_string(), false),
            ("a name starting with a hyphen", "-tier".to_string(), false),
            ("a name ending with a dot", "tier.".to_string(), false),
            ("a second slash", "a/b/c".to_string(), false),
            ("a space inside the name", "two words".to_string(), false),
            ("a name holding a colon", "a:b".to_string(), false),
        ];
        for (case, key, expected) in rows {
            let admitted = is_eks_label_key(&key);
            assert_eq!(
                admitted, expected,
                "case {case:?}: expected {expected:?} for a key of {} character(s), got \
                 {admitted:?}",
                key.chars().count()
            );
        }
    }

    /// One row of the refusal table: why it is here, the configuration a request carried, and
    /// whether that configuration is refused.
    type ConfigurationRow = (&'static str, ResourceConfiguration, bool);

    /// RULE: the refusal names the map member by its whole path and every requirement a key of
    /// it has to satisfy, and nothing of the key that was sent — whichever key broke which
    /// requirement, and whichever union member the request chose.
    #[test]
    fn the_refusal_states_what_a_label_key_has_to_satisfy() {
        let expected = "1 validation error detected: Value at \
                        'resourceConfiguration.eks.labelSelector.matchLabels' failed to \
                        satisfy constraint: Map keys must satisfy constraint: [Member must \
                        have length less than or equal to 317, Member must have length \
                        greater than or equal to 1, Member must satisfy regular expression \
                        pattern: ([a-z0-9]([-a-z0-9.]*[a-z0-9])?/)?[A-Za-z0-9]([-A-Za-z0-9_.]\
                        *[A-Za-z0-9])?]";
        let rows: [ConfigurationRow; 7] = [
            ("no label selector at all", eks_configuration(None), false),
            (
                "an empty label map",
                eks_configuration(Some(HashMap::new())),
                false,
            ),
            (
                "keys the shape admits",
                eks_configuration(Some(labels(&[
                    ("tier", "web"),
                    ("example.com/tier", "web"),
                ]))),
                false,
            ),
            (
                "an uppercase prefix",
                eks_configuration(Some(labels(&[("Example.com/tier", "web")]))),
                true,
            ),
            (
                "a key past the length maximum",
                eks_configuration(Some(labels(&[(
                    &"k".repeat(EKS_LABEL_KEY_MAX_LENGTH as usize + 1),
                    "web",
                )]))),
                true,
            ),
            (
                "one admitted key beside one the shape refuses",
                eks_configuration(Some(labels(&[("tier", "web"), ("tier!", "web")]))),
                true,
            ),
            (
                "a configuration that carries no label selector to judge",
                ResourceConfiguration::resourceTags(vec![ResourceTag {
                    key: "tier".to_string(),
                    values: vec!["web".to_string()],
                }]),
                false,
            ),
        ];
        for (case, configuration, refused) in rows {
            let stated = eks_label_key_rejection(&configuration);
            assert_eq!(
                stated.is_some(),
                refused,
                "case {case:?}: expected refused={refused:?}, got {stated:?}"
            );
            let Some(stated) = stated else {
                continue;
            };
            assert_eq!(
                stated.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                stated.message
            );
        }
    }
}
