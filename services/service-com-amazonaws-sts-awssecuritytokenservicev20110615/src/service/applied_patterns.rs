// SPDX-License-Identifier: CC0-1.0

//! The REQUIREMENT a modelled `@pattern` of this model states where the engine the framework's
//! boundary applies it with reads its text more widely than the validator in front of this
//! service does.
//!
//! ## The rule
//!
//! A member's `@pattern` is a rule about the REQUEST: a value the expression does not admit is
//! refused in the input-validation plane — the constraint envelope naming the member and
//! quoting the expression — before anything the request names is resolved, before any device,
//! provider or credential it names is looked up, and before any handler is asked. A Smithy
//! `@pattern` is an ECMA-262 regular expression, and there the shorthand classes are the ASCII
//! sets: `\w` is `[A-Za-z0-9_]` and `\d` is `[0-9]`, so a letter or a digit of another script
//! is outside them however much of a letter or a digit it is. Each member's own documentation
//! says the same of the class it declares — "a string of characters consisting of upper- and
//! lower-case alphanumeric characters with no spaces … underscores or any of the following
//! characters" (`AssumeRoleRequest$SerialNumber`), and "a sequence of six numeric digits"
//! (`AssumeRoleRequest$TokenCode`).
//!
//! ## Why a class and not the expression's text
//!
//! The framework's constraint walk compiles a `@pattern` with the `regex` crate, whose `\w` and
//! `\d` are the UNICODE word and digit sets (`pattern_matches` in
//! `vendor/smithy-schema-server/src/constraints.rs`, read-only from here), so a value carrying
//! a non-ASCII letter satisfies an expression whose `\w` had to match it and travels past the
//! boundary into a handler — where it is answered by whatever that member feeds: an MFA
//! challenge decided against the devices the account holds, an authorization decision, a
//! lookup that reports the value names nothing. Each of those is a different error class, a
//! different status and a diagnostic naming something other than the member the caller has to
//! fix.
//!
//! So the requirement such an expression states is applied as the class it is — a pass over the
//! value ([`AdmittedValues`]) — through the shared entry point for a requirement a validator
//! applies and a published expression leaves unenforced
//! ([`::service_common::unapplied_patterns::violations_outside_the_applied_class`], driven for
//! every operation of this service by [`super::stated_refusal`]). Nothing about the refusal is
//! this module's: the clause quotes the member's DECLARED expression, and the envelope, the
//! error code and the status stay the ones this service already answers a broken constraint
//! with.
//!
//! ## Which expressions are here
//!
//! The ones this model writes a shorthand class in, and only those. They are read off the
//! shapes the model declares them on
//! (`smithy_query(query="shape",shape="roleSessionNameType,sourceIdentityType,userNameType,serialNumberType,externalIdType,tokenCodeType,accessKeyIdType,workloadIdentityTemplateArnType",model_path="services/service-com-amazonaws-sts-awssecuritytokenservicev20110615/smithy-model/com-amazonaws-sts-awssecuritytokenservicev20110615.json")`),
//! so ONE entry covers every member of every operation that targets that shape: the session
//! name of each assume, the source identity, the federated user's name, the MFA pair of
//! `AssumeRole` and `GetSessionToken`, the external id, the access key id a lookup names and
//! the workload identity template ARN. Every OTHER expression this model declares names its
//! characters outright — the ARN character class, the session policy's printable range, the
//! scope's `\x21`-`\x7E` runs, the session tag's Unicode categories — so the engines that
//! compile those read exactly the class the model wrote and nothing here touches them.

use ::service_common::unapplied_patterns::{modelled_pattern_admits, AdmittedValues};

/// The expression a session NAME, a source identity and a federated user's name declare: the
/// word class plus `+=,.@-` (`roleSessionNameType`, `sourceIdentityType`, `userNameType`).
const WORD_CLASS_NAME: &str = r"^[\w+=,.@-]*$";

/// The literals [`WORD_CLASS_NAME`] lists beside the word class.
const WORD_CLASS_NAME_LITERALS: &[u8] = b"+=,.@-";

/// The expression an MFA device's SERIAL NUMBER declares: the word class plus `+=/:,.@-`, the
/// colon and the solidus letting it be a virtual device's ARN (`serialNumberType`).
const SERIAL_NUMBER: &str = r"^[\w+=/:,.@-]*$";

