// SPDX-License-Identifier: CC0-1.0

//! The TYPE POLICY a private resource type carries: the document `PutTypePolicy` stores,
//! `GetTypePolicy` reports and `DeleteTypePolicy` removes.
//!
//! A type policy is how the management account of an organization SHARES one of its private
//! resource types: "a type policy shares the type with other accounts. Those accounts are in
//! your organization in Organizations" (`PutTypePolicy`). It belongs to the extension record
//! itself rather than to a version of it — "each type has no more than one type policy. If a
//! policy already exists, `PutTypePolicy` replaces it" — so it is held on that record
//! ([`super::registry::StoredExtension::type_policy`]) the way an extension's account-level
//! configuration is, and every read is served from what the write left.
//!
//! ## Which extensions carry one
//!
//! "You can share only private resource types (`RESOURCE`). You can't share modules or
//! Hooks": a request naming another category names an extension that holds no type policy at
//! all, which is the registry's own modelled 400 ([`not_supported_for`]) — the same refusal
//! shape a configuration against a category that holds none earns. Inside the `RESOURCE`
//! category the record has to be one this account registered and still in active use ("the
//! resource type must be registered in the management account in the current Region and must
//! not be deprecated"), which the registry resolves the way every other registry WRITER
//! resolves a registration: anything else is not an extension these operations can name.
//!
//! ## What a document has to be
//!
//! "A type policy uses the IAM JSON policy format", so the GRAMMAR is the tree's one reading
//! of that language ([`::service_common::iam_policy`]) rather than a second reading here: the
//! document is an object, it declares statements, and each statement carries an `Effect` of
//! `Allow` or `Deny`, an action and a principal. What this API states BESIDE the language is
//! the list `PutTypePolicy` documents, and that is what [`policy_defect`] reads: the one
//! policy version, 1 to 25 statements, the one action a type policy grants, the type's own
//! unversioned ARN as the resource, a wildcard or account principal, and the two condition
//! keys that keep the grant inside the caller's own organization. The elements the API does
//! not support (`NotAction`, `NotResource`, `NotPrincipal`) are refused rather than stored,
//! since a document carrying one states a grant nothing here would apply.
//!
//! Every refusal is one sentence stating the requirement that was broken and the value that
//! broke it, which is what a caller has to fix the document from.

use ::std::time::SystemTime;

use ::serde_json::Value;

use ::service_common::iam_policy::{self, PolicyDefect};
use ::service_common::iam_policy_principals::EVERY_PRINCIPAL;

/// The one policy-language version a type policy may declare: "`Version` must be
/// `2012-10-17`".
///
/// The IAM language itself admits a legacy version beside it
/// ([`iam_policy::POLICY_VERSIONS`]); this API admits only the current one, so the clause is
/// read here rather than left to the grammar.
pub const POLICY_VERSION: &str = "2012-10-17";

/// How many statements a type policy may carry: "it can have 1 to 25 statements".
pub const MIN_STATEMENTS: usize = 1;
pub const MAX_STATEMENTS: usize = 25;

/// The one action a type policy grants: "`Action` must be exactly
/// `cloudformation:DescribeType`".
pub const SHARED_ACTION: &str = "cloudformation:DescribeType";

/// How many accounts an `AWS` principal may name: "an `AWS` principal lists 1 to 50 account
/// IDs or account root ARNs".
pub const MIN_PRINCIPAL_ACCOUNTS: usize = 1;
pub const MAX_PRINCIPAL_ACCOUNTS: usize = 50;

/// The principal TYPE a type policy's statement may be keyed by: the account type, which is
/// what "or an `AWS` principal" names ([`::service_common::iam_policy_principals::PRINCIPAL_TYPES`]
/// is the whole set the language defines, of which this API supports this one).
const AWS_PRINCIPAL_TYPE: &str = "AWS";

/// The resource type an account's ROOT is named by in an ARN, which is the one identity form
/// an `AWS` principal of a type policy may name beside a bare account id: "1 to 50 account IDs
/// or account root ARNs".
const ACCOUNT_ROOT_RESOURCE: &str = "root";

/// The vendor an account root ARN names.
const IAM_VENDOR: &str = "iam";

/// The two condition keys a type policy may hold its grant under: "the condition must use
/// `aws:PrincipalOrgID` or `aws:PrincipalOrgPaths`".
pub const ORGANIZATION_ID_KEY: &str = "aws:PrincipalOrgID";
pub const ORGANIZATION_PATHS_KEY: &str = "aws:PrincipalOrgPaths";

