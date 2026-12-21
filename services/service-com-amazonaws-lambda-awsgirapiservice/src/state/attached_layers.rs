// SPDX-License-Identifier: CC0-1.0

//! The LAYER VERSIONS a request attaches to a function: the condition key IAM decides them by,
//! and the read grant the caller has to hold on each of them.
//!
//! A layer version is a package of someone else's bytes that Lambda unpacks into the execution
//! environment the function's own code then runs in, so naming one in `Layers` — "a list of
//! function layers to add to the function's execution environment. Specify each layer by its
//! ARN, including the version" (`CreateFunction$Layers`,
//! `UpdateFunctionConfigurationRequest$Layers`, `smithy_query(query="operation",
//! operation="CreateFunction,UpdateFunctionConfiguration")`) — is a READ of that layer version.
//! That is why AWS decides such a call on two things at once, and both of them live here:
//!
//! 1. **the read of every layer version named.** The caller has to hold the layer-read action
//!    ([`super::layer_authorization::GET_LAYER_VERSION_ACTION`]) on each layer version the
//!    request names, judged one at a time against that version's own ARN
//!    ([`authorize_attached_layers`]) — so a principal allowed to deploy functions can still
//!    only mount the layers its policies let it read, and a call naming one it may not read is
//!    refused before anything is created or replaced. Without it a function is a way to read
//!    any layer version of the account, whatever the policies say.
//! 2. **the condition key the attachment publishes.** Which layers a function may mount is a
//!    control a policy writer binds at the IAM layer, so the grant of the operation itself can
//!    be narrowed to approved layer versions; for that to hold, the versions the request names
//!    have to reach the decision ([`attached_layer_conditions`]). Without it the clause names a
//!    key the request publishes nothing for, the statement cannot be decided, and a grant
//!    written over it allows nothing at all.
//!
//! The key is named after this service's IAM prefix and the value it carries
//! ([`super::invoke_authorization::ACTION_PREFIX`]), the way every service-specific condition
//! key is: `lambda:Layer`, holding the layer version ARNs the request named. It is
//! MULTI-VALUED, because the member is a list: the context carries one pair per version named,
//! which is how IAM's set qualifiers (`ForAllValues:` / `ForAnyValue:`) decide a clause over all
//! or any of them.
//!
//! The key is PUBLISHED on every call that binds the list, whether or not this request named a
//! layer ([`LAYER_CONDITION_KEYS`]): mounting no layer is a fact about such a request — the
//! member is optional and this one omitted it — rather than a key this emulator does not model,
//! and that is what lets a statement conditioned on the key decide a call that attaches nothing
//! (IAM's `Null` guard, and its empty-set reading of `ForAllValues:`) instead of leaving the
//! clause undecidable.
//!
//! The versions read are the DISTINCT ones the list names, bounded by the quota a function's
//! layer list is held to ([`super::MAX_FUNCTION_LAYERS`]), exactly as the attachment itself
//! reads them ([`super::resolve_function_layers`]), so what one request publishes and how many
//! decisions it costs do not follow the length of the list it arrived with.
//!
//! WHERE IT IS TAKEN: at this service's front door, beside the identity decision of the
//! operation itself ([`crate::service::control_plane_authorization`]), so a refused call locks
//! nothing, changes nothing and reads nothing back.

use ::service_common::iam_authorization as iam;

use super::layer_authorization::GET_LAYER_VERSION_ACTION;
use crate::scaffolded::AccessDeniedException;

/// The condition key a call that attaches LAYER VERSIONS publishes a value for: the ARN of each
/// layer version the request names, as its own member spells it.
pub const LAYER_CONDITION_KEY: &str = "lambda:Layer";

/// The condition keys such a call MODELS — every key it would carry values for, named whether
/// or not this request attached a layer, so a statement written over the key is decided on the
/// absence of values as well as on the values themselves (see the module docs).
pub const LAYER_CONDITION_KEYS: &[&str] = &[LAYER_CONDITION_KEY];

/// The layer versions a request's `Layers` list names, as the decisions below read them: the
/// DISTINCT entries in the order the list carried them, bounded by the quota a function's layer
/// list is held to (see the module docs).
///
/// A pure function of what the request named: nothing is resolved and nothing is read out of
/// any store, so it answers the same whether or not those versions exist here.
#[must_use]
pub fn attached_layer_versions(layers: &[String]) -> Vec<String> {
    let mut distinct: Vec<String> = Vec::new();
    for named in layers.iter().filter(|named| !named.is_empty()) {
        if distinct.len() == super::MAX_FUNCTION_LAYERS {
            break;
        }
        if !distinct.iter().any(|held| held == named) {
            distinct.push(named.clone());
        }
    }
    distinct
}

/// The condition context a call attaching the layer versions `layers` publishes: one pair under
/// [`LAYER_CONDITION_KEY`] per version it names, and nothing at all for a request that attaches
/// none — the absence itself, which [`LAYER_CONDITION_KEYS`] is what makes decidable.
#[must_use]
pub fn attached_layer_conditions(layers: &[String]) -> Vec<(String, String)> {
    attached_layer_versions(layers)
        .into_iter()
        .map(|arn| (LAYER_CONDITION_KEY.to_string(), arn))
        .collect()
}

