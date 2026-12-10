// SPDX-License-Identifier: CC0-1.0

//! The history a domain keeps for each of its profiles: one record per action taken on a
//! profile, and the projection a listing reports them through.
//!
//! `ListProfileHistoryRecords` "returns a list of history records for a specific profile,
//! for a specific domain", and the actions a record can describe are the `ActionType`
//! enum's: `CREATED`, `UPDATED`, `ADDED_PROFILE_KEY`, `DELETED_PROFILE_KEY`, `INGESTED`,
//! `DELETED_BY_CUSTOMER`, `EXPIRED`, `MERGED` and `DELETED_BY_MERGE`
//! (`smithy_query(query="shape", shape="ActionType")`). So the history is not a resource a
//! caller creates: it is written BY the operations that change a profile or the objects
//! ingested onto it, which is what makes a listing report what actually happened to that
//! profile rather than a value invented when it is read.
//!
//! Every record is held with the profile it describes, in the order the actions happened,
//! so one listing walks them in one stable order — which is what makes its `NextToken`
//! cursor resumable — and deleting a profile takes its history with it ("deletes the
//! standard customer profile and all data pertaining to the profile", `DeleteProfile`).

use std::collections::BTreeMap;
use std::time::SystemTime;

use crate::ops::types::{Address, EngagementPreferences, Profile, ProfileHistoryRecord};

use super::{to_date_time, Domain};

/// The `ObjectTypeName` of a record describing an action on the PROFILE itself rather
/// than on one ingested object.
///
/// `ProfileHistoryRecord$ObjectTypeName` is required, and the standard profile model this
/// service names a profile's own data by is `_profile`: an object type's
/// `ObjectTypeField$Target` is documented as "the location of the data in the standard
/// ProfileObject model. For example: _profile.Address.PostalCode", so the data a profile
/// carries sits under that one name (see [`super::PROFILE_TARGET_PREFIX`], which is this
/// name followed by the member separator). A record about an ingested object carries that
/// object's OWN type name instead.
pub const STANDARD_PROFILE_OBJECT_TYPE: &str = "_profile";

/// `ActionType` of the record a profile's creation writes.
pub const ACTION_CREATED: &str = "CREATED";

/// `ActionType` of the record a write to a profile's own members writes.
pub const ACTION_UPDATED: &str = "UPDATED";

/// `ActionType` of the record associating a key value with a profile writes.
pub const ACTION_ADDED_PROFILE_KEY: &str = "ADDED_PROFILE_KEY";

/// `ActionType` of the record disassociating a key value from a profile writes.
pub const ACTION_DELETED_PROFILE_KEY: &str = "DELETED_PROFILE_KEY";

/// `ActionType` of the record ingesting a profile object writes.
pub const ACTION_INGESTED: &str = "INGESTED";

/// `ActionType` of the record a caller's own deletion of a profile object writes.
pub const ACTION_DELETED_BY_CUSTOMER: &str = "DELETED_BY_CUSTOMER";

/// `ActionType` of the record an object dropped because its retention ran out writes.
pub const ACTION_EXPIRED: &str = "EXPIRED";

/// `ActionType` of the record a merge writes for the profile that absorbed the others.
pub const ACTION_MERGED: &str = "MERGED";

/// `ActionType` of the record a merge writes for a profile the merge ended.
pub const ACTION_DELETED_BY_MERGE: &str = "DELETED_BY_MERGE";

/// Emulator resource guard, NOT an AWS quota (the service publishes no limit on a
/// profile's history): the most history records this emulator keeps for one profile.
///
/// Records are written by the service as actions happen, so nothing a caller sends bounds
/// them: past this many the OLDEST record of that profile is dropped as the newest is
/// appended, which is what keeps a long-lived profile from growing the store without
/// bound. A refusal would be wrong here — the action itself is valid, and the history is
/// the service's own bookkeeping, not something the request asked to store.
pub const MAX_PROFILE_HISTORY_RECORDS: usize = 1_000;

