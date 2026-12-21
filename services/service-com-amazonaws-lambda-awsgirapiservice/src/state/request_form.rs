// SPDX-License-Identifier: CC0-1.0

//! The FORM a request has to have BEFORE anything is looked up: a `FunctionName` that names
//! the function ITSELF where that is all the operation addresses, and a `Marker` this
//! service issued.
//!
//! Lambda reads such a request as a REQUEST first and as a resource second: the value is
//! judged against what the operation admits, and only a request that passes reaches the
//! store. So the answer to a malformed identifier is the same whether or not the resource
//! exists — which is the whole difference a caller acts on, because a 404 says "create it
//! first" while this 400 says "stop sending this value". A request that DOES pass and finds
//! nothing is answered for the resource it resolved, which is what
//! [`reserved_concurrency_not_found_message`] words for the operations whose subject is a
//! function's reserved concurrency.
//!
//! Two clauses live here rather than once per handler, because each is the SERVICE's and not
//! one operation's:
//!
//! 1. an operation whose subject is the FUNCTION — the aliases it holds, the versions it
//!    holds, the reserved concurrency of the whole function, the asynchronous-invocation
//!    configurations it holds — addresses no version and no alias, so it takes no qualifier
//!    at all and a `FunctionName` carrying one names nothing it could act on
//!    ([`names_a_qualifier`]). The refusal is the modelled `InvalidParameterValueException`
//!    (400), with the fixed sentence that operation words for it — fixed, because the only
//!    thing wrong is that a qualifier is there at all;
//! 2. a `Marker` is "the pagination token that's returned by a previous request", so a value
//!    no page of a listing ever handed back names no place to continue from, and the listing
//!    refuses it with the sentence THAT listing words for it. Which sentence, and whether it
//!    quotes the value the request carried, is a property of the listing and is RECORDED per
//!    operation rather than derived — so this module holds one constant or one builder per
//!    recorded sentence ([`INVALID_MARKER_MESSAGE`], [`INVALID_PAGINATION_KEY_MESSAGE`],
//!    [`INVALID_DURABLE_MARKER_MESSAGE`], [`invalid_marker_value_message`] and
//!    [`marker_value_not_valid_message`]), and a listing names the one recorded for it rather
//!    than a default.
//!
//! Every sentence here is RECORDED behaviour, from corpus `simparity-wire-aws-v1` and corpus
//! `simparity-behavioral-aws-v1`; each constant names the fixture or trace it was recorded
//! from.

/// Whether `function_name` carries a QUALIFIER — a published version or an alias — as well
/// as the name of a function.
///
/// The model's `NamespacedFunctionName` pattern admits a trailing `:<qualifier>` on every
/// documented form of the member (`smithy_query(query="shape",
/// shape="NamespacedFunctionName")`), so the pattern the request walk checks cannot be what
/// refuses one: the rule is the OPERATION's, and this is the reading of the value it applies.
///
/// The unpublished version is not a qualifier in this sense: `$LATEST` is the function's own
/// current configuration, which is what an unqualified name already addresses, so a name
/// carrying it addresses exactly what the bare name does. An operation that refuses a
/// qualifier of ANY kind reads [`carries_a_qualifier`] instead.
///
/// A value in none of the documented forms names no function at all, which is a different
/// refusal (`super::resolve_function` states it), so it is not reported as qualified here.
#[must_use]
pub fn names_a_qualifier(function_name: &str) -> bool {
    super::parse_function_reference(function_name).is_some_and(|reference| {
        reference
            .qualifier
            .as_deref()
            .is_some_and(|qualifier| qualifier != super::VERSION_LATEST)
    })
}

