// SPDX-License-Identifier: CC0-1.0

//! The CREDENTIAL the application an environment runs makes its own AWS calls
//! with: a SESSION of the role the environment's instance profile carries.
//!
//! "IamInstanceProfile: instance profile that gives the environment's instances
//! the permissions they need" — the instances of an Elastic Beanstalk environment
//! run as that profile, so every SDK, agent and script INSIDE the machine signs
//! the calls it makes with temporary credentials for the role the profile
//! carries, and the service serving such a call judges it against the policies in
//! force on that role exactly as it judges any other signed request. A worker
//! application that writes its results to a queue, a web application that reads a
//! table: both call AWS as that role and as nothing else.
//!
//! Nothing here constructs an access key id, a secret or a session token:
//!
//! * WHICH role the instances run as is read through this service's one
//!   resolution of that fact ([`launch_instance_profile`] and
//!   [`instance_profile_role_arn`], the pair the launch itself takes its
//!   `iam:PassRole` decision on), so the role a call is made as and the role the
//!   launch passed cannot come from two different readings;
//! * the SESSION is minted by the one mint this workspace has for a service that
//!   runs other work as a role
//!   (`…lambda…::state::execution::execution_role_session`), which records it
//!   wherever a temporary credential's principal is resolved from — so the call
//!   is judged on the policies in force on the role whichever service serves it,
//!   and the credential is one this emulator's own request verifier accepts;
//! * it is opened under the ENVIRONMENT's own id, so a service refusing one of
//!   the application's calls names the environment whose instances made it.
//!
//! Where nothing can be SHOWN about the role — this account's IAM holds no record
//! of it, which is the normal case for a profile provisioned outside this emulator
//! — no session is minted and the application's calls present the credential the
//! framework hands this emulator's handlers, as every other in-process call
//! between two emulated services does. Refusing the calls of an application whose
//! role this emulator knows nothing about would deny what AWS permits.
//!
//! # Why the session is REMEMBERED
//!
//! A session can only be minted where a REQUEST's own context is — the credential
//! store is the request's, not the engine's — while the application is also run by
//! work that belongs to the environment rather than to a call: the daemon of a
//! worker environment polls its queue on its own ([`super::worker_daemon`]). So
//! each call of this service refreshes the session of the environments it holds
//! and the session is kept beside them, and every run of an application presents
//! the one that was minted for its environment. The credential is held by host
//! code: it goes onto the requests the run makes and into nothing this service
//! reports or logs.

use super::*;

use ::service_com_amazonaws_lambda_awsgirapiservice::state::execution::aws_api::CallerIdentity;
use ::service_com_amazonaws_lambda_awsgirapiservice::state::execution::execution_role_session::execution_role_identity;
use ::service_com_amazonaws_lambda_awsgirapiservice::state::execution::AwsAccess;

/// How many environments' sessions ONE call refreshes, and how many this emulator
/// keeps: an EMULATOR ceiling on the work one request does and on what the holder
/// grows to, not an AWS quota.
const MAX_REFRESHED_PER_CALL: usize = 8;
/// See [`MAX_REFRESHED_PER_CALL`].
const MAX_HELD_SESSIONS: usize = 256;

/// The sessions this emulator holds for the applications its environments run,
/// keyed by the environment whose instances present them.
#[derive(Default)]
pub struct ApplicationSessions {
    held: BTreeMap<String, CallerIdentity>,
}

/// Written by hand rather than derived: a session's own secrets are not
/// disclosed in a debug form, and what is diagnosable about the holder is which
/// environments hold one.
impl ::std::fmt::Debug for ApplicationSessions {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("ApplicationSessions")
            .field("environments", &self.held.keys().collect::<Vec<_>>())
            .finish()
    }
}

impl ComAmazonawsElasticbeanstalkAwselasticbeanstalkserviceState {
    /// The IAM role the instances of the environment `environment_id` run as: the
    /// role of the instance profile its own configuration associates with them,
    /// and the account role Elastic Beanstalk falls back to for a configuration
    /// that associates none ([`launch_instance_profile`]).
    ///
    /// `None` for an environment this store does not hold, and for one that is
    /// not running at all — "Terminated: Environment is not running", so it runs
    /// no application to make a call.
    pub fn application_role_arn(&self, environment_id: &str) -> Option<String> {
        let environment = self.environments.get(environment_id)?;
        if environment.is_terminated() {
            return None;
        }
        Some(instance_profile_role_arn(&launch_instance_profile(
            &environment.option_settings,
        )))
    }

