// SPDX-License-Identifier: CC0-1.0

//! The Amazon Web Services Secrets Manager secret GLUE OWNS for one connection's credentials.
//!
//! A create may state a connection's credentials in either of two ways, and the two are not
//! the same thing:
//!
//! * it NAMES a secret of the caller's own (`AuthenticationConfigurationInput$SecretArn`, "the
//!   secret manager ARN to store credentials in"), which is the caller's resource — Glue reads
//!   it and never writes it, so a create that references one leaves that secret exactly as it
//!   was and deleting the connection leaves it standing;
//! * or it states the credentials INLINE (`BasicAuthenticationCredentials`, or the credential
//!   map whose keys the connector defines), and those credentials cannot live on the
//!   connection: no read of a connection has a member for them. So Glue puts them in a secret
//!   IT owns, and `SecretArn` reports that secret — which is how a client reaches the
//!   credentials it supplied, and the only handle to them that outlives the create.
//!
//! The lifecycle of a secret Glue owns is Glue's:
//!
//! 1. MINT. [`mint_connection_credentials_secret`] calls Secrets Manager's own `CreateSecret`
//!    under the name Glue gives a secret of its own
//!    ([`connection_credentials_secret_name`]), holding the credential document the request
//!    carried ([`credentials_document`]). `GetSecretValue` on the ARN it answers reads those
//!    credentials back and `DescribeSecret` resolves it.
//! 2. RETIRE. Deleting the connection SCHEDULES that secret for deletion
//!    ([`schedule_connection_credentials_secret_deletion`]) — Secrets Manager's own
//!    `DeleteSecret`, which owns a secret's lifecycle, with the recovery window that call
//!    applies by default — so the credentials of a connection nothing can reach any more are
//!    on their way out while the secret is still resolvable for the window AWS gives one.
//!
//! Every call is made as GLUE's own service principal acting for the connection
//! ([`GlueServicePrincipalCall`]): that is what lets the secret be named under the reserved
//! prefix no caller can mint and be reported with Glue as its `OwningService`. A call that
//! cannot be made that way cannot create that secret AT ALL, so it is reported as this
//! emulator failing rather than quietly creating an ordinary secret of the account — or,
//! worse, reporting an ARN nothing holds.
//!
//! Secrets Manager is reached the way the rest of this emulator reaches another service: the
//! AWS SDK driven over the emulator's own in-process transport, through the operation callback
//! ([`smithy_server_runtime::OperationContext::callback`]), so no socket is opened and no
//! request leaves the process.

use super::*;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

/// The prefix every secret GLUE owns is named under: the service's own id and the character
/// AWS reserves for a secret an Amazon Web Services service owns.
///
/// A secret in this form is not a caller's to create — the mark is not one of the characters a
/// secret name may carry — which is what makes the name itself say the secret is the service's.
pub const MANAGED_SECRET_NAME_PREFIX: &str = "glue!";

/// The name of the secret Glue owns for one connection's credentials:
/// `glue!<account>-<connection>-<number>`.
///
/// AWS names a secret of its own under the reserved prefix every such secret carries
/// ([`MANAGED_SECRET_NAME_PREFIX`]), and the rest of the name says which connection's
/// credentials it holds: the account the connection lives in
/// ([`::engine::emulator_account_id`]), the connection's own name, and a number that makes the
/// name unique — so a connection deleted and created again under the same name is given a
/// secret of its own rather than the one still on its way out of the deletion the first one was
/// scheduled for.
///
/// The number is drawn from this process's own sequence of minted secrets
/// ([`MINTED_CREDENTIALS_SECRETS`]), never from anything the request carried, and is not what
/// the secret is addressed by: every later call reads the ARN Secrets Manager allocated, which
/// the connection record stores.
#[must_use]
pub fn connection_credentials_secret_name(connection_name: &str) -> String {
    let ordinal = MINTED_CREDENTIALS_SECRETS.fetch_add(1, Ordering::Relaxed);
    format!(
        "{MANAGED_SECRET_NAME_PREFIX}{account}-{connection_name}-{ordinal}",
        account = ::engine::emulator_account_id()
    )
}