/// The comparison each of those keys may be compared by: "use `StringEquals` with
/// `aws:PrincipalOrgID`. Or use `ForAnyValue:StringEquals` or `ForAnyValue:StringLike` with
/// `aws:PrincipalOrgPaths`."
const ORGANIZATION_ID_OPERATOR: &str = "StringEquals";
const ORGANIZATION_PATHS_OPERATORS: [&str; 2] =
    ["ForAnyValue:StringEquals", "ForAnyValue:StringLike"];

/// The statement elements this API does not support: "`NotAction`, `NotResource`, and
/// `NotPrincipal` aren't supported."
const UNSUPPORTED_STATEMENT_ELEMENTS: [&str; 3] = ["NotAction", "NotResource", "NotPrincipal"];

/// The statement element a type policy's one action is named by, and the ones its resource,
/// its principal, its condition and its id are named by — the names the IAM policy language
/// defines ([`iam_policy::STATEMENT_ELEMENTS`]), named here because this module reads these
/// elements individually.
const ACTION_ELEMENT: &str = "Action";
const RESOURCE_ELEMENT: &str = "Resource";
const PRINCIPAL_ELEMENT: &str = "Principal";
const CONDITION_ELEMENT: &str = "Condition";
const SID_ELEMENT: &str = "Sid";
const VERSION_ELEMENT: &str = "Version";

/// One type policy, as the registry holds it for a private resource type.
///
/// `GetTypePolicy` reports exactly these (`PolicyDocument`, `OrganizationId`,
/// `OwnerAccountId`, `UpdatedAt`), so the read is served from the record the write left
/// rather than from the request that read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredTypePolicy {
    /// `PolicyDocument`, in the NORMALIZED form a read reports: "CloudFormation returns the
    /// policy in a normalized form, so key order and whitespace might differ from the
    /// document that you specified in `PutTypePolicy`". The normalization is the tree's one
    /// rendering of a stored policy document
    /// ([`iam_policy::canonical_document_keeping_value_lists`]) — the layout every service
    /// that attaches a policy reports one in — so the document a client reads back is laid
    /// out the way a policy engine lays one out, whatever layout it submitted. The flavour
    /// that keeps a one-value list as the caller wrote it, because what this API documents as
    /// differing from the submitted document is its key order and its whitespace and not the
    /// form of its values.
    pub document: String,
    /// `OrganizationId`, "the ID of the organization in Organizations that the type policy
    /// applies to": the organization the account MANAGED when the policy was written, read
    /// from Organizations' own record ([`caller_organization_id`]). `None` where this account
    /// managed no organization then, which is the one case the member is withheld in — the
    /// model marks it optional.
    pub organization_id: Option<String>,
    /// `OwnerAccountId`, "the ID of the Amazon Web Services account that owns the resource
    /// type and the type policy. This is the management account of the organization."
    pub owner_account_id: String,
    /// `UpdatedAt`, "the date and time when the type policy was created or last updated".
    pub last_updated: SystemTime,
}

impl StoredTypePolicy {
    /// The policy one `PutTypePolicy` writes: the submitted document in the form a read
    /// reports it, the organization it shares the type inside, the account that owns both,
    /// and the instant of the write.
    ///
    /// The owner is the account every request to this emulator is made by
    /// ([`::emulator_server::emulator_account_id`]), which is the account the registration
    /// this policy is attached to belongs to.
    pub fn new(document: &str, organization_id: Option<String>, now: SystemTime) -> Self {
        Self {
            document: iam_policy::canonical_document_keeping_value_lists(document),
            organization_id,
            owner_account_id: ::emulator_server::emulator_account_id().to_string(),
            last_updated: now,
        }
    }
}

/// The organization this account MANAGES, as AWS Organizations records it, or `None` while it
/// manages none.
///
/// A type policy shares a type inside the caller's organization and "you must call this
/// action as the organization's management account", so the organization is the one this
/// account created — the same record the trusted-access switch reads
/// ([`super::organizations_access`]) — read from that service's own store through the shared
/// engine rather than from a copy kept here. `None` also for an engine carrying no
/// Organizations store, which establishes nothing either way.
pub fn caller_organization_id<Eng: Send + Sync + 'static>(engine: &Eng) -> Option<String> {
    let organizations = super::organizations_access::organizations_state(engine)?;
    let held = organizations.lock();
    held.organization
        .as_ref()
        .map(|organization| organization.id.clone())
}

/// The message answered a request whose `Type` names a category that holds no type policy:
/// "you can share only private resource types (`RESOURCE`). You can't share modules or
/// Hooks."
///
/// Fixed text naming the category refused, the way the registry's other
/// category-not-supported refusal is worded ("TypeConfiguration is not supported for …
/// types"), and nothing else of the request.
pub fn not_supported_for(type_kind: &str) -> String {
    format!("TypePolicy is not supported for {type_kind} types")
}

