// SPDX-License-Identifier: CC0-1.0

//! The configuration-set plane of this service's state: one configuration set, the
//! event destinations it publishes to, and the wording every operation that addresses
//! one refuses with.
//!
//! Split out of the state module root so the records a configuration-set operation
//! reads and writes live beside the rules that govern them; every item is re-exported
//! from [`crate::state`], so a handler still reaches it as `crate::state::…`.
//!
//! Because the APIs over the account's configuration sets page ONE collection, the
//! continuation token of the listing is the registry's
//! ([`configuration_set_page_token`]), authenticated under the key the registry holds, so
//! a token either surface's listing issued continues that collection on either one.

use std::collections::BTreeMap;
use std::time::SystemTime;

use super::{
    domain_covers, domain_key, modelled_enum_value, own_state,
    ComAmazonawsSesv2SimpleemailserviceV2State, IdentityKind, SesStatus,
    MAX_CONFIGURATION_SET_NAME_LEN,
};

/// The `NextToken` the configuration-set listing hands back to resume at `cursor` — the set
/// the NEXT page starts at — and the reading of one it is handed.
///
/// The registry's, not this surface's: the account's configuration-set APIs page one
/// collection, so one token form serves them all
/// ([`::service_common::ses_configuration_sets::page_token`]).
pub use ::service_common::ses_configuration_sets::{
    page_cursor as configuration_set_page_cursor, page_token as configuration_set_page_token,
};

/// The key this account's configuration-set listing tokens are authenticated under
/// ([`configuration_set_page_token`]), or `None` when the engine holds no registry at all.
///
/// Taken by value — the key is `Copy` — so a listing reads the key and then goes on to read
/// the sets it is about to report without holding the registry's lock.
pub fn configuration_set_page_token_key<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::service_common::page_tokens::PageTokenKey> {
    Some(configuration_set_registry(engine)?.lock().page_token_key())
}

/// The account's configuration-set registry in the shared engine, which this service and
/// the classic SES surface both publish to and read: call it with a handler's
/// `&*self.engine`.
///
/// An operation that CREATES, CONFIGURES or DELETES a configuration set publishes the
/// change here, so the other surface answers for it from the moment the call returns. Take
/// this lock while holding this service's own store, never the other way round, so two
/// callers on different surfaces cannot wait on each other.
pub fn configuration_set_registry<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<
    ::engine::ServiceState<
        ::service_common::ses_configuration_sets::SesConfigurationSetDirectory,
    >,
> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<
            ::service_common::ses_configuration_sets::SesConfigurationSetDirectory,
        >)
}

/// Bring this service's configuration-set table and the account's configuration-set
/// registry back into agreement at `now`, so every API over the account's configuration
/// sets answers for ONE set of them.
///
/// The reconciliation itself is the registry's
/// ([`::service_common::ses_configuration_sets::SesConfigurationSetDirectory::reconcile`]),
/// written once there rather than per surface; what this service contributes is its
/// [`::service_common::ses_configuration_sets::AccountConfigurationSetRecord`] impl below.
pub(super) fn reconcile_configuration_sets(
    state: &::engine::ServiceState<super::ComAmazonawsSesv2SimpleemailserviceV2State>,
    registry: &::engine::ServiceState<
        ::service_common::ses_configuration_sets::SesConfigurationSetDirectory,
    >,
    now: SystemTime,
) {
    // The lock order of this service: its own store, then the registry.
    let mut state = state.lock();
    let mut registry = registry.lock();
    registry.reconcile(&mut state.configuration_sets, now);
}

/// Publish the configuration set `name` as this service now holds it — its tracking
/// options, its delivery options, whether its reputation metrics are collected and whether
/// sending through it is enabled — to the account's configuration-set registry, so every
/// other API over the account's configuration sets reports what this one last wrote.
///
/// What an operation that CREATES or CHANGES a configuration set calls once it has written
/// it. Changes nothing when the account holds no such set, and writes nothing but the
/// registry's record of it. Reads this service's store WITHOUT reconciling it
/// ([`own_state`]): the change being published is newer than the registry's copy of it.
pub fn publish_configuration_set<Eng: Send + Sync + 'static>(engine: &Eng, name: &str) {
    let Some(state) = own_state(engine) else {
        return;
    };
    let Some(registry) = configuration_set_registry(engine) else {
        return;
    };
    // The lock order of this service: its own store, then the registry.
    let mut state = state.lock();
    let mut registry = registry.lock();
    let Some(held) = state.configuration_sets.get(name) else {
        return;
    };
    if registry
        .publish(
            ::service_common::ses_configuration_sets::AccountConfigurationSetRecord::published(
                held,
            ),
            SystemTime::now(),
        )
        .is_some()
    {
        if let Some(held) = state.configuration_sets.get_mut(name) {
            held.registered = true;
        }
    }
}

/// Remove the configuration set `name` names from this account — from this service's own
/// store and from the account registry both — so neither SES surface reports it afterwards.
///
/// Removing a set this account does not hold changes nothing, which is the rule the delete
/// operation of this surface follows.
pub fn forget_configuration_set<Eng: Send + Sync + 'static>(engine: &Eng, name: &str) {
    let Some(state) = own_state(engine) else {
        return;
    };
    let Some(registry) = configuration_set_registry(engine) else {
        return;
    };
    let mut state = state.lock();
    let mut registry = registry.lock();
    state.configuration_sets.remove(name);
    registry.forget(name);
}

