// SPDX-License-Identifier: CC0-1.0

//! The restore METADATA a start has to carry for the type of resource it restores.
//!
//! # The rule this module implements
//!
//! `StartRestoreJob`'s `Metadata` is "a set of metadata key-value pairs ... values in
//! addition to those provided by `GetRecoveryPointRestoreMetadata` might be required to
//! restore a resource. For example, you might need to provide a new resource name if the
//! original already exists" (the model's own doc for the member). For a resource type whose
//! restore cannot be performed without such a value, metadata that carries no entry for it
//! is a value AWS Backup REFUSES synchronously, with the parameter-value class: the restore is
//! not started, so nothing is stored and no restore job is listed for the recovery point.
//!
//! WHICH refusal sentence the service states is owned by the validation that took the
//! decision. A restore's metadata is checked by AWS Backup's own required-key check, which
//! names every key the request omitted and nothing else ([`missing_keys_message`]); a resource
//! type whose restore brings a validation of its own states that validation's sentence about
//! the first key it found missing, inside its own frame
//! ([`RESOURCE_TYPES_VALIDATING_PER_KEY`], [`validation_failure_message`]).
//!
//! The refusal is taken BEFORE the job is stored, which is what keeps it a refusal rather
//! than a failed restore: a start the service accepts stores a job every read answers from,
//! while a start it refuses leaves no trace at all.
//!
//! One entry per resource type that requires a metadata key; the first is Amazon DynamoDB,
//! whose restore creates a table under the name the metadata gives
//! ([`super::METADATA_TARGET_TABLE_NAME`]). A type with no entry here requires no particular
//! key, so its metadata is whatever the restore of that type reads.
//!
//! The same catalog answers part of the READ side ([`restore_metadata_of`]): the pairs a
//! stored recovery point reports include the keys the restore of its resource type reads,
//! filled from the resource the backup captured — so the metadata a client is HANDED for a
//! recovery point is metadata a start from it requires, and the two sides of one contract
//! cannot drift apart. The rest of what a point reports is the configuration the backup
//! captured from the resource's own service ([`super::captured_restore_metadata`]).

use std::collections::BTreeMap;

use crate::ops::types::InvalidParameterValueException;

/// The lead every restore-metadata refusal opens with.
const MESSAGE_INVALID_RESTORE_METADATA: &str = "Invalid restore metadata.";

/// What a restore of one resource type cannot be started without: the metadata key, and
/// whether the recovery point's own read REPORTS that key, filled with the backed-up
/// resource's name.
///
/// A type may require more than one key, and then a start that carries none of them is refused
/// for ALL of them at once. The wording each refusal states is not recorded per row: it is the
/// one rule every row follows ([`rejected_restore_metadata`]).
///
/// SOURCE: the per-resource metadata AWS publishes for a restore (AWS Backup, *Metadata for
/// Amazon DynamoDB* and *Metadata for CloudFormation*, which the model's doc for
/// `StartRestoreJob$Metadata` links) — the keys a restore of that type has no target without.
///
/// A DynamoDB restore's target table is reported by the read, filled with the captured table's
/// own name: "you might need to provide a new resource name if the original already exists"
/// (that same doc), so the name a client is handed is the original's and a client that wants
/// another replaces it. The stack a captured TEMPLATE is proposed against, and the name of the
/// change set that proposal is recorded as, are no part of the backed-up resource at all: they
/// are values "in addition to those provided by `GetRecoveryPointRestoreMetadata`" that the
/// restore supplies, so the read reports neither and a start carrying neither is refused.
const REQUIRED_RESTORE_METADATA: &[(&str, &str, bool)] = &[
    (
        super::RESOURCE_TYPE_DYNAMODB,
        super::METADATA_TARGET_TABLE_NAME,
        true,
    ),
    (
        super::RESOURCE_TYPE_CLOUDFORMATION,
        super::METADATA_CHANGE_SET_NAME,
        false,
    ),
    (
        super::RESOURCE_TYPE_CLOUDFORMATION,
        super::METADATA_STACK_NAME,
        false,
    ),
];

