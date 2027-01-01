// SPDX-License-Identifier: CC0-1.0

//! How this service QUOTES a `@pattern` requirement back in a constraint-violation
//! message.
//!
//! The envelope, the member paths, the clause count and every other requirement are the
//! framework's own (`service_common::validation_message::aws_validation_refusal_with`,
//! reached from [`crate::service::EmulatedService::override_refusal`]); the one rendering
//! this module owns is the EXPRESSION a clause publishes for a pattern-constrained member:
//!
//! * the `^`/`$` pair a model writes to turn Smithy's find into a whole-value match is not
//!   part of the character grammar a service publishes, so it is dropped — the one rule
//!   this workspace owns for that (`service_common::validation::unanchored`), so this
//!   service cannot disagree with its siblings about what an unanchored expression is;
//! * an identity ARN is accepted in whichever AWS partition the account is in, so the
//!   clause publishes the partition-aware segment rather than the partition-pinned literal
//!   ([`PUBLISHED_ARN_PARTITION`]).
//!
//! The CHECK is untouched either way: the framework's walk still runs the model's pattern
//! exactly as written, and only the text quoted back changes.

/// The partition segment an ARN pattern of this model PINS, and the one this service
/// publishes for it.
///
/// An identity ARN of this service names the partition its account is in, and the model
/// spells that grammar itself: `ExcludedPrincipal` — the identity-ARN member of
/// `PutResourcePermissionStatement` — carries
/// `^arn:aws(-[a-z]+)*:((iam::[0-9]{12}:role/…)|…)$`, the same expression as `PrincipalArn`
/// and `PrincipalArnFilter` but with the partition suffix group the other two leave out
/// (`smithy_query(query="shape",shape="ExcludedPrincipal,PrincipalArn,PrincipalArnFilter",
/// model_path="services/service-com-amazonaws-signin-signin/smithy-model/\
/// com-amazonaws-signin-signin.json")`). So a clause that published the pinned literal
/// would tell a caller that an `aws-cn` or `aws-us-gov` identity is structurally invalid at
/// one member and admitted at another, for one and the same ARN grammar. Nothing else of
/// the expression is touched, and a pattern that already spells the suffix group carries no
/// occurrence of the pinned literal, so publishing is idempotent.
const MODELLED_ARN_PARTITION: &str = "arn:aws:";

/// See [`MODELLED_ARN_PARTITION`].
const PUBLISHED_ARN_PARTITION: &str = "arn:aws(-[a-z]+)*:";