/// One stored history record: the action, what it was about, when it happened, and who
/// performed it.
///
/// A record is a log entry — nothing changes one after the action it describes — so it
/// carries no "last updated" instant of its own, and `LastUpdatedAt` is reported unset.
///
/// A record also keeps the CONTENT the action was about, snapshotted as the action
/// happened: `GetProfileHistoryRecord$Content` is "a string containing the customer
/// profile, profile object, or profile key content", and because the snapshot is taken
/// when the record is written, a later write to the same profile leaves the earlier
/// record's content exactly as the action left it.
#[derive(Debug, Clone)]
pub struct StoredProfileHistoryRecord {
    /// `Id`, as minted by [`new_history_record_id`].
    pub id: String,
    /// Where this record sits in the order its DOMAIN's actions happened: the cursor a
    /// listing pages through ([`StoredProfileHistoryRecord::cursor`]). Kept on the record
    /// so the order survives a merge moving another profile's history in beside it.
    pub sequence: u64,
    /// `ActionType`: one of the modelled values above.
    pub action_type: String,
    /// `ObjectTypeName`: the object type the action was about, or
    /// [`STANDARD_PROFILE_OBJECT_TYPE`] for an action on the profile itself.
    pub object_type_name: String,
    /// `ProfileObjectUniqueKey`: the identity of the profile object the action was about,
    /// so an action on the profile itself carries none.
    pub profile_object_unique_key: Option<String>,
    /// `PerformedBy`: the principal whose request performed the action. An action nobody
    /// asked for — one the clock owed, such as an object's retention running out — was
    /// performed by no principal and carries none.
    pub performed_by: Option<String>,
    /// `CreatedAt`: the instant the action happened.
    pub created_at: SystemTime,
    /// `Content`: the stringified JSON of what the action was about, as it stood when the
    /// action happened — the customer profile ([`profile_content`]), the profile key
    /// ([`profile_key_content`]), or the profile object as it was ingested. `None` for an
    /// action whose subject the store no longer holds anything of.
    pub content: Option<String>,
}

impl StoredProfileHistoryRecord {
    /// This record as one entry of a `ListProfileHistoryRecords` page.
    pub fn as_record(&self) -> ProfileHistoryRecord {
        ProfileHistoryRecord {
            id: self.id.clone(),
            object_type_name: self.object_type_name.clone(),
            created_at: to_date_time(self.created_at),
            // Nothing updates a record after the action it describes, so there is no
            // later instant to report.
            last_updated_at: None,
            action_type: self.action_type.clone(),
            profile_object_unique_key: self.profile_object_unique_key.clone(),
            performed_by: self.performed_by.clone(),
        }
    }

    /// The pagination cursor of this record: its sequence, zero padded to a fixed width so
    /// comparing two cursors as text orders them as the actions happened.
    pub fn cursor(&self) -> String {
        format!("{:0width$}", self.sequence, width = CURSOR_WIDTH)
    }

    /// Whether this record passes the filters a listing carries.
    ///
    /// Each of `ActionType`, `ObjectTypeName` and `PerformedBy` "applies a filter to
    /// include profile history records only with the specified … value in the response",
    /// so a filter a request omits selects nothing out, and the filters a request does
    /// carry all have to hold.
    pub fn selected_by(
        &self,
        action_type: Option<&str>,
        object_type_name: Option<&str>,
        performed_by: Option<&str>,
    ) -> bool {
        action_type.is_none_or(|wanted| self.action_type == wanted)
            && object_type_name.is_none_or(|wanted| self.object_type_name == wanted)
            && performed_by.is_none_or(|wanted| self.performed_by.as_deref() == Some(wanted))
    }
}

/// How many digits a cursor is padded to: enough for every sequence a `u64` counter can
/// reach, so one cursor never sorts before an earlier one for being shorter.
const CURSOR_WIDTH: usize = 20;