/// How many credentials secrets this process has minted, which is where the number closing a
/// secret's name comes from: the first secret of the process is `1`, so a name never carries a
/// `0` and two secrets of one connection never carry the same number.
static MINTED_CREDENTIALS_SECRETS: AtomicU64 = AtomicU64::new(1);

/// The document the secret of one connection holds: the credentials the request stated inline,
/// keyed as the connector that reaches the source keys them, or `None` for a configuration
/// that states none inline — a connection naming a secret of the caller's own, or one reached
/// with the caller's own identity.
///
/// A credential map is held under the keys the connector defines, exactly as the request
/// addressed them ([`crate::state::unpublished_credential_keys`] is what holds those keys to the
/// ones the connector publishes), and basic credentials under the keys the Data Catalog
/// addresses a connection's stored user name and password by
/// ([`BASIC_CREDENTIAL_USERNAME_KEY`]).
#[must_use]
pub fn credentials_document(
    configuration: &AuthenticationConfigurationInput,
) -> Option<String> {
    let mut held = ::serde_json::Map::new();
    if let Some(credentials) = configuration.basic_authentication_credentials.as_ref() {
        if let Some(username) = credentials.username.as_ref() {
            held.insert(
                BASIC_CREDENTIAL_USERNAME_KEY.to_string(),
                ::serde_json::Value::String(username.clone()),
            );
        }
        if let Some(password) = credentials.password.as_ref() {
            held.insert(
                BASIC_CREDENTIAL_PASSWORD_KEY.to_string(),
                ::serde_json::Value::String(password.clone()),
            );
        }
    }
    if let Some(credentials) = configuration.custom_authentication_credentials.as_ref() {
        for (key, value) in credentials {
            held.insert(key.clone(), ::serde_json::Value::String(value.clone()));
        }
    }
    (!held.is_empty()).then(|| ::serde_json::Value::Object(held).to_string())
}

/// The key the user name of a basic credential is held under in that document: the key the
/// Data Catalog addresses a connection's stored user name by, which is the `USERNAME` value of
/// the modelled `ConnectionPropertyKey` enum
/// ([`crate::ops::types::CONNECTION_PROPERTY_KEY_VALUES`]) — the key space a connection's own
/// configuration is keyed by, and so the one its credentials are held under.
const BASIC_CREDENTIAL_USERNAME_KEY: &str = "USERNAME";

/// See [`BASIC_CREDENTIAL_USERNAME_KEY`]: the password of the same credential, the `PASSWORD`
/// value of that same enum.
const BASIC_CREDENTIAL_PASSWORD_KEY: &str = "PASSWORD";

/// A version id for the secret version this call stakes.
///
/// `ClientRequestToken` becomes the version's id, and "if you generate a raw HTTP request to
/// the Secrets Manager service endpoint, then you must generate a ClientRequestToken and
/// include it in the request" — which is the position this service is in, since it is Glue that
/// creates the secret. The canonically hyphenated v4 UUID that member documents, from the one
/// generator this crate mints an opaque identifier with
/// ([`super::new_generated_identifier`]), so two calls never stake the same version and this
/// crate adds no second path to a uuid generator.
fn fresh_version_token() -> String {
    super::new_generated_identifier()
}