impl ::service_common::ses_configuration_sets::AccountConfigurationSetRecord
    for ConfigurationSetRecord
{
    fn set_name(&self) -> &str {
        &self.name
    }

    fn is_registered(&self) -> bool {
        self.registered
    }

    fn mark_registered(&mut self) {
        self.registered = true;
    }

    /// The account's configuration for the set, onto the members this surface's own model
    /// spells them with. Everything this surface adds beside them — the set's suppression,
    /// VDM, archiving and message-security options, its dedicated IP pool, its tags and its
    /// event destinations — is untouched.
    ///
    /// A set the account holds no fresh start for keeps none: a fresh start is an event, so
    /// a set whose sending has never been disabled and re-enabled has had none and reports
    /// none.
    fn take_shared(
        &mut self,
        published: &::service_common::ses_configuration_sets::SesConfigurationSetRecord,
    ) {
        let https_policy = self
            .tracking_options
            .as_ref()
            .and_then(|options| options.https_policy.clone());
        // The message-threading options are this surface's own member too — the classic
        // surface's model carries none — so whatever this service holds for the set is
        // kept, and the structure is reported only where one of the members that may
        // stand alone in it (the tracking domain or the threading options) is there.
        let message_threading = self
            .tracking_options
            .as_ref()
            .and_then(|options| options.message_threading.clone());
        let custom_redirect_domain = published.custom_redirect_domain.clone();
        self.tracking_options = (custom_redirect_domain.is_some()
            || message_threading.is_some())
        .then_some(crate::ops::types::TrackingOptions {
            custom_redirect_domain,
            // The policy the tracking link is followed under is this surface's own
            // member — the classic surface's model carries none — so whatever this
            // service holds for the set is kept.
            https_policy,
            message_threading,
        });
        // The set's delivery options are a SUB-RESOURCE the account's set either carries or
        // does not: the dedicated IP pool, the delivery window and the shared-pool delivery
        // mode are this surface's own members of the block, and the TLS policy is the one
        // member every surface carries — so while the account states a block, the account
        // decides that member and the block itself stays, which is what every read of such a
        // set reports ([`ConfigurationSetRecord::reported_delivery_options`]). A write that
        // REMOVED the account's delivery options takes this record's block with it, since the
        // sub-resource it held is gone; an account that states nothing about them leaves the
        // set carrying the block this surface records with every set, configuring no TLS
        // policy.
        let held_delivery_options = self.delivery_options.take();
        // The policy is spelled with THIS model's own value set
        // (`crate::ops::types::TLS_POLICY_VALUES`), which the classic surface spells in
        // mixed case: a client of this API reads a value its own model declares.
        let tls_policy = published
            .delivery_options
            .stated()
            .and_then(|options| options.tls_policy)
            .map(|policy| {
                match policy {
                    ::service_common::ses_configuration_sets::SesTlsPolicy::Require => "REQUIRE",
                    ::service_common::ses_configuration_sets::SesTlsPolicy::Optional => "OPTIONAL",
                }
                .to_string()
            });
        self.delivery_options = (!published.delivery_options.removed()).then(|| {
            crate::ops::types::DeliveryOptions {
                tls_policy,
                ..held_delivery_options.unwrap_or_default()
            }
        });
        self.reputation_metrics_enabled = published.reputation_metrics_enabled;
        self.sending_enabled = published.sending_enabled;
        self.last_fresh_start = published.last_fresh_start;
    }

    /// How the registry carries this record: the set's name and the whole configuration both
    /// surfaces publish. The fresh start is stated only where one has HAPPENED, so a set
    /// whose sending has never been disabled and re-enabled carries none across either.
    fn published(
        &self,
    ) -> ::service_common::ses_configuration_sets::SesConfigurationSetRecord {
        ::service_common::ses_configuration_sets::SesConfigurationSetRecord {
            name: self.name.clone(),
            custom_redirect_domain: self
                .tracking_options
                .as_ref()
                .and_then(|options| options.custom_redirect_domain.clone()),
            // What the account states about the set's delivery options: the block the set
            // CONFIGURES ([`Self::configured_delivery_options`]), nothing at all for a set
            // that carries the structure while configuring nothing in it — it overrides no
            // delivery behaviour, so no surface reports a block for it on the strength of this
            // one — and their REMOVAL for a set that carries no structure at all, which on
            // this surface is a set a write deleted the sub-resource from, since every set it
            // records carries one from the moment it exists.
            delivery_options: match self.configured_delivery_options() {
                Some(options) => {
                    ::service_common::ses_configuration_sets::SesDeliveryOptionsState::Stated(
                        ::service_common::ses_configuration_sets::SesDeliveryOptions {
                            tls_policy: options
                                .tls_policy
                                .as_deref()
                                .and_then(
                                    ::service_common::ses_configuration_sets::SesTlsPolicy::of,
                                ),
                        },
                    )
                }
                None if self.delivery_options.is_none() => {
                    ::service_common::ses_configuration_sets::SesDeliveryOptionsState::Removed
                }
                None => ::service_common::ses_configuration_sets::SesDeliveryOptionsState::Unstated,
            },
            reputation_metrics_enabled: self.reputation_metrics_enabled,
            sending_enabled: self.sending_enabled,
            last_fresh_start: self.last_fresh_start,
        }
    }

    /// This surface's record of a set the account holds that it does not: the set exists and
    /// has existed since `created_at`, carries the account's own configuration (applied by
    /// [`Self::take_shared`], which runs for every set both sides hold) and holds none of
    /// what this surface's own API adds, since none of it has been asked for.
    fn adopt(
        record: &::service_common::ses_configuration_sets::SesConfigurationSetRecord,
        created_at: SystemTime,
    ) -> Self {
        let mut adopted = Self::new(&record.name, created_at);
        adopted.registered = true;
        adopted
    }
}

/// How this service refuses a `ConfigurationSetName` outside the documented rule, and
/// `None` for one SES accepts: stated once for every operation that takes such a name.
///
/// The member documents TWO independent requirements — "The name can contain up to 64
/// alphanumeric characters, including letters, numbers, hyphens (-) and underscores (_)
/// only" — and SES reports the one the name actually breaks, since a client reading the
/// refusal has to learn which part of the name to change:
///
/// * a name carrying a character outside the admitted set (the empty name included, which
///   is no run of them at all) breaks the CHARACTER rule and is refused in the sentence
///   this service refuses every resource name it does not accept in
///   ([`configuration_set_name_invalid`]);
/// * a name built only of admitted characters that runs past the documented ceiling breaks
///   the LENGTH rule alone and is refused with the sentence that names that ceiling
///   ([`configuration_set_name_too_long`]).
pub fn configuration_set_name_refusal(configuration_set_name: &str) -> Option<String> {
    let admitted = !configuration_set_name.is_empty()
        && configuration_set_name
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_'));
    if !admitted {
        return Some(configuration_set_name_invalid(configuration_set_name));
    }
    (configuration_set_name.chars().count() > MAX_CONFIGURATION_SET_NAME_LEN)
        .then(configuration_set_name_too_long)
}

/// How this service words the refusal of a `ConfigurationSetName` outside the documented
/// CHARACTER rule, stated once for every operation that takes one.
///
/// SES refuses such a name in the form it refuses every resource NAME it does not accept
/// in ([`super::invalid_resource_name`]): the rejected name between angle brackets, then
/// the characters a name may carry.
pub fn configuration_set_name_invalid(configuration_set_name: &str) -> String {
    super::invalid_resource_name(CONFIGURATION_SET_RESOURCE_KIND, configuration_set_name)
}

/// How this service words the refusal of a `ConfigurationSetName` past the documented
/// LENGTH ceiling, stated once for every operation that takes one.
///
/// The sentence is entirely fixed text: it states the ceiling
/// ([`MAX_CONFIGURATION_SET_NAME_LEN`]) and names no value from the request, since what a
/// caller has to change is the length of the name it already sent.
pub fn configuration_set_name_too_long() -> String {
    format!("Configuration set name cannot exceed {MAX_CONFIGURATION_SET_NAME_LEN} characters.")
}

/// The resource kind a configuration set's name is refused as, as SES names it in that
/// sentence.
const CONFIGURATION_SET_RESOURCE_KIND: &str = "configuration set";