/// The `TypePolicyNotFoundException` message: "the specified resource type doesn't have a
/// type policy. To create one, use `PutTypePolicy`."
///
/// The type the request named is quoted in it, the way every other registry not-found
/// sentence of this service quotes what the request identified
/// ([`super::extension_does_not_exist`]); the rest is fixed text, including the remedy the
/// model's own documentation states.
pub fn type_policy_does_not_exist(type_name: &str) -> String {
    format!(
        "The type '{type_name}' does not have a type policy. To create one, use PutTypePolicy."
    )
}

/// How every refusal of a document this API will not store opens: the rest of the sentence
/// states the requirement that was broken.
const NOT_VALID: &str = "The type policy document isn't valid";

/// One clause of the requirements, stated after [`NOT_VALID`].
fn not_valid(clause: &str) -> String {
    format!("{NOT_VALID}: {clause}.")
}

/// The requirement a document the service will not store broke, as one sentence, or `None`
/// for a document it stores.
///
/// `type_arn` is the unversioned ARN of the extension the policy is being attached to, which
/// is what the document's resource element has to name: "`Resource` must be the unversioned
/// ARN of the type. Use the ARN in the management account and current Region." It is the ARN
/// the registry holds for the resolved record rather than one built from the request, so a
/// document naming the type a second way names no resource here.
///
/// `organization_id` is the organization this account manages
/// ([`caller_organization_id`]), which is what "condition values must stay in your own
/// organization" is read against. `None` — no organization recorded — leaves that one clause
/// unread, since there is no organization to hold the values to; every other clause is read
/// either way.
///
/// The document is parsed ONCE, by `serde_json` (which bounds its own nesting depth), and
/// every clause is read off the parsed value. The clauses are read in the order
/// `PutTypePolicy` documents them, so a document breaking several is refused with the first.
pub fn policy_defect(
    document: &str,
    type_arn: &str,
    organization_id: Option<&str>,
) -> Option<String> {
    let Ok(parsed) = ::serde_json::from_str::<Value>(document) else {
        return Some(not_valid(PolicyDefect::NotJson.as_str()));
    };
    // The version the document declares, read once: which versions exist at all is the
    // language's own clause and which of them this API admits is the narrower one below.
    let version = parsed.get(VERSION_ELEMENT).and_then(Value::as_str);
    // The IAM JSON policy language's own grammar, which is what "a type policy uses the IAM
    // JSON policy format" comes to: the shared reading, so this service cannot come to differ
    // from the others about what a policy document is.
    if let Some(defect) = iam_policy::resource_policy_defect_of(&parsed) {
        return Some(match defect {
            // A statement that DECLARES an effect outside the language's two words declares a
            // value this refusal can name, rather than an element it left out.
            PolicyDefect::MissingEffect => match iam_policy::undefined_effect_of(&parsed) {
                Some(declared) => effect_message(&declared),
                None => not_valid(defect.as_str()),
            },
            // The two version clauses are the same sentence to a caller: the version the
            // document has to declare.
            PolicyDefect::UnsupportedVersion => version_message(version),
            other => not_valid(other.as_str()),
        });
    }
    // "Version must be 2012-10-17": the ONE version this API admits, which is narrower than
    // the two the language defines, so the legacy one — and a document declaring none — is
    // refused here.
    if version != Some(POLICY_VERSION) {
        return Some(version_message(version));
    }
    // "It can have 1 to 25 statements."
    let statements = iam_policy::statements(&parsed);
    if statements.len() < MIN_STATEMENTS || statements.len() > MAX_STATEMENTS {
        return Some(statement_count_message(statements.len()));
    }
    statements
        .into_iter()
        .find_map(|statement| statement_defect(statement, type_arn, organization_id))
}