/// Mint the secret holding `document` for the connection `connection_name` names, and answer
/// the ARN Secrets Manager allocated for it — the `SecretArn` the connection reports.
///
/// `Err` carries the sentence to report the failure with. Every failure here is a failure of
/// this EMULATOR to do what the service does — Secrets Manager not mounted beside this
/// service, or a store that would not take the secret — never anything the request carried.
pub async fn mint_connection_credentials_secret<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    connection_name: &str,
    document: &str,
) -> Result<String, String> {
    let connection_arn = connection_arn(region, connection_name);
    let acting = GlueServicePrincipalCall::begin(engine, ctx, &connection_arn)
        .ok_or_else(|| unactable_principal("created", &connection_arn))?;
    let created = acting
        .secrets_manager_client(ctx, region)?
        .create_secret()
        .name(connection_credentials_secret_name(connection_name))
        .client_request_token(fresh_version_token())
        .secret_string(document)
        .send()
        .await
        .map_err(|error| failed_call("created", &error))?;
    created.arn().map(str::to_string).ok_or_else(|| {
        "Amazon Web Services Secrets Manager created the connection credentials secret without \
         an ARN"
            .to_string()
    })
}

/// Put `document` into the secret `secret_arn` names as a new version, for an update that
/// restated a connection's inline credentials.
///
/// The connection keeps the handle it was created with: a client that read `SecretArn` before
/// the update reads the same secret after it, now holding what the update stated.
pub async fn store_connection_credentials<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    connection_name: &str,
    secret_arn: &str,
    document: &str,
) -> Result<(), String> {
    let connection_arn = connection_arn(region, connection_name);
    let acting = GlueServicePrincipalCall::begin(engine, ctx, &connection_arn)
        .ok_or_else(|| unactable_principal("updated", &connection_arn))?;
    acting
        .secrets_manager_client(ctx, region)?
        .put_secret_value()
        .secret_id(secret_arn)
        .client_request_token(fresh_version_token())
        .secret_string(document)
        .send()
        .await
        .map_err(|error| failed_call("updated", &error))?;
    Ok(())
}

/// Schedule the secret `secret_arn` names for deletion, for credentials no connection reports
/// any more: the secret of a connection a delete removed, one an update gave up for a secret of
/// the caller's own, and one minted for a create that was then refused.
///
/// The delete goes through Secrets Manager's own `DeleteSecret`, which owns the secret's
/// lifecycle, made as the service's own principal acting for the connection for the reason the
/// create is: a caller's own `DeleteSecret` on such a secret is refused. It names no recovery
/// window of its own, so the secret is recoverable for exactly as long as that call's own
/// default leaves it.
///
/// Best effort by design: the answer to the caller is already decided — the connection is gone,
/// the update stands, or the refusal that orphaned the secret stands — so a Secrets Manager
/// call that fails here cannot change it. It is recorded and the answer stands.
pub async fn retire_connection_credentials_secret<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    connection_name: &str,
    secret_arn: &str,
) {
    let connection_arn = connection_arn(region, connection_name);
    let scheduled = async {
        let acting = GlueServicePrincipalCall::begin(engine, ctx, &connection_arn)
            .ok_or_else(|| unactable_principal("deleted", &connection_arn))?;
        acting
            .secrets_manager_client(ctx, region)?
            .delete_secret()
            .secret_id(secret_arn)
            .send()
            .await
            .map_err(|error| failed_call("deleted", &error))?;
        Ok::<(), String>(())
    }
    .await;
    if let Err(message) = scheduled {
        ::tracing::debug!(
            secret = secret_arn,
            %message,
            "the credentials secret of a connection no caller can reach any more was not \
             scheduled for deletion"
        );
    }
}

/// The ARN of the connection `connection_name` names, which is the resource every call here is
/// made FOR: the one ARN form this crate mints for a connection
/// ([`super::TaggedResourceKind::Connection`]).
fn connection_arn(region: &str, connection_name: &str) -> String {
    super::TaggedResourceKind::Connection.arn(region, connection_name)
}

/// How long a record of one in-flight call stays readable when nothing has dropped it.
///
/// The guard below is what ENDS a record; this is the floor that bounds one nothing dropped.
/// It is far above the time an in-process call takes (there is no socket and no retry) and far
/// below any human timescale, so a record can neither expire while the serving handler is still
/// deciding the call nor accumulate.
pub const IN_FLIGHT_RECORD_TTL: Duration = Duration::from_secs(60);