/// A fresh history record `Id`: the 32 lowercase hexadecimal characters the modelled
/// pattern `^[a-f0-9]{32}$` requires, taken from a v4 UUID's simple (undashed) form — the
/// same shape every other identifier of this service's `uuid` shape carries.
pub fn new_history_record_id() -> String {
    ::uuid::Uuid::new_v4().simple().to_string()
}

/// One action to be recorded against a profile: what happened, what it was about, and who
/// performed it. The record's id, instant and position are the store's to assign, so they
/// are not part of this.
#[derive(Debug, Clone)]
pub struct ProfileAction {
    /// `ActionType` of the record this writes.
    pub action_type: String,
    /// `ObjectTypeName` of the record this writes.
    pub object_type_name: String,
    /// `ProfileObjectUniqueKey` of the record this writes.
    pub profile_object_unique_key: Option<String>,
    /// `PerformedBy` of the record this writes.
    pub performed_by: Option<String>,
    /// `Content` of the record this writes: the subject of the action as it stood when it
    /// happened, set by [`ProfileAction::with_content`].
    pub content: Option<String>,
}

impl ProfileAction {
    /// An action a caller's request performed on the PROFILE itself: its object type is
    /// the standard profile and it names no object.
    pub fn on_profile(action_type: &str) -> Self {
        Self {
            action_type: action_type.to_string(),
            object_type_name: STANDARD_PROFILE_OBJECT_TYPE.to_string(),
            profile_object_unique_key: None,
            performed_by: Some(caller_principal()),
            content: None,
        }
    }

    /// An action a caller's request performed on ONE ingested object of a profile: the
    /// record names that object's type and its unique key.
    pub fn on_object(action_type: &str, object_type_name: &str, unique_key: &str) -> Self {
        Self {
            action_type: action_type.to_string(),
            object_type_name: object_type_name.to_string(),
            profile_object_unique_key: Some(unique_key.to_string()),
            performed_by: Some(caller_principal()),
            content: None,
        }
    }

    /// The same action with no principal behind it: the clock, not a request, performed
    /// it, so the record reports nobody.
    pub fn performed_by_nobody(mut self) -> Self {
        self.performed_by = None;
        self
    }

    /// The same action carrying the content its subject held when it happened: the
    /// profile, the key or the object the action was about, rendered as the stringified
    /// JSON `Content` reports.
    ///
    /// Taken HERE, as the record is written, so the record keeps what the action saw: a
    /// later action on the same profile writes its own record with its own content and
    /// changes nothing about this one.
    ///
    /// Content past what the member admits is not kept: `Content` is a `stringifiedJson`
    /// of at most [`MAX_RECORD_CONTENT_LENGTH`] characters, so a subject whose rendering
    /// is longer than that has no value the member could carry, and the record reports
    /// none rather than a value outside the modelled length.
    pub fn with_content(mut self, content: String) -> Self {
        self.content =
            (content.chars().count() <= MAX_RECORD_CONTENT_LENGTH).then_some(content);
        self
    }
}

/// The most characters a history record's `Content` can carry: the maximum of the
/// `stringifiedJson` shape `GetProfileHistoryRecordResponse$Content` targets
/// (`@length(min: 1, max: 256000)`).
pub const MAX_RECORD_CONTENT_LENGTH: usize = 256_000;