/// Whether `function_name` carries a qualifier of ANY kind — a published version, an alias,
/// or the unpublished version — past the name of a function.
///
/// The wider reading of the same member [`names_a_qualifier`] makes: an operation whose
/// subject is the function ITSELF asks for "either a function name or an unqualified function
/// ARN" ([`FUNCTION_ONLY_OPERATION_MESSAGE`]), so what is wrong there is that the identifier
/// carries a qualifier at all — the unpublished version included, which such an operation
/// refuses exactly as it refuses a version number or an alias (corpus `simparity-wire-aws-v1`,
/// fixtures `function-code-signing-config-attach-rejections` step `task#6`,
/// `function-code-signing-config-detach-rejections` step `task#7` and
/// `function-event-invoke-config-list-rejections` step `task#7`, each a `:$LATEST`-qualified
/// name answered `400 InvalidParameterValueException`).
///
/// A value in none of the documented forms names no function at all, which is a different
/// refusal (`super::resolve_function` states it), so it is not reported as qualified here.
#[must_use]
pub fn carries_a_qualifier(function_name: &str) -> bool {
    super::parse_function_reference(function_name)
        .is_some_and(|reference| reference.qualifier.is_some())
}

/// The ALIAS a `FunctionName`/`Qualifier` pair names, or `None` where what it names is a
/// VERSION — a published version number, the unpublished version or its published reading —
/// or no qualifier at all.
///
/// An alias shares the qualifier namespace with the published version numbers, and
/// [`super::is_alias_name`] is the one reading of a qualifier that keeps the two apart. Which
/// of the two a request names is therefore a fact about the REQUEST, settled before anything
/// is looked up — exactly as `DeleteFunction` settles the same question for the version it
/// deletes ([`super::ALIAS_DELETION_UNSUPPORTED_MESSAGE`]) — so an operation that serves a
/// version and not an alias refuses one whether or not the alias exists.
#[must_use]
pub fn named_alias(function_name: &str, qualifier: Option<&str>) -> Option<String> {
    super::named_qualifier(function_name, qualifier).filter(|named| super::is_alias_name(named))
}

/// What an operation whose subject is ONE VERSION of a function refuses an ALIAS qualifier
/// with: the fixed text around the caller's own fully qualified function reference — the
/// function ARN this endpoint resolves the name to, carrying the alias the request named — and
/// `None` where the pair names no alias, or names a function of another Region (which is
/// refused on the Region instead, `super::foreign_region_function_message`).
///
/// Recorded behaviour: corpus `simparity-wire-aws-v1`, fixture
/// `lambda-get-runtime-management-config-qualifier-and-absent-function`, step `task#8`, where
/// a runtime management configuration read at an alias is answered
/// `400 InvalidParameterValueException` with `message` exactly this sentence over the
/// alias-qualified function ARN.
#[must_use]
pub fn alias_qualifier_unsupported_message(
    region: &str,
    function_name: &str,
    qualifier: Option<&str>,
) -> Option<String> {
    let reference = super::parse_function_reference(function_name)?;
    let alias = named_alias(function_name, qualifier)?;
    let arn = super::addressed_arn_of(region, &reference, Some(&alias))?;
    Some(format!(
        "{ALIAS_QUALIFIER_UNSUPPORTED_PREFIX}{arn} is invalid. Aliases are not allowed."
    ))
}

/// The FIXED text [`alias_qualifier_unsupported_message`] opens with, which the caller's own
/// reference follows.
///
/// Stated apart from the sentence for the reason [`INVALID_MARKER_VALUE_PREFIX`] is: a reader
/// that has only the rendered body recognises the refusal by the text it opens with, the one
/// part of it that is not the request's.
pub const ALIAS_QUALIFIER_UNSUPPORTED_PREFIX: &str = "The provided function name ";

/// What an operation that selects a function's DURABLE EXECUTIONS, or the jobs over them, by
/// version refuses an ALIAS qualifier with.
///
/// "Specify a version number or `$LATEST`. [...] You can't specify an alias" (the model's own
/// `Qualifier` documentation for this family, `smithy_query(query="doc",
/// shape="ListDurableExecutionJobsRequest", member="Qualifier")`): an execution is started
/// against a VERSION and is selected by one, and an alias is a pointer to a version rather
/// than a version itself. The sentence carries nothing of the request — what is wrong is only
/// that a qualifier naming an alias is there at all.
///
/// Recorded behaviour: corpus `simparity-wire-aws-v1`, fixture
/// `lambda-durable-executions-list-name-and-qualifier-pattern-edges`, step `task#6`, where
/// `ListDurableExecutionsByFunction` at an alias is answered
/// `400 InvalidParameterValueException` with `message` exactly this.
pub const DURABLE_EXECUTION_ALIAS_QUALIFIER_MESSAGE: &str = "Cannot filter by alias";

