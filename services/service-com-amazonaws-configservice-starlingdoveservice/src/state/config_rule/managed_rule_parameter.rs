// SPDX-License-Identifier: CC0-1.0

//! The parameters each AWS MANAGED Config rule declares, and which of the parameters a
//! rule STATES name none of them.
//!
//! A rule owned by Amazon Web Services is an instance of one of Config's own managed
//! rules ([`super::managed_rule_identifier`]), and that managed rule declares the
//! parameters its check reads — the requirements the instance may state through
//! `ConfigRule$InputParameters`. A parameter naming none of them is a requirement the
//! managed rule's check never reads, so the instance would evaluate nothing it asks for;
//! Config therefore refuses the write rather than creating a rule that can never report
//! what the caller asked about.
//!
//! The catalogue below is stated per managed rule, and an identifier it does NOT hold is
//! not judged here at all: *List of Config Managed Rules* holds hundreds of entries this
//! emulator does not enumerate, so a rule outside the catalogue states parameters this
//! emulator cannot tell apart from the ones that rule declares — the same reading
//! [`super::WITHDRAWN_MANAGED_RULE_IDENTIFIERS`] takes of an identifier Config offers.

use crate::ops::types::Source;
use crate::state::{managed_rule_identifier, RuleParameters};

/// One AWS managed Config rule's own parameters.
///
/// `identifier` is the `Source$SourceIdentifier` Config knows the managed rule by, and
/// `declared` the parameter NAMES that rule's check reads, spelled as the rule's own
/// documentation spells them — case included, because a rule's parameters are keyed by
/// name. A managed rule that takes no parameter at all declares none.
#[derive(Debug)]
pub struct ManagedRuleParameters {
    /// See [`ManagedRuleParameters`].
    pub identifier: &'static str,
    /// See [`ManagedRuleParameters`].
    pub declared: &'static [&'static str],
}

/// The parameter names `REQUIRED_TAGS` declares: the numbered pairs the rule's check
/// reads (`required_tag_key_parameter` and `required_tag_value_parameter`, up to
/// `REQUIRED_TAG_PAIRS` of them — "you can check up to 6 tags at a time"). Spelled out
/// here because a catalogue entry is a constant; the two statements are held together by
/// `required_tags_declares_every_numbered_pair`.
const REQUIRED_TAGS_PARAMETERS: &[&str] = &[
    "tag1Key", "tag1Value", "tag2Key", "tag2Value", "tag3Key", "tag3Value", "tag4Key",
    "tag4Value", "tag5Key", "tag5Value", "tag6Key", "tag6Value",
];