/// One customer profile as a history record carries it: the stringified JSON of the
/// members the profile holds, under the names the model declares for them.
///
/// The member names are the standard profile model's own — the names an object type field's
/// `Target` addresses a profile member by (`super::apply_profile_target` writes the same
/// set) — so the content a record reports a profile with names its data the way the rest of
/// the API does. A member the profile does not carry is left out rather than rendered null,
/// and `FoundByItems` is never part of it: it describes one search's result, not the
/// profile.
pub fn profile_content(profile: &Profile) -> String {
    let mut content = ::serde_json::Map::new();
    // Rendered in one fixed order, so the same profile renders the same content.
    let members = [
        ("ProfileId", profile.profile_id.as_deref()),
        ("AccountNumber", profile.account_number.as_deref()),
        (
            "AdditionalInformation",
            profile.additional_information.as_deref(),
        ),
        ("PartyType", profile.party_type.as_deref()),
        ("PartyTypeString", profile.party_type_string.as_deref()),
        ("BusinessName", profile.business_name.as_deref()),
        ("FirstName", profile.first_name.as_deref()),
        ("MiddleName", profile.middle_name.as_deref()),
        ("LastName", profile.last_name.as_deref()),
        ("BirthDate", profile.birth_date.as_deref()),
        ("Gender", profile.gender.as_deref()),
        ("GenderString", profile.gender_string.as_deref()),
        ("PhoneNumber", profile.phone_number.as_deref()),
        ("MobilePhoneNumber", profile.mobile_phone_number.as_deref()),
        ("HomePhoneNumber", profile.home_phone_number.as_deref()),
        (
            "BusinessPhoneNumber",
            profile.business_phone_number.as_deref(),
        ),
        ("EmailAddress", profile.email_address.as_deref()),
        (
            "PersonalEmailAddress",
            profile.personal_email_address.as_deref(),
        ),
        (
            "BusinessEmailAddress",
            profile.business_email_address.as_deref(),
        ),
        ("ProfileType", profile.profile_type.as_deref()),
    ];
    for (name, value) in members {
        if let Some(value) = value {
            content.insert(name.to_string(), ::serde_json::Value::from(value));
        }
    }
    let addresses = [
        ("Address", profile.address.as_ref()),
        ("ShippingAddress", profile.shipping_address.as_ref()),
        ("MailingAddress", profile.mailing_address.as_ref()),
        ("BillingAddress", profile.billing_address.as_ref()),
    ];
    for (name, address) in addresses {
        if let Some(address) = address {
            content.insert(name.to_string(), address_content(address));
        }
    }
    if let Some(attributes) = profile.attributes.as_ref() {
        // Sorted, because the stored map is unordered and one profile has one content.
        let sorted: BTreeMap<&String, &String> = attributes.iter().collect();
        let rendered: ::serde_json::Map<String, ::serde_json::Value> = sorted
            .into_iter()
            .map(|(name, value)| (name.clone(), ::serde_json::Value::from(value.as_str())))
            .collect();
        content.insert(
            "Attributes".to_string(),
            ::serde_json::Value::Object(rendered),
        );
    }
    if let Some(preferences) = profile.engagement_preferences.as_ref() {
        content.insert(
            "EngagementPreferences".to_string(),
            engagement_preferences_content(preferences),
        );
    }
    ::serde_json::Value::Object(content).to_string()
}

/// One of a profile's addresses as its content renders it: the members the address
/// carries, under the names `Address` declares.
fn address_content(address: &Address) -> ::serde_json::Value {
    let members = [
        ("Address1", address.address1.as_deref()),
        ("Address2", address.address2.as_deref()),
        ("Address3", address.address3.as_deref()),
        ("Address4", address.address4.as_deref()),
        ("City", address.city.as_deref()),
        ("County", address.county.as_deref()),
        ("State", address.state.as_deref()),
        ("Province", address.province.as_deref()),
        ("Country", address.country.as_deref()),
        ("PostalCode", address.postal_code.as_deref()),
    ];
    let mut rendered = ::serde_json::Map::new();
    for (name, value) in members {
        if let Some(value) = value {
            rendered.insert(name.to_string(), ::serde_json::Value::from(value));
        }
    }
    ::serde_json::Value::Object(rendered)
}