/// How this service words `NotFoundException` for a configuration set it does not
/// hold.
///
/// One wording for every operation that takes a `ConfigurationSetName`, so a client
/// sees the same sentence whichever call first tells it the set is not there. SES
/// delimits the name it interpolated with angle brackets, so the sentence stays
/// readable for a name that is itself a sentence fragment.
pub fn configuration_set_not_found(configuration_set_name: &str) -> String {
    format!("Configuration set <{configuration_set_name}> does not exist.")
}

/// How this service words `AlreadyExistsException` for a configuration-set name the
/// account already holds.
///
/// One wording for every operation that mints a configuration set. The sentence is
/// fixed text around the one variable part, the name from the request, which SES
/// delimits with angle brackets exactly as it does in the sentence for a set it does
/// not hold ([`configuration_set_not_found`]) — the form every refusal of this service
/// that names the resource the request addressed takes.
pub fn configuration_set_already_exists(configuration_set_name: &str) -> String {
    format!("Configuration set <{configuration_set_name}> already exists.")
}

/// How this service words the refusal of a send whose configuration set has sending
/// disabled (`SendingOptions$SendingEnabled` false, which
/// `PutConfigurationSetSendingOptions` is what turns off).
///
/// One wording for every send path that resolves a `ConfigurationSetName`, so whichever
/// send a client tries while the set is paused reports the pause in the same sentence.
/// The set's name is the only variable part, taken from the request.
pub fn configuration_set_sending_paused(configuration_set_name: &str) -> String {
    format!("Sending is paused for configuration set {configuration_set_name}")
}

/// One configuration set: the rules a send that names it is subject to.
///
/// A member a caller configured is held as supplied, and one no caller has configured
/// is held ABSENT rather than as the documented default: what the record carries — and
/// what a read of the set reports inside its `DeliveryOptions` — is the configuration the
/// set took and nothing it never took. A send through a set that holds no `TlsPolicy` is
/// delivered under SES's own policy, which `TlsPolicy` documents as the opportunistic one
/// ("if the value is Optional, messages can be delivered in plain text if a TLS connection
/// can't be established"); that fall-back is the policy itself, never a value this record
/// stores or a read reports.
#[derive(Debug, Clone)]
pub struct ConfigurationSetRecord {
    /// The `ConfigurationSetName` this record is keyed by, as the request spelled it.
    pub name: String,
    /// `TrackingOptions`: the custom open/click redirect domain, when the caller
    /// configured one. SES tracks through its own domain otherwise, so an
    /// unconfigured set holds nothing here.
    pub tracking_options: Option<crate::ops::types::TrackingOptions>,
    /// `DeliveryOptions`, as supplied: the set's delivery-options SUB-RESOURCE, which this
    /// surface's `CreateConfigurationSet` records with the set and which a request that
    /// states no delivery options at all removes. `None` is a set that carries no delivery
    /// options, so no read of it reports the member; a block that states no member is a set
    /// that carries the sub-resource and configures nothing in it, which sends under SES's
    /// own opportunistic policy.
    pub delivery_options: Option<crate::ops::types::DeliveryOptions>,
    /// `ReputationOptions$ReputationMetricsEnabled`: whether SES publishes this set's
    /// reputation metrics, which a caller turns off rather than on (see
    /// [`ConfigurationSetRecord::new`]).
    pub reputation_metrics_enabled: bool,
    /// `SendingOptions$SendingEnabled`.
    pub sending_enabled: bool,
    /// `SuppressionOptions`, as supplied: a set that configures none falls back to
    /// the tenant or account suppression preferences, so nothing is stored.
    pub suppression_options: Option<crate::ops::types::SuppressionOptions>,
    /// `VdmOptions`, as supplied.
    pub vdm_options: Option<crate::ops::types::VdmOptions>,
    /// `ArchivingOptions$ArchiveArn`: the Mail Manager archive every message sent through
    /// this set is deposited into, as the write that bound it supplied the ARN — and which
    /// that write resolved against the service that holds the archive
    /// ([`crate::state::archive_destination_refusal`]). A set that archives nowhere holds
    /// nothing here, and a send through it deposits nothing.
    pub archive_arn: Option<String>,
    /// `MessageSecurityOptions`, as supplied.
    pub message_security_options: Option<crate::ops::types::MessageSecurityOptions>,
    /// `ContactListOptions`, as supplied: "the contact list, and optionally the topic,
    /// that Amazon SES applies to emails that you send using a configuration set". A set
    /// no caller has stated them for holds nothing here, which is neither of the union's
    /// members — the set states nothing about list management, and a send through it is
    /// subject to whatever its own `ListManagementOptions` carry.
    pub contact_list_options: Option<crate::ops::types::ContactListOptions>,
    /// Tags, in the order they were supplied.
    pub tags: Vec<(String, String)>,
    /// The event destinations this set publishes its events to, keyed by the
    /// `EventDestinationName` they were created with — a name that "identifies the
    /// event destination within the configuration set", so it is keyed exactly as
    /// supplied and unique only within this set. Ordered, so a read enumerates them
    /// deterministically.
    pub event_destinations: BTreeMap<String, EventDestinationRecord>,
    /// When the set was created.
    pub created_at: SystemTime,
    /// When the set's reputation metrics were last given a fresh start, and `None` while
    /// they have never been given one.
    ///
    /// `ReputationOptions$LastFreshStart` is "the date and time when the reputation metrics
    /// were last given a fresh start", which is an EVENT: SES documents that disabling
    /// sending for a set and later re-enabling it resets that set's reputation metrics, so
    /// a set whose sending has never been disabled and re-enabled has had no fresh start
    /// and reports none. Written only by [`Self::set_sending_enabled`], where that rule
    /// lives.
    pub last_fresh_start: Option<SystemTime>,
    /// Whether the ACCOUNT's configuration-set registry
    /// ([`::service_common::ses_configuration_sets`]) already carries this set.
    ///
    /// A set this service recorded is published there, so the classic SES surface answers
    /// for it too; this flag is what tells a set deleted through that surface — registered
    /// here, gone from the registry — from one this service has recorded but not published
    /// yet.
    pub registered: bool,
}