/// Whether the caller may READ every layer version `layers` names.
///
/// Each version is judged on its own, under the layer-read action and against that version's own
/// ARN as the request spelled it, through the one identity decision this service takes
/// ([`super::caller_authorization::authorize_caller`]) — so the refusal names the action and the
/// layer version the caller may not read, and every caller that decision does not bound is
/// served here too.
///
/// An entry that is no layer version ARN at all names no resource to be judged about, and is
/// left to the reading of the member that refuses it as the malformed value it is
/// ([`super::resolve_function_layers`]).
///
/// `Ok(())` for a request whose every named version the caller may read; the 403 refusal
/// otherwise. Taken BEFORE this service's store is locked and before anything is resolved, so a
/// refused call changes nothing.
pub fn authorize_attached_layers<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    layers: &[String],
) -> Result<(), AccessDeniedException> {
    for arn in attached_layer_versions(layers) {
        if super::parse_layer_version_arn(&arn).is_none() {
            continue;
        }
        super::caller_authorization::authorize_caller(
            engine,
            ctx,
            GET_LAYER_VERSION_ACTION,
            &arn,
            &[],
            &[],
        )?;
    }
    Ok(())
}

/// The sentence a caller that may not read one of the layer versions it named is refused with:
/// the one wording every identity decision in this tree carries
/// ([`iam::not_authorized_by_identity_policy`]), naming the layer-read action and that version.
///
/// Stated here so the gate's test and the decision above read the same sentence.
#[must_use]
pub fn unreadable_layer_message(principal: &str, layer_version_arn: &str) -> String {
    iam::not_authorized_by_identity_policy(
        principal,
        GET_LAYER_VERSION_ACTION,
        layer_version_arn,
        &iam::no_identity_policy_allows(GET_LAYER_VERSION_ACTION),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The ARNs a case names, as the owned strings a request's member hands over.
    fn named(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_string()).collect()
    }

    /// One layer version ARN of this account, as the model's `LayerVersionArn` pattern spells
    /// one.
    fn layer(name: &str, version: i64) -> String {
        format!("arn:aws:lambda:us-west-2:000000000000:layer:{name}:{version}")
    }

    /// RULE: the context carries one pair per layer version the request names, and no entry at
    /// all for a request that names none — the key itself being modelled either way.
    ///
    /// The rows differ along what the rule generalises over: how many versions travel (several,
    /// one, none), whether the list repeats one, whether an entry is a layer Lambda itself
    /// provides, and whether the list overruns the quota a function's layers are held to.
    #[test]
    fn the_context_carries_one_pair_per_layer_version_the_request_names() {
        let over_quota: Vec<String> = (1..=super::super::MAX_FUNCTION_LAYERS + 2)
            .map(|index| layer(&format!("over-{index}"), 1))
            .collect();
        // (case, the entries the request carried, the values published for the key)
        let rows: Vec<(&str, Vec<String>, Vec<String>)> = vec![
            (
                "one version of this account",
                named(&[&layer("shared", 1)]),
                named(&[&layer("shared", 1)]),
            ),
            (
                "two versions, each published once in the order named",
                named(&[&layer("shared", 2), &layer("other", 7)]),
                named(&[&layer("shared", 2), &layer("other", 7)]),
            ),
            (
                "one version named twice, published once",
                named(&[&layer("shared", 1), &layer("shared", 1)]),
                named(&[&layer("shared", 1)]),
            ),
            (
                "a layer Lambda itself provides, which belongs to no account",
                named(&["arn:aws:lambda:::awslayer:AWSLambdaInsightsExtension"]),
                named(&["arn:aws:lambda:::awslayer:AWSLambdaInsightsExtension"]),
            ),
            ("no layer at all", Vec::new(), Vec::new()),
            (
                "more versions than a function may reference, bounded by that quota",
                over_quota.clone(),
                over_quota[..super::super::MAX_FUNCTION_LAYERS].to_vec(),
            ),
        ];

        for (case, carried, expected) in rows {
            let published = attached_layer_conditions(&carried);
            let expected: Vec<(String, String)> = expected
                .into_iter()
                .map(|value| (LAYER_CONDITION_KEY.to_string(), value))
                .collect();
            assert_eq!(
                published, expected,
                "case {case:?}: expected the context {expected:?}, got {published:?}"
            );
            for (key, _) in &published {
                assert!(
                    LAYER_CONDITION_KEYS.contains(&key.as_str()),
                    "case {case:?}: {key:?} must be one of the keys the call models, got \
                     {LAYER_CONDITION_KEYS:?}"
                );
            }
        }
    }

    /// The key the call models is published whether or not a value travels, and it is named
    /// after this service's IAM prefix.
    #[test]
    fn the_key_is_modelled_and_named_under_this_services_prefix() {
        let prefix = format!("{}:", super::super::invoke_authorization::ACTION_PREFIX);
        assert!(
            LAYER_CONDITION_KEY.starts_with(&prefix),
            "a service-specific condition key is named under {prefix:?}, got \
             {LAYER_CONDITION_KEY:?}"
        );
        assert!(
            LAYER_CONDITION_KEYS.contains(&LAYER_CONDITION_KEY),
            "the key must be modelled whether or not a value travels, got \
             {LAYER_CONDITION_KEYS:?}"
        );
    }

    /// RULE: the refusal a caller that may not read a named layer version gets names the
    /// layer-read action and that version's own ARN.
    #[test]
    fn the_refusal_names_the_read_action_and_the_layer_version() {
        let principal = "arn:aws:sts::000000000000:assumed-role/deployer/session";
        for version in [1, 2, 11] {
            let arn = layer("held", version);
            let message = unreadable_layer_message(principal, &arn);
            assert_eq!(
                message,
                format!(
                    "User: {principal} is not authorized to perform: \
                     {GET_LAYER_VERSION_ACTION} on resource: {arn} because no identity-based \
                     policy allows the {GET_LAYER_VERSION_ACTION} action"
                ),
                "case {arn:?}: expected IAM's default-deny sentence, got {message:?}"
            );
        }
    }
}
