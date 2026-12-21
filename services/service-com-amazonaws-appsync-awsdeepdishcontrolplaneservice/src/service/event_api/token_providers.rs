// SPDX-License-Identifier: CC0-1.0

//! The authorization providers of an EVENT API that are decided from the TOKEN a call
//! presents: `AMAZON_COGNITO_USER_POOLS` and `OPENID_CONNECT`.
//!
//! An Event API sets its providers up in `EventConfig$authProviders`, each an `AuthProvider`
//! whose `AMAZON_COGNITO_USER_POOLS` entry carries a `CognitoConfig` — `userPoolId` in
//! `awsRegion`, with `appIdClientRegex` — and whose `OPENID_CONNECT` entry carries an
//! `OpenIDConnectConfig` (`smithy_query(query="shape", shape="AuthProvider,CognitoConfig")`).
//! Those are the pools and the issuers the API accepts tokens OF, so for a call whose
//! authorization modes include one of those providers the presented token is judged against
//! them: a token of any other pool or issuer authorizes nobody, and a token of one of them is
//! WHO the call speaks for.
//!
//! The rule and the checks are the same ones a GraphQL API's call is decided by — the token is
//! a compact JWS, its `iss` names a provider this API configured, its signature checks out
//! against the key set that provider publishes, it is inside its own validity window, and the
//! app client it names satisfies the expression the configuration states — so this module
//! states WHICH providers an Event API configured for the call and hands them to the one
//! reading of that rule ([`user_pool::decided_over`], [`open_id_connect::decided_over`]).
//! Nothing of the decision is written again here.
//!
//! What an admitted token CLAIMS is what a channel namespace's handler reads as `ctx.identity`:
//! its whole claim set, the subject it names, the user's own name and the groups it claims. So
//! a handler that gates a publish by the publisher's groups, stamps an event with its author or
//! routes a subscribe to one user's own channel reads the caller off the very token the call
//! presented.
//!
//! The THIRD token provider (`AWS_LAMBDA`) is not decided here: its decision is an INVOCATION of
//! the function the API named ([`super::authorizer`]), which no reading of the presented value
//! can make. A value one of these two providers placed is never handed to it — the three read
//! the same field, and the provider that ISSUED the material is the one that decides it.

use ::std::time::SystemTime;

use ::serde_json::Value as Json;

use super::{PlaneCall, PlaneContext, PresentedAuth};
use crate::service::graphql_api::{open_id_connect, user_pool};

/// The `AuthProvider$authType` values this module decides for.
pub const USER_POOL_AUTH_TYPE: &str = user_pool::USER_POOL_AUTH_TYPE;
pub const OPEN_ID_CONNECT_AUTH_TYPE: &str = open_id_connect::OPEN_ID_CONNECT_AUTH_TYPE;

/// What these providers decided about one call.
#[derive(Debug, Clone)]
pub enum Decided {
    /// Neither provider decides this call: the API set neither up for it, the call presented
    /// nothing in the field they read, or what it presented is another provider's material —
    /// an API key, a signature, or a token for the API's own Lambda authorizer.
    NotApplicable,
    /// The token authorizes nobody, so the call reaches nothing of the API. `reason` is which
    /// check it failed, kept for this emulator's own log and never answered to the caller.
    Refused(user_pool::Refusal),
    /// The call is served, under what the token says about the caller — which is what a channel
    /// namespace's handler reads as `ctx.identity`.
    Admitted {
        /// See [`Decided::Admitted`].
        identity: Json,
    },
}