/// The resource types whose restore validates its own metadata, and therefore words the
/// refusal as a SENTENCE about the key it wanted inside its own validation frame, rather than
/// as the list of keys the request omitted.
///
/// The key-list wording ([`missing_keys_message`]) is AWS Backup's own check and so the
/// DEFAULT for every type; this list is the recorded exception.
///
/// SOURCE: the two recorded refusals. A DynamoDB restore whose metadata names no target table
/// is answered "Invalid restore metadata. Target table name must be provided with restore
/// metadata. Restore metadata validation failed for DynamoDB with recoveryPoint <the request's
/// RecoveryPointArn>." — that type's own restore validation, naming the key as prose and the
/// type and point it was validating. A CloudFormation template restore whose metadata names no
/// change set is answered "Invalid restore metadata. Required metadata key(s) 'changesetname'
/// are missing." — the required-key check, which names the omitted key and nothing else.
const RESOURCE_TYPES_VALIDATING_PER_KEY: &[&str] = &[super::RESOURCE_TYPE_DYNAMODB];

/// What a restore-metadata refusal of the DEFAULT wording states: the keys the request left
/// out, lower-cased, inside the one fixed sentence.
///
/// The whole message is fixed text apart from the quoted list; the keys are stated
/// lower-cased whatever casing the catalog spells them in, because the check reports the
/// metadata keys as the service holds them rather than as the request or the catalog writes
/// them. A refusal names EVERY key the request omitted, which is what the plural the sentence
/// is worded for admits.
fn missing_keys_message(missing: &[&str]) -> String {
    let keys = missing
        .iter()
        .map(|key| key.to_ascii_lowercase())
        .collect::<Vec<String>>()
        .join(MISSING_KEY_SEPARATOR);
    format!("{MESSAGE_INVALID_RESTORE_METADATA} Required metadata key(s) '{keys}' are missing.")
}

/// What separates two key names inside that quoted list. Only a refusal naming ONE key is
/// recorded, so this is the separator a list of names takes.
const MISSING_KEY_SEPARATOR: &str = ", ";

/// What a refusal taken by a resource type's OWN restore validation states: the sentence for
/// the key it wanted, then the frame naming what was being validated.
fn validation_failure_message(resource_type: &str, key: &str, recovery_point_arn: &str) -> String {
    format!(
        "{MESSAGE_INVALID_RESTORE_METADATA} {} Restore metadata validation failed \
         for {resource_type} with recoveryPoint {recovery_point_arn}.",
        required_key_sentence(key)
    )
}

/// The sentence a type's own restore validation states for a metadata key a start did not
/// carry: the key named as PROSE, then the fixed requirement.
///
/// ONE rule for every key rather than a sentence written out per row, so no row carries
/// wording of its own. SOURCE: the recorded refusal of a DynamoDB restore whose metadata names
/// no target table, whose message is
/// "Invalid restore metadata. Target table name must be provided with restore metadata.
/// Restore metadata validation failed for DynamoDB with recoveryPoint <the request's
/// RecoveryPointArn>." — the sentence in the middle is this rule applied to that type's key
/// ([`super::METADATA_TARGET_TABLE_NAME`]), and the test below pins the rule against it.
fn required_key_sentence(key: &str) -> String {
    format!(
        "{} must be provided with restore metadata.",
        prose_member_name(key)
    )
}

/// One metadata key's name as prose: the words it is spelled from, separated by spaces, with
/// only the first letter capitalised (`targetTableName` -> `Target table name`).
fn prose_member_name(key: &str) -> String {
    let mut prose = String::with_capacity(key.len() + 4);
    for character in key.chars() {
        if character.is_ascii_uppercase() && !prose.is_empty() {
            prose.push(' ');
        }
        prose.push(character.to_ascii_lowercase());
    }
    let mut characters = prose.chars();
    match characters.next() {
        Some(first) => first.to_ascii_uppercase().to_string() + characters.as_str(),
        None => prose,
    }
}

/// The key every recovery point's restore metadata names the backup request that captured it
/// under.
///
/// SOURCE: the restore metadata AWS Backup reports for a recovery point, where this is the
/// one key in the service's own `aws:backup:` namespace rather than the owning service's — so
/// it is answered for every resource type, from the job that wrote the point.
const METADATA_BACKUP_REQUEST_ID: &str = "aws:backup:request-id";

