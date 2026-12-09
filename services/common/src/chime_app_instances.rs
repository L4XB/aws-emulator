// SPDX-License-Identifier: CC0-1.0

//! The APP-INSTANCE directory the Amazon Chime SDK family shares: which app instances this
//! emulator holds, and which ones it HELD and no longer does.
//!
//! An `AppInstance` is a resource of ONE service — Chime SDK Identity creates it and
//! deletes it — while it is the SCOPE another service's requests are addressed in: every
//! Chime SDK Messaging route under `/app-instances/{AppInstanceArn}/…` is a call about one
//! app instance, and such a call can only be answered against the app instance that
//! actually exists. The messaging service cannot read the identity service's own store,
//! because the engine keys state by TYPE, so the identity service PUBLISHES each app
//! instance here and the sibling that resolves one reads it. Without that hand-off an ARN
//! nothing ever created is indistinguishable from an app instance that exists and holds
//! nothing, and a deleted app instance goes on being served as a live one.
//!
//! Three standings a reader can meet ([`AppInstanceStanding`]), because the refusals they
//! earn differ: an app instance the owner HOLDS, one the owner has WITHDRAWN — deleted, or
//! otherwise no longer serving requests — and an ARN nothing was ever published under. What
//! each standing is refused with is the READER's to word, out of the shapes its own model
//! declares: nothing here names a wire shape, a status or a sentence, exactly as the
//! family's other shared directories ([`crate::chime_app_instance_admins`],
//! [`crate::chime_identity_names`], [`crate::chime_tags`]) hold facts rather than answers.
//!
//! The owning service's own record stays the authority — this is the index it keeps in step
//! with it on every create and delete, so an app instance a caller just created is
//! resolvable on the next read and a deleted one leaves a withdrawal behind rather than
//! nothing at all.
//!
//! Both halves are BOUNDED — see [`MAX_PUBLISHED_APP_INSTANCES`] and
//! [`MAX_WITHDRAWN_APP_INSTANCES`] — so a caller looping on create and delete cannot grow
//! either without end; the oldest entry is dropped first, which keeps the app instances a
//! live workflow just created, and the ones it just deleted, answered as they are.

use std::collections::{BTreeSet, VecDeque};

/// How many app instances the directory holds at once.
///
/// An EMULATOR ceiling, not an AWS quota, and a structural safety net rather than a bound a
/// workflow can reach: a held entry is dropped the moment the owner stops holding the app
/// instance ([`ChimeAppInstanceDirectory::withdraw`],
/// [`ChimeAppInstanceDirectory::forget`]), so the held half's size is the number of app
/// instances the owning service holds LIVE — and that service caps those far below this on
/// its own, refusing a create past its maximum, so this eviction cannot drop an instance it
/// still holds. The bound is here because the directory lives in memory for the lifetime of
/// the process and a publisher with no cap of its own would otherwise grow it without end;
/// past it the OLDEST entry is dropped — never a newer one — so the app instances a running
/// workflow just created are always still resolvable.
pub const MAX_PUBLISHED_APP_INSTANCES: usize = 10_000;

/// How many WITHDRAWN app instances the directory remembers.
///
/// Bounded for the same reason and in the same way: the record grows by one ARN per delete
/// and is released by no client call, so past the bound the OLDEST withdrawal is forgotten
/// and that ARN reads as one nothing was ever published under
/// ([`AppInstanceStanding::Unpublished`]) — which is the standing it was in before the app
/// instance existed.
pub const MAX_WITHDRAWN_APP_INSTANCES: usize = MAX_PUBLISHED_APP_INSTANCES;

/// What the directory answers about one app-instance ARN.
///
/// The STANDING, not a refusal: which error shape, status and sentence each standing earns
/// is a fact about the model of the service SERVING the call, so the reader words it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppInstanceStanding {
    /// The owning service holds an app instance under that ARN now, so a call addressed in
    /// its scope has an app instance to be answered against.
    Held,
    /// The owning service HELD one and no longer does: the app instance has been deleted, so
    /// its scope no longer serves requests.
    Withdrawn,
    /// Nothing was ever published under that ARN here: no app instance of this emulator
    /// carries it.
    Unpublished,
}

/// The directory itself: the ARN of every app instance this emulator holds, and of every one
/// it has stopped holding.
///
/// `BTreeSet` (not `HashSet`) so a reader that walks either half walks it in a stable key
/// order rather than a per-process random one.
#[derive(Debug, Default)]
pub struct ChimeAppInstanceDirectory {
    held: BTreeSet<String>,
    /// The order the held entries were first published in, so the oldest can be dropped
    /// first.
    held_order: VecDeque<String>,
    withdrawn: BTreeSet<String>,
    /// The order the ARNs were withdrawn in, so the oldest can be dropped first.
    withdrawn_order: VecDeque<String>,
}