/// One call this service is making as its own service principal: the credential it is signed
/// with, and the record that says whose call it is.
///
/// A secret Glue owns is created as the `glue.amazonaws.com` service principal acting for the
/// connection it belongs to, which is what lets it be named under the reserved prefix and
/// report Glue as its `OwningService` — neither of which a caller's own `CreateSecret` can do.
/// WHICH credential the call presents is what says so: one is minted in the emulator's own
/// credential store for the one call, and the principal the call is made as and the resource it
/// is made for are recorded under that credential's access key id
/// ([`::service_common::service_principal_calls`], the one directory in the shared engine both
/// sides read). The service serving the call resolves the record from the access key id the
/// request presents — the one thing about a request a client cannot choose for itself.
///
/// The credential and the record live only as long as the call: this value deletes both when it
/// is dropped, which is every path out of the call, and the record carries a deadline of its own
/// ([`IN_FLIGHT_RECORD_TTL`]) so neither outlives the call it describes even if nothing drops it.
pub struct GlueServicePrincipalCall<'a, Eng: Send + Sync + 'static> {
    engine: &'a Eng,
    credentials: &'a ::emulator_server::CredentialStore,
    /// The access key id of the credential minted for this one call.
    access_key_id: String,
    /// Its secret, which signs this one call and goes nowhere else.
    secret: String,
}

/// Prints the access key id of the credential, never its secret.
impl<Eng: Send + Sync + 'static> std::fmt::Debug for GlueServicePrincipalCall<'_, Eng> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("GlueServicePrincipalCall")
            .field("access_key_id", &self.access_key_id)
            .finish_non_exhaustive()
    }
}

impl<'a, Eng: Send + Sync + 'static> GlueServicePrincipalCall<'a, Eng> {
    /// Begin a call made as Glue's own service principal
    /// ([`super::GLUE_SERVICE_PRINCIPAL`]) on behalf of the resource `source_arn` names.
    ///
    /// `None` when the call cannot be made that way: an engine carrying no directory of such
    /// calls, a resource ARN naming no account (no record could carry the account a reader
    /// matches on), or a directory already holding as many in-flight calls as it records.
    #[must_use]
    pub fn begin(
        engine: &'a Eng,
        ctx: &'a ::smithy_server_runtime::OperationContext<'_>,
        source_arn: &str,
    ) -> Option<Self> {
        let directory = in_flight_calls(engine)?;
        let source_account = ::service_common::arn::parse(source_arn)
            .map(|arn| arn.account.to_string())
            .filter(|account| !account.is_empty())?;
        let minted = ctx
            .credential_store()
            .create(&::emulator_server::aws_credentials::AWS_ACCESS_KEY);
        let secret = minted
            .secret(::emulator_server::aws_credentials::SECRET_ACCESS_KEY)
            .map(str::to_string);
        let Some(secret) = secret else {
            let _ = ctx.credential_store().delete(&minted.id);
            return None;
        };
        let now = SystemTime::now();
        let recorded = directory.lock().remember(
            minted.id.clone(),
            ::service_common::service_principal_calls::ServicePrincipalCall {
                principal: super::GLUE_SERVICE_PRINCIPAL.to_string(),
                source_arn: source_arn.to_string(),
                source_account,
                expires_at: now + IN_FLIGHT_RECORD_TTL,
            },
            now,
        );
        if !recorded {
            let _ = ctx.credential_store().delete(&minted.id);
            return None;
        }
        Some(Self {
            engine,
            credentials: ctx.credential_store(),
            access_key_id: minted.id,
            secret,
        })
    }

    /// A Secrets Manager client over the in-process callback that signs with THIS call's
    /// credential, so the service serving it resolves the record written above.
    pub fn secrets_manager_client(
        &self,
        ctx: &::smithy_server_runtime::OperationContext<'_>,
        region: &str,
    ) -> Result<::aws_sdk_secretsmanager::Client, String> {
        secrets_manager_client_signed_as(
            ctx,
            region,
            ::aws_sdk_secretsmanager::config::Credentials::new(
                self.access_key_id.clone(),
                self.secret.clone(),
                None,
                None,
                IN_PROCESS_CREDENTIAL_PROVIDER,
            ),
        )
        .ok_or_else(unaskable_region_message)
    }
}

