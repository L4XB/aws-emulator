// SPDX-License-Identifier: CC0-1.0

//! The GRAMMAR a submitted bucket policy has to satisfy before S3 attaches it to a bucket.
//!
//! `PutBucketPolicy` takes "the bucket policy as a JSON document", and a document is a policy
//! only when it is written in the IAM JSON policy language: the elements that language
//! DEFINES, in the places it defines them. S3 reads the document before it stores anything
//! and refuses one that is not such a policy with `MalformedPolicy` (400), stating in the
//! `<Message>` which clause of the language the document broke — so a caller that submitted a
//! document AWS would never accept is told so rather than handed a success, and the policy the
//! bucket already carried is left exactly as it was.
//!
//! The clauses, each from the IAM JSON policy reference, read in the order the language
//! enumerates them:
//!
//! * the document is a JSON OBJECT, and the text opens with that object's own first byte —
//!   the policy's top-level elements are an object's members, so a text that opens with
//!   anything else carries no policy. The two ways a text fails that are two clauses, because
//!   S3 states them differently: one that does not OPEN the object, and one that opens it and
//!   is no JSON the parser can read;
//! * a `Version` it states is one the language defines
//!   ([`::service_common::iam_policy::POLICY_VERSIONS`]); a document may state none, in which
//!   case the language's own default applies;
//! * `Statement` names at least one statement — one statement object, or a list of them —
//!   because that element is what carries the permissions the document grants (a document
//!   carrying the element and naming no statement is told that it is EMPTY, one carrying no
//!   such element that it owes it), and every
//!   member name the document and its statements carry is one the language DEFINES
//!   ([`::service_common::iam_policy::POLICY_ELEMENTS`] and `STATEMENT_ELEMENTS`): a name
//!   outside them describes nothing a policy engine could enforce, so a misspelled element is
//!   refused rather than ignored;
//! * every statement states an `Effect` of [`::service_common::iam_policy::POLICY_EFFECTS`]
//!   and names a principal and an action, in either spelling the language admits for each (the
//!   element itself or its complement): the principal states WHO the grant reaches and the
//!   action WHAT it covers, and the policy language requires both of a RESOURCE-based
//!   statement;
//! * and every statement names the RESOURCES its actions apply to (`Resource`, or its
//!   complement). That clause is S3's own rather than the language's — the language lets a
//!   resource-based statement leave the element out, taking the resource the document is
//!   attached to as the implicit one, while the Amazon S3 User Guide's bucket-policy reference
//!   documents `Resource` as a required element of a bucket-policy statement — which is why S3
//!   states it in a sentence about the STATEMENT that owes an element rather than one naming
//!   the element ([`STATEMENT_MISSING_ELEMENT_MESSAGE`]);
//! * and a `Condition` a statement holds its grant under is keyed by comparisons the language
//!   defines ([`::service_common::iam_policy::names_condition_operator`]): a clause keyed by
//!   anything else states a comparison nothing can perform.
//!
//! The elements a statement owes are read in the order the policy language enumerates a
//! statement's members ([`::service_common::iam_policy::STATEMENT_ELEMENTS`]), so a statement
//! leaving out more than one is told about the first of them the language lists.
//!
//! What this reads is the SHAPE of the document. Which values its elements may then name is
//! read beside it, each by its own reading: the actions a statement can be performed with
//! ([`super::policy_action_fault`]), the resources it may name
//! ([`super::policy_resource_fault`]) and the identities its principals resolve to
//! (`crate::service::policy_principals`).