/// The requirement ONE statement broke, or `None` for a statement this API stores.
///
/// Every statement is already known to be an object carrying an `Effect` of `Allow` or
/// `Deny`, an action element and a principal element: that is the grammar, read before this.
fn statement_defect(
    statement: &Value,
    type_arn: &str,
    organization_id: Option<&str>,
) -> Option<String> {
    let members = statement.as_object()?;
    if let Some(element) = UNSUPPORTED_STATEMENT_ELEMENTS
        .into_iter()
        .find(|element| members.contains_key(*element))
    {
        return Some(not_valid(&format!("{element} isn't supported")));
    }
    // "`Sid` values must be alphanumeric": a statement that declares one has to name it in
    // those characters, and a value that is not a non-empty string names no id at all.
    if let Some(declared) = members.get(SID_ELEMENT) {
        let named = declared.as_str().unwrap_or_default();
        if named.is_empty()
            || !named
                .chars()
                .all(|character| character.is_ascii_alphanumeric())
        {
            return Some(sid_message(&value_text(declared)));
        }
    }
    // "`Action` must be exactly `cloudformation:DescribeType`." The grammar already refused a
    // statement naming no action, and the complement spelling is refused above, so what is
    // left is the VALUES this element names.
    let actions = element_values(members.get(ACTION_ELEMENT));
    if let Some(named) = actions.iter().find(|action| *action != SHARED_ACTION) {
        return Some(action_message(named));
    }
    // "`Resource` must be the unversioned ARN of the type … Don't add a version ID. Don't add
    // a trailing wildcard such as `/*`." Every value is held to that one ARN, so a version's
    // ARN and a wildcard under it are both refused by naming no resource this policy is for;
    // a statement naming none at all states no resource the grant applies to.
    let resources = element_values(members.get(RESOURCE_ELEMENT));
    if resources.is_empty() {
        return Some(resource_message(type_arn, None));
    }
    if let Some(named) = resources.iter().find(|resource| *resource != type_arn) {
        return Some(resource_message(type_arn, Some(named)));
    }
    // "`Principal` must be `"*"` or an `AWS` principal. An `AWS` principal lists 1 to 50
    // account IDs or account root ARNs."
    let principal = members.get(PRINCIPAL_ELEMENT)?;
    if let Some(message) = principal_defect(principal) {
        return Some(message);
    }
    condition_defect(
        members.get(CONDITION_ELEMENT),
        principal.as_str() == Some(EVERY_PRINCIPAL),
        organization_id,
    )
}

/// The requirement a statement's `Principal` broke, or `None` for a principal this API
/// stores: the wildcard, or the account type naming 1 to [`MAX_PRINCIPAL_ACCOUNTS`] accounts.
fn principal_defect(principal: &Value) -> Option<String> {
    match principal {
        Value::String(named) if named == EVERY_PRINCIPAL => None,
        Value::Object(types) => {
            if let Some(named) = types
                .keys()
                .find(|principal_type| principal_type.as_str() != AWS_PRINCIPAL_TYPE)
            {
                return Some(principal_message(named));
            }
            let accounts = element_values(types.get(AWS_PRINCIPAL_TYPE));
            if accounts.len() < MIN_PRINCIPAL_ACCOUNTS || accounts.len() > MAX_PRINCIPAL_ACCOUNTS {
                return Some(principal_count_message(accounts.len()));
            }
            accounts
                .iter()
                .find(|named| !names_an_account(named))
                .map(|named| principal_message(named))
        }
        other => Some(principal_message(&value_text(other))),
    }
}

/// Whether `value` names ONE account: its 12-digit id
/// ([`::service_common::arn::is_account_id`]), or the ARN of that account's root.
///
/// An account root ARN is `arn:<partition>:iam::<account>:root` — global, like every identity
/// ARN, and naming the root rather than an identity inside the account — so the ARN is read
/// through the tree's one ARN reading rather than matched as text.
fn names_an_account(value: &str) -> bool {
    if ::service_common::arn::is_account_id(value) {
        return true;
    }
    ::service_common::arn::parse(value).is_some_and(|arn| {
        arn.vendor == IAM_VENDOR
            && arn.region.is_empty()
            && ::service_common::arn::is_account_id(arn.account)
            && arn.resource == ACCOUNT_ROOT_RESOURCE
    })
}