/// What `ListAliases` refuses a qualified `FunctionName` with.
///
/// Recorded behaviour: fixture `lambda-listing-qualified-identifier-and-missing-function-errors`,
/// step `task#5`, where a `FunctionName` carrying a qualifier is answered
/// `400 InvalidParameterValueException` with `message` exactly this.
pub const LIST_ALIASES_QUALIFIER_MESSAGE: &str =
    "Should not specify a qualifier in list alias request.";

/// What `ListVersionsByFunction` refuses a qualified `FunctionName` with.
///
/// Recorded behaviour: fixture `lambda-listing-qualified-identifier-and-missing-function-errors`,
/// step `task#8`.
pub const LIST_VERSIONS_QUALIFIER_MESSAGE: &str =
    "Should not specify a version number in list version request.";

/// What `ListFunctionEventInvokeConfigs` refuses a qualified `FunctionName` with.
///
/// The listing is per FUNCTION, so the unpublished version is a qualifier here too and the
/// sentence covers it ([`carries_a_qualifier`]).
///
/// Recorded behaviour: fixture `function-event-invoke-config-qualifier-error-paths`, step
/// `task#6`; and fixture `function-event-invoke-config-list-rejections`, step `task#7`, where
/// a `:$LATEST`-qualified name is answered the same status and sentence.
pub const EVENT_INVOKE_CONFIGS_QUALIFIER_MESSAGE: &str =
    "The function name must not include a version number or alias.";

/// What an operation whose subject is the FUNCTION AS A WHOLE refuses a qualified
/// `FunctionName` with.
///
/// "The number of simultaneous executions to reserve for the function" is a property of the
/// whole function, "including all published versions and the unpublished version"
/// (`PutFunctionConcurrency`), so every operation on it — the read, the write and the
/// removal — addresses the function alone and words this one sentence for a qualifier. The
/// same holds of a function's CODE SIGNING CONFIGURATION: "Changes to the code signing
/// configuration take effect the next time a user tries to deploy a code package to the
/// function" (`PutFunctionCodeSigningConfig`), and a package is deployed to the function
/// rather than to one of its published versions, so the attach, the read and the detach
/// address the function alone and answer this sentence too. What it asks for is "either a
/// function name or an UNQUALIFIED function ARN", so the unpublished version is a qualifier
/// here as well: what is wrong is that the identifier carries one at all, which is why these
/// operations read `FunctionReference::qualifier` directly (or [`carries_a_qualifier`]) rather
/// than through [`names_a_qualifier`].
///
/// Recorded behaviour: fixture `lambda-concurrency-qualified-and-missing-function-errors`,
/// step `task#5`, where `GetFunctionConcurrency` on a qualified function ARN is answered
/// `400 InvalidParameterValueException` with `message` exactly this; and fixtures
/// `function-code-signing-config-attach-rejections` (step `task#6`),
/// `function-code-signing-config-detach-rejections` (step `task#7`) and
/// `lambda-get-function-code-signing-config-function-name-length-bound` (step `task#2`), where
/// the three code-signing operations on a qualified name are answered the same status and
/// sentence.
pub const FUNCTION_ONLY_OPERATION_MESSAGE: &str =
    "This operation is permitted on Lambda functions only. Aliases and versions do not \
     support this operation. Please specify either a function name or an unqualified \
     function ARN.";