/// A profile's `EngagementPreferences` as its content renders them: the contact
/// preferences held for each channel, each with the members it carries.
fn engagement_preferences_content(preferences: &EngagementPreferences) -> ::serde_json::Value {
    let channels = [
        ("Phone", preferences.phone.as_ref()),
        ("Email", preferences.email.as_ref()),
    ];
    let mut rendered = ::serde_json::Map::new();
    for (name, contacts) in channels {
        let Some(contacts) = contacts else {
            continue;
        };
        let listed: Vec<::serde_json::Value> = contacts
            .iter()
            .map(|contact| {
                let members = [
                    ("KeyName", contact.key_name.as_deref()),
                    ("KeyValue", contact.key_value.as_deref()),
                    ("ProfileId", contact.profile_id.as_deref()),
                    ("ContactType", contact.contact_type.as_deref()),
                ];
                let mut entry = ::serde_json::Map::new();
                for (member, value) in members {
                    if let Some(value) = value {
                        entry.insert(member.to_string(), ::serde_json::Value::from(value));
                    }
                }
                ::serde_json::Value::Object(entry)
            })
            .collect();
        rendered.insert(name.to_string(), ::serde_json::Value::Array(listed));
    }
    ::serde_json::Value::Object(rendered)
}

/// One profile key as a history record carries it: the stringified JSON of the key name
/// the action named and the values it associated or disassociated under it.
///
/// `KeyName` and `Values` are the two members every profile-key request and response of
/// this service states a key with (`AddProfileKey`), so that is how the key content names
/// them. The values are deduplicated and ordered, because a key carries a SET of values.
pub fn profile_key_content(key_name: &str, values: &[String]) -> String {
    let listed: ::std::collections::BTreeSet<&String> = values.iter().collect();
    ::serde_json::json!({
        "KeyName": key_name,
        "Values": listed.into_iter().collect::<Vec<&String>>(),
    })
    .to_string()
}

/// The ARN of the principal a request to this emulator speaks for — what `PerformedBy`,
/// "the Amazon Resource Name (ARN) of the person or service principal who performed the
/// action", carries.
///
/// This emulator publishes one long-term credential, which belongs to one IAM user of the
/// account; that user is stated once for the whole emulator, so the identity recorded here
/// is the same one STS reports as the caller and IAM holds as a user, and is never
/// invented per service.
fn caller_principal() -> String {
    ::service_common::caller_principal::ambient_user_arn()
}

impl Domain {
    /// Record `action` against `profile_id` as of `now`.
    ///
    /// Called by the operations that change a profile or its objects, so a listing reports
    /// actions that really happened. An object the ingest could tie to no profile records
    /// nothing: there is no profile whose history it would belong to (see
    /// [`super::ProfileObjectId`]).
    pub fn record_profile_action(
        &mut self,
        profile_id: &str,
        action: ProfileAction,
        now: SystemTime,
    ) {
        if profile_id.is_empty() {
            return;
        }
        let sequence = self.history_sequence;
        self.history_sequence = self.history_sequence.saturating_add(1);
        let records = self.profile_history.entry(profile_id.to_string()).or_default();
        trim_to_cap(records, MAX_PROFILE_HISTORY_RECORDS.saturating_sub(1));
        records.push(StoredProfileHistoryRecord {
            id: new_history_record_id(),
            sequence,
            action_type: action.action_type,
            object_type_name: action.object_type_name,
            profile_object_unique_key: action.profile_object_unique_key,
            performed_by: action.performed_by,
            created_at: now,
            content: action.content,
        });
    }

    /// The history of one profile, oldest action first — empty for a profile nothing has
    /// happened to.
    pub fn profile_history_records(&self, profile_id: &str) -> &[StoredProfileHistoryRecord] {
        self.profile_history
            .get(profile_id)
            .map_or(&[][..], Vec::as_slice)
    }