/// Dropping the call forgets its record and DELETES its credential: an identity nothing holds
/// can sign nothing, and a record nothing holds decides nothing.
impl<Eng: Send + Sync + 'static> Drop for GlueServicePrincipalCall<'_, Eng> {
    fn drop(&mut self) {
        if let Some(directory) = in_flight_calls(self.engine) {
            directory.lock().forget(&self.access_key_id);
        }
        let _ = self.credentials.delete(&self.access_key_id);
    }
}

/// The name the one-call credential is presented under, which is what an SDK records as the
/// provider of the identity it signed with: this emulator itself, since the credential was
/// minted by its own credential store.
const IN_PROCESS_CREDENTIAL_PROVIDER: &str = "aws-emulator";

/// The shared directory of the calls a service is making as its own service principal, in the
/// one shared engine: written here and read by the service serving the call.
fn in_flight_calls<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<::service_common::service_principal_calls::ServicePrincipalCalls>>
{
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(
            ::engine::InMemoryEngine::state::<
                ::service_common::service_principal_calls::ServicePrincipalCalls,
            >,
        )
}

/// A Secrets Manager client over the IN-PROCESS callback into this same emulator: the secret
/// Glue owns is one this emulator holds, so creating and retiring it never leaves the process.
///
/// `signed_as` names the credential the call presents: the service's own principal credential,
/// because this call has to be the service's.
///
/// `region` is the request's own signing region, so the secret is created where the connection
/// that carries it lives. The transport is in-process, so everything a network client needs and
/// this one cannot have is disabled: retries, timeouts, stalled-stream protection and identity
/// caching each need a sleep implementation the callback transport is not given, and there is
/// nothing behind it to retry.
///
/// The Region a request is signed for is CALLER-SUPPLIED text and here it ends up in an
/// endpoint URL's authority, so it is read as a Region LABEL
/// (`service_common::arn::region_label`, the one place this tree states that grammar) instead
/// of being interpolated as given: `None` for a value that would name an authority the caller
/// chose rather than the peer service this emulator asks.
fn secrets_manager_client_signed_as(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    signed_as: ::aws_sdk_secretsmanager::config::Credentials,
) -> Option<::aws_sdk_secretsmanager::Client> {
    let region = ::service_common::arn::region_label(region)?;
    let config = ::aws_sdk_secretsmanager::Config::builder()
        .behavior_version(::aws_sdk_secretsmanager::config::BehaviorVersion::latest())
        .region(::aws_sdk_secretsmanager::config::Region::new(
            region.to_string(),
        ))
        .endpoint_url(format!("https://secretsmanager.{region}.amazonaws.com"))
        .http_client(ctx.callback().http_client())
        .retry_config(::aws_sdk_secretsmanager::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_secretsmanager::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_secretsmanager::config::IdentityCache::no_cache())
        .stalled_stream_protection(
            ::aws_sdk_secretsmanager::config::StalledStreamProtectionConfig::disabled(),
        )
        .credentials_provider(signed_as);
    Some(::aws_sdk_secretsmanager::Client::from_conf(config.build()))
}

/// The sentence a managed-secret call reports when the request's signing scope names no Region
/// this emulator can ask a peer service in: a failure of this emulator to reach the service
/// that owns the secret, like the others here.
#[must_use]
fn unaskable_region_message() -> String {
    "the connection credentials secret could not be reached in Amazon Web Services Secrets \
     Manager: the request's signing scope names no Amazon Web Services Region"
        .to_string()
}