    /// The environments whose application sessions a call refreshes: the live
    /// ones, at most [`MAX_REFRESHED_PER_CALL`] of them.
    fn session_holders(&self) -> Vec<(String, String)> {
        self.environments
            .values()
            .filter(|environment| !environment.is_terminated())
            .take(MAX_REFRESHED_PER_CALL)
            .filter_map(|environment| {
                let role_arn = self.application_role_arn(&environment.environment_id)?;
                Some((environment.environment_id.clone(), role_arn))
            })
            .collect()
    }
}

/// Refresh the session each of this store's environments runs its application
/// with, so a run performed by work the CLOCK owes presents the credential of the
/// role its instances run as (see the module docs).
///
/// Called from the one place every answered call of this service passes through
/// (`crate::service::query_error_envelope`), because the credential store a
/// session is minted in is the REQUEST's.
pub fn refresh_application_sessions<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
) {
    let Some(state) = service_state(engine) else {
        return;
    };
    let holders = state.lock().session_holders();
    for (environment_id, _) in holders {
        minted_session(engine, Some(ctx.credential_store()), &environment_id);
    }
}

/// The credential the application of the environment `environment_id` makes its
/// calls with: a session of the role its instances run as, minted where this
/// caller holds the credential store to mint one in and remembered for the work
/// that runs the application with no request of its own
/// ([`refresh_application_sessions`]).
///
/// `None` where nothing can be shown about the role — this account's IAM holds no
/// record of it — and for a caller holding no credential store that no session has
/// been minted for yet.
fn minted_session<Eng: Send + Sync + 'static>(
    engine: &Eng,
    credentials: Option<&::emulator_server::CredentialStore>,
    environment_id: &str,
) -> Option<CallerIdentity> {
    let held = sessions(engine)?;
    let remembered = held.lock().held.get(environment_id).cloned();
    let Some(credentials) = credentials else {
        return remembered;
    };
    let state = service_state(engine)?;
    let role_arn = state.lock().application_role_arn(environment_id)?;
    // The session is opened under the ENVIRONMENT's own id, and the mint holds
    // one per (role, session name): a call that finds the held session still good
    // re-mints nothing.
    let Some(identity) = execution_role_identity(
        engine,
        credentials,
        &role_arn,
        environment_id,
        ::std::time::SystemTime::now(),
    ) else {
        return remembered;
    };
    let mut sessions = held.lock();
    if sessions.held.len() >= MAX_HELD_SESSIONS && !sessions.held.contains_key(environment_id) {
        // The holder keeps the environments this emulator is running applications
        // for, not every environment it has ever held: one of those already held
        // makes room. The session itself stays valid where the mint holds it.
        if let Some(dropped) = sessions.held.keys().next().cloned() {
            sessions.held.remove(&dropped);
        }
    }
    sessions
        .held
        .insert(environment_id.to_string(), identity.clone());
    Some(identity)
}

/// What the application of the environment `environment_id` reaches the rest of
/// this emulator through: the in-process callback, signing as the session of the
/// role its instances run as where one was minted for it, and with the credential
/// the framework hands this emulator's handlers where none was.
///
/// `credentials` is the credential store of the REQUEST this is built for, where
/// the caller has one in hand — the launch that starts the application and the
/// request its address serves do — and `None` for work that belongs to the
/// environment rather than to a call, which presents the session that was last
/// minted for it.
///
/// `None` on an engine that vends no such seam at all, in which case the
/// application makes no AWS call.
#[must_use]
pub fn application_aws_access<Eng: Send + Sync + 'static>(
    engine: &Eng,
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    credentials: Option<&::emulator_server::CredentialStore>,
    region: &str,
    environment_id: &str,
) -> Option<AwsAccess> {
    let identity = minted_session(engine, credentials, environment_id);
    Some(
        AwsAccess::new(callback.clone(), region)?
            .signing_as(identity)
            // The addresses this emulator has published for a resource's own data
            // plane and the planes it has opened, so a client library the
            // application uses reaches the very endpoints this emulator answers.
            .resolving_published_planes(
                ::service_common::published_data_planes::PublishedPlanes::of(engine),
            )
            .dialing_opened_planes(::service_common::dialable_data_planes::DialablePlanes::of(
                engine,
            )),
    )
}

/// The sessions held in the SAME shared engine this service's store lives in.
fn sessions<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<ApplicationSessions>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<ApplicationSessions>)
}