    /// One record of one profile's history, by the `Id` it was minted with — `None` when
    /// this profile's history holds no record under that id.
    ///
    /// A record is addressed through the profile it describes, so an id another profile's
    /// history holds is not this profile's record.
    pub fn profile_history_record(
        &self,
        profile_id: &str,
        id: &str,
    ) -> Option<&StoredProfileHistoryRecord> {
        self.profile_history_records(profile_id)
            .iter()
            .find(|record| record.id == id)
    }

    /// Drop one profile's history: the records are part of the data pertaining to that
    /// profile, so they go when it does.
    pub fn remove_profile_history(&mut self, profile_id: &str) {
        self.profile_history.remove(profile_id);
    }

    /// Move one profile's history onto another, keeping both profiles' actions in the
    /// order they happened: the history of a profile merged into another belongs to the
    /// profile that absorbed it, as its keys and its objects do.
    pub fn move_profile_history(&mut self, from: &str, to: &str) {
        if from == to {
            return;
        }
        let Some(moved) = self.profile_history.remove(from) else {
            return;
        };
        let records = self.profile_history.entry(to.to_string()).or_default();
        records.extend(moved);
        records.sort_by_key(|record| record.sequence);
        trim_to_cap(records, MAX_PROFILE_HISTORY_RECORDS);
    }
}

/// The `ResourceNotFoundException` message the history reads word an absent profile with: a
/// fixed sentence whose variable parts are BOTH identifiers the request carried — the
/// `ProfileId` whose history was asked for and the `DomainName` it was looked for in.
///
/// Specific to the operations that read a profile's history: the operations that WRITE one
/// profile report an id the domain does not hold with the service's generic by-id sentence
/// ([`super::profile_not_found`]), which names no domain.
pub fn profile_not_found_in_domain(profile_id: &str, domain_name: &str) -> String {
    format!("Profile {profile_id} not found in domain {domain_name}")
}

/// The `ResourceNotFoundException` message a read of one history record words an absent
/// record with: the resource kind as the API spells it, the `Id` the request carried, and
/// the profile the record was looked for on.
///
/// The same shape this service words every other absent sub-resource of a parent with — the
/// kind, the identifier it was addressed by, and the parent it was looked for in
/// ([`super::event_stream_not_found`], [`super::replica_definition_not_found`]).
pub fn history_record_not_found(id: &str, profile_id: &str) -> String {
    format!("ProfileHistoryRecord with Id {id} not found for profile {profile_id}")
}