/// The requirement a statement's `Condition` broke, or `None` for a condition this API
/// stores.
///
/// `wildcard_principal` says whether the statement grants to every principal, which is what
/// makes a condition REQUIRED: "a `"*"` principal must also include a `Condition`. The
/// condition must use `aws:PrincipalOrgID` or `aws:PrincipalOrgPaths`."
///
/// What a condition may SAY is the short list the API documents, and nothing else: one
/// comparison per key, and — where the organization is known — values inside it, since
/// "condition values must stay in your own organization".
fn condition_defect(
    condition: Option<&Value>,
    wildcard_principal: bool,
    organization_id: Option<&str>,
) -> Option<String> {
    let clauses = condition.and_then(Value::as_object);
    if wildcard_principal && clauses.is_none_or(::serde_json::Map::is_empty) {
        return Some(not_valid(&format!(
            "a \"*\" Principal must include a Condition using {ORGANIZATION_ID_KEY} or \
             {ORGANIZATION_PATHS_KEY}"
        )));
    }
    if let Some(condition) = condition {
        if clauses.is_none() {
            return Some(condition_message(&value_text(condition)));
        }
    }
    for (clause, compared) in clauses.into_iter().flatten() {
        let key = if clause.eq_ignore_ascii_case(ORGANIZATION_ID_OPERATOR) {
            ORGANIZATION_ID_KEY
        } else if ORGANIZATION_PATHS_OPERATORS
            .iter()
            .any(|supported| clause.eq_ignore_ascii_case(supported))
        {
            ORGANIZATION_PATHS_KEY
        } else {
            return Some(condition_message(clause));
        };
        let Some(compared) = compared.as_object() else {
            return Some(condition_message(&value_text(compared)));
        };
        for (named, values) in compared {
            if !named.eq_ignore_ascii_case(key) {
                return Some(condition_message(named));
            }
            let values = element_values(Some(values));
            if values.is_empty() {
                return Some(condition_message(named));
            }
            let Some(organization_id) = organization_id else {
                continue;
            };
            if let Some(outside) = values
                .iter()
                .find(|value| !within_the_organization(key, value, organization_id))
            {
                return Some(outside_the_organization_message(organization_id, outside));
            }
        }
    }
    None
}

/// Whether one condition value stays inside the caller's own organization.
///
/// An organization id names that organization only when it IS it; a path names something
/// inside it only when it starts at it — Organizations writes an OU's path as the
/// organization's id followed by the nodes above it (`o-…/r-…/ou-…/`), so a path that starts
/// elsewhere names a node of another organization. A trailing `/*`, which is how a path
/// covers an organizational unit and its children, is inside the organization exactly when
/// the path it qualifies is.
fn within_the_organization(key: &str, value: &str, organization_id: &str) -> bool {
    if key == ORGANIZATION_ID_KEY {
        return value == organization_id;
    }
    value
        .strip_prefix(organization_id)
        .is_some_and(|rest| rest.starts_with('/'))
}

/// `element`'s values, as the policy language writes them — one string or a list of them,
/// through the tree's one reading of that form ([`iam_policy::element_values`]). An element
/// the statement does not carry names no value.
fn element_values(element: Option<&Value>) -> Vec<String> {
    element.map(iam_policy::element_values).unwrap_or_default()
}

/// What a refusal quotes for a value that is no string: the value as JSON, so a caller can
/// see which one of its document was read.
fn value_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// The refusal of a statement declaring an `Effect` the language does not define: "`Effect`
/// must be `Allow` or `Deny`".
fn effect_message(declared: &str) -> String {
    not_valid(&format!(
        "Effect must be {} or {}, not '{declared}'",
        iam_policy::POLICY_EFFECTS[0], iam_policy::POLICY_EFFECTS[1]
    ))
}

/// The refusal of a document declaring a version other than [`POLICY_VERSION`], including one
/// declaring none at all.
fn version_message(declared: Option<&str>) -> String {
    match declared {
        Some(declared) => not_valid(&format!(
            "Version must be {POLICY_VERSION}, not '{declared}'"
        )),
        None => not_valid(&format!("Version must be {POLICY_VERSION}")),
    }
}

/// The refusal of a document carrying a number of statements outside the documented range.
fn statement_count_message(statements: usize) -> String {
    not_valid(&format!(
        "a type policy can have {MIN_STATEMENTS} to {MAX_STATEMENTS} statements, not \
         {statements}"
    ))
}

/// The refusal of a statement declaring a `Sid` that is not alphanumeric: "`Sid` values must
/// be alphanumeric."
fn sid_message(declared: &str) -> String {
    not_valid(&format!(
        "Sid values must be alphanumeric, not '{declared}'"
    ))
}

/// The refusal of a statement naming an action other than the one a type policy grants.
fn action_message(named: &str) -> String {
    not_valid(&format!(
        "Action must be exactly {SHARED_ACTION}, not '{named}'"
    ))
}

/// The refusal of a statement whose resource element does not name the type's own unversioned
/// ARN, naming the ARN it has to be — and the value it named instead, where it named one.
fn resource_message(type_arn: &str, named: Option<&str>) -> String {
    match named {
        Some(named) => not_valid(&format!(
            "Resource must be the unversioned ARN of the type, {type_arn}, not '{named}'"
        )),
        None => not_valid(&format!(
            "Resource must be the unversioned ARN of the type, {type_arn}"
        )),
    }
}