/// `pattern` as this service publishes it: unanchored, with the partition segment of an ARN
/// pattern stated over the partitions an identity ARN can name.
#[must_use]
pub fn published_pattern(pattern: &str) -> String {
    ::service_common::validation::unanchored(pattern)
        .replace(MODELLED_ARN_PARTITION, PUBLISHED_ARN_PARTITION)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A `@pattern` this model declares at a request member, as the model declares it,
    /// beside the expression this service publishes for it
    /// (`smithy_query(query="digest")` for the members, then
    /// `smithy_query(query="shape",shape="…")` for each constrained shape).
    ///
    /// The rows span what the rendering generalises over: an ARN pattern whose partition is
    /// pinned (the two identity-ARN shapes, one of them with the account-wide wildcard
    /// branch), an ARN pattern that ALREADY publishes the suffix group, and the
    /// non-ARN patterns of this service — a character class, an alternation of literals, a
    /// Region grammar whose own `(-[a-z]+)+` group must survive untouched, and an
    /// expression with no anchor pair at all.
    const PUBLISHED: &[(&str, &str, &str)] = &[
        (
            "PrincipalArnFilter: the identity ARN with the account-wide wildcard branch",
            "^arn:aws:((iam::[0-9]{12}:role/[a-zA-Z0-9_+=,.@-]{1,64})|(iam::[0-9]{12}:user/[a-zA-Z0-9_+=,.@-]{1,64})|(sts::[0-9]{12}:federated-user/[a-zA-Z0-9_+=,.@-]{2,193})|(iam::[0-9]{12}:root)|(iam::[0-9]{12}:[*]))$",
            "arn:aws(-[a-z]+)*:((iam::[0-9]{12}:role/[a-zA-Z0-9_+=,.@-]{1,64})|(iam::[0-9]{12}:user/[a-zA-Z0-9_+=,.@-]{1,64})|(sts::[0-9]{12}:federated-user/[a-zA-Z0-9_+=,.@-]{2,193})|(iam::[0-9]{12}:root)|(iam::[0-9]{12}:[*]))",
        ),
        (
            "PrincipalArn: the identity ARN a session reports its owner as",
            "^arn:aws:((iam::[0-9]{12}:role/[a-zA-Z0-9_+=,.@-]{1,64})|(iam::[0-9]{12}:user/[a-zA-Z0-9_+=,.@-]{1,64})|(sts::[0-9]{12}:federated-user/[a-zA-Z0-9_+=,.@-]{2,193})|(iam::[0-9]{12}:root))$",
            "arn:aws(-[a-z]+)*:((iam::[0-9]{12}:role/[a-zA-Z0-9_+=,.@-]{1,64})|(iam::[0-9]{12}:user/[a-zA-Z0-9_+=,.@-]{1,64})|(sts::[0-9]{12}:federated-user/[a-zA-Z0-9_+=,.@-]{2,193})|(iam::[0-9]{12}:root))",
        ),
        (
            "ExcludedPrincipal: the identity ARN the model already publishes partition-aware",
            "^arn:aws(-[a-z]+)*:((iam::[0-9]{12}:role/[a-zA-Z0-9_+=,.@-]{1,64})|(iam::[0-9]{12}:user/[a-zA-Z0-9_+=,.@-]{1,64})|(sts::[0-9]{12}:federated-user/[a-zA-Z0-9_+=,.@-]{2,193})|(iam::[0-9]{12}:root))$",
            "arn:aws(-[a-z]+)*:((iam::[0-9]{12}:role/[a-zA-Z0-9_+=,.@-]{1,64})|(iam::[0-9]{12}:user/[a-zA-Z0-9_+=,.@-]{1,64})|(sts::[0-9]{12}:federated-user/[a-zA-Z0-9_+=,.@-]{2,193})|(iam::[0-9]{12}:root))",
        ),
        ("AccountId: a fixed-width digit run", "^[0-9]{12}$", "[0-9]{12}"),
        (
            "TargetId: an alternation of identifier forms",
            r"^(\d{12}|o-[a-z0-9]{10}|r-[0-9a-z]{4,32})$",
            r"(\d{12}|o-[a-z0-9]{10}|r-[0-9a-z]{4,32})",
        ),
        (
            "RequestedRegion: a grammar carrying a hyphen-suffix group of its own",
            r"^[a-z]{2}(-[a-z]+)+-\d+$",
            r"[a-z]{2}(-[a-z]+)+-\d+",
        ),
        ("StatementId: the statement id alphabet", "^[A-Za-z0-9+/]{64}=?$", "[A-Za-z0-9+/]{64}=?"),
        ("ClientToken: the printable-ASCII run", "^[!-~]+$", "[!-~]+"),
        (
            "NextToken: a run that admits the empty token",
            "^[-a-zA-Z0-9+=/_]*$",
            "[-a-zA-Z0-9+=/_]*",
        ),
        ("GrantType: a literal a value must be", "^client_credentials$", "client_credentials"),
        (
            "SubjectTokenType: a URN prefix with a free tail",
            "^urn:ietf:params:oauth:token-type:.+$",
            "urn:ietf:params:oauth:token-type:.+",
        ),
        (
            "an expression carrying no anchor pair keeps its own text, partition aside",
            "arn:aws:iam::[0-9]{12}:root",
            "arn:aws(-[a-z]+)*:iam::[0-9]{12}:root",
        ),
    ];

    /// RULE: the expression a clause publishes is the model's own, with the whole-value
    /// anchor pair dropped and an ARN pattern's pinned partition stated over the partitions
    /// an identity ARN can name.
    #[test]
    fn every_modelled_pattern_is_published_unanchored_and_partition_aware() {
        for (case, modelled, expected) in PUBLISHED {
            let published = published_pattern(modelled);
            assert_eq!(
                &published.as_str(),
                expected,
                "case {case:?}: expected {expected:?}, got {published:?}"
            );
        }
    }

    /// RULE: publishing is idempotent — an expression already published carries no anchor
    /// pair and no pinned partition left to state, so stating it again changes nothing.
    #[test]
    fn publishing_a_published_expression_changes_nothing() {
        for (case, modelled, _) in PUBLISHED {
            let once = published_pattern(modelled);
            let twice = published_pattern(&once);
            assert_eq!(
                twice, once,
                "case {case:?}: expected {once:?} to be published unchanged, got {twice:?}"
            );
        }
    }
}