/// Drop the oldest records until at most `cap` are left.
fn trim_to_cap(records: &mut Vec<StoredProfileHistoryRecord>, cap: usize) {
    if records.len() > cap {
        records.drain(..records.len() - cap);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::ContactPreference;

    /// What a record's `Content` may carry is the modelled length of the member: a
    /// rendering at the maximum is kept, one character past it is not reported at all.
    /// The rows span the bound — just inside it, exactly on it, and just past it.
    #[test]
    fn content_is_kept_only_within_the_modelled_length() {
        let rows = [
            ("one character inside the maximum", MAX_RECORD_CONTENT_LENGTH - 1, true),
            ("exactly the maximum", MAX_RECORD_CONTENT_LENGTH, true),
            ("one character past the maximum", MAX_RECORD_CONTENT_LENGTH + 1, false),
            ("the shortest content there is", 1, true),
        ];
        for (case, length, kept) in rows {
            let content = "c".repeat(length);
            let action = ProfileAction::on_profile(ACTION_UPDATED).with_content(content.clone());
            assert_eq!(
                action.content.is_some(),
                kept,
                "case {case:?}: expected content of {length} characters to be kept={kept}, \
                 got {:?}",
                action.content.as_ref().map(String::len)
            );
            if kept {
                assert_eq!(
                    action.content.as_deref(),
                    Some(content.as_str()),
                    "case {case:?}: expected the content as it was rendered"
                );
            }
        }
    }

    /// A profile renders the members it carries, under the names the model declares, and
    /// leaves out the ones it does not carry.
    #[test]
    fn profile_content_renders_the_members_the_profile_carries() {
        let mut profile = Profile {
            profile_id: Some("a".repeat(32)),
            first_name: Some("Ada".to_string()),
            ..Profile::default()
        };
        profile.address = Some(Address {
            city: Some("Cambridge".to_string()),
            ..Address::default()
        });
        profile.attributes = Some(
            [
                ("tier".to_string(), "gold".to_string()),
                ("region".to_string(), "emea".to_string()),
            ]
            .into_iter()
            .collect(),
        );
        profile.engagement_preferences = Some(EngagementPreferences {
            phone: Some(vec![ContactPreference {
                key_name: Some("_phone".to_string()),
                key_value: Some("+15550100".to_string()),
                ..ContactPreference::default()
            }]),
            email: None,
        });

        let rendered: ::serde_json::Value = ::serde_json::from_str(&profile_content(&profile))
            .expect("the content is JSON");
        let cases = [
            ("the profile's own id", vec!["ProfileId"], Some(&*"a".repeat(32))),
            ("a top-level string member", vec!["FirstName"], Some("Ada")),
            ("a nested address member", vec!["Address", "City"], Some("Cambridge")),
            ("an entry of the attributes map", vec!["Attributes", "tier"], Some("gold")),
            (
                "a contact preference's key value",
                vec!["EngagementPreferences", "Phone"],
                None,
            ),
            ("a member the profile does not carry", vec!["LastName"], None),
            (
                "an address member the profile does not carry",
                vec!["Address", "PostalCode"],
                None,
            ),
        ];
        for (case, path, expected) in cases {
            let held = path
                .iter()
                .try_fold(&rendered, |value, step| value.get(step))
                .and_then(::serde_json::Value::as_str);
            assert_eq!(
                held, expected,
                "case {case:?}: expected {expected:?} at {path:?}, got {rendered:?}"
            );
        }
        // The one list-valued member renders as the list of preferences it holds.
        let phone = rendered
            .get("EngagementPreferences")
            .and_then(|preferences| preferences.get("Phone"))
            .and_then(::serde_json::Value::as_array)
            .unwrap_or_else(|| panic!("case \"contact preferences\": got {rendered:?}"));
        assert_eq!(
            phone
                .first()
                .and_then(|contact| contact.get("KeyValue"))
                .and_then(::serde_json::Value::as_str),
            Some("+15550100"),
            "case \"contact preferences\": expected the preference the profile carries, \
             got {phone:?}"
        );
    }

    /// A profile key renders as the key name and the SET of values the action named: a
    /// repeated value is one value, and the values render in one order.
    #[test]
    fn profile_key_content_renders_the_key_and_its_value_set() {
        let rows = [
            ("one value", vec!["c-1"], vec!["c-1"]),
            (
                "two values",
                vec!["c-2", "c-1"],
                vec!["c-1", "c-2"],
            ),
            (
                "a value named twice",
                vec!["c-1", "c-1"],
                vec!["c-1"],
            ),
        ];
        for (case, values, expected) in rows {
            let values: Vec<String> = values.into_iter().map(str::to_string).collect();
            let rendered: ::serde_json::Value =
                ::serde_json::from_str(&profile_key_content("_contactId", &values))
                    .expect("the content is JSON");
            assert_eq!(
                rendered.get("KeyName").and_then(::serde_json::Value::as_str),
                Some("_contactId"),
                "case {case:?}: expected the key the action named, got {rendered:?}"
            );
            let held: Vec<&str> = rendered
                .get("Values")
                .and_then(::serde_json::Value::as_array)
                .unwrap_or_else(|| panic!("case {case:?}: no Values in {rendered:?}"))
                .iter()
                .filter_map(::serde_json::Value::as_str)
                .collect();
            assert_eq!(
                held, expected,
                "case {case:?}: expected the value set {expected:?}, got {held:?}"
            );
        }
    }
}