impl ChimeAppInstanceDirectory {
    /// Publish `app_instance_arn` as an app instance this emulator HOLDS — what the owning
    /// service does when a caller creates one.
    ///
    /// It clears any withdrawal the directory held for that ARN, so an ARN published again
    /// stands as held rather than as the deleted instance it once named. Past
    /// [`MAX_PUBLISHED_APP_INSTANCES`] the oldest entry is dropped.
    pub fn publish(&mut self, app_instance_arn: &str) {
        self.readmit(app_instance_arn);
        if self.held.insert(app_instance_arn.to_string()) {
            self.held_order.push_back(app_instance_arn.to_string());
            while self.held_order.len() > MAX_PUBLISHED_APP_INSTANCES {
                if let Some(oldest) = self.held_order.pop_front() {
                    self.held.remove(&oldest);
                }
            }
        }
    }

    /// Record that the owning service has stopped holding `app_instance_arn` — what it does
    /// when a caller deletes the app instance — and answer whether the directory held it.
    ///
    /// The ARN is WITHDRAWN rather than merely forgotten, because the sibling serving the
    /// next call in that scope cannot read the owner's store and would otherwise take the
    /// ARN at its word: a withdrawal is what tells a deleted app instance apart from one
    /// this emulator never created. Past [`MAX_WITHDRAWN_APP_INSTANCES`] the oldest
    /// withdrawal is forgotten.
    pub fn withdraw(&mut self, app_instance_arn: &str) -> bool {
        let was_held = self.forget(app_instance_arn);
        if self.withdrawn.insert(app_instance_arn.to_string()) {
            self.withdrawn_order
                .push_back(app_instance_arn.to_string());
            while self.withdrawn_order.len() > MAX_WITHDRAWN_APP_INSTANCES {
                if let Some(oldest) = self.withdrawn_order.pop_front() {
                    self.withdrawn.remove(&oldest);
                }
            }
        }
        was_held
    }

    /// Drop `app_instance_arn` from the held half WITHOUT recording a withdrawal, and answer
    /// whether it was there — what the owning service calls when a create it had already
    /// published is rolled back, so an app instance no caller was ever handed leaves nothing
    /// behind.
    pub fn forget(&mut self, app_instance_arn: &str) -> bool {
        if !self.held.remove(app_instance_arn) {
            return false;
        }
        self.held_order.retain(|held| held != app_instance_arn);
        true
    }

    /// Drop the withdrawal the directory holds for `app_instance_arn`, and answer whether it
    /// held one.
    ///
    /// The eviction order is walked only for an ARN the directory actually held, so the
    /// ordinary publish of a fresh ARN costs a set lookup rather than a walk of the whole
    /// order.
    pub fn readmit(&mut self, app_instance_arn: &str) -> bool {
        if !self.withdrawn.remove(app_instance_arn) {
            return false;
        }
        self.withdrawn_order
            .retain(|withdrawn| withdrawn != app_instance_arn);
        true
    }

    /// What the directory says about `app_instance_arn`.
    ///
    /// A held ARN answers [`AppInstanceStanding::Held`] whatever else it may also be recorded
    /// as, so a re-published ARN is never reported as withdrawn.
    #[must_use]
    pub fn standing_of(&self, app_instance_arn: &str) -> AppInstanceStanding {
        if self.held.contains(app_instance_arn) {
            AppInstanceStanding::Held
        } else if self.withdrawn.contains(app_instance_arn) {
            AppInstanceStanding::Withdrawn
        } else {
            AppInstanceStanding::Unpublished
        }
    }

    /// Whether the directory holds an app instance under `app_instance_arn` now.
    #[must_use]
    pub fn holds(&self, app_instance_arn: &str) -> bool {
        self.standing_of(app_instance_arn) == AppInstanceStanding::Held
    }

    /// How many app instances the directory holds at once — the held half's size.
    #[must_use]
    pub fn published_app_instances(&self) -> usize {
        self.held.len()
    }

    /// How many withdrawals it remembers.
    #[must_use]
    pub fn withdrawn_app_instances(&self) -> usize {
        self.withdrawn.len()
    }
}

#[cfg(test)]
mod tests {
    //! The directory over what the hand-off generalises over: an app instance published and
    //! read back, one withdrawn, an ARN nothing published, a rolled-back create, an ARN
    //! published again after a withdrawal, and both capacity bounds.

    use super::*;

    fn instance(id: &str) -> String {
        format!("arn:aws:chime:us-east-1:000000000000:app-instance/{id}")
    }