/// The literals [`SERIAL_NUMBER`] lists beside the word class.
const SERIAL_NUMBER_LITERALS: &[u8] = b"+=/:,.@-";

/// The expression an EXTERNAL ID declares: the word class plus `+=,.@:/-`, written with the
/// solidus escaped (`externalIdType`).
const EXTERNAL_ID: &str = r"^[\w+=,.@:\/-]*$";

/// The literals [`EXTERNAL_ID`] lists beside the word class.
const EXTERNAL_ID_LITERALS: &[u8] = b"+=,.@:/-";

/// The expression an MFA one-time PASS CODE declares: digits alone (`tokenCodeType`, whose
/// length is fixed at six by the same shape).
const PASS_CODE: &str = r"^[\d]*$";

/// The expression an ACCESS KEY ID declares: the word class alone, with no literal beside it
/// (`accessKeyIdType`).
const ACCESS_KEY_ID: &str = r"^[\w]*$";

/// The expression the ARN of a WORKLOAD IDENTITY TEMPLATE declares
/// (`workloadIdentityTemplateArnType`): the ARN form of a template an account or an
/// organization owns, whose account-id branch is twelve digits and whose template name is the
/// word class plus `+=,.@/-`.
const WORKLOAD_IDENTITY_TEMPLATE_ARN: &str =
    r"^arn:[^:]+:iam::(\d{12}|o-[a-z0-9]{10,32}):workload-identity-template/[\w+=,.@/-]+$";

/// [`WORKLOAD_IDENTITY_TEMPLATE_ARN`] with its two shorthand classes written out as the ASCII
/// sets ECMA-262 means by them, which is the only part of that expression the engines read more
/// widely than the validator does: every other atom of it names its characters outright.
const WORKLOAD_IDENTITY_TEMPLATE_ARN_IN_ASCII: &str =
    r"^arn:[^:]+:iam::([0-9]{12}|o-[a-z0-9]{10,32}):workload-identity-template/[0-9A-Za-z_+=,.@/-]+$";

/// Which values the requirement `declared` states admits, or `None` for an expression this
/// service leaves to the engines that compile it.
///
/// Keyed by the expression's own text, so the class answered for a member is the one its model
/// declares and a member whose expression is not among these is untouched.
pub(super) fn applied_class(declared: &str) -> Option<AdmittedValues> {
    match declared {
        WORD_CLASS_NAME => Some(is_a_word_class_name),
        SERIAL_NUMBER => Some(is_a_serial_number),
        EXTERNAL_ID => Some(is_an_external_id),
        PASS_CODE => Some(is_a_pass_code),
        ACCESS_KEY_ID => Some(is_an_access_key_id),
        WORKLOAD_IDENTITY_TEMPLATE_ARN => Some(is_a_workload_identity_template_arn),
        _ => None,
    }
}

/// Whether every character of `value` is an ASCII word character or one of `literals`.
///
/// The reading each of the character-class expressions above states once its `\w` is the ASCII
/// word set: the expression is anchored at both ends and is one repeated class, so what it
/// admits is a pass over the value. A multi-byte character is outside the set by that same
/// pass, each of its bytes being no ASCII character at all. The repetition is `*` on every one
/// of them, so a value of NO characters is admitted here and its length is the boundary's own
/// `@length` to state.
fn every_character_in(value: &str, literals: &[u8]) -> bool {
    value
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || literals.contains(&byte))
}

/// Whether `value` satisfies [`WORD_CLASS_NAME`] read as the validator in front of this service
/// reads it.
fn is_a_word_class_name(value: &str) -> bool {
    every_character_in(value, WORD_CLASS_NAME_LITERALS)
}

/// Whether `value` satisfies [`SERIAL_NUMBER`] read the same way.
fn is_a_serial_number(value: &str) -> bool {
    every_character_in(value, SERIAL_NUMBER_LITERALS)
}

/// Whether `value` satisfies [`EXTERNAL_ID`] read the same way.
fn is_an_external_id(value: &str) -> bool {
    every_character_in(value, EXTERNAL_ID_LITERALS)
}