impl ConfigurationSetRecord {
    /// A set as `CreateConfigurationSet` stores it when the request configures
    /// nothing.
    pub fn new(name: &str, now: SystemTime) -> Self {
        Self {
            name: name.to_string(),
            tracking_options: None,
            // This surface records a set's delivery options WITH the set — `DeliveryOptions`
            // is a member of its own `CreateConfigurationSet` request — so a set created here
            // carries the sub-resource from the moment it exists, configuring nothing in it
            // until a write states a member. A read of such a set reports the structure with
            // the shared-pool delivery mode the member's own doc gives it and no other
            // member ([`Self::reported_delivery_options`]).
            delivery_options: Some(crate::ops::types::DeliveryOptions::default()),
            // Publishing a configuration set's reputation metrics is something a caller
            // turns OFF (`PutConfigurationSetReputationOptions` "enable or disable
            // collection of reputation metrics for emails that you send using this
            // configuration set"): a recorded read of a set created without reputation
            // options reports collection as enabled, so that is the state a set starts
            // in and a request is what moves it.
            reputation_metrics_enabled: true,
            // Sending through a configuration set is something a caller PAUSES
            // (`PutConfigurationSetSendingOptions` "enable or disable email sending
            // for messages that use this configuration set"), so a newly created set
            // does not itself hold sending back.
            sending_enabled: true,
            suppression_options: None,
            vdm_options: None,
            // A set archives only where a caller names the archive it archives into, so a
            // newly created set that named none deposits nowhere.
            archive_arn: None,
            message_security_options: None,
            // A set applies a contact list only where a caller stated one, so a newly
            // created set that stated none applies none.
            contact_list_options: None,
            tags: Vec::new(),
            // A set publishes events only where a caller attaches a destination to
            // it, so a newly created set has none.
            event_destinations: BTreeMap::new(),
            created_at: now,
            // A fresh start is something that HAPPENS to a set's reputation metrics, and
            // nothing has happened to a set being created: it has had none.
            last_fresh_start: None,
            // And the account's configuration-set registry does not carry it yet: the
            // operation that recorded it publishes it
            // ([`crate::state::publish_configuration_set`]), and a record written straight
            // into this store reaches the registry on the next reconciliation.
            registered: false,
        }
    }

    /// The modelled `ReputationOptions` view of this record.
    ///
    /// `LastFreshStart` is reported only where the set's reputation metrics have actually
    /// been given a fresh start ([`Self::last_fresh_start`]): the member states WHEN one
    /// happened, so a set that has had none states no instant at all.
    pub fn reputation_options(&self) -> crate::ops::types::ReputationOptions {
        crate::ops::types::ReputationOptions {
            reputation_metrics_enabled: self.reputation_metrics_enabled,
            last_fresh_start: self.last_fresh_start.map(::aws_smithy_types::DateTime::from),
        }
    }

    /// Enable or disable email sending through this set, as of `at`.
    ///
    /// Re-enabling a set whose sending was disabled gives the set's reputation metrics a
    /// fresh start — `ReputationOptions$LastFreshStart` documents that "when you disable
    /// email sending for a configuration set [...] and later re-enable it, the reputation
    /// metrics for the configuration set (but not for the entire account) are reset" — so
    /// the fresh start is stamped on the disabled-to-enabled transition ALONE: a call
    /// writing the state the set already holds resets nothing, and disabling stamps none.
    pub fn set_sending_enabled(&mut self, enabled: bool, at: SystemTime) {
        if enabled && !self.sending_enabled {
            self.last_fresh_start = Some(at);
        }
        self.sending_enabled = enabled;
    }

    /// The modelled `SendingOptions` view of this record.
    pub fn sending_options(&self) -> crate::ops::types::SendingOptions {
        crate::ops::types::SendingOptions {
            sending_enabled: self.sending_enabled,
        }
    }

    /// The modelled `DeliveryOptions` view of this record: the members a write CONFIGURED on
    /// this set beside the shared-pool delivery mode every read of a set that carries the
    /// sub-resource states, and `None` for a set that carries no such sub-resource at all.
    ///
    /// A set's delivery options are a SUB-RESOURCE it either carries or does not. Every set
    /// this surface records carries one from the moment it exists, configuring nothing in it
    /// until a write states a member — and a read of such a set still reports the structure:
    /// RECORDED, a set created naming no delivery object at all is read back with
    /// `DeliveryOptions` carrying the shared-pool delivery mode and no other member. A set the
    /// sub-resource was REMOVED from carries none — the put that writes a set's delivery
    /// options takes the whole block as an optional member, so one that states none deletes it
    /// — and a read of such a set reports no member at all until a later write gives the set
    /// delivery options again.
    ///
    /// Inside the structure, a member is reported where a write stated it and absent otherwise,
    /// rather than reported as the behaviour a send falls back to: the TLS policy, the
    /// dedicated pool and the delivery window are absent where no write stated them, and a
    /// write that states only one member leaves the rest absent rather than retaining what an
    /// earlier write stored. `SharedPoolDeliveryMode` is the one member with a value for a set
    /// that states none, because the member's own doc gives it one — "if you don't specify a
    /// value, the configuration set uses the shared pool delivery mode of your account", which
    /// is the `ACCOUNT` value of that member's own enum
    /// ([`crate::state::SHARED_POOL_DELIVERY_MODE_ACCOUNT`]) — so a read reports the mode the
    /// set is delivered under rather than leaving the caller to infer it.
    ///
    /// One projection shared by every operation that reports a set's delivery options, so a
    /// write and the read after it cannot disagree: it reports the stored configuration as
    /// stored ([`configuration_set_delivery_options`]) and resolves that one documented default.
    pub fn reported_delivery_options(&self) -> Option<crate::ops::types::DeliveryOptions> {
        let options = self.delivery_options.clone()?;
        Some(crate::ops::types::DeliveryOptions {
            shared_pool_delivery_mode: Some(options.shared_pool_delivery_mode.unwrap_or_else(
                || crate::state::SHARED_POOL_DELIVERY_MODE_ACCOUNT.to_string(),
            )),
            ..options
        })
    }

    /// The delivery configuration this set OVERRIDES the account's behaviour with: the stored
    /// structure while it configures at least one member
    /// ([`delivery_options_configure_a_member`]), and `None` for a set that configures none.
    ///
    /// What the ACCOUNT's shared registry carries as the block a write STATED for the set
    /// ([`Self::published`]), where a structure configuring nothing states nothing at all: it
    /// is the override that is published, not the view a read of this surface reports
    /// ([`Self::reported_delivery_options`]). A set carrying no structure at all is a set a
    /// write REMOVED the sub-resource from, which the registry carries as that removal rather
    /// than as an override of none.
    pub fn configured_delivery_options(&self) -> Option<crate::ops::types::DeliveryOptions> {
        let options = self.delivery_options.clone()?;
        delivery_options_configure_a_member(&options).then_some(options)
    }

    /// The modelled `ArchivingOptions` view of this record, reported only where the set names
    /// an archive at all: a set that archives nowhere carries no such structure, exactly as a
    /// set that configures no suppression or VDM preferences carries none of those.
    ///
    /// One projection shared by every operation that reports a set's archiving options, so a
    /// write and the read after it cannot disagree.
    pub fn archiving_options(&self) -> Option<crate::ops::types::ArchivingOptions> {
        self.archive_arn
            .as_ref()
            .map(|archive_arn| crate::ops::types::ArchivingOptions {
                archive_arn: Some(archive_arn.clone()),
            })
    }

    /// The modelled `TagList` view of this record's tags.
    pub fn tag_list(&self) -> Vec<crate::ops::types::Tag> {
        self.tags
            .iter()
            .map(|(key, value)| crate::ops::types::Tag {
                key: key.clone(),
                value: value.clone(),
            })
            .collect()
    }