/// What an operation on the function's RESERVED CONCURRENCY says it could not FIND: the fixed
/// `Function not found: ` followed by the ARN the request RESOLVED.
///
/// The capacity a reservation sets aside is the capacity an INVOCATION of the function holds,
/// so the resource one of these WRITES addresses is the function AT the version such an
/// invocation runs: the identifier they take carries no qualifier of its own
/// ([`FUNCTION_ONLY_OPERATION_MESSAGE`]), so it resolves to the unpublished version, and the
/// refusal names that fully qualified ARN — the same resource a synchronous invocation of the
/// same name says it could not find ([`super::resolved_invocation_arn`]).
///
/// WHICH spelling of the ARN the sentence carries is RECORDED PER OPERATION rather than
/// derived — as the sentence a listing refuses a marker with is
/// ([`INVALID_PAGINATION_KEY_MESSAGE`]) — so the READ of the reservation words its own
/// ([`reserved_concurrency_read_not_found_message`]).
///
/// `resolution_stated` is what the resolution itself worded, which stands wherever this
/// endpoint resolves no ARN for the reference at all: an ARN of ANOTHER Region names no
/// function here and is refused on the Region rather than on a version
/// ([`super::foreign_region_function_message`]).
///
/// Recorded behaviour: corpus `simparity-behavioral-aws-v1`, trace
/// `iam__lambda__logs.put-concurrency-refused-on-unknown-function-preserves-real-reservation`,
/// where `PutFunctionConcurrency` on an unqualified name no function is held under is answered
/// `404 ResourceNotFoundException` with the `:$LATEST`-qualified ARN after the fixed prefix.
#[must_use]
pub fn reserved_concurrency_not_found_message(
    region: &str,
    reference: &super::FunctionReference,
    resolution_stated: String,
) -> String {
    super::resolved_invocation_arn(region, reference, None)
        .map_or(resolution_stated, |arn| format!("Function not found: {arn}"))
}

/// What a READ of the function's reserved concurrency says it could not FIND: the same fixed
/// `Function not found: ` prefix, followed by the function's OWN ARN — the resource the read
/// addressed, spelled with exactly the qualifier the request named, which for these operations
/// is none at all ([`FUNCTION_ONLY_OPERATION_MESSAGE`], and [`super::addressed_arn_of`] for
/// that spelling).
///
/// `resolution_stated` stands for the same reason it does in
/// [`reserved_concurrency_not_found_message`]: a reference this endpoint resolves no ARN of
/// this Region for is refused on the Region.
///
/// Recorded behaviour: fixture `lambda-concurrency-qualified-and-missing-function-errors`,
/// step `task#6`, where `GetFunctionConcurrency` on an unqualified name no function is held
/// under is answered `404 ResourceNotFoundException` with the UNQUALIFIED function ARN after
/// the fixed prefix.
#[must_use]
pub fn reserved_concurrency_read_not_found_message(
    region: &str,
    reference: &super::FunctionReference,
    resolution_stated: String,
) -> String {
    super::addressed_arn_of(region, reference, None)
        .map_or(resolution_stated, |arn| format!("Function not found: {arn}"))
}

/// What a paginated listing refuses a `Marker` it did not issue with.
///
/// A marker is a position in ONE listing's order, handed out by the page before it, so a
/// value that listing never minted names no place to continue from — whatever it is spelled
/// like. The sentence carries nothing of the request: the value is the caller's own, and what
/// is wrong with it is only that this service did not issue it.
///
/// Recorded behaviour: fixture `list-function-url-configs-error-paths`, step `task#6`, where
/// `ListFunctionUrlConfigs` with an unparseable `Marker` is answered
/// `400 InvalidParameterValueException` with `message` exactly this.
pub const INVALID_MARKER_MESSAGE: &str = "Invalid marker value from user.";