/// Whether `value` satisfies [`PASS_CODE`] read the same way: ASCII digits alone, so a digit of
/// another script is outside it.
fn is_a_pass_code(value: &str) -> bool {
    value.bytes().all(|byte| byte.is_ascii_digit())
}

/// Whether `value` satisfies [`ACCESS_KEY_ID`] read the same way: the word class with no
/// literal beside it.
fn is_an_access_key_id(value: &str) -> bool {
    every_character_in(value, b"")
}

/// Whether `value` satisfies [`WORKLOAD_IDENTITY_TEMPLATE_ARN`] read the same way.
///
/// That expression states a FORM rather than one repeated class, so the reading is the
/// expression itself with its shorthand classes written out
/// ([`WORKLOAD_IDENTITY_TEMPLATE_ARN_IN_ASCII`]), held to by the same engines every other
/// request of this tree is held to a modelled expression by
/// ([`modelled_pattern_admits`], which keeps the one compiled form per expression text and the
/// bounds that reading states) — so nothing about the match is this module's, and what keeps
/// the two readings the same expression is the text itself.
fn is_a_workload_identity_template_arn(value: &str) -> bool {
    modelled_pattern_admits(WORKLOAD_IDENTITY_TEMPLATE_ARN_IN_ASCII, value)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every way a value can reach outside ASCII, as a character: a letter of another script,
    /// an accented letter, a combining mark and a digit of another script.
    const OUTSIDE_ASCII: [(&str, char); 4] = [
        ("a letter of another script", '\u{30c8}'),
        ("an accented letter", 'é'),
        ("a combining mark", '\u{0301}'),
        ("a digit of another script", '\u{0661}'),
    ];

    /// RULE: the class answered for an expression this model writes a shorthand class in is
    /// that expression with `\w` the ASCII word set and `\d` the ASCII digits — so a value is
    /// admitted exactly when every character of it is one the class names, and a character
    /// outside ASCII never is.
    ///
    /// The rows span what the rule generalises over: WHICH expression (each of the five
    /// character-class ones this model declares), the character classes each names (letter,
    /// digit, underscore and each literal it lists), a literal ANOTHER of those expressions
    /// lists but this one does not, the empty value the repetition admits, and — through
    /// [`OUTSIDE_ASCII`] — every way of reaching outside ASCII in every place a character can
    /// sit.
    #[test]
    fn a_shorthand_class_is_answered_as_the_ascii_set_it_means() {
        // (the declared expression, the case, the value, whether the class admits it)
        let mut rows: Vec<(&str, String, String, bool)> = vec![
            (WORD_CLASS_NAME, "a plain name".into(), "hop-one".into(), true),
            (
                WORD_CLASS_NAME,
                "every literal the class lists".into(),
                "a_b+c=d,e.f@g-h".into(),
                true,
            ),
            (
                WORD_CLASS_NAME,
                "a solidus, which this class does not list".into(),
                "hop/one".into(),
                false,
            ),
            (WORD_CLASS_NAME, "no character at all".into(), String::new(), true),
            (
                SERIAL_NUMBER,
                "a hardware device's serial".into(),
                "GAHT12345678".into(),
                true,
            ),
            (
                SERIAL_NUMBER,
                "a virtual device's ARN, which needs the colon and the solidus".into(),
                "arn:aws:iam::123456789012:mfa/user".into(),
                true,
            ),
            (
                SERIAL_NUMBER,
                "a space, which no class here lists".into(),
                "GAHT 12345678".into(),
                false,
            ),
            (
                EXTERNAL_ID,
                "the literals this class lists, the escaped solidus included".into(),
                "shared:secret/1+2=3,4.5@6-7".into(),
                true,
            ),
            (PASS_CODE, "six digits".into(), "123456".into(), true),
            (
                PASS_CODE,
                "a letter, which the digit class does not name".into(),
                "12a456".into(),
                false,
            ),
            (
                ACCESS_KEY_ID,
                "a key id of the shape the store mints".into(),
                "AKIAIOSFODNN7EXAMPLE".into(),
                true,
            ),
            (
                ACCESS_KEY_ID,
                "a hyphen, which this class lists no literal at all beside".into(),
                "AKIA-IOSFODNN7EXAMP".into(),
                false,
            ),
        ];
        for (declared, member) in [
            (WORD_CLASS_NAME, "hop-one"),
            (SERIAL_NUMBER, "GAHT12345678"),
            (EXTERNAL_ID, "shared-secret-1"),
            (PASS_CODE, "123456"),
            (ACCESS_KEY_ID, "AKIAIOSFODNN7EXAMPLE"),
        ] {
            for (named, outside) in OUTSIDE_ASCII {
                for (place, value) in [
                    ("as the whole value", outside.to_string()),
                    ("at the end", format!("{member}{outside}")),
                    ("inside", format!("{outside}{member}")),
                ] {
                    rows.push((declared, format!("{named} {place}"), value, false));
                }
            }
        }

        for (declared, case, value, expected) in rows {
            let class = applied_class(declared).unwrap_or_else(|| {
                panic!("case {case:?}: expression {declared:?} must state a class")
            });
            let admitted = class(&value);
            assert_eq!(
                admitted, expected,
                "case {case:?} on {declared:?}: expected the class to admit {value:?} \
                 {expected}, got {admitted}"
            );
        }
    }

    /// RULE: the same reading holds for an expression that states a FORM rather than one
    /// repeated class — the template ARN, whose account-id branch is `\d{12}` and whose name is
    /// a word class.
    ///
    /// The rows span the two ownership branches the expression names, each of its shorthand
    /// atoms carrying a character outside ASCII, and a value of the wrong form altogether.
    #[test]
    fn the_template_arn_class_reads_both_of_its_shorthand_atoms_as_ascii() {
        let rows: [(&str, String, bool); 7] = [
            (
                "a template the account owns",
                "arn:aws:iam::123456789012:workload-identity-template/builders".to_string(),
                true,
            ),
            (
                "a template the organization owns",
                "arn:aws:iam::o-a1b2c3d4e5:workload-identity-template/builders".to_string(),
                true,
            ),
            (
                "a name carrying the literals its class lists",
                "arn:aws:iam::123456789012:workload-identity-template/a_b+c=d,e.f@g/h-i"
                    .to_string(),
                true,
            ),
            (
                "a digit of another script in the account id",
                format!("arn:aws:iam::12345678901{}:workload-identity-template/builders", '\u{0661}'),
                false,
            ),
            (
                "a letter of another script in the template name",
                format!("arn:aws:iam::123456789012:workload-identity-template/{}", '\u{30c8}'),
                false,
            ),
            (
                "an account id of the wrong length",
                "arn:aws:iam::12345:workload-identity-template/builders".to_string(),
                false,
            ),
            (
                "a value that is no ARN at all",
                "builders".to_string(),
                false,
            ),
        ];
        let class = applied_class(WORKLOAD_IDENTITY_TEMPLATE_ARN)
            .expect("the template ARN expression must state a class");
        for (case, value, expected) in rows {
            let admitted = class(&value);
            assert_eq!(
                admitted, expected,
                "case {case:?}: expected the class to admit {value:?} {expected}, got {admitted}"
            );
        }
    }

    /// RULE: a class is answered for the expressions this model writes a shorthand class in and
    /// for no other, so an expression naming its characters outright keeps being read by the
    /// engines that compile it.
    #[test]
    fn an_expression_naming_its_characters_states_no_class_of_its_own() {
        for declared in [
            // `arnType`, `sessionPolicyDocumentType`, `scopedSessionDescriptionType`,
            // `webIdentityTokenScopeType` and `tagKeyType`: every atom of each names the
            // characters it admits, as a code-point range or a Unicode category.
            r"^[\u0009\u000A\u000D\u0020-\u007E\u0085\u00A0-\uD7FF\uE000-\uFFFD\u10000-\u10FFFF]+$",
            r"^[\u0009\u000A\u000D\u0020-\u00FF]+$",
            r"^[\u0009\u000A\u000D\u0020-\u007E\u00A1-\u00FF]*$",
            r"^[\x21\x23-\x2B\x2D-\x5B\x5D-\x7E]+( [\x21\x23-\x2B\x2D-\x5B\x5D-\x7E]+)*$",
            r"^[\p{L}\p{Z}\p{N}_.:/=+\-@]*$",
        ] {
            assert!(
                applied_class(declared).is_none(),
                "expression {declared:?}: expected no class of this service's own"
            );
        }
    }
}