    /// The contact list, and the topic of it, this set applies to the emails sent through
    /// it — or `None` where it applies none.
    ///
    /// `ContactListOptions` is a union of "no contact list or topic" and the list the set
    /// uses, so only the second member names anything: a set holding the first USES no
    /// list, which is what releases a list a set held before.
    pub fn applied_contact_list(&self) -> Option<(&str, Option<&str>)> {
        match self.contact_list_options.as_ref()? {
            crate::ops::types::ContactListOptions::NoContactListOptions(_) => None,
            crate::ops::types::ContactListOptions::ListManagementOptions(options) => Some((
                options.contact_list_name.as_str(),
                options.topic_name.as_deref(),
            )),
        }
    }
}

/// The name of one configuration set that uses the contact list `contact_list_name`
/// names, when any does.
///
/// `ContactListOptions` states what that costs the list: "while a configuration set uses a
/// contact list, a `DeleteContactList` request for that list fails with a
/// `BadRequestException`", so a delete asks this first and refuses while a set holds the
/// list. The sets are read in name order, so the same store answers with the same set
/// whichever call asks.
pub fn configuration_set_using_contact_list<'store>(
    store: &'store ComAmazonawsSesv2SimpleemailserviceV2State,
    contact_list_name: &str,
) -> Option<&'store str> {
    store.configuration_sets.values().find_map(|set| {
        let (list_name, _) = set.applied_contact_list()?;
        (list_name == contact_list_name).then_some(set.name.as_str())
    })
}

/// The name of one configuration set that uses the topic `topic_name` of the contact list
/// `contact_list_name` names, when any does.
///
/// The other half of what `ContactListOptions` states: "while a configuration set uses a
/// topic, an `UpdateContactList` request that removes that topic fails with a
/// `BadRequestException`".
pub fn configuration_set_using_topic<'store>(
    store: &'store ComAmazonawsSesv2SimpleemailserviceV2State,
    contact_list_name: &str,
    topic_name: &str,
) -> Option<&'store str> {
    store.configuration_sets.values().find_map(|set| {
        let (list_name, topic) = set.applied_contact_list()?;
        (list_name == contact_list_name && topic == Some(topic_name)).then_some(set.name.as_str())
    })
}

/// Why a configuration set cannot be bound to the contact list a request named: the list
/// is not there at all, or it is there and does not publish the topic the request named.
///
/// The two conditions are reported by different errors — both `CreateConfigurationSet` and
/// `UpdateConfigurationSet` bind `NotFoundException` for a resource that does not exist and
/// `BadRequestException` for input that is invalid — so the caller that resolves the
/// binding lifts each into its own error channel.
#[derive(Debug, Clone)]
pub enum ContactListBindingRefusal {
    /// No contact list of that name exists.
    NoSuchList(String),
    /// The list exists and publishes no such topic.
    NoSuchTopic(String),
}

/// The `ContactListOptions` a request stated, resolved against the account's own contact
/// lists — or why the set cannot be bound to what the request named.
///
/// The member names a contact list "and optionally the topic … that Amazon SES applies to
/// emails that you send using the configuration set", so both have to be there before a
/// send through the set could apply them: the list is looked up by name and the topic has to
/// be one that list publishes, which is the same pair every other operation that names a
/// topic within a list resolves ([`contact_list_topic_not_found`]). Stating the union's
/// other member names nothing and so resolves to itself.
pub fn resolved_contact_list_options(
    store: &ComAmazonawsSesv2SimpleemailserviceV2State,
    options: crate::ops::types::ContactListOptions,
) -> Result<crate::ops::types::ContactListOptions, ContactListBindingRefusal> {
    let crate::ops::types::ContactListOptions::ListManagementOptions(stated) = &options else {
        return Ok(options);
    };
    let Some(list) = store.contact_lists.get(&stated.contact_list_name) else {
        return Err(ContactListBindingRefusal::NoSuchList(
            crate::state::contact_list_not_found(&stated.contact_list_name),
        ));
    };
    if let Some(topic_name) = stated.topic_name.as_deref() {
        if !list.publishes_topic(topic_name) {
            return Err(ContactListBindingRefusal::NoSuchTopic(
                crate::state::contact_list_topic_not_found(&stated.contact_list_name, topic_name),
            ));
        }
    }
    Ok(options)
}

/// How this service words `BadRequestException` for a contact list a configuration set
/// still uses.
pub fn contact_list_in_use_by_configuration_set(
    contact_list_name: &str,
    configuration_set_name: &str,
) -> String {
    format!(
        "List with name: {contact_list_name} is used by configuration set: \
         {configuration_set_name}."
    )
}

/// How this service words `BadRequestException` for a topic a configuration set still
/// uses, which is why the replacement that would drop it is refused.
pub fn contact_list_topic_in_use_by_configuration_set(
    contact_list_name: &str,
    topic_name: &str,
    configuration_set_name: &str,
) -> String {
    format!(
        "List: {contact_list_name} Topic: {topic_name} is used by configuration set: \
         {configuration_set_name}."
    )
}

/// One event destination of a configuration set: where the events a send through
/// that set produces are published to, and which of them are.
#[derive(Debug, Clone)]
pub struct EventDestinationRecord {
    /// The `EventDestinationName` this record is keyed by, as the request spelled it.
    pub name: String,
    /// `EventDestinationDefinition$Enabled`: whether SES publishes to this
    /// destination at all.
    pub enabled: bool,
    /// `EventDestinationDefinition$MatchingEventTypes`: the event types this
    /// destination receives, in the order SES reports them
    /// ([`sorted_event_types`]) rather than the order one request happened to list
    /// them in. A definition that named none receives nothing, which is an empty list
    /// rather than an absent member — `EventDestination` models the member as required.
    pub matching_event_types: Vec<String>,
    /// The Kinesis Data Firehose stream this destination publishes to, when it is one.
    pub kinesis_firehose_destination: Option<crate::ops::types::KinesisFirehoseDestination>,
    /// The CloudWatch dimensions this destination publishes, when it is one.
    pub cloud_watch_destination: Option<crate::ops::types::CloudWatchDestination>,
    /// The SNS topic this destination publishes to, when it is one.
    pub sns_destination: Option<crate::ops::types::SnsDestination>,
    /// The EventBridge event bus this destination publishes to, when it is one.
    pub event_bridge_destination: Option<crate::ops::types::EventBridgeDestination>,
    /// The Pinpoint application this destination publishes to, when it is one.
    pub pinpoint_destination: Option<crate::ops::types::PinpointDestination>,
}

impl EventDestinationRecord {
    /// The destination `name` as the definition in a create or update request
    /// describes it.
    pub fn new(name: &str, definition: crate::ops::types::EventDestinationDefinition) -> Self {
        Self {
            name: name.to_string(),
            enabled: definition.enabled,
            matching_event_types: sorted_event_types(
                definition.matching_event_types.unwrap_or_default(),
            ),
            kinesis_firehose_destination: definition.kinesis_firehose_destination,
            cloud_watch_destination: definition.cloud_watch_destination,
            sns_destination: definition.sns_destination,
            event_bridge_destination: definition.event_bridge_destination,
            pinpoint_destination: definition.pinpoint_destination,
        }
    }