/// The restore metadata a stored recovery point CARRIES: what
/// `GetRecoveryPointRestoreMetadata` reports for `point`.
///
/// That read reports "the set of metadata key-value pairs that describe the original
/// configuration of the backed-up resource" (the member's model doc), and a restore is
/// started with those pairs — "values in addition to those provided by
/// `GetRecoveryPointRestoreMetadata` might be required ... for example, you might need to
/// provide a new resource name if the original already exists" (the model's doc for
/// `StartRestoreJob$Metadata`). Three sources answer it, each from state the backup already
/// stored, so two reads of one point can never disagree and the read performs no write:
///
/// * the keys the restore of that resource type reads AND the point's own read REPORTS
///   ([`REQUIRED_RESTORE_METADATA`], the catalog the synchronous refusal below measures a
///   start against), each filled with the backed-up resource's own name as the point's stored
///   ARN gives it ([`super::resource_name_of`]) — so a client that hands the metadata back
///   unchanged carries those keys, whatever else the point knows;
/// * the CONFIGURATION the backup captured from the resource's own service
///   ([`super::captured_restore_metadata`]), which is the authority on how the resource was
///   configured and therefore overrides the pairs above where it names the same key;
/// * the backup REQUEST that captured the point, which is the job stored on it.
#[must_use]
pub fn restore_metadata_of(point: &super::RecoveryPoint) -> BTreeMap<String, String> {
    let mut metadata = required_restore_metadata_of(
        point.resource_type.as_deref(),
        super::resource_name_of(&point.resource_arn),
    );
    metadata.extend(
        point
            .captured_restore_metadata
            .iter()
            .map(|(key, value)| (key.clone(), value.clone())),
    );
    metadata.insert(
        METADATA_BACKUP_REQUEST_ID.to_string(),
        point.created_by_job_id.clone(),
    );
    metadata
}

/// The keys the restore of a `resource_type` resource reads that the point's own read reports,
/// filled with that resource's own name — nothing for a type the catalog names no such key
/// for, and nothing for a resource whose ARN names no resource at all.
fn required_restore_metadata_of(
    resource_type: Option<&str>,
    resource_name: Option<String>,
) -> BTreeMap<String, String> {
    let (Some(resource_type), Some(resource_name)) = (resource_type, resource_name) else {
        return BTreeMap::new();
    };
    REQUIRED_RESTORE_METADATA
        .iter()
        .filter(|(named, _, reported)| *named == resource_type && *reported)
        .map(|(_, key, _)| ((*key).to_string(), resource_name.clone()))
        .collect()
}