/// What the LAYER listings — `ListLayers` and `ListLayerVersions` — refuse a `Marker` they
/// did not issue with.
///
/// The same CLASS of refusal as [`INVALID_MARKER_MESSAGE`] — a value a listing never
/// handed back names no place to continue from — worded as these listings word it, and
/// carrying nothing of the request for the same reason: the value is the caller's own, and
/// what is wrong with it is only that this service did not issue it.
///
/// Which sentence a listing words it with is RECORDED per operation rather than derived,
/// exactly as the fault class a refusal names is
/// (`crate::service::fault_class::NAMES_NO_CLASS`). Recorded behaviour: corpus
/// `simparity-wire-aws-v1`, fixture
/// `lambda-lls-list-filter-and-paging-parameter-mistakes`, step `task#4`, where `ListLayers`
/// with a `Marker` this service never issued is answered
/// `400 InvalidParameterValueException` with `message` exactly this, and fixture
/// `lambda-list-layer-versions-marker-and-region-refusals`, step `task#5`, where
/// `ListLayerVersions` with such a `Marker` is answered the same status and sentence.
pub const INVALID_PAGINATION_KEY_MESSAGE: &str = "Invalid pagination key.";

/// What the paginated reads of the DURABLE-EXECUTION API date refuse a `Marker` they did not
/// issue with.
///
/// The same CLASS of refusal as [`INVALID_MARKER_MESSAGE`] and
/// [`INVALID_PAGINATION_KEY_MESSAGE`] — a value this page's own listing never handed back
/// names no place to continue from — worded as THAT API date words it, and carrying nothing of
/// the request for the same reason: the value is the caller's own, and what is wrong with it
/// is only that this service did not issue it. Which sentence a listing words it with is
/// RECORDED per operation rather than derived, exactly as the fault class a refusal names is.
///
/// Recorded behaviour: corpus `simparity-behavioral-aws-v1`, traces
/// `lambda.durable-history-marker-not-issued-rejected` and
/// `lambda.durable-history-unissued-marker-rejected`, where a durable-execution history read
/// carrying a `Marker` this service never issued is answered `400
/// InvalidParameterValueException` with `message` exactly this.
pub const INVALID_DURABLE_MARKER_MESSAGE: &str = "Invalid Marker";

/// What `ListFunctions`, `ListCodeSigningConfigs` and `ListFunctionsByCodeSigningConfig`
/// refuse a `Marker` they did not issue with.
///
/// The same CLASS of refusal as [`INVALID_MARKER_MESSAGE`] and
/// [`INVALID_PAGINATION_KEY_MESSAGE`] — a value this listing never handed back names no place
/// to continue from — worded as THESE listings word it, which is the one of the three that
/// QUOTES the value: the token the request carried, exactly as it was sent, after the fixed
/// text. Which sentence a listing words it with is recorded per operation rather than derived,
/// and so is whether that sentence quotes the value.
///
/// Recorded behaviour: corpus `simparity-behavioral-aws-v1`, traces
/// `lambda.list-functions-unissued-marker-rejected` and
/// `lambda.code-signing-config-listing-unissued-marker-rejected`, where `ListFunctions` and
/// `ListCodeSigningConfigs` with a `Marker` this service never issued are answered
/// `400 InvalidParameterValueException` with `message` exactly this; and corpus
/// `simparity-wire-aws-v1`, fixture
/// `list-functions-by-code-signing-config-bounds-marker-and-missing-config`, step `task#6`,
/// where `ListFunctionsByCodeSigningConfig` with such a `Marker` is answered the same
/// status and sentence.
#[must_use]
pub fn invalid_marker_value_message(marker: &str) -> String {
    format!("{INVALID_MARKER_VALUE_PREFIX}{marker}")
}

/// The FIXED text of [`invalid_marker_value_message`], which the caller's own value follows.
///
/// Stated apart from the sentence because a reader that has only the rendered body — the
/// renderer that names the class of a fault on it
/// ([`crate::service::fault_class`]) — recognises the refusal by the text it opens with,
/// the one part of it that is not the request's.
pub const INVALID_MARKER_VALUE_PREFIX: &str = "Invalid marker value: ";