    /// Make `definition` this destination's configuration.
    ///
    /// `UpdateConfigurationSetEventDestination` "update[s] the configuration of an
    /// event destination", and the `EventDestinationDefinition` it requires is a
    /// whole definition of that destination — which services receive events from the
    /// set and which event types they receive — so afterwards the destination
    /// publishes what the definition describes and nothing else. The name is not part
    /// of the definition: it identifies the destination within the set and an update
    /// addresses the destination by it, so it is kept.
    pub fn replace_definition(&mut self, definition: crate::ops::types::EventDestinationDefinition) {
        let name = self.name.clone();
        *self = Self::new(&name, definition);
    }

    /// The modelled `EventDestination` view of this record.
    ///
    /// One projection shared by every operation that reports a set's event
    /// destinations, so a create and the read after it cannot disagree.
    pub fn view(&self) -> crate::ops::types::EventDestination {
        crate::ops::types::EventDestination {
            name: self.name.clone(),
            enabled: self.enabled,
            matching_event_types: self.matching_event_types.clone(),
            kinesis_firehose_destination: self.kinesis_firehose_destination.clone(),
            cloud_watch_destination: self.cloud_watch_destination.clone(),
            sns_destination: self.sns_destination.clone(),
            event_bridge_destination: self.event_bridge_destination.clone(),
            pinpoint_destination: self.pinpoint_destination.clone(),
        }
    }
}

/// `event_types` in the order SES reports a destination's matching event types:
/// ascending by the event-type name.
///
/// The order is SES's own and not the order a request listed the types in — a recorded
/// read of a destination created with its types in another order answers them
/// ascending — so it is applied where a destination's types enter the store, and every
/// read of that destination reports the one order.
pub fn sorted_event_types(mut event_types: Vec<String>) -> Vec<String> {
    event_types.sort();
    event_types
}

/// How this service words `AlreadyExistsException` for an event-destination name a
/// configuration set already holds, stated once for every operation that attaches
/// one.
///
/// The sentence is SES's own: fixed text naming the kind of resource that is taken,
/// with each of its two variable parts — the destination name the request asked for and
/// the configuration set the request path addressed it within — wrapped in literal
/// angle brackets, and a closing period.
pub fn event_destination_already_exists(
    configuration_set_name: &str,
    event_destination_name: &str,
) -> String {
    format!(
        "An event destination with name <{event_destination_name}> already exists for \
         configuration set <{configuration_set_name}>."
    )
}

/// How the DELETE of an event destination words `NotFoundException` for a destination
/// the addressed configuration set does not hold.
///
/// The sentence is fixed text naming the kind of resource that was not found, and its one
/// variable part is the CONFIGURATION SET the request addressed the destination within,
/// taken from the request path; the destination's own name is not part of it, and there is
/// no closing period.
pub fn event_destination_not_found(configuration_set_name: &str) -> String {
    format!("No EventDestination found for {configuration_set_name}")
}

/// How the UPDATE of an event destination words `NotFoundException` for a destination the
/// addressed configuration set does not hold.
///
/// The counterpart of [`event_destination_already_exists`], worded the same way: fixed
/// text naming the kind of resource, with each of its two variable parts — the destination
/// name the request addressed and the configuration set it addressed the destination
/// within — wrapped in literal angle brackets, and a closing period. The DELETE answers
/// its own sentence ([`event_destination_not_found`]): each operation carries the wording
/// the service words for it rather than one wording shared across them.
pub fn event_destination_does_not_exist(
    configuration_set_name: &str,
    event_destination_name: &str,
) -> String {
    format!(
        "An event destination with name <{event_destination_name}> does not exist for \
         configuration set <{configuration_set_name}>."
    )
}

/// The delivery configuration a write of ONE configuration set stores, from the members
/// the request carried, or the refusal wording for a value outside a modelled value set.
///
/// Shared by every operation that writes a set's delivery configuration, so the
/// configuration a set ends up with does not depend on which one wrote it. A member the
/// request does not state is stored ABSENT rather than defaulted, so what a read reports
/// inside the set's delivery options is what a caller configured; the policy a send is
/// delivered under where a set configured none is the service's own, and no value of the
/// set's. A request that states NO member at all stores a block that configures nothing,
/// which is what RESETS the members an earlier write stored, leaving the set following the
/// account's delivery behaviour — which a read of it reports as the shared-pool delivery mode
/// alone ([`ConfigurationSetRecord::reported_delivery_options`]). Each
/// enum-valued member —
/// `TlsPolicy` and `SharedPoolDeliveryMode` — carries its value as a plain string, so its
/// value set is enforced here with the service's shared wording
/// ([`modelled_enum_value`]).
pub fn configuration_set_delivery_options(
    options: crate::ops::types::DeliveryOptions,
) -> Result<crate::ops::types::DeliveryOptions, String> {
    let tls_policy = match options.tls_policy {
        Some(policy) => Some(modelled_enum_value(
            "TlsPolicy",
            policy,
            crate::ops::types::TLS_POLICY_VALUES,
        )?),
        None => None,
    };
    let shared_pool_delivery_mode = match options.shared_pool_delivery_mode {
        Some(mode) => Some(modelled_enum_value(
            "SharedPoolDeliveryMode",
            mode,
            crate::ops::types::SHARED_POOL_DELIVERY_MODE_VALUES,
        )?),
        None => None,
    };
    let configured = crate::ops::types::DeliveryOptions {
        tls_policy,
        sending_pool_name: options.sending_pool_name,
        // The modelled range (300..=50400 seconds) is refused on the request boundary,
        // so a value that reaches here is one SES would attempt delivery for.
        max_delivery_seconds: options.max_delivery_seconds,
        // The set's own shared-pool delivery mode, which the set's model spells with one
        // value more than the account's: a set that states none is delivered under
        // whatever mode the account holds, which is what storing it absent says.
        shared_pool_delivery_mode,
    };
    Ok(configured)
}

/// Whether `options` configures ANY member of a set's delivery behaviour.
///
/// A structure that configures none overrides nothing — the set is delivered under the
/// account's own behaviour — which is what the account's shared registry carries no block for
/// ([`ConfigurationSetRecord::configured_delivery_options`]).
/// The ONE reading of that question, so the write that stores a structure and the registry
/// that publishes it cannot disagree about which set configures delivery of its own.
pub fn delivery_options_configure_a_member(options: &crate::ops::types::DeliveryOptions) -> bool {
    options.tls_policy.is_some()
        || options.sending_pool_name.is_some()
        || options.max_delivery_seconds.is_some()
        || options.shared_pool_delivery_mode.is_some()
}