/// The parameters the AWS managed rules this emulator states a parameter set for declare.
///
/// Source: each managed rule's own entry in *List of Config Managed Rules*, the list
/// `Source$SourceIdentifier` points at, which states the parameters that rule takes —
/// `s3-bucket-versioning-enabled`, `s3-bucket-server-side-encryption-enabled`,
/// `required-tags`, `iam-password-policy`, `cloudtrail-enabled`,
/// `acm-certificate-rsa-check` and `route53-resolver-resolver-rule-tagged`. The first six
/// are the rules this emulator EVALUATES, so the names below are the ones its own checks
/// read (`MANAGED_RULES` and `ACCOUNT_MANAGED_RULES`).
pub const MANAGED_RULE_PARAMETERS: [ManagedRuleParameters; 11] = [
    ManagedRuleParameters {
        identifier: "RDS_STORAGE_ENCRYPTED",
        declared: &["kmsKeyId"],
    },
    ManagedRuleParameters {
        identifier: "RDS_INSTANCE_DELETION_PROTECTION_ENABLED",
        declared: &[],
    },
    ManagedRuleParameters {
        identifier: "RDS_CLUSTER_DELETION_PROTECTION_ENABLED",
        declared: &[],
    },
    ManagedRuleParameters {
        identifier: "RDS_SNAPSHOTS_PUBLIC_PROHIBITED",
        declared: &[],
    },
    ManagedRuleParameters {
        // "Checks if RSA certificates managed by AWS Certificate Manager (ACM) have a key
        // length of at least '2048' bits": the check reads the certificate's own key
        // algorithm alone, so the rule takes no parameter.
        identifier: "ACM_CERTIFICATE_RSA_CHECK",
        declared: &[],
    },
    ManagedRuleParameters {
        // "Checks if an CloudTrail trail is enabled": the destinations it optionally
        // checks the trail delivers to.
        identifier: "CLOUD_TRAIL_ENABLED",
        declared: &["s3BucketName", "snsTopicArn", "cloudWatchLogsLogGroupArn"],
    },
    ManagedRuleParameters {
        // "Checks if the account password policy for users meets the specified
        // requirements indicated in the parameters": one parameter per requirement.
        identifier: "IAM_PASSWORD_POLICY",
        declared: &[
            "RequireUppercaseCharacters",
            "RequireLowercaseCharacters",
            "RequireSymbols",
            "RequireNumbers",
            "MinimumPasswordLength",
            "PasswordReusePrevention",
            "MaxPasswordAge",
        ],
    },
    ManagedRuleParameters {
        // "Checks if your resources have the tags that you specify".
        identifier: "REQUIRED_TAGS",
        declared: REQUIRED_TAGS_PARAMETERS,
    },
    ManagedRuleParameters {
        // "Checks whether Amazon Route 53 Resolver rules are tagged with the required
        // tag keys": the tag keys a resolver rule has to carry.
        identifier: "ROUTE53_RESOLVER_RESOLVER_RULE_TAGGED",
        declared: &["requiredKeyTags"],
    },
    ManagedRuleParameters {
        // "Checks whether the S3 buckets have default encryption enabled": the check
        // reads the bucket's encryption configuration alone, so the rule takes no
        // parameter.
        identifier: "S3_BUCKET_SERVER_SIDE_ENCRYPTION_ENABLED",
        declared: &[],
    },
    ManagedRuleParameters {
        // "Checks if versioning is enabled for your S3 buckets": the rule can also be
        // asked to require MFA delete.
        identifier: "S3_BUCKET_VERSIONING_ENABLED",
        declared: &["isMfaDeleteEnabled"],
    },
];

/// The parameters the managed rule `source` names declares, or `None` when `source` names
/// no managed rule at all or one this emulator states no parameter set for.
pub fn managed_rule_parameters_of(source: &Source) -> Option<&'static ManagedRuleParameters> {
    let identifier = managed_rule_identifier(source)?;
    MANAGED_RULE_PARAMETERS
        .iter()
        .find(|managed| managed.identifier == identifier)
}

/// The parameters `input_parameters` states that the managed rule `source` names does NOT
/// declare, in the order Config reads them, or none at all where every one of them is
/// declared.
///
/// The parameters are read the one way a rule's parameters are read
/// ([`RuleParameters`]), so a rule carrying no parameters, parameters that are no JSON
/// object, or an empty document states no undeclared parameter; and a `source` outside
/// the catalogue states none either, because what that managed rule declares is not
/// stated here.
pub fn undeclared_input_parameters(source: &Source, input_parameters: Option<&str>) -> Vec<String> {
    let Some(managed) = managed_rule_parameters_of(source) else {
        return Vec::new();
    };
    RuleParameters::of(input_parameters)
        .names()
        .filter(|stated| !managed.declared.iter().any(|declared| declared == stated))
        .map(str::to_string)
        .collect()
}