/// The refusal of a statement whose `Principal` is neither the wildcard nor an account.
fn principal_message(named: &str) -> String {
    not_valid(&format!(
        "Principal must be \"{EVERY_PRINCIPAL}\" or an {AWS_PRINCIPAL_TYPE} principal naming \
         account IDs or account root ARNs, not '{named}'"
    ))
}

/// The refusal of an `AWS` principal naming a number of accounts outside the documented
/// range.
fn principal_count_message(accounts: usize) -> String {
    not_valid(&format!(
        "an {AWS_PRINCIPAL_TYPE} principal must name {MIN_PRINCIPAL_ACCOUNTS} to \
         {MAX_PRINCIPAL_ACCOUNTS} account IDs or account root ARNs, not {accounts}"
    ))
}

/// The refusal of a condition this API does not support, naming the comparison or the key at
/// fault and stating the ones it does support.
fn condition_message(named: &str) -> String {
    not_valid(&format!(
        "Condition supports only {ORGANIZATION_ID_OPERATOR} with {ORGANIZATION_ID_KEY} and {} \
         or {} with {ORGANIZATION_PATHS_KEY}, not '{named}'",
        ORGANIZATION_PATHS_OPERATORS[0], ORGANIZATION_PATHS_OPERATORS[1]
    ))
}