/// The tracking configuration a write of ONE configuration set states, from the members
/// the request carried, or the refusal wording for a value the model does not admit.
///
/// Shared by every operation that writes a set's tracking options, so the configuration a
/// set ends up with does not depend on which one wrote it.
///
/// `TrackingOptions` holds two things a set may be configured with independently: the
/// domain its open- and click-tracking links are served from, and the message-threading
/// options its replies are threaded under — "You must specify `CustomRedirectDomain`,
/// `MessageThreading`, or both", so an object that states NEITHER configures nothing and is
/// refused ([`TRACKING_OPTIONS_STATE_NOTHING`]) rather than stored as an object a caller
/// configured nothing in. `CustomRedirectDomain` carries a default of the empty string, so
/// a request that leaves it empty states no domain and it is held ABSENT, exactly as one
/// that omits it: a set that holds no domain of its own tracks through SES's own. The
/// enum-valued members (`HttpsPolicy` and the threading `Status`) carry their values as
/// plain strings, so their value sets are enforced here with the service's shared wording
/// ([`modelled_enum_value`]).
pub fn configuration_set_tracking_options(
    options: crate::ops::types::TrackingOptions,
) -> Result<crate::ops::types::TrackingOptions, String> {
    let custom_redirect_domain = options
        .custom_redirect_domain
        .filter(|domain| !domain.is_empty());
    let https_policy = match options.https_policy {
        Some(policy) => Some(modelled_enum_value(
            "HttpsPolicy",
            policy,
            crate::ops::types::HTTPS_POLICY_VALUES,
        )?),
        None => None,
    };
    let message_threading = match options.message_threading {
        Some(threading) => Some(crate::ops::types::MessageThreading {
            status: match threading.status {
                Some(status) => Some(modelled_enum_value(
                    "MessageThreading.Status",
                    status,
                    crate::ops::types::FEATURE_STATUS_VALUES,
                )?),
                None => None,
            },
            // The reply-to prefix, the display name and the rule-set ARN each carry a
            // modelled length and pattern, refused on the request boundary, so a value
            // that reaches here is one SES would thread a reply under.
            ..threading
        }),
        None => None,
    };
    if custom_redirect_domain.is_none() && message_threading.is_none() {
        return Err(TRACKING_OPTIONS_STATE_NOTHING.to_string());
    }
    Ok(crate::ops::types::TrackingOptions {
        custom_redirect_domain,
        https_policy,
        message_threading,
    })
}

/// How this service words `BadRequestException` for a write of a configuration set's
/// tracking options that states neither the tracking domain nor the threading options.
///
/// Stated once for every operation that writes them, so the refusal reads the same
/// whichever one the request reached. It is the requirement `TrackingOptions` states of
/// itself — "You must specify `CustomRedirectDomain`, `MessageThreading`, or both" — and
/// has no variable part: neither member was there to name.
pub const TRACKING_OPTIONS_STATE_NOTHING: &str =
    "You must specify CustomRedirectDomain, MessageThreading, or both.";

/// The refusal for message-threading options a set cannot be CREATED with, or `None`
/// where they are complete.
///
/// `MessageThreading$Status` and `MessageThreading$ReplyRuleSetArn` are each documented
/// with "You must specify this value when you create a configuration set that uses message
/// threading": a set whose create states message threading at all has to say whether
/// threading is on and which Mail Manager rule set processes the replies, so a create that
/// omits either is refused and nothing is stored. The refusal names the member that was
/// missing, worded as this service words a member required by what another member says
/// ([`crate::state::MESSAGE_THREADING_MEMBER_REQUIRED`]); an UPDATE of a set that already
/// holds threading options states only the members it changes, so this is the create's
/// rule rather than the structure's.
pub fn message_threading_create_refusal(
    threading: &crate::ops::types::MessageThreading,
) -> Option<String> {
    for (member, stated) in [
        ("Status", threading.status.is_some()),
        ("ReplyRuleSetArn", threading.reply_rule_set_arn.is_some()),
    ] {
        if !stated {
            return Some(format!("{member}{MESSAGE_THREADING_MEMBER_REQUIRED}"));
        }
    }
    None
}

/// The rest of the sentence a create refused for an incomplete `MessageThreading` answers,
/// after the name of the member that was missing.
pub const MESSAGE_THREADING_MEMBER_REQUIRED: &str =
    " is required when you create a configuration set that uses message threading.";

/// The message-threading options a configuration set holds once an update has stated
/// `stated` over the `held` options it carried.
///
/// `UpdateConfigurationSet$TrackingOptions` is documented as a member-wise update of them —
/// "You can specify only the message threading members that you want to change. [SES] does
/// not change the members that you omit" — so a member the update states is written and a
/// member it omits keeps the value the set held. An EMPTY value is a value: the reply-to
/// prefix documents one ("An empty value, or no value, means that the local part has the
/// token only"), so it is written like any other rather than read as an omission.
pub fn merged_message_threading(
    held: Option<&crate::ops::types::MessageThreading>,
    stated: crate::ops::types::MessageThreading,
) -> crate::ops::types::MessageThreading {
    let held = held.cloned().unwrap_or_default();
    crate::ops::types::MessageThreading {
        status: stated.status.or(held.status),
        reply_to_local_part_prefix: stated
            .reply_to_local_part_prefix
            .or(held.reply_to_local_part_prefix),
        reply_to_display_name: stated
            .reply_to_display_name
            .or(held.reply_to_display_name),
        reply_rule_set_arn: stated.reply_rule_set_arn.or(held.reply_rule_set_arn),
    }
}

/// The `VdmOptions` a write of ONE configuration set's VDM preferences stores, from the
/// members the request carried, or the refusal wording for a value outside a modelled
/// value set.
///
/// Shared by every operation that writes a set's VDM preferences, so the preferences a
/// set ends up with do not depend on which one wrote them. Each nested member carries
/// its `FeatureStatus` as a plain string, so the value set is enforced here with the
/// service's shared wording ([`modelled_enum_value`]), and a member the request does
/// not state is stored ABSENT rather than defaulted.
pub fn configuration_set_vdm_options(
    options: crate::ops::types::VdmOptions,
) -> Result<crate::ops::types::VdmOptions, String> {
    let dashboard_options = match options.dashboard_options {
        Some(dashboard) => Some(crate::ops::types::DashboardOptions {
            engagement_metrics: match dashboard.engagement_metrics {
                Some(status) => Some(modelled_enum_value(
                    "EngagementMetrics",
                    status,
                    crate::ops::types::FEATURE_STATUS_VALUES,
                )?),
                None => None,
            },
        }),
        None => None,
    };
    let guardian_options = match options.guardian_options {
        Some(guardian) => Some(crate::ops::types::GuardianOptions {
            optimized_shared_delivery: match guardian.optimized_shared_delivery {
                Some(status) => Some(modelled_enum_value(
                    "OptimizedSharedDelivery",
                    status,
                    crate::ops::types::FEATURE_STATUS_VALUES,
                )?),
                None => None,
            },
        }),
        None => None,
    };
    Ok(crate::ops::types::VdmOptions {
        dashboard_options,
        guardian_options,
    })
}