/// What a submitted bucket policy document failed to BE — one variant per clause of the
/// grammar above, so the refusal can state the clause the document broke.
///
/// Handed back rather than answered here: the operation owns its error channel, and this
/// carries everything that channel needs beside the `MalformedPolicy` code and its 400: the
/// sentence the clause is stated in ([`Self::message`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BucketPolicyDefect {
    /// The text does not OPEN the policy object: its first byte is not the one a JSON object
    /// begins with.
    NotAPolicyObject,
    /// The text opens the object but is no JSON the parser can read, or is a JSON value that
    /// is no object — including a `Statement` entry that is no object, which is no statement.
    UnreadableJson,
    /// The document states a `Version` the policy language does not define.
    UndefinedVersion,
    /// The document, or one of its statements, carries a member name the policy language does
    /// not define, as the document spelled it.
    UnknownElement(String),
    /// An element the policy language requires is not there, named as the language names it:
    /// absent from the statement, or — `spelled_empty` — carried by it and naming no value at
    /// all, which S3 states as the same clause with the emptiness said out loud.
    MissingElement {
        /// The element the statement owes, spelled as the policy language names it.
        element: &'static str,
        /// Whether the statement CARRIED that element and named nothing under it.
        spelled_empty: bool,
    },
    /// The document carries the `Statement` element and it names no statement at all.
    EmptyStatement,
    /// A statement states an `Effect` that is neither of the two decisions the language
    /// defines, carrying the value it stated as the document spelled it.
    UndefinedEffect(String),
    /// A statement holds its grant under a clause keyed by no condition operator the language
    /// defines, carrying that key as the document spelled it.
    UndefinedConditionType(String),
    /// A statement names no resources for its actions to apply to — S3's own clause, which it
    /// states in a sentence about the STATEMENT rather than about the element.
    StatementMissingResource,
}

impl BucketPolicyDefect {
    /// The `<Message>` S3 states this clause in.
    ///
    /// Only the missing-element clause carries anything of the document — the NAME of the
    /// element the statement owes, which is that element's own spelling in the policy language
    /// rather than a value the caller wrote — and the two clauses about a value the document
    /// STATED, which quote that value back: the effect the statement decided by and the key
    /// its condition clause compares under, each as the document spelled it, because those are
    /// what the caller has to change.
    #[must_use]
    pub fn message(&self) -> String {
        match self {
            Self::NotAPolicyObject => {
                ::service_common::iam_policy::NOT_A_JSON_POLICY_MESSAGE.to_string()
            }
            Self::UnreadableJson => UNREADABLE_JSON_MESSAGE.to_string(),
            Self::UndefinedVersion => {
                ::service_common::iam_policy::INVALID_POLICY_VERSION_MESSAGE.to_string()
            }
            Self::MissingElement {
                element,
                spelled_empty,
            } => {
                let empty = if *spelled_empty {
                    EMPTY_ELEMENT_CLAUSE
                } else {
                    ""
                };
                format!("Missing required field {element}{empty}")
            }
            Self::EmptyStatement => EMPTY_STATEMENT_MESSAGE.to_string(),
            Self::UnknownElement(name) => format!("Unknown field {name}"),
            Self::UndefinedEffect(stated) => format!("Invalid effect: {stated}"),
            Self::UndefinedConditionType(clause) => {
                format!("Invalid Condition type : {clause}")
            }
            Self::StatementMissingResource => STATEMENT_MISSING_ELEMENT_MESSAGE.to_string(),
        }
    }
}

