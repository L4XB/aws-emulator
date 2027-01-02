// SPDX-License-Identifier: CC0-1.0

//! The CONNECTION TYPES a connection of this account may be created with, and the clause a
//! value outside them is refused with.
//!
//! One statement of that set, because it belongs to the `ConnectionInput$ConnectionType`
//! member and not to one operation: the create, the update and the connection test all read a
//! connection's definition, so all three admit and refuse the same values.
//!
//! WHAT DECIDES THE SET. Two things, and the second is why the member is taken off the
//! boundary's value-set check (`skip_validation` on `ConnectionInput` in `src/ops/types/`) and
//! judged by the operation that reads it:
//!
//! * the connector types the service itself publishes, which is the value set the model
//!   declares for the type ([`MODEL_DECLARED_CONNECTION_TYPES`]); and
//! * the CUSTOM connector types THIS ACCOUNT registered
//!   (`RegisterConnectionType`, [`crate::state::RegisteredConnectionTypeEntry`]) — a set no
//!   enumerated type can hold, because a caller writes it at runtime: "this unique identifier
//!   can be used to reference the connection type in other Glue operations", so the name a
//!   registration wrote is a name a create may state, and the name of a type that has since
//!   been DELETED is not — while the connections already created with it stay exactly as they
//!   were, the registration being a record of the TYPE and not of the connections.
//!
//! WHICH REFUSAL a value outside the set earns follows from the NAMESPACE the name is in
//! ([`ConnectionTypeRefusal`]), the same split every read of a connection type makes: a name of
//! the custom namespace is resolved against the account's own registry and its absence is
//! stated as a type that does not exist, while a name outside that namespace could only have
//! come from the value set the model declares and is refused as a value outside it.

use ::smithy_server_runtime::{Refusal, Violation, ViolationKind};

use crate::state::ComAmazonawsGlueAwsglueState;

/// `com.amazonaws.glue#ConnectionType` as this checkout's model declares it: the GENERATED,
/// model-derived value set, so a connector the model gains reaches this set with the model and
/// nothing of the model is re-typed here.
pub const MODEL_DECLARED_CONNECTION_TYPES: &[&str] = crate::ops::types::CONNECTION_TYPE_VALUES;

/// Whether `connection_type` names a type a connection may be created with in the account
/// `store` holds: one the model declares, or one this account registered.
///
/// Compared exactly, as a value set is: a connector named in another case is a different value
/// and is refused rather than folded, which is what the recorded refusal of a lower-case
/// spelling of a published type shows.
#[must_use]
pub fn is_accepted_connection_type(
    store: &ComAmazonawsGlueAwsglueState,
    connection_type: &str,
) -> bool {
    MODEL_DECLARED_CONNECTION_TYPES.contains(&connection_type)
        || store.registered_connection_type(connection_type).is_some()
}

/// How a connection type outside [`is_accepted_connection_type`] is refused, which depends on
/// the NAMESPACE the name belongs to — the same split every read of a connection type makes
/// ([`crate::state::is_custom_connection_type`], `src/ops/describe_connection_type.rs`).
///
/// Each variant carries the whole sentence its refusal states; the error CLASS is the
/// operation's own, so the handler that matches this picks the modelled error it answers with.
#[derive(Debug)]
pub enum ConnectionTypeRefusal {
    /// The type is ABSENT from the namespace the name belongs to, stated in that namespace's
    /// own wording of an absence — for the CUSTOM namespace, a name this account holds no
    /// registration under (one nothing ever registered and one a `DeleteConnectionType`
    /// removed alike), which is the account's own registry rather than a value set of the
    /// model, so the name is resolved against it and its absence is stated as a type that is
    /// NOT THERE ([`crate::state::messages::CONNECTION_TYPE_DOES_NOT_EXIST`], the sentence a
    /// read of such a name answers, which names nothing of the request).
    Absent(String),
    /// A name OUTSIDE that namespace that names no connector the service publishes: nothing
    /// can register such a name, so the value had to come from the set the model declares and
    /// the refusal is the boundary's own constraint clause over that set.
    OutsideValueSet(String),
}

/// The refusal a connection type outside [`is_accepted_connection_type`] earns — stated at
/// `member_path` where it is a constraint clause — or `None` for a definition naming a type
/// this account can use.
///
/// WHICH refusal follows from the namespace, exactly as it does for a READ of the type: a name
/// carrying the prefix a registration must name its type with is resolved against this
/// account's own registry ([`crate::state::is_custom_connection_type`]), so one it holds no
/// record under names a type that does not exist rather than a value outside an enumerated
/// set — a custom type is written at runtime and no closed value set can hold it, which is why
/// a model-level enum clause would state a requirement this member does not have. A name
/// outside that namespace can only be one of the connectors the service publishes, which is
/// the value set the model declares, so that one IS the clause.
///
/// The clause is AWS's own validation-error envelope over the one requirement that fired,
/// naming the value the caller submitted, the member path it was sent at and the value set it
/// had to come from — built through the one renderer this service words a constraint clause
/// with (`crate::service::glue_constraint_refusal`, reached the way the sibling check
/// [`crate::service::worker_types::worker_type_refusal`] reaches it), so a clause this service
/// states itself reads like one the boundary states for a constraint it does check.
///
/// The set the CLAUSE enumerates is the type's own ([`MODEL_DECLARED_CONNECTION_TYPES`]) and
/// not the account's: a custom type is a record of ONE account, so naming the registered names
/// in the refusal would disclose them to every caller that mistypes a connector's name.
///
/// The value is quoted back under the ceiling every clause of this emulator quotes one under
/// (`service_common::validation::quoted_echo`), so no refusal is sized by the request; the
/// CHECK itself is always made against the bytes the caller sent.
#[must_use]
pub fn connection_type_refusal(
    store: &ComAmazonawsGlueAwsglueState,
    member_path: &str,
    connection_type: &str,
) -> Option<ConnectionTypeRefusal> {
    if is_accepted_connection_type(store, connection_type) {
        return None;
    }
    if crate::state::is_custom_connection_type(connection_type) {
        return Some(ConnectionTypeRefusal::Absent(
            crate::state::messages::CONNECTION_TYPE_DOES_NOT_EXIST.to_string(),
        ));
    }
    let clause = crate::service::glue_constraint_refusal(&Refusal::Invalid(vec![Violation {
        path: member_path.to_string(),
        kind: ViolationKind::EnumValue(
            MODEL_DECLARED_CONNECTION_TYPES
                .iter()
                .map(|value| (*value).to_string())
                .collect(),
        ),
        value: Some(::service_common::validation::quoted_echo(connection_type).into_owned()),
        sensitive: false,
    }]))
    .map(|refused| refused.message);
    Some(match clause {
        Some(message) => ConnectionTypeRefusal::OutsideValueSet(message),
        // The renderer states every clause it is handed, so nothing reaches this arm; it
        // REFUSES rather than admits all the same — with the sentence THIS namespace words an
        // absence in ([`crate::state::messages::CONNECTION_TYPE_NOT_AVAILABLE`], what a read of
        // such a name answers) — so a type outside the set this account can use can never be
        // accepted because a rendering produced no sentence.
        None => ConnectionTypeRefusal::Absent(
            crate::state::messages::CONNECTION_TYPE_NOT_AVAILABLE.to_string(),
        ),
    })
}
