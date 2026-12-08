// SPDX-License-Identifier: CC0-1.0

//! What a stored policy `Principal` naming an IAM entity of this account READS BACK AS once
//! that entity is no longer held at the ARN the statement was written with.
//!
//! "If you delete the principal entity, the principal ID in the policy is no longer valid" (IAM
//! User Guide, *Principals*). The value a policy reports for an entity ARN therefore FOLLOWS the
//! entity rather than being frozen at the text a caller submitted:
//!
//! * while the account holds no entity at that ARN, the value is that entity's own unique id — a
//!   role's `RoleId`, a user's `UserId` — which names the entity that is gone and nothing else,
//!   so a client reading the document can see the grant addresses nobody;
//! * once the account holds an entity at that ARN again, the value is the ARN once more.
//!
//! RECORDED behaviour (the behavioral corpus `simparity-behavioral-aws-v1`, the trust-policy
//! principal fixtures): the trust policy of a role that named a deleted role reads back that
//! role's `RoleId`, and a role created again AT THE SAME ARN relinks the stored principal back to
//! the ARN — which is why this is stated as a rendering that follows the entity rather than as a
//! one-way rewrite of the document.
//!
//! The rule is about the ENTITY's lifecycle rather than about saving a policy, which is why it
//! lives here rather than beside [`super::trust_policy`]: its two writers are the calls that take
//! an entity away from an ARN (`DeleteRole`, `DeleteUser`, `DeleteServiceLinkedRole`, and the
//! `UpdateUser` rename, which moves a user to another ARN) and the calls that put one there
//! (`CreateRole`, `CreateUser`, `AcquireRole`, `CreateServiceLinkedRole`, and the provision on
//! demand `UpdateRoleDescription` makes). `DeleteGroup` is not one of them: a group is not a
//! principal a policy may name.
//!
//! Where the account HOLDS a stored principal is the trust policy of each of its roles
//! ([`Role::assume_role_policy_document`](crate::ops::types::Role::assume_role_policy_document)),
//! so that is what both directions walk; the readers of a role report the stored text and need no
//! knowledge of this rule.

use super::*;

/// The most ARNs of DELETED entities one account remembers a unique id for
/// ([`ComAmazonawsIamAwsidentitymanagementv20100508State::deleted_entity_unique_ids`]).
///
/// A ceiling of this emulator's own rather than one AWS states: an entity created at an ARN takes
/// that ARN's entry away, so the map only grows with the distinct ARNs an account has deleted and
/// not created again, and this keeps a caller that deletes entity after entity under distinct
/// names from growing it without a bound. Well above the roles and users one account may hold at
/// once, so no realistic sequence of deletes reaches it.
pub const MAX_DELETED_ENTITY_IDS: usize = 5_000;

impl ComAmazonawsIamAwsidentitymanagementv20100508State {
    /// Record that the entity at `arn` is GONE and that the account held it under `unique_id`:
    /// every stored `Principal` naming that ARN is written as the unique id, and the id is
    /// remembered under the ARN so an entity created there again can take the ARN back
    /// ([`Self::relink_recreated_entity`]).
    ///
    /// The id is passed IN rather than looked up because by the time this runs the entity is
    /// gone, and nothing could resolve it again.
    pub fn record_deleted_entity(&mut self, arn: &str, unique_id: &str) {
        self.rewrite_trust_policy_principals(arn, unique_id);
        // Past the ceiling an entry gives way — the one under the LEXICOGRAPHICALLY FIRST ARN,
        // because that is the order this map is keyed in and the record carries no instant to
        // order by; an ARN whose entry has gone reads back as the ARN it was written as, which
        // is what a document naming an entity this account never held does. The entry being
        // recorded is always recorded.
        while !self.deleted_entity_unique_ids.contains_key(arn)
            && self.deleted_entity_unique_ids.len() >= MAX_DELETED_ENTITY_IDS
        {
            let Some(first) = self.deleted_entity_unique_ids.keys().next().cloned() else {
                break;
            };
            self.deleted_entity_unique_ids.remove(&first);
        }
        self.deleted_entity_unique_ids
            .insert(arn.to_string(), unique_id.to_string());
    }

    /// Record that the account holds an entity at `arn` AGAIN: every stored `Principal` that was
    /// written as the deleted entity's unique id takes the ARN back, and the id is forgotten.
    ///
    /// The other direction of [`Self::record_deleted_entity`]. Does nothing for an ARN the
    /// account remembers no deleted entity at, which is every create of an entity at a fresh
    /// ARN.
    pub fn relink_recreated_entity(&mut self, arn: &str) {
        let Some(unique_id) = self.deleted_entity_unique_ids.remove(arn) else {
            return;
        };
        self.rewrite_trust_policy_principals(&unique_id, arn);
    }

    /// Write every ACCOUNT principal of every role's trust policy whose value is `from` as `to`:
    /// the one walk both directions of the rule above are made by.
    ///
    /// A document that does not carry the value at all is left alone, so a rewrite costs nothing
    /// for the roles it does not concern and cannot perturb their stored text.
    fn rewrite_trust_policy_principals(&mut self, from: &str, to: &str) {
        for role in self.roles.values_mut() {
            let Some(document) = role.assume_role_policy_document.as_deref() else {
                continue;
            };
            if !document.contains(from) {
                continue;
            }
            role.assume_role_policy_document =
                Some(trust_policy_principal_written_as(document, from, to));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the record of a deleted entity is bounded, and recording one past the ceiling keeps
    /// the entry being recorded while giving up one that was already held.
    #[test]
    fn the_record_of_deleted_entities_is_bounded() {
        let mut account = ComAmazonawsIamAwsidentitymanagementv20100508State::default();
        // One past the ceiling, so the last record has to displace an earlier one.
        for index in 0..=MAX_DELETED_ENTITY_IDS {
            let arn = format!("arn:aws:iam::000000000000:role/gone-{index:06}");
            account.record_deleted_entity(&arn, &format!("AROAGONE{index:012}"));
        }
        let held = account.deleted_entity_unique_ids.len();
        assert_eq!(
            held, MAX_DELETED_ENTITY_IDS,
            "case \"one record past the ceiling\": expected the map held to \
             {MAX_DELETED_ENTITY_IDS} entries, got {held}"
        );
        let last = format!(
            "arn:aws:iam::000000000000:role/gone-{MAX_DELETED_ENTITY_IDS:06}"
        );
        assert!(
            account.deleted_entity_unique_ids.contains_key(&last),
            "case \"one record past the ceiling\": the entry being recorded must be kept"
        );
    }
}