/// How this service words the refusal of an `EventDestinationDefinition` naming more than
/// one destination object: entirely fixed text, carrying no value of the request.
pub const ONE_DESTINATION_PER_DEFINITION: &str =
    "Please provide only one destination with each request. Either a Firehose Destination or a \
     Cloudwatch Destination or an SNS Destination or an EventBridge Destination.";

/// How this service words the refusal of an `EventDestinationDefinition` naming no
/// destination object at all: entirely fixed text, carrying no value of the request.
pub const NO_DESTINATION_PROVIDED: &str = "Event destination is not provided.";

/// How many destination objects `definition` names.
///
/// `EventDestinationDefinition` carries one optional member per destination KIND
/// (`smithy_query(query="shape",shape="EventDestinationDefinition")`), and the definition
/// describes ONE place the configuration set's events are delivered to, so the destination
/// it names is the one member it states.
fn named_destination_count(definition: &crate::ops::types::EventDestinationDefinition) -> usize {
    [
        definition.cloud_watch_destination.is_some(),
        definition.kinesis_firehose_destination.is_some(),
        definition.sns_destination.is_some(),
        definition.event_bridge_destination.is_some(),
        definition.pinpoint_destination.is_some(),
    ]
    .into_iter()
    .filter(|named| *named)
    .count()
}

/// `definition` once every enum-valued member in it carries one of the model's own
/// values for that member, every destination object it carries names a resource this
/// service can publish to at all, and the dimensions a CloudWatch destination declares are
/// ones it could publish under ([`super::checked_cloud_watch_dimensions`]), and the message
/// naming the offending member otherwise.
///
/// One check for every operation that takes an `EventDestinationDefinition`, so the
/// create of a destination and an update of the same destination cannot accept
/// different values. The value sets are the generated consts, so they follow the
/// model.
pub fn checked_event_destination_definition(
    definition: crate::ops::types::EventDestinationDefinition,
) -> Result<crate::ops::types::EventDestinationDefinition, String> {
    // What the definition DELIVERS to is read first, because the number of destinations it
    // names is a fault of the definition as a whole rather than of any one member's value: an
    // event destination is ONE place the set's events are delivered to, so a definition naming
    // none names nothing to deliver to and one naming several names no single destination,
    // and either way the request is refused before anything is stored.
    match named_destination_count(&definition) {
        1 => {}
        0 => return Err(NO_DESTINATION_PROVIDED.to_string()),
        _ => return Err(ONE_DESTINATION_PER_DEFINITION.to_string()),
    }
    // An EventBridge destination names the bus the set's events are published onto, and
    // this service publishes them onto the account's DEFAULT bus alone, so a destination
    // naming any other bus is one no event could ever arrive on and the request is refused
    // before anything is stored. The bus rule itself lives with that destination kind
    // ([`super::event_publication::event_bridge`]).
    if let Some(refusal) = definition
        .event_bridge_destination
        .as_ref()
        .and_then(super::event_publication::event_bridge::unsupported_bus_refusal)
    {
        return Err(refusal.to_string());
    }
    let matching_event_types = match definition.matching_event_types {
        Some(event_types) => Some(
            event_types
                .into_iter()
                .map(|event_type| {
                    modelled_enum_value(
                        "MatchingEventTypes",
                        event_type,
                        crate::ops::types::EVENT_TYPE_VALUES,
                    )
                })
                .collect::<Result<Vec<_>, _>>()?,
        ),
        None => None,
    };
    let cloud_watch_destination = match definition.cloud_watch_destination {
        Some(destination) => {
            // A CloudWatch destination publishes its events under exactly the dimensions
            // it DECLARES, so a declaration outside the rules those dimensions are held
            // to — how many there may be, and what each one's name and default value may
            // hold ([`super::cloud_watch_dimensions`]) — is one no event could ever be
            // published under, and the request is refused before anything is stored.
            super::checked_cloud_watch_dimensions(&destination.dimension_configurations)?;
            Some(crate::ops::types::CloudWatchDestination {
                dimension_configurations: destination
                    .dimension_configurations
                    .into_iter()
                    .map(|dimension| {
                        Ok(crate::ops::types::CloudWatchDimensionConfiguration {
                            dimension_value_source: modelled_enum_value(
                                "CloudWatchDestination.DimensionConfigurations.DimensionValueSource",
                                dimension.dimension_value_source,
                                crate::ops::types::DIMENSION_VALUE_SOURCE_VALUES,
                            )?,
                            ..dimension
                        })
                    })
                    .collect::<Result<Vec<_>, String>>()?,
            })
        }
        None => None,
    };
    Ok(crate::ops::types::EventDestinationDefinition {
        matching_event_types,
        cloud_watch_destination,
        ..definition
    })
}

/// Whether the account has VERIFIED a domain identity covering `domain`, which is what a
/// configuration set's custom open- and click-tracking domain has to be.
///
/// `TrackingOptions$CustomRedirectDomain` is "the domain to use for tracking open and
/// click events": SES rewrites a tracked link to a URL under that domain and serves the
/// redirect from it, so the account has to have proved it owns the name before a set may
/// be configured with it — an unverified one would serve nothing. Ownership of a domain is
/// proved by verifying a domain identity for it, and a verified domain identity speaks for
/// that domain and every domain under it (the same reading of one that authorises a send,
/// [`ComAmazonawsSesv2SimpleemailserviceV2State::sending_identity_in`]), so the most specific
/// verified domain identity covering the tracking name is what admits it. Verification is
/// a state the clock moves, so settle the store before reading this
/// ([`ComAmazonawsSesv2SimpleemailserviceV2State::settle`]).
///
/// `region` is the Region the call executes in: an email identity belongs to one Region, so
/// only the identities THAT Region holds prove ownership for a set created in it.
pub fn tracking_domain_is_verified(
    store: &ComAmazonawsSesv2SimpleemailserviceV2State,
    region: &str,
    domain: &str,
) -> bool {
    let tracked = domain_key(domain);
    store.identities_in(region).any(|(_, identity)| {
        identity.identity_kind == IdentityKind::Domain
            && identity.verification_status == SesStatus::Success
            && domain_covers(&domain_key(&identity.name), &tracked)
    })
}

/// How this service words `BadRequestException` for a custom tracking domain the account
/// has not verified ([`tracking_domain_is_verified`]).
///
/// Stated once for every operation that writes a configuration set's tracking options, so
/// the refusal reads the same whichever of them the request reached. The fixed text is
/// `Domain <` + `> is not verified under this account.`; the one variable part is the
/// domain, as the request spelled it.
pub fn tracking_domain_not_verified(domain: &str) -> String {
    format!("Domain <{domain}> is not verified under this account.")
}