/// The refusal of a condition value that names something outside the caller's own
/// organization.
fn outside_the_organization_message(organization_id: &str, named: &str) -> String {
    not_valid(&format!(
        "Condition values must stay in organization {organization_id}, not '{named}'"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::state::registry;

    /// The ARN a document under test shares, which is the one its resource element must name.
    const TYPE_ARN: &str = "arn:aws:cloudformation:us-east-1:000000000000:type/resource/MyOrg-Storage-Bucket";

    /// The organization the account under test manages.
    const ORGANIZATION_ID: &str = "o-abcde12345";

    /// A document granting the shared action to one account, written as a client writes one.
    fn one_account_policy() -> String {
        format!(
            r#"{{"Version":"{POLICY_VERSION}","Statement":[{{"Sid":"Share","Effect":"Allow",
               "Principal":{{"AWS":["111122223333"]}},"Action":"{SHARED_ACTION}",
               "Resource":"{TYPE_ARN}"}}]}}"#
        )
    }

    /// The category clause and the two not-found sentences name what the request identified
    /// and nothing else of it, so a caller reads the same text whatever it asked about.
    #[test]
    fn the_refusals_name_what_the_request_identified() {
        for kind in [registry::registry_type::MODULE, registry::registry_type::HOOK] {
            let message = not_supported_for(kind);
            assert!(
                message.contains(kind),
                "case {kind:?}: expected the refusal to name the category, got {message:?}"
            );
        }
        let message = type_policy_does_not_exist("My::Sample::Resource");
        assert!(
            message.contains("My::Sample::Resource") && message.contains("PutTypePolicy"),
            "case \"no policy\": expected the type and the remedy, got {message:?}"
        );
    }

    /// A document meeting every requirement is stored, and the record carries it in the
    /// normalized form a read reports — a form re-rendering leaves unchanged, so a client
    /// that puts back what it read sees no drift.
    #[test]
    fn a_document_meeting_the_requirements_is_stored_normalized() {
        let document = one_account_policy();
        let defect = policy_defect(&document, TYPE_ARN, Some(ORGANIZATION_ID));
        assert!(
            defect.is_none(),
            "case \"one account\": expected no defect, got {defect:?}"
        );
        let stored = StoredTypePolicy::new(
            &document,
            Some(ORGANIZATION_ID.to_string()),
            SystemTime::UNIX_EPOCH,
        );
        let submitted: Value = ::serde_json::from_str(&document).expect("a JSON document");
        let reported: Value = ::serde_json::from_str(&stored.document).expect("a JSON document");
        assert_eq!(
            submitted, reported,
            "case \"one account\": expected the stored document to say what was submitted, got \
             {:?}",
            stored.document
        );
        let again = StoredTypePolicy::new(
            &stored.document,
            Some(ORGANIZATION_ID.to_string()),
            SystemTime::UNIX_EPOCH,
        );
        assert_eq!(
            again.document, stored.document,
            "case \"one account\": expected the normalized form to be a fixed point, got {:?}",
            again.document
        );
    }

    /// Each requirement the API documents refuses the document that breaks it, with a
    /// sentence naming that requirement — and the value that broke it, where the document
    /// names one.
    #[test]
    fn every_documented_requirement_is_read() {
        // Each row: the case, the statement (or document) under test, and a fragment the
        // refusal must carry. The requirements are `PutTypePolicy`'s own list.
        let cases: Vec<(&str, String, &str)> = vec![
            ("not JSON", "not a policy".to_string(), "not JSON"),
            (
                "the legacy policy version",
                one_account_policy().replace(POLICY_VERSION, "2008-10-17"),
                "Version must be",
            ),
            (
                "no version at all",
                format!(
                    r#"{{"Statement":[{{"Effect":"Allow","Principal":{{"AWS":"111122223333"}},
                       "Action":"{SHARED_ACTION}","Resource":"{TYPE_ARN}"}}]}}"#
                ),
                "Version must be",
            ),
            (
                "an effect the language does not define",
                one_account_policy().replace("Allow", "Permit"),
                "Effect must be",
            ),
            (
                "an action beside the one a type policy grants",
                one_account_policy().replace(SHARED_ACTION, "cloudformation:DeregisterType"),
                "Action must be exactly",
            ),
            (
                "a version id appended to the resource",
                one_account_policy().replace(TYPE_ARN, &format!("{TYPE_ARN}/00000001")),
                "Resource must be the unversioned ARN",
            ),
            (
                "a trailing wildcard on the resource",
                one_account_policy().replace(TYPE_ARN, &format!("{TYPE_ARN}/*")),
                "Resource must be the unversioned ARN",
            ),
            (
                "a principal that is neither the wildcard nor an account",
                one_account_policy().replace("111122223333", "11112222333"),
                "Principal must be",
            ),
            (
                "a principal type the API does not support",
                one_account_policy().replace(AWS_PRINCIPAL_TYPE, "Service"),
                "Principal must be",
            ),
            (
                "a wildcard principal with no condition",
                one_account_policy()
                    .replace(r#"{"AWS":["111122223333"]}"#, r#""*""#),
                "must include a Condition",
            ),
            (
                "a comparison the API does not support",
                conditioned_policy("StringLike", ORGANIZATION_ID_KEY, ORGANIZATION_ID),
                "Condition supports only",
            ),
            (
                "a condition key the API does not support",
                conditioned_policy(
                    ORGANIZATION_ID_OPERATOR,
                    "aws:PrincipalAccount",
                    ORGANIZATION_ID,
                ),
                "Condition supports only",
            ),
            (
                "a condition value outside the caller's organization",
                conditioned_policy(ORGANIZATION_ID_OPERATOR, ORGANIZATION_ID_KEY, "o-zzzzz99999"),
                "must stay in organization",
            ),
            (
                "an element the API does not support",
                one_account_policy().replace(r#""Action""#, r#""NotAction""#),
                "NotAction isn't supported",
            ),
            (
                "a Sid that is not alphanumeric",
                one_account_policy().replace(r#""Share""#, r#""Share-1""#),
                "Sid values must be alphanumeric",
            ),
        ];
        for (case, document, expected) in cases {
            let defect = policy_defect(&document, TYPE_ARN, Some(ORGANIZATION_ID));
            let message = defect.unwrap_or_default();
            assert!(
                message.contains(expected),
                "case {case:?}: expected a refusal carrying {expected:?}, got {message:?}"
            );
        }
    }

    /// A document granting to every principal under one organization-scoped condition, as the
    /// documented way of sharing with a whole organization.
    fn conditioned_policy(operator: &str, key: &str, value: &str) -> String {
        format!(
            r#"{{"Version":"{POLICY_VERSION}","Statement":{{"Effect":"Allow","Principal":"*",
               "Action":"{SHARED_ACTION}","Resource":"{TYPE_ARN}",
               "Condition":{{"{operator}":{{"{key}":"{value}"}}}}}}}}"#
        )
    }

    /// The statement COUNT is read at both ends of the documented range, and one past the top
    /// of it: a document is stored at the bound and refused past it.
    #[test]
    fn the_statement_count_is_read_at_its_bounds() {
        for (case, statements, stored) in [
            ("one statement", MIN_STATEMENTS, true),
            ("the most statements a policy may carry", MAX_STATEMENTS, true),
            ("one statement past the bound", MAX_STATEMENTS + 1, false),
        ] {
            let document = policy_of(statements);
            let defect = policy_defect(&document, TYPE_ARN, Some(ORGANIZATION_ID));
            assert_eq!(
                defect.is_none(),
                stored,
                "case {case:?}: expected stored={stored}, got {defect:?}"
            );
        }
    }

    /// The accounts an `AWS` principal names are read at both ends of the documented range,
    /// and one past each.
    #[test]
    fn the_principal_count_is_read_at_its_bounds() {
        for (case, accounts, stored) in [
            ("no account at all", 0, false),
            ("one account", MIN_PRINCIPAL_ACCOUNTS, true),
            ("the most accounts a principal may name", MAX_PRINCIPAL_ACCOUNTS, true),
            ("one account past the bound", MAX_PRINCIPAL_ACCOUNTS + 1, false),
        ] {
            let named: Vec<String> = (0..accounts)
                .map(|at| format!("{:012}", 111_122_223_333u64 + at as u64))
                .collect();
            let document = format!(
                r#"{{"Version":"{POLICY_VERSION}","Statement":{{"Effect":"Allow",
                   "Principal":{{"AWS":{}}},"Action":"{SHARED_ACTION}",
                   "Resource":"{TYPE_ARN}"}}}}"#,
                ::serde_json::to_string(&named).expect("a JSON list")
            );
            let defect = policy_defect(&document, TYPE_ARN, Some(ORGANIZATION_ID));
            assert_eq!(
                defect.is_none(),
                stored,
                "case {case:?}: expected stored={stored}, got {defect:?}"
            );
        }
    }

    /// A document carrying `statements` statements, each meeting every requirement.
    fn policy_of(statements: usize) -> String {
        let written: Vec<String> = (0..statements)
            .map(|at| {
                format!(
                    r#"{{"Sid":"Share{at}","Effect":"Allow","Principal":{{"AWS":"111122223333"}},
                       "Action":"{SHARED_ACTION}","Resource":"{TYPE_ARN}"}}"#
                )
            })
            .collect();
        format!(
            r#"{{"Version":"{POLICY_VERSION}","Statement":[{}]}}"#,
            written.join(",")
        )
    }

    /// The forms an account principal may be named in, and the ones that name no account:
    /// the identity ARNs inside an account are not the account itself.
    #[test]
    fn an_account_principal_is_an_id_or_an_account_root() {
        for (case, value, expected) in [
            ("an account id", "111122223333", true),
            ("an account root ARN", "arn:aws:iam::111122223333:root", true),
            (
                "an account root ARN in another partition",
                "arn:aws-cn:iam::111122223333:root",
                true,
            ),
            ("an account id one digit short", "11112222333", false),
            (
                "a role inside the account",
                "arn:aws:iam::111122223333:role/Deployer",
                false,
            ),
            ("the wildcard under the account type", "*", false),
            ("a service principal", "cloudformation.amazonaws.com", false),
        ] {
            let actual = names_an_account(value);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected}, got {actual}"
            );
        }
    }

    /// Which organization a condition value belongs to: an id is the organization only when it
    /// is it, and a path only when it starts at it — a path under another organization, and
    /// one whose id merely starts with it, are outside.
    #[test]
    fn a_condition_value_stays_in_the_callers_organization() {
        for (case, key, value, expected) in [
            ("the organization's own id", ORGANIZATION_ID_KEY, ORGANIZATION_ID, true),
            ("another organization's id", ORGANIZATION_ID_KEY, "o-zzzzz99999", false),
            (
                "a path at the organization's root",
                ORGANIZATION_PATHS_KEY,
                "o-abcde12345/r-ab12/",
                true,
            ),
            (
                "a path covering an organizational unit and its children",
                ORGANIZATION_PATHS_KEY,
                "o-abcde12345/r-ab12/ou-ab12-11111111/*",
                true,
            ),
            (
                "a path in another organization",
                ORGANIZATION_PATHS_KEY,
                "o-zzzzz99999/r-ab12/",
                false,
            ),
            (
                "a path whose organization id merely starts with this one",
                ORGANIZATION_PATHS_KEY,
                "o-abcde123456/r-ab12/",
                false,
            ),
        ] {
            let actual = within_the_organization(key, value, ORGANIZATION_ID);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected}, got {actual}"
            );
        }
    }

    /// With no organization recorded, the organization-scope clause is unread and every other
    /// clause still holds: there is no organization to hold the values to.
    #[test]
    fn the_organization_scope_clause_needs_an_organization() {
        let document = conditioned_policy(ORGANIZATION_ID_OPERATOR, ORGANIZATION_ID_KEY, "o-zzzzz99999");
        let defect = policy_defect(&document, TYPE_ARN, None);
        assert!(
            defect.is_none(),
            "case \"no organization recorded\": expected the value clause unread, got {defect:?}"
        );
        let refused = policy_defect(&document, "arn:aws:cloudformation:us-east-1:000000000000:type/resource/Other-Sample-Resource", None);
        assert!(
            refused.is_some_and(|message| message.contains("Resource must be the unversioned ARN")),
            "case \"no organization recorded\": expected the resource clause still read"
        );
    }
}