/// The sentence reported when Secrets Manager refused the call, carrying that service's own
/// diagnostic. `action` is what could not be done to the secret ("created", "deleted").
fn failed_call<Error: std::error::Error>(action: &str, error: &Error) -> String {
    format!(
        "the connection credentials secret could not be {action} in Amazon Web Services Secrets \
         Manager: {}",
        ::aws_smithy_types::error::display::DisplayErrorContext(error)
    )
}

/// The sentence reported when this emulator could not make the call AS the Glue service
/// principal acting for `connection_arn` ([`GlueServicePrincipalCall::begin`]).
///
/// Such a secret is the service's own — its name is not a caller's to write, and neither its
/// value nor its lifecycle is a caller's to change — so a call that cannot be made as that
/// principal does nothing.
fn unactable_principal(action: &str, connection_arn: &str) -> String {
    format!(
        "the connection credentials secret could not be {action} in Amazon Web Services Secrets \
         Manager: this emulator could not make the call as the Glue service principal acting \
         for {connection_arn}, which is the identity that owns the secret"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::BasicAuthenticationCredentials;

    /// The document holds the credentials the request stated, under the keys it stated them
    /// by: the connector's own keys for a credential map, and the two members basic
    /// credentials are stated in.
    #[test]
    fn the_document_holds_the_credentials_the_request_stated() {
        let basic = AuthenticationConfigurationInput {
            authentication_type: Some(AUTHENTICATION_TYPE_BASIC.to_string()),
            basic_authentication_credentials: Some(BasicAuthenticationCredentials {
                username: Some("an-account".to_string()),
                password: Some("a-secret".to_string()),
            }),
            ..Default::default()
        };
        assert_eq!(
            credentials_document(&basic).as_deref(),
            Some(r#"{"USERNAME":"an-account","PASSWORD":"a-secret"}"#),
            "case basic: the secret holds the user name and the password"
        );

        let custom = AuthenticationConfigurationInput {
            authentication_type: Some(AUTHENTICATION_TYPE_CUSTOM.to_string()),
            custom_authentication_credentials: Some(
                [("apiKey".to_string(), "a-key".to_string())]
                    .into_iter()
                    .collect(),
            ),
            ..Default::default()
        };
        assert_eq!(
            credentials_document(&custom).as_deref(),
            Some(r#"{"apiKey":"a-key"}"#),
            "case custom: the secret holds the credential under the connector's own key"
        );

        let referenced = AuthenticationConfigurationInput {
            authentication_type: Some(AUTHENTICATION_TYPE_CUSTOM.to_string()),
            secret_arn: Some("arn:aws:secretsmanager:us-east-1:000000000000:secret:mine".to_string()),
            ..Default::default()
        };
        assert_eq!(
            credentials_document(&referenced),
            None,
            "case referenced: a connection naming a secret of the caller's own states no \
             credentials inline, so Glue holds none of its own"
        );
    }

    /// A secret Glue owns is named under the reserved prefix and says which connection's
    /// credentials it holds, so the name itself tells it from a caller's own secret.
    #[test]
    fn the_secret_is_named_under_the_reserved_prefix() {
        let first = connection_credentials_secret_name("a-connection");
        let second = connection_credentials_secret_name("a-connection");
        for name in [&first, &second] {
            let expected_prefix = format!(
                "glue!{}-a-connection-",
                ::engine::emulator_account_id()
            );
            assert!(
                name.starts_with(&expected_prefix),
                "case {name}: the name carries the reserved prefix, the account and the \
                 connection, expected it to start with {expected_prefix}"
            );
            let ordinal = &name[expected_prefix.len()..];
            assert!(
                !ordinal.is_empty() && ordinal.bytes().all(|digit| digit.is_ascii_digit()),
                "case {name}: the name closes with a number, got {ordinal:?}"
            );
        }
        assert_ne!(
            first, second,
            "two secrets of one connection are named apart, got {first} twice"
        );
    }
}