/// How Config words `InvalidParameterValueException` for a rule stating parameters the
/// managed rule it is an instance of does not declare.
///
/// RECORDED behaviour: the sentence states the `InputParameters` document the request
/// carried, exactly as it was sent, and that document is the one part of it taken from
/// the request.
pub fn unknown_input_parameters_message(input_parameters: &str) -> String {
    format!("Unknown parameters provided in the inputParameters: {input_parameters}.")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::recording::{
        required_tag_key_parameter, required_tag_value_parameter, REQUIRED_TAG_PAIRS,
    };

    /// A `Source` owned by Amazon Web Services naming the managed rule `identifier`.
    fn aws_owned(identifier: &str) -> Source {
        Source {
            owner: crate::state::OWNER_AWS.to_string(),
            source_identifier: Some(identifier.to_string()),
            ..Source::default()
        }
    }

    #[test]
    fn required_tags_declares_every_numbered_pair() {
        // The catalogue entry and the parameters the `REQUIRED_TAGS` check READS are two
        // statements of one thing, so every numbered pair the check reads is declared and
        // the entry names nothing beyond them.
        let mut expected: Vec<String> = Vec::new();
        for pair in 1..=REQUIRED_TAG_PAIRS {
            expected.push(required_tag_key_parameter(pair));
            expected.push(required_tag_value_parameter(pair));
        }
        let mut declared: Vec<String> = REQUIRED_TAGS_PARAMETERS
            .iter()
            .map(|name| (*name).to_string())
            .collect();
        declared.sort();
        expected.sort();
        assert_eq!(
            declared, expected,
            "the REQUIRED_TAGS catalogue entry must declare exactly the numbered pairs its \
             check reads, got {declared:?}"
        );
    }

    #[test]
    fn every_catalogue_entry_names_a_managed_rule_once() {
        // One entry per managed rule, so a lookup cannot find two parameter sets for one
        // identifier.
        let mut identifiers: Vec<&str> = MANAGED_RULE_PARAMETERS
            .iter()
            .map(|managed| managed.identifier)
            .collect();
        let found = identifiers.len();
        identifiers.sort_unstable();
        identifiers.dedup();
        assert_eq!(
            identifiers.len(),
            found,
            "every catalogue entry must name a different managed rule, got {identifiers:?}"
        );
    }

    #[test]
    fn the_parameters_a_rule_states_are_read_against_what_its_managed_rule_declares() {
        // Rows differ along what the rule states and which managed rule it is an instance
        // of: declared names alone, an undeclared name alone, the two together, a name
        // differing from a declared one in case, a document that is no JSON object, a rule
        // stating nothing, a managed rule the catalogue does not hold, and a rule whose
        // owner makes its identifier no managed rule's at all.
        let lambda = Source {
            owner: "CUSTOM_LAMBDA".to_string(),
            source_identifier: Some(
                "arn:aws:lambda:us-east-1:000000000000:function:f".to_string(),
            ),
            ..Source::default()
        };
        for (case, source, stated, expected) in [
            (
                "only declared parameters",
                aws_owned("REQUIRED_TAGS"),
                Some(r#"{"tag1Key":"stage","tag1Value":"prod"}"#),
                Vec::new(),
            ),
            (
                "one undeclared parameter",
                aws_owned("ROUTE53_RESOLVER_RESOLVER_RULE_TAGGED"),
                Some(r#"{"requiredTagKeys":"Owner"}"#),
                vec!["requiredTagKeys".to_string()],
            ),
            (
                "a declared and an undeclared parameter together",
                aws_owned("IAM_PASSWORD_POLICY"),
                Some(r#"{"MaxPasswordAge":"90","maxAccessKeyAge":"90"}"#),
                vec!["maxAccessKeyAge".to_string()],
            ),
            (
                "a parameter whose case differs from the declared one",
                aws_owned("S3_BUCKET_VERSIONING_ENABLED"),
                Some(r#"{"IsMfaDeleteEnabled":"true"}"#),
                vec!["IsMfaDeleteEnabled".to_string()],
            ),
            (
                "a document that is no JSON object",
                aws_owned("S3_BUCKET_VERSIONING_ENABLED"),
                Some("[1]"),
                Vec::new(),
            ),
            (
                "a rule stating no parameters at all",
                aws_owned("S3_BUCKET_SERVER_SIDE_ENCRYPTION_ENABLED"),
                None,
                Vec::new(),
            ),
            (
                "a managed rule the catalogue does not hold",
                aws_owned("ACCESS_KEYS_ROTATED"),
                Some(r#"{"maxAccessKeyAge":"90"}"#),
                Vec::new(),
            ),
            (
                "a rule whose owner names no managed rule",
                lambda,
                Some(r#"{"anything":"at all"}"#),
                Vec::new(),
            ),
        ] {
            let undeclared = undeclared_input_parameters(&source, stated);
            assert_eq!(
                undeclared, expected,
                "case {case:?}: expected the undeclared parameters {expected:?}, got \
                 {undeclared:?}"
            );
        }
    }

    #[test]
    fn a_parameter_a_catalogued_rule_declares_is_not_undeclared() {
        // Every name the catalogue declares is a name a rule of that managed rule may
        // state, whatever value it states it with.
        for entry in &MANAGED_RULE_PARAMETERS {
            for name in entry.declared {
                let stated = format!("{{{:?}: \"a value\"}}", *name);
                let undeclared =
                    undeclared_input_parameters(&aws_owned(entry.identifier), Some(&stated));
                assert!(
                    undeclared.is_empty(),
                    "case {}/{name}: a declared parameter must be accepted, got {undeclared:?}",
                    entry.identifier,
                );
            }
        }
    }
}
