// SPDX-License-Identifier: CC0-1.0

//! How a refusal the store states ([`super::StateError`]) becomes the modelled error an
//! operation answers with — stated ONCE, for every handler that reaches into the store.
//!
//! The generated error enums are per-operation types, so the SHAPES an operation can
//! answer with are named by that operation; the CLASSIFICATION — which store refusal
//! becomes which class of modelled error, and what a lookup failure becomes on an
//! operation whose model declares no not-found shape — is one rule and lives here. A
//! handler maps a store refusal with [`modelled`], and names its own shapes by
//! implementing [`StateRefusal`] for its modelled error enum.

use super::StateError;

/// The modelled shapes one operation states a store refusal with.
///
/// Implemented on an operation's `#[operation_error]` enum, so each operation names the
/// shapes its OWN model declares and nothing more: the two constructors below are the
/// ones every operation of this service that reaches the store has, and
/// [`resource_not_found`](Self::resource_not_found) is overridden only by an operation
/// whose model declares a not-found shape.
pub trait StateRefusal: Sized {
    /// This operation's `ValidationException`, carrying `message`.
    fn validation(message: String) -> Self;

    /// This operation's `InternalServerException`, carrying `message`.
    fn internal_server(message: String) -> Self;

    /// This operation's not-found error, carrying `message`.
    ///
    /// The default is [`internal_server`](Self::internal_server): an operation whose
    /// model declares no not-found shape has no way to report an absent resource, and a
    /// lookup failure reaching such an operation is this emulator's own fault rather
    /// than a request the caller can fix — so it is reported as a server fault instead
    /// of being re-coded as a client error the model does not list. An operation that
    /// DOES address one resource overrides this with the shape its model declares.
    fn resource_not_found(message: String) -> Self {
        Self::internal_server(message)
    }
}

/// Classify `error` onto the error channel of the operation that is being served.
///
/// A malformed request the model cannot refuse on its own — a pagination cursor this
/// endpoint never issued, a filter naming no member of the listed resource — is the
/// operation's `ValidationException`; a lookup that addressed no resource is its
/// not-found shape where its model declares one and its `InternalServerException` where
/// it does not ([`StateRefusal::resource_not_found`]). The message travels exactly as the
/// store worded it, so where a refusal is stated does not change what it says.
pub fn modelled<E: StateRefusal>(error: StateError) -> crate::scaffolded::Scaffolded<E> {
    crate::scaffolded::Scaffolded::Modeled(match error {
        StateError::NotFound(message) => E::resource_not_found(message),
        StateError::Validation(message) => E::validation(message),
    })
}

#[cfg(test)]
mod tests {
    use super::{modelled, StateRefusal};
    use crate::state::StateError;
    use smithy_server_runtime::OperationError;

    use crate::ops::deregister_subscription_provider::DeregisterSubscriptionProviderErrorModeled;
    use crate::ops::get_registered_subscription_provider::GetRegisteredSubscriptionProviderErrorModeled;
    use crate::ops::list_linux_subscription_instances::ListLinuxSubscriptionInstancesErrorModeled;
    use crate::ops::list_linux_subscriptions::ListLinuxSubscriptionsErrorModeled;
    use crate::ops::list_registered_subscription_providers::ListRegisteredSubscriptionProvidersErrorModeled;

    /// The wire identity of a classified refusal: the error code a client branches on and
    /// the HTTP status beside it.
    type WireIdentity = (&'static str, u16);

    /// The wire identity `error` is classified to on the error channel of the operation
    /// `E` belongs to.
    fn classified<E: StateRefusal + OperationError>(error: StateError) -> WireIdentity {
        let channel = modelled::<E>(error);
        (channel.shape_name(), channel.http_status())
    }

    /// A malformed request the store refuses is every operation's `ValidationException`,
    /// and a lookup that found nothing is the not-found shape of the operations whose
    /// model declares one and the server fault of those that do not — the branch no call
    /// to a paged list can reach, because the lists address no single resource.
    #[test]
    fn each_operation_states_the_one_classification_with_its_own_shapes() {
        let message = || "a refusal the store worded".to_string();
        let cases: &[(&str, WireIdentity, WireIdentity)] = &[
            (
                "ListLinuxSubscriptionInstances",
                classified::<ListLinuxSubscriptionInstancesErrorModeled>(StateError::Validation(
                    message(),
                )),
                classified::<ListLinuxSubscriptionInstancesErrorModeled>(StateError::NotFound(
                    message(),
                )),
            ),
            (
                "ListLinuxSubscriptions",
                classified::<ListLinuxSubscriptionsErrorModeled>(StateError::Validation(message())),
                classified::<ListLinuxSubscriptionsErrorModeled>(StateError::NotFound(message())),
            ),
            (
                "ListRegisteredSubscriptionProviders",
                classified::<ListRegisteredSubscriptionProvidersErrorModeled>(
                    StateError::Validation(message()),
                ),
                classified::<ListRegisteredSubscriptionProvidersErrorModeled>(
                    StateError::NotFound(message()),
                ),
            ),
            (
                "GetRegisteredSubscriptionProvider",
                classified::<GetRegisteredSubscriptionProviderErrorModeled>(
                    StateError::Validation(message()),
                ),
                classified::<GetRegisteredSubscriptionProviderErrorModeled>(StateError::NotFound(
                    message(),
                )),
            ),
            (
                "DeregisterSubscriptionProvider",
                classified::<DeregisterSubscriptionProviderErrorModeled>(StateError::Validation(
                    message(),
                )),
                classified::<DeregisterSubscriptionProviderErrorModeled>(StateError::NotFound(
                    message(),
                )),
            ),
        ];
        // The operations that address ONE registration; every other one addresses a list.
        let addresses_one_resource = [
            "GetRegisteredSubscriptionProvider",
            "DeregisterSubscriptionProvider",
        ];
        for (case, validation, lookup) in cases {
            assert_eq!(
                *validation,
                ("ValidationException", 400),
                "case {case:?}: expected the modelled ValidationException, got {validation:?}"
            );
            let expected = if addresses_one_resource.contains(case) {
                ("ResourceNotFoundException", 400)
            } else {
                ("InternalServerException", 500)
            };
            assert_eq!(
                *lookup, expected,
                "case {case:?}: expected {expected:?} for a lookup that found nothing, got \
                 {lookup:?}"
            );
        }
    }

    /// The sentence the store worded travels unchanged through the classification, so
    /// where a refusal is turned into a modelled error does not change what it says.
    #[test]
    fn the_stores_own_sentence_is_what_the_modelled_error_carries() {
        for (case, error) in [
            ("a malformed request", StateError::Validation("why".into())),
            ("a lookup that found nothing", StateError::NotFound("why".into())),
        ] {
            let channel = modelled::<GetRegisteredSubscriptionProviderErrorModeled>(error);
            let rendered = format!("{channel}");
            assert!(
                rendered.ends_with("why"),
                "case {case:?}: expected the store's sentence, got {rendered:?}"
            );
        }
    }
}