/// The clause of the grammar `document` breaks, or `None` for a document S3 attaches.
///
/// The FIRST clause broken answers, the way every other refusal of this service names one
/// fault: the document's own clauses first, then its statements in the order it states them,
/// and each statement's elements in the order the language enumerates them.
#[must_use]
pub fn bucket_policy_defect(document: &str) -> Option<BucketPolicyDefect> {
    // "The first byte must be '{'": the top-level elements of a policy are the members of a
    // JSON object, so a text opening with anything else — a list, a scalar, whitespace, or no
    // byte at all — carries no policy, whatever the rest of it parses as. A text that DOES
    // open the object and still does not parse is the other clause: the JSON itself is not
    // readable.
    if document.as_bytes().first() != Some(&b'{') {
        return Some(BucketPolicyDefect::NotAPolicyObject);
    }
    let Ok(parsed) = ::serde_json::from_str::<::serde_json::Value>(document) else {
        return Some(BucketPolicyDefect::UnreadableJson);
    };
    // The language ENUMERATES the members a policy and a statement may carry
    // ([`::service_common::iam_policy::POLICY_ELEMENTS`] and `STATEMENT_ELEMENTS`), so a name
    // outside them describes nothing a policy engine could enforce: a misspelled element is
    // silently ignored otherwise, and the grant the caller believes it wrote is not the grant
    // the document makes. Only the two levels the language fixes are read — the names inside a
    // `Condition` are operators and condition keys, and those inside a `Principal` are
    // principal types, neither of which the language enumerates.
    let statements = super::policy_statements(&parsed).unwrap_or_default();
    if let Some(name) = undefined_element_of(&parsed, &::service_common::iam_policy::POLICY_ELEMENTS)
        .or_else(|| {
            statements.iter().find_map(|statement| {
                undefined_element_of(statement, &::service_common::iam_policy::STATEMENT_ELEMENTS)
            })
        })
    {
        return Some(BucketPolicyDefect::UnknownElement(name));
    }
    // `Statement` is the one top-level element the language requires, and what it has to carry
    // is statements: a document carrying the element and naming no statement grants nothing,
    // which S3 states as the element being EMPTY rather than as the element being absent — two
    // conditions, two sentences, because what the caller has to add differs.
    if statements.is_empty() {
        return Some(match parsed.get(::service_common::iam_policy::REQUIRED_POLICY_ELEMENT) {
            Some(_) => BucketPolicyDefect::EmptyStatement,
            None => BucketPolicyDefect::MissingElement {
                element: ::service_common::iam_policy::REQUIRED_POLICY_ELEMENT,
                spelled_empty: false,
            },
        });
    }
    if parsed.get(VERSION_ELEMENT).is_some_and(|version| {
        !::service_common::iam_policy::POLICY_VERSIONS
            .contains(&version.as_str().unwrap_or_default())
    }) {
        return Some(BucketPolicyDefect::UndefinedVersion);
    }
    statements.into_iter().find_map(statement_defect)
}

/// The first member name `value` carries that is not one of `defined`, or `None` for a value
/// that carries only defined names — or that is not an object at all.
fn undefined_element_of(value: &::serde_json::Value, defined: &[&str]) -> Option<String> {
    value
        .as_object()?
        .keys()
        .find(|name| !defined.contains(&name.as_str()))
        .cloned()
}

/// The clause ONE statement breaks, or `None` for a statement the language reads.
fn statement_defect(statement: &::serde_json::Value) -> Option<BucketPolicyDefect> {
    // A statement is an object of policy elements; anything else in the `Statement` element
    // is no statement, so the document is not readable as a policy.
    let Some(statement) = statement.as_object() else {
        return Some(BucketPolicyDefect::UnreadableJson);
    };
    match statement.get(EFFECT_ELEMENT) {
        None => {
            return Some(BucketPolicyDefect::MissingElement {
                element: EFFECT_ELEMENT,
                spelled_empty: false,
            })
        }
        Some(effect) => {
            // "The `Effect` element is required and specifies whether the statement results
            // in an allow or an explicit deny": a value naming neither decision — including
            // one that is no string — states no effect the language can read, and the refusal
            // quotes the value the statement stated.
            if !effect.as_str().is_some_and(|effect| {
                ::service_common::iam_policy::POLICY_EFFECTS.contains(&effect)
            }) {
                return Some(BucketPolicyDefect::UndefinedEffect(stated_value(effect)));
            }
        }
    }
    if let Some((element, complement)) = REQUIRED_LANGUAGE_ELEMENTS
        .into_iter()
        .find(|spellings| !names_a_value_under(statement, *spellings))
    {
        // The statement CARRYING the element and naming nothing under it is the same clause
        // with the emptiness said out loud: what the caller has to add is a value rather than
        // the element.
        let spelled_empty = [element, complement]
            .into_iter()
            .any(|spelling| statement.contains_key(spelling));
        return Some(BucketPolicyDefect::MissingElement {
            element,
            spelled_empty,
        });
    }
    if !names_a_value_under(statement, RESOURCE_ELEMENTS) {
        return Some(BucketPolicyDefect::StatementMissingResource);
    }
    // A statement may hold its grant under a `Condition`, and a clause of that block is keyed
    // by the COMPARISON it performs — one of the operators the policy language defines
    // (`::service_common::iam_policy::names_condition_operator`, the tree's one reading of
    // that catalogue). A clause keyed by anything else states a comparison nothing can
    // perform, so the statement holds its grant under a condition no decision could ever read,
    // and S3 refuses the document naming the key the caller has to correct.
    statement
        .get(CONDITION_ELEMENT)
        .and_then(::serde_json::Value::as_object)
        .and_then(|clauses| {
            clauses
                .keys()
                .find(|clause| !::service_common::iam_policy::names_condition_operator(clause))
        })
        .map(|clause| BucketPolicyDefect::UndefinedConditionType(clause.clone()))
}