    #[test]
    fn each_standing_is_read_back_as_the_owner_recorded_it() {
        let mut directory = ChimeAppInstanceDirectory::default();
        directory.publish(&instance("held"));
        directory.publish(&instance("gone"));
        assert!(
            directory.withdraw(&instance("gone")),
            "case {:?}: expected the directory to have held the app instance",
            "withdrawing a published app instance"
        );

        // Rows: the three standings a reader can meet, which earn three different answers.
        for (case, id, standing, holds) in [
            ("an app instance the owner holds", "held", AppInstanceStanding::Held, true),
            (
                "an app instance the owner has withdrawn",
                "gone",
                AppInstanceStanding::Withdrawn,
                false,
            ),
            (
                "an ARN nothing was ever published under",
                "never-created",
                AppInstanceStanding::Unpublished,
                false,
            ),
        ] {
            let actual = (
                directory.standing_of(&instance(id)),
                directory.holds(&instance(id)),
            );
            assert_eq!(
                actual,
                (standing, holds),
                "case {case:?}: expected {:?}, got {actual:?}",
                (standing, holds)
            );
        }

        assert!(
            !directory.withdraw(&instance("never-created")),
            "case {:?}: expected the directory to have held nothing",
            "withdrawing an ARN nothing published"
        );
    }

    #[test]
    fn a_rolled_back_create_leaves_nothing_and_a_republished_arn_stands_as_held() {
        let mut directory = ChimeAppInstanceDirectory::default();

        directory.publish(&instance("rolled-back"));
        assert!(
            directory.forget(&instance("rolled-back")),
            "case {:?}: expected the directory to have held the app instance",
            "a create rolled back"
        );
        let actual = directory.standing_of(&instance("rolled-back"));
        assert_eq!(
            actual,
            AppInstanceStanding::Unpublished,
            "case {:?}: expected no withdrawal left behind, got {actual:?}",
            "a create rolled back"
        );

        directory.publish(&instance("reused"));
        directory.withdraw(&instance("reused"));
        directory.publish(&instance("reused"));
        let actual = directory.standing_of(&instance("reused"));
        assert_eq!(
            actual,
            AppInstanceStanding::Held,
            "case {:?}: expected the ARN to stand as held again, got {actual:?}",
            "an ARN published again after a withdrawal"
        );
        assert_eq!(
            directory.withdrawn_app_instances(),
            0,
            "case {:?}: expected the withdrawal cleared, got {}",
            "an ARN published again after a withdrawal",
            directory.withdrawn_app_instances()
        );
    }

    #[test]
    fn both_halves_stay_inside_their_capacity_bounds() {
        let mut directory = ChimeAppInstanceDirectory::default();
        for index in 0..=MAX_PUBLISHED_APP_INSTANCES {
            directory.publish(&instance(&format!("ai{index:06}")));
        }
        assert_eq!(
            directory.published_app_instances(),
            MAX_PUBLISHED_APP_INSTANCES,
            "case {:?}: expected the held half to stay at its bound, got {}",
            "one app instance past capacity",
            directory.published_app_instances()
        );
        let actual = directory.standing_of(&instance("ai000000"));
        assert_eq!(
            actual,
            AppInstanceStanding::Unpublished,
            "case {:?}: expected the oldest entry dropped, got {actual:?}",
            "one app instance past capacity"
        );
        let newest = instance(&format!("ai{MAX_PUBLISHED_APP_INSTANCES:06}"));
        assert!(
            directory.holds(&newest),
            "case {:?}: expected the newest entry kept",
            "one app instance past capacity"
        );

        let mut directory = ChimeAppInstanceDirectory::default();
        for index in 0..=MAX_WITHDRAWN_APP_INSTANCES {
            let arn = instance(&format!("gone{index:06}"));
            directory.publish(&arn);
            directory.withdraw(&arn);
        }
        assert_eq!(
            directory.withdrawn_app_instances(),
            MAX_WITHDRAWN_APP_INSTANCES,
            "case {:?}: expected the withdrawn half to stay at its bound, got {}",
            "one withdrawal past capacity",
            directory.withdrawn_app_instances()
        );
        let actual = directory.standing_of(&instance("gone000000"));
        assert_eq!(
            actual,
            AppInstanceStanding::Unpublished,
            "case {:?}: expected the oldest withdrawal forgotten, got {actual:?}",
            "one withdrawal past capacity"
        );
        let newest = instance(&format!("gone{MAX_WITHDRAWN_APP_INSTANCES:06}"));
        let actual = directory.standing_of(&newest);
        assert_eq!(
            actual,
            AppInstanceStanding::Withdrawn,
            "case {:?}: expected the newest withdrawal kept, got {actual:?}",
            "one withdrawal past capacity"
        );
    }
}