/// What the CAPACITY-PROVIDER function-version listing refuses a `Marker` it did not issue
/// with.
///
/// The same CLASS of refusal as [`INVALID_MARKER_MESSAGE`] and
/// [`INVALID_PAGINATION_KEY_MESSAGE`] — a value this listing never handed back names no place
/// to continue from — worded as THIS listing words it, and quoting the token the request
/// carried, exactly as it was sent, inside the sentence. Which sentence a listing words it
/// with, and whether that sentence quotes the value, is RECORDED per operation rather than
/// derived, exactly as the fault class a refusal names is.
///
/// Recorded behaviour: corpus `simparity-behavioral-aws-v1`, check
/// `lambda.list-function-versions-by-capacity-provider-invalid-parameter-rejected`, where
/// `ListFunctionVersionsByCapacityProvider` carrying a `Marker` this service never issued is
/// answered `400 InvalidParameterValueException` with `message` exactly this.
///
/// What it quotes is held to the ceiling one clause of this service carries
/// (`crate::service::LARGEST_QUOTED_VALUE_BYTES`, through the shared
/// `service_common::validation::quoted_echo_up_to`), so a sentence a HANDLER words cannot
/// carry more of one request than a clause the validating walk words.
#[must_use]
pub fn marker_value_not_valid_message(marker: &str) -> String {
    format!(
        "The marker value isn't valid: {}. Specify a valid marker value and try again.",
        ::service_common::validation::quoted_echo_up_to(
            marker,
            crate::service::LARGEST_QUOTED_VALUE_BYTES
        )
    )
}