/// Why the `Metadata` of a restore of `resource_type` from `recovery_point_arn` cannot start
/// one, or `None` when it carries everything that type requires.
///
/// The keys are read through the same case-insensitive step the restore itself reads them
/// with ([`super::metadata_value`]), so a request this accepts is one the restore can perform
/// and a request it refuses is one the restore could not.
///
/// The refusal is worded by whichever validation took it: the required-key check names every
/// key the request left out ([`missing_keys_message`]), while a type that validates its own
/// metadata states its sentence for the first one ([`validation_failure_message`]).
#[must_use]
pub fn rejected_restore_metadata(
    resource_type: Option<&str>,
    recovery_point_arn: &str,
    metadata: &BTreeMap<String, String>,
) -> Option<InvalidParameterValueException> {
    let resource_type = resource_type?;
    let missing: Vec<&str> = REQUIRED_RESTORE_METADATA
        .iter()
        .filter(|(named, _, _)| *named == resource_type)
        .map(|(_, key, _)| *key)
        .filter(|key| super::metadata_value(metadata, key).is_none())
        .collect();
    let first = *missing.first()?;
    let message = if RESOURCE_TYPES_VALIDATING_PER_KEY.contains(&resource_type) {
        validation_failure_message(resource_type, first, recovery_point_arn)
    } else {
        missing_keys_message(&missing)
    };
    Some(InvalidParameterValueException {
        message: Some(message),
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The recovery point a case measures a start against; only its type and its ARN decide
    /// what the metadata must carry.
    const POINT: &str = "arn:aws:backup:us-east-1:000000000000:recovery-point:a-point";

    /// A start carrying every required key of the type is accepted, and one leaving any of them
    /// out is refused with the WHOLE message the validation that took the decision words: the
    /// required-key check names every omitted key lower-cased, while a type that validates its
    /// own metadata states its sentence for the first one inside its own frame.
    ///
    /// The rows span what the rule generalises over: a type that requires ONE key and a type
    /// that requires TWO (either one missing, and both missing, which is one refusal naming
    /// both), each of the two wordings, a key carried empty, a type that requires none, and a
    /// start whose type is unknown. The keys are matched case-insensitively, so a client
    /// handing the metadata back in another spelling is accepted too.
    #[test]
    fn a_start_is_refused_for_the_required_keys_it_leaves_out() {
        let metadata = |pairs: &[(&str, &str)]| -> BTreeMap<String, String> {
            pairs
                .iter()
                .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
                .collect()
        };
        for (case, resource_type, carried, expected) in [
            (
                "a table restore carrying its target",
                Some(super::super::RESOURCE_TYPE_DYNAMODB),
                &[("TargetTableName", "orders")][..],
                None,
            ),
            (
                "a table restore carrying its target in another spelling",
                Some(super::super::RESOURCE_TYPE_DYNAMODB),
                &[("targettablename", "orders")][..],
                None,
            ),
            (
                "a table restore carrying nothing it needs",
                Some(super::super::RESOURCE_TYPE_DYNAMODB),
                &[("NotAKey", "x")][..],
                Some(format!(
                    "Invalid restore metadata. Target table name must be provided with restore \
                     metadata. Restore metadata validation failed for DynamoDB with \
                     recoveryPoint {POINT}."
                )),
            ),
            (
                "a template restore carrying both the stack and the change set",
                Some(super::super::RESOURCE_TYPE_CLOUDFORMATION),
                &[("StackName", "a-stack"), ("ChangeSetName", "a-change-set")][..],
                None,
            ),
            (
                "a template restore carrying no change set",
                Some(super::super::RESOURCE_TYPE_CLOUDFORMATION),
                &[("StackName", "a-stack")][..],
                Some(
                    "Invalid restore metadata. Required metadata key(s) 'changesetname' are \
                     missing."
                        .to_string(),
                ),
            ),
            (
                "a template restore carrying no stack",
                Some(super::super::RESOURCE_TYPE_CLOUDFORMATION),
                &[("ChangeSetName", "a-change-set")][..],
                Some(
                    "Invalid restore metadata. Required metadata key(s) 'stackname' are missing."
                        .to_string(),
                ),
            ),
            (
                "a template restore carrying neither",
                Some(super::super::RESOURCE_TYPE_CLOUDFORMATION),
                &[("NotAKey", "x")][..],
                Some(
                    "Invalid restore metadata. Required metadata key(s) 'changesetname, \
                     stackname' are missing."
                        .to_string(),
                ),
            ),
            (
                "a template restore carrying an empty change set name",
                Some(super::super::RESOURCE_TYPE_CLOUDFORMATION),
                &[("StackName", "a-stack"), ("ChangeSetName", "")][..],
                Some(
                    "Invalid restore metadata. Required metadata key(s) 'changesetname' are \
                     missing."
                        .to_string(),
                ),
            ),
            (
                "a type that requires no key at all",
                Some("EBS"),
                &[][..],
                None,
            ),
            ("a start whose type is unknown", None, &[][..], None),
        ] {
            let refusal = rejected_restore_metadata(resource_type, POINT, &metadata(carried));
            match expected {
                None => assert!(
                    refusal.is_none(),
                    "case {case:?}: expected the start to be accepted, got {refusal:?}"
                ),
                Some(expected) => {
                    let message = refusal
                        .as_ref()
                        .and_then(|refusal| refusal.message.as_deref())
                        .unwrap_or_default();
                    assert_eq!(
                        message, expected,
                        "case {case:?}: expected {expected:?}, got {message:?}"
                    );
                }
            }
        }
    }

    /// The sentence a type that validates its OWN restore metadata states for the key a start
    /// left out is the one rule every key
    /// follows, pinned against the RECORDED one: the message AWS answered a DynamoDB restore
    /// whose metadata named no target table states "Target table name must be provided with
    /// restore metadata." for the `targetTableName` key
    /// (issues/things-that-now-work/20261110T114929Z-…), so the rule that produces it produces
    /// every other key's sentence too.
    ///
    /// The rows span what the rule generalises over: a key of one word, of two and of three,
    /// spelled lower-camel as that recorded key is and upper-camel as the stack's are.
    #[test]
    fn the_sentence_names_the_key_as_prose() {
        for (case, key, expected) in [
            (
                "the recorded key",
                super::super::METADATA_TARGET_TABLE_NAME,
                "Target table name must be provided with restore metadata.",
            ),
            (
                "a two-word key",
                super::super::METADATA_STACK_NAME,
                "Stack name must be provided with restore metadata.",
            ),
            (
                "a three-word key",
                super::super::METADATA_CHANGE_SET_NAME,
                "Change set name must be provided with restore metadata.",
            ),
            ("a one-word key", "Stack", "Stack must be provided with restore metadata."),
        ] {
            let stated = required_key_sentence(key);
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// The required-key check names the keys the request left out LOWER-CASED, whatever casing
    /// the catalog spells them in, inside one fixed sentence that is the whole of the rest of
    /// the message — no resource type, no recovery point.
    ///
    /// The rows span what the rule generalises over: how MANY keys are missing (one, two,
    /// three) and how each is spelled (upper-camel as the stack's keys are, lower-camel as the
    /// table's is, and one already lower-case).
    #[test]
    fn the_required_key_check_names_the_omitted_keys_lower_cased() {
        for (case, missing, expected) in [
            (
                "one upper-camel key",
                &[super::super::METADATA_CHANGE_SET_NAME][..],
                "Invalid restore metadata. Required metadata key(s) 'changesetname' are missing.",
            ),
            (
                "one lower-camel key",
                &[super::super::METADATA_TARGET_TABLE_NAME][..],
                "Invalid restore metadata. Required metadata key(s) 'targettablename' are \
                 missing.",
            ),
            (
                "two keys",
                &[
                    super::super::METADATA_CHANGE_SET_NAME,
                    super::super::METADATA_STACK_NAME,
                ][..],
                "Invalid restore metadata. Required metadata key(s) 'changesetname, stackname' \
                 are missing.",
            ),
            (
                "three keys, one already lower-case",
                &[
                    super::super::METADATA_CHANGE_SET_NAME,
                    super::super::METADATA_CHANGE_SET_DESCRIPTION,
                    "stackname",
                ][..],
                "Invalid restore metadata. Required metadata key(s) 'changesetname, \
                 changesetdescription, stackname' are missing.",
            ),
        ] {
            let stated = missing_keys_message(missing);
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// What the point's own read REPORTS is the keys a restore of its type reads that the
    /// backed-up resource answers — filled with that resource's name — and not the values the
    /// restore itself supplies: the stack a captured template is proposed against and the name
    /// of the change set are no part of the resource, so the read reports neither.
    #[test]
    fn the_read_reports_only_the_keys_the_backed_up_resource_answers() {
        for (case, resource_type, resource_name, expected) in [
            (
                "a table point",
                super::super::RESOURCE_TYPE_DYNAMODB,
                "orders",
                vec![(super::super::METADATA_TARGET_TABLE_NAME, "orders")],
            ),
            (
                "a template point",
                super::super::RESOURCE_TYPE_CLOUDFORMATION,
                "a-stack",
                Vec::new(),
            ),
        ] {
            let reported =
                required_restore_metadata_of(Some(resource_type), Some(resource_name.to_string()));
            let expected: BTreeMap<String, String> = expected
                .into_iter()
                .map(|(key, value)| (key.to_string(), value.to_string()))
                .collect();
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {expected:?}, got {reported:?}"
            );
        }
    }
}