/// A value a statement STATED, as the document spelled it: the text of a string, and the JSON
/// rendering of anything else — so a refusal quoting the value back quotes what was written.
fn stated_value(value: &::serde_json::Value) -> String {
    value
        .as_str()
        .map_or_else(|| value.to_string(), ToString::to_string)
}

/// Whether `statement` names at least one value under either of `spellings` — the element
/// itself or the complement the policy language admits beside it.
fn names_a_value_under(
    statement: &::serde_json::Map<String, ::serde_json::Value>,
    spellings: (&str, &str),
) -> bool {
    let (element, complement) = spellings;
    [element, complement]
        .into_iter()
        .any(|spelling| statement.get(spelling).is_some_and(names_a_value))
}

/// Whether a policy element names at least one value: a non-empty string, a non-empty list of
/// them, or — as a `Principal` is also written — a non-empty map of principal type to either
/// of those. An element the document spelled empty names nothing, so the statement owes it
/// still.
fn names_a_value(element: &::serde_json::Value) -> bool {
    match element {
        ::serde_json::Value::String(value) => !value.is_empty(),
        ::serde_json::Value::Array(entries) => {
            !entries.is_empty() && entries.iter().all(names_a_value)
        }
        ::serde_json::Value::Object(members) => {
            !members.is_empty() && members.values().all(names_a_value)
        }
        _ => false,
    }
}

/// The elements the POLICY LANGUAGE requires of a resource-based statement, each beside the
/// complement spelling it admits, in the order the language enumerates a statement's members
/// ([`::service_common::iam_policy::STATEMENT_ELEMENTS`]): WHO the statement grants to, and
/// WHAT it grants.
const REQUIRED_LANGUAGE_ELEMENTS: [(&str, &str); 2] =
    [("Principal", "NotPrincipal"), ("Action", "NotAction")];

/// The resource element and its complement — the pair S3's own clause requires one of, read
/// after the language's own elements because it is the later clause.
const RESOURCE_ELEMENTS: (&str, &str) = ("Resource", "NotResource");

/// The top-level element that states the policy language's version, as the language spells it.
const VERSION_ELEMENT: &str = "Version";

/// The statement element that states the decision, as the language spells it.
const EFFECT_ELEMENT: &str = "Effect";

/// The statement element that holds a grant under a comparison, as the language spells it.
const CONDITION_ELEMENT: &str = "Condition";

/// The `<Message>` S3 refuses a text that opens a policy object and is no readable JSON with:
/// fixed text about the document's JSON, carrying nothing of it.
///
/// A second sentence beside the one for a text that does not open the object at all
/// ([`::service_common::iam_policy::NOT_A_JSON_POLICY_MESSAGE`], which states the first-byte
/// rule): the two conditions are told apart, so a caller whose document IS an object is not
/// told to check its first byte.
pub const UNREADABLE_JSON_MESSAGE: &str = "This policy contains invalid Json";

/// What S3 adds to the missing-element sentence for an element the statement CARRIED and named
/// nothing under: the clause that says the element is there and empty.
const EMPTY_ELEMENT_CLAUSE: &str = " cannot be empty!";

/// The `<Message>` S3 refuses a document whose `Statement` element names no statement with:
/// fixed text stating that the element the permissions travel in is empty, carrying nothing of
/// the document. A document carrying no such element at all is the other clause, told about
/// the element it owes.
pub const EMPTY_STATEMENT_MESSAGE: &str = "Could not parse the policy: Statement is empty!";

/// The `<Message>` S3 refuses a statement that leaves out an element S3 itself requires of a
/// bucket-policy statement with: fixed text stating that a statement owes an element, naming
/// neither the element nor the statement — nothing of the document is in it.
pub const STATEMENT_MISSING_ELEMENT_MESSAGE: &str = "Statement is missing required element";