/// What an operation that RESOLVES the function version its request names says it could not
/// FIND: the fixed `Function not found: ` followed by the function's own ARN spelled AT that
/// version.
///
/// Such an operation — the create and the update of an alias both name the version the alias
/// is to invoke — resolves that version before it acts, so the resource it could not resolve
/// is the function AT the version the request named, and the sentence names THAT however the
/// resolution failed: whether the function holds no such version
/// ([`super::FunctionRecord::versioned_arn`]) or this store holds no such function at all.
/// One spelling for both, because a function that is not there has the requested version no
/// more than one that is there without it.
///
/// `version` is the version the request named, spelled into the ARN exactly as the request
/// spelled it — the unpublished version's own label included, which such a refusal states
/// rather than collapsing to the unqualified ARN, as every other refusal naming the version a
/// call RESOLVED does ([`super::resolved_invocation_arn`], whose synchronous invocation names
/// `:$LATEST` for a call that named no qualifier at all). `None` is a request that named no
/// version, which resolves the function itself and so carries no qualifier in the sentence.
///
/// Recorded behaviour: corpus `simparity-wire-aws-v1`, fixture
/// `create-alias-function-name-length-bound-at-140`, step `task#5`, where `CreateAlias` on a
/// function nobody created is answered `404 ResourceNotFoundException` with the
/// `:$LATEST`-qualified ARN after the fixed prefix; and corpus `simparity-behavioral-aws-v1`,
/// trace
/// `iam__lambda.cfnuf-unqualified-delete-function-ignores-the-alias-and-removes-versions-and-aliases`,
/// where `UpdateAlias` naming a published version of a function that has been deleted is
/// answered the same status with the `:<FunctionVersion>`-qualified ARN — the same ARN
/// `GetFunction` names for that version of the same deleted function.
#[must_use]
pub fn function_version_not_found_message(
    region: &str,
    name: &str,
    version: Option<&str>,
) -> String {
    let arn = super::function_arn(region, name);
    let arn = match version {
        Some(version) => format!("{arn}:{version}"),
        None => arn,
    };
    format!("Function not found: {arn}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A `FunctionName` carries a qualifier only when it names a version or an alias past
    /// the function's own name — one row per documented form of the member, qualified and
    /// not, plus the unpublished version (which is what the bare name already addresses) and
    /// the values that name no function at all.
    #[test]
    fn a_qualifier_is_recognised_in_every_documented_form_of_the_member() {
        // (case, the value a client sent, whether it names a version or an alias)
        let rows: [(&str, &str, bool); 14] = [
            ("a bare name", "my-function", false),
            ("a bare name with the unpublished qualifier", "my-function:$LATEST", false),
            ("a bare name with a version", "my-function:1", true),
            ("a bare name with an alias", "my-function:prod", true),
            ("a bare name with the latest published version", "my-function:$LATEST.PUBLISHED", true),
            ("the resource-type prefix form", "function:my-function", false),
            ("the resource-type prefix form with a version", "function:my-function:7", true),
            ("a partial ARN", "123456789012:function:my-function", false),
            ("a partial ARN with an alias", "123456789012:function:my-function:live", true),
            (
                "a function ARN",
                "arn:aws:lambda:us-west-2:123456789012:function:my-function",
                false,
            ),
            (
                "a function ARN with a version",
                "arn:aws:lambda:us-west-2:123456789012:function:my-function:3",
                true,
            ),
            (
                "a function ARN with an alias",
                "arn:aws:lambda:us-west-2:123456789012:function:my-function:blue",
                true,
            ),
            // Values in none of the documented forms: the identifier names no function, so
            // it is not a qualified one.
            ("two qualifiers", "my-function:1:2", false),
            ("an empty qualifier", "my-function:", false),
        ];
        for (case, value, expected) in rows {
            let actual = names_a_qualifier(value);
            assert_eq!(
                actual, expected,
                "case {case:?} ({value:?}): expected names_a_qualifier {expected}, got {actual}"
            );
        }
    }

    /// A `FunctionName` carries a qualifier of ANY kind — the unpublished version included —
    /// in every documented form of the member, and a value in none of those forms carries
    /// none: one row per form, qualified by each kind of qualifier and unqualified.
    #[test]
    fn any_qualifier_is_recognised_in_every_documented_form_of_the_member() {
        // (case, the value a client sent, whether it carries a qualifier at all)
        let rows: [(&str, &str, bool); 13] = [
            ("a bare name", "my-function", false),
            ("a bare name with the unpublished version", "my-function:$LATEST", true),
            (
                "a bare name with the latest published version",
                "my-function:$LATEST.PUBLISHED",
                true,
            ),
            ("a bare name with a version", "my-function:1", true),
            ("a bare name with an alias", "my-function:prod", true),
            ("the resource-type prefix form", "function:my-function", false),
            (
                "the resource-type prefix form with the unpublished version",
                "function:my-function:$LATEST",
                true,
            ),
            ("a partial ARN", "123456789012:function:my-function", false),
            (
                "a partial ARN with the unpublished version",
                "123456789012:function:my-function:$LATEST",
                true,
            ),
            (
                "a function ARN",
                "arn:aws:lambda:us-west-2:123456789012:function:my-function",
                false,
            ),
            (
                "a function ARN with the unpublished version",
                "arn:aws:lambda:us-west-2:123456789012:function:my-function:$LATEST",
                true,
            ),
            // Values in none of the documented forms name no function, so they carry no
            // qualifier either.
            ("two qualifiers", "my-function:1:2", false),
            ("an empty qualifier", "my-function:", false),
        ];
        for (case, value, expected) in rows {
            let actual = carries_a_qualifier(value);
            assert_eq!(
                actual, expected,
                "case {case:?} ({value:?}): expected carries_a_qualifier {expected}, got {actual}"
            );
        }
    }

    /// What a `FunctionName`/`Qualifier` pair names is an ALIAS only when the qualifier is
    /// outside the version namespace: one row per kind of qualifier, named by the parameter
    /// and by the name itself, plus the pair that names none at all.
    #[test]
    fn an_alias_qualifier_is_told_apart_from_every_version_qualifier() {
        // (case, the FunctionName, the Qualifier parameter, the alias it names)
        let rows: [(&str, &str, Option<&str>, Option<&str>); 10] = [
            ("no qualifier at all", "my-function", None, None),
            ("the unpublished version", "my-function", Some("$LATEST"), None),
            (
                "the latest published version",
                "my-function",
                Some("$LATEST.PUBLISHED"),
                None,
            ),
            ("the first published version", "my-function", Some("1"), None),
            (
                "a version number wider than 64 bits",
                "my-function",
                Some("999999999999999999999999999999"),
                None,
            ),
            ("an alias in the parameter", "my-function", Some("live"), Some("live")),
            (
                "an alias in the name",
                "my-function:blue",
                None,
                Some("blue"),
            ),
            (
                "an alias in a qualified function ARN",
                "arn:aws:lambda:us-west-2:123456789012:function:my-function:green",
                None,
                Some("green"),
            ),
            (
                "an alias name made of the characters the member admits",
                "my-function",
                Some("Edge-2_release"),
                Some("Edge-2_release"),
            ),
            (
                "a version in the name with an alias in the parameter",
                "my-function:1",
                Some("live"),
                Some("live"),
            ),
        ];
        for (case, function_name, qualifier, expected) in rows {
            let actual = named_alias(function_name, qualifier);
            assert_eq!(
                actual.as_deref(),
                expected,
                "case {case:?} ({function_name:?}, {qualifier:?}): expected the alias \
                 {expected:?}, got {actual:?}"
            );
        }
    }

    /// The refusal an operation serving ONE VERSION gives an alias qualifier names the
    /// function ARN this endpoint resolves the request to, carrying the alias: one row per way
    /// the pair can name that alias, plus the pairs that name a version (no refusal) and the
    /// ARN of another Region (refused on the Region instead).
    #[test]
    fn the_alias_refusal_names_the_reference_the_request_addressed() {
        let region = "eu-west-1";
        let arn = super::super::function_arn(region, "ledger");
        // (case, the FunctionName, the Qualifier parameter, the sentence expected)
        let rows: [(&str, String, Option<&str>, Option<String>); 6] = [
            (
                "an alias in the parameter",
                "ledger".to_string(),
                Some("live"),
                Some(format!(
                    "The provided function name {arn}:live is invalid. Aliases are not allowed."
                )),
            ),
            (
                "an alias in the name",
                "ledger:blue".to_string(),
                None,
                Some(format!(
                    "The provided function name {arn}:blue is invalid. Aliases are not allowed."
                )),
            ),
            (
                "an alias on a partial ARN",
                "123456789012:function:ledger:green".to_string(),
                None,
                Some(format!(
                    "The provided function name {arn}:green is invalid. Aliases are not allowed."
                )),
            ),
            (
                "a published version names no alias",
                "ledger".to_string(),
                Some("1"),
                None,
            ),
            (
                "the unpublished version names no alias",
                "ledger:$LATEST".to_string(),
                None,
                None,
            ),
            (
                "an alias on an ARN of another Region",
                "arn:aws:lambda:us-west-2:123456789012:function:ledger:live".to_string(),
                None,
                None,
            ),
        ];
        for (case, function_name, qualifier, expected) in rows {
            let actual = alias_qualifier_unsupported_message(region, &function_name, qualifier);
            assert_eq!(
                actual, expected,
                "case {case:?} ({function_name:?}, {qualifier:?}): expected {expected:?}, got \
                 {actual:?}"
            );
        }
    }

    /// The sentence an operation that resolved a version states names the function's ARN at
    /// exactly the version the request named — the unpublished version's own label included —
    /// and the unqualified ARN for a request that named none.
    #[test]
    fn a_resolved_version_is_named_in_the_arn_the_sentence_carries() {
        let region = "eu-west-1";
        // (case, the version the request named, the suffix the ARN carries)
        let rows: [(&str, Option<&str>, &str); 5] = [
            ("no version named", None, ""),
            (
                "the unpublished version",
                Some(crate::state::VERSION_LATEST),
                ":$LATEST",
            ),
            ("the first published version", Some("1"), ":1"),
            ("a far published version", Some("4096"), ":4096"),
            (
                "a version number wider than 64 bits",
                Some("999999999999999999999999999999"),
                ":999999999999999999999999999999",
            ),
        ];
        for (case, version, suffix) in rows {
            let expected = format!(
                "Function not found: {}{suffix}",
                crate::state::function_arn(region, "ledger")
            );
            let actual = function_version_not_found_message(region, "ledger", version);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