/// Decide the material `auth` presents under the token providers the API `context` serves set
/// up for `call` on `namespace`, at `now`.
///
/// The providers are asked in the order they claim material — the Cognito user pool provider
/// first, which leaves a value it cannot place to whichever other provider reading the same
/// field the API set up, and the OpenID Connect provider for what is left — exactly as a
/// GraphQL API's own token modes are asked
/// ([`crate::service::graphql_api::token_decision`]).
///
/// An API KEY is the `API_KEY` provider's material and a SIGNATURE is the `AWS_IAM` provider's,
/// so neither is judged here whatever else the API set up.
///
/// LOCK ORDER: this service's own store is read and released before the user-pool service's
/// store is taken, which is the order every reading of a pool's key set in this crate takes.
pub fn decided(
    context: &PlaneContext,
    call: PlaneCall,
    namespace: Option<&str>,
    auth: &PresentedAuth,
    now: SystemTime,
) -> Decided {
    if auth.api_key.is_some() {
        return Decided::NotApplicable;
    }
    let Some(presented) = auth.authorization.as_deref() else {
        return Decided::NotApplicable;
    };
    let could_be = crate::service::presented_material::provider_types_of(presented);
    if !could_be.contains(&USER_POOL_AUTH_TYPE) {
        return Decided::NotApplicable;
    }
    let configured = configured_for(context, call, namespace);
    let engine = &*context.calls.engine;
    match user_pool::decided_over(
        engine,
        &configured.pools,
        configured.defers_from_user_pool(),
        presented,
        // AppSync reports the address a call came from under `sourceIp`; a call on this plane
        // states none this service reads, so the member is left off rather than invented.
        None,
        now,
    ) {
        user_pool::Decided::Refused(refused) => Decided::Refused(refused),
        user_pool::Decided::Admitted(admitted) => Decided::Admitted {
            identity: admitted.identity,
        },
        user_pool::Decided::NotApplicable => {
            match open_id_connect::decided_over(
                engine,
                &configured.issuers,
                configured.defers_from_open_id_connect(),
                presented,
                now,
            ) {
                open_id_connect::Decided::Refused(refused) => Decided::Refused(refused),
                open_id_connect::Decided::Admitted(admitted) => Decided::Admitted {
                    identity: admitted.identity,
                },
                open_id_connect::Decided::NotApplicable => Decided::NotApplicable,
            }
        }
    }
}

/// The token providers one call of an Event API is decided against: the pools and the issuers
/// its configuration names, and whether it also set up the provider whose decision is an
/// invocation.
#[derive(Debug, Default)]
struct ConfiguredProviders {
    /// The user pools the API accepts tokens of for this call.
    pools: Vec<user_pool::ConfiguredPool>,
    /// The OpenID Connect providers it accepts tokens of for this call.
    issuers: Vec<open_id_connect::ConfiguredIssuer>,
    /// Whether this call's modes include the provider that decides a token by INVOKING a
    /// function, which is the other reader of the same field ([`super::authorizer`]).
    authorizer: bool,
}

impl ConfiguredProviders {
    /// Whether a value the user pool provider cannot place is left to another provider reading
    /// the same field rather than refused: the OpenID Connect provider, or the authorizer.
    fn defers_from_user_pool(&self) -> bool {
        !self.issuers.is_empty() || self.authorizer
    }

    /// The same for the OpenID Connect provider.
    fn defers_from_open_id_connect(&self) -> bool {
        !self.pools.is_empty() || self.authorizer
    }
}

/// What the API `context` serves configured for `call` on `namespace`.
///
/// A provider decides a call only where the API set it up FOR THAT CALL — the authorization
/// modes `EventConfig` declares for connecting, publishing or subscribing, with the channel
/// namespace's own override where it carries one ([`super::authorized_modes`]) — and only where
/// `authProviders` carries that provider's own configuration: a mode naming a provider the API
/// configured nothing for accepts no token, because there is no pool or issuer to judge one
/// against.
fn configured_for(
    context: &PlaneContext,
    call: PlaneCall,
    namespace: Option<&str>,
) -> ConfiguredProviders {
    let store = context.state.lock();
    let Some(api) = store.event_apis.get(&context.api_id) else {
        return ConfiguredProviders::default();
    };
    let namespace_record = namespace.and_then(|name| api.channel_namespaces.get(name));
    let modes = super::authorized_modes(
        &api.event_config,
        call,
        namespace_record.map(|record| match call {
            PlaneCall::Publish => record.publish_auth_modes.as_slice(),
            _ => record.subscribe_auth_modes.as_slice(),
        }),
    );
    let authorized = |auth_type: &str| modes.iter().any(|mode| mode.auth_type == auth_type);
    let providers = &api.event_config.auth_providers;
    ConfiguredProviders {
        pools: match authorized(USER_POOL_AUTH_TYPE) {
            false => Vec::new(),
            true => providers
                .iter()
                .filter(|provider| provider.auth_type == USER_POOL_AUTH_TYPE)
                .filter_map(|provider| provider.cognito_config.as_ref())
                .map(user_pool::ConfiguredPool::of_cognito_config)
                .filter(|pool| !pool.user_pool_id.is_empty())
                .collect(),
        },
        issuers: match authorized(OPEN_ID_CONNECT_AUTH_TYPE) {
            false => Vec::new(),
            true => providers
                .iter()
                .filter(|provider| provider.auth_type == OPEN_ID_CONNECT_AUTH_TYPE)
                .filter_map(|provider| provider.open_id_connect_config.as_ref())
                .map(open_id_connect::ConfiguredIssuer::of)
                .filter(open_id_connect::ConfiguredIssuer::names_an_issuer)
                .collect(),
        },
        authorizer: authorized(super::authorizer::LAMBDA_AUTH_TYPE),
    }
}
