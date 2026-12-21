// SPDX-License-Identifier: CC0-1.0

//! CHECKS on the values a request carries — identifiers, name forms, list lengths, tags,
//! page sizes and topic ARNs — and the wording each refusal answers with.
//!
//! One module because every door of this service holds the same member to the same rule:
//! the check lives here once and each handler reads it, so one member's constraint is
//! stated in one place.

use super::*;

/// How Amazon RDS WORDS the refusal of an identifier member's value: by the SUBJECT the
/// member carries, or by the sentence pair that states the rule.
///
/// The subject wording is `Invalid <subject>:  <value>` — it names what the parameter is
/// rather than the member, carries no reason, and echoes the value as the request spelled
/// it (the two spaces after the colon are part of it, not a typo). The other is
/// [`not_a_valid_identifier_message`], which names the member at fault, states the whole
/// rule and echoes nothing.
///
/// Neither is anything the model states: which one a member answers, and for which clause,
/// is the service's own and is recorded per member — so it is given here, once, rather than
/// decided in each handler.
pub(super) enum IdentifierWording {
    /// This member is refused by its subject whichever clause the value broke.
    Subject(&'static str),
    /// This member is refused by its subject only where the value is no identifier TOKEN of
    /// it at all; a token of that shape which still breaks one of the two HYPHEN rules is
    /// refused with the sentence pair instead.
    SubjectForAValueThatIsNoToken(&'static str),
    /// This member is refused with the sentence pair whichever clause the value broke.
    TheRule,
}

/// Which wording each identifier member of this front door carries.
pub(super) fn identifier_wording(member: &str) -> IdentifierWording {
    match member {
        // The identifier of a DB instance, whether `CreateDBInstance` is naming the one to
        // create or `ModifyDBInstance` the one to rename to: RDS answers its subject for a
        // value that is no identifier token of the member at all, and states the rule for a
        // token of that shape which breaks one of the two hyphen rules.
        "DBInstanceIdentifier" | "NewDBInstanceIdentifier" => {
            IdentifierWording::SubjectForAValueThatIsNoToken("database identifier")
        }
        // The identifier of a DB cluster, whose subject is the other one this front door
        // words a refusal by — the two differ in that one word — and which answers the same
        // CLAUSE SPLIT as the instance's: its subject for a value that is no identifier token
        // of the member at all, and the sentence pair that states the rule for a token of that
        // shape which breaks one of the two hyphen rules.
        "DBClusterIdentifier" | "NewDBClusterIdentifier" => {
            IdentifierWording::SubjectForAValueThatIsNoToken("database cluster identifier")
        }
        // The identifier of a CUSTOM ENDPOINT of a DB cluster, which this front door words
        // by the subject it calls that member by — "cluster endpoint identifier" — for every
        // clause of the identifier rule, the way a DB subnet group's and an option group's
        // name are worded: the cluster-endpoint API answers the short sentence that echoes
        // the value for every clause, including the two hyphen rules the identifiers of the
        // resources it belongs to state the rule for.
        "DBClusterEndpointIdentifier" => {
            IdentifierWording::Subject("cluster endpoint identifier")
        }
        // The name of a DB SUBNET group, which RDS words by its own subject — the one it
        // calls that member by, which names neither the resource type's `DB` nor the member
        // — for every clause of the name rule, the way a DB cluster's identifier is worded.
        "DBSubnetGroupName" => IdentifierWording::Subject("subnet group name"),
        // The name of an option group: on create, on modify, and the name a COPY of a
        // group is created under, which is an option group's name too — so a caller
        // reading the refusal cannot tell those paths apart by its wording.
        "OptionGroupName" | "TargetOptionGroupIdentifier" => {
            IdentifierWording::Subject("option group name")
        }
        // The name of a DB CLUSTER parameter group, which RDS words by its own subject
        // rather than by the sentence pair the DB parameter group's name answers — the two
        // members differ in that — for every clause of the name rule, and at the create and
        // at the name a COPY of a group is created under alike.
        "DBClusterParameterGroupName" | "TargetDBClusterParameterGroupIdentifier" => {
            IdentifierWording::Subject("cluster parameter group name")
        }
        // The identifier of a DB SNAPSHOT a copy names: the source it is taken of and the
        // name the copy is created under are both a snapshot's identifier, so the one
        // subject answers either.
        "SourceDBSnapshotIdentifier" | "TargetDBSnapshotIdentifier" => {
            IdentifierWording::Subject("snapshot identifier")
        }
        // The identifier of a GLOBAL database, whether `CreateGlobalCluster` is naming the
        // one to create or `ModifyGlobalCluster` the one to rename to: RDS answers the DB
        // instance's split here too — its subject for a value that is no identifier token
        // of the member at all, the rule for a token of that shape which breaks one of the
        // two hyphen rules — with the subject a global database carries.
        "GlobalClusterIdentifier" | "NewGlobalClusterIdentifier" => {
            IdentifierWording::SubjectForAValueThatIsNoToken("global cluster identifier")
        }
        // Every other identifier member — a DB parameter group's name, a subscription's, a
        // shard group's, a tenant database's — states the rule and names itself.
        _ => IdentifierWording::TheRule,
    }
}

/// The length bound a GLOBAL CLUSTER identifier is held to, at every member that names one.
///
/// A global database has ONE identifier rule, and the member that renames it is where the API
/// writes that rule down: `ModifyGlobalClusterMessage$NewGlobalClusterIdentifier` states "Must
/// contain from 1 to 63 letters, numbers, or hyphens. The first character must be a letter.
/// Can't end with a hyphen or contain two consecutive hyphens." The create's own member
/// documents only that the value "is stored as a lowercase string", and the model's `@length`
/// on it (1..255) is wider than the rule the API publishes — exactly as its `@pattern` is
/// wider than the alphabet an identifier may use — so both members are held to the one
/// published rule, and an identifier a create refuses cannot be reached by a rename either.
pub const MAX_GLOBAL_CLUSTER_IDENTIFIER_LEN: usize = 63;

/// Refuse an identifier that breaks the constraints its member documents.
///
/// `DBInstanceIdentifier` and `DBSnapshotIdentifier` share one rule, differing only
/// in the length bound (63 and 255): "Must contain from 1 to N letters, numbers, or
/// hyphens. First character must be a letter. Can't end with a hyphen or contain two
/// consecutive hyphens."
///
/// Returns the message to refuse the request with: the MEMBER, and for the members that
/// split them the CLAUSE the value broke, settle which of the two wordings Amazon RDS
/// answers with (see [`IdentifierWording`]).
///
/// This is the gate for a value a request OFFERS as the identifier of a resource it creates,
/// copies, restores or renames. A REFERENCE being resolved — the identifier a request names
/// an EXISTING resource by — goes through [`check_identifier_reference`], which words every
/// clause by the member's subject.
///
/// The wording is the MEMBER's and the CLAUSE's, for a request of THIS control plane. A
/// request naming a SIBLING control plane's engine is a request to THAT service, and that
/// service's own wording is [`check_identifier_of_engine`].
///
/// The CALLER answers this with `InvalidParameterValue`: a value outside the constraints
/// its own member publishes is exactly what that Query API common error reports, and the
/// error code is what a client branches on.
pub fn check_identifier(member: &str, value: &str, max_len: usize) -> Result<(), String> {
    if identifier_is_well_formed(value, max_len) {
        return Ok(());
    }
    Err(identifier_refusal_message(member, value, max_len))
}

/// Refuse an identifier a request OFFERS for a resource of `engine`, in the wording of the
/// control plane that engine belongs to.
///
/// The rule is the one walk ([`identifier_is_well_formed`]); what the engine settles is the
/// WORDING. A resource of one of the sibling engines this front door also serves
/// ([`is_sibling_control_plane_engine`]) is a resource of THAT service, so its refusal is the
/// sentence that service words an identifier refusal with: the Amazon DocumentDB control
/// plane answers the one sentence pair for every member and every clause
/// ([`identifier_states_the_rule_for_engine`]), where this front door's own API and the
/// Amazon Neptune one word it by the member's subject ([`identifier_wording`]).
///
/// Reach for this where the REQUEST names the engine of the resource being created; a path
/// that learns the engine from state keeps this front door's own wording
/// ([`check_identifier`]).
pub fn check_identifier_of_engine(
    member: &str,
    value: &str,
    max_len: usize,
    engine: &str,
) -> Result<(), String> {
    if !identifier_states_the_rule_for_engine(engine) {
        return check_identifier(member, value, max_len);
    }
    if identifier_is_well_formed(value, max_len) {
        return Ok(());
    }
    Err(not_a_valid_identifier_message(member))
}

/// Whether the control plane `engine` belongs to words an identifier refusal by STATING the
/// rule and naming the member, rather than by the member's own subject.
///
/// The Amazon DocumentDB control plane does: its API answers that one sentence pair for every
/// identifier member it publishes and every clause of the rule, where the identifier members
/// of this front door's own API and of the Amazon Neptune one carry their subject.
pub(super) fn identifier_states_the_rule_for_engine(engine: &str) -> bool {
    engine.eq_ignore_ascii_case(DOCDB_ENGINE)
}

/// Refuse a REFERENCE that is no identifier of its member at all: the value a request names
/// an EXISTING resource by, as opposed to one it offers to be stored ([`check_identifier`]).
///
/// Named apart from [`check_identifier`] because the two gates are different questions about
/// a value, not because they answer differently: a reference carries the member's own wording
/// for every clause, which is also what an OFFERED value carries unless the control plane the
/// request named words it otherwise ([`check_identifier_of_engine`]) — a request resolving a
/// reference names no engine of its own.
pub fn check_identifier_reference(
    member: &str,
    value: &str,
    max_len: usize,
) -> Result<(), String> {
    check_identifier(member, value, max_len)
}

/// The message a value outside its identifier member's rule is refused with: the wording
/// that member carries ([`identifier_wording`]), filled in from the member and the value.
///
/// Stated once here because the rule a value broke and the WORDING of the refusal are two
/// different things: every member whose value has to be an identifier of this front door —
/// whether its rule is the identifier walk ([`check_identifier`]) or the name rule a
/// parameter group's name follows ([`check_parameter_group_name`]) — words its refusal from
/// this one place, so no two of them can disagree about what a member is called.
pub(super) fn identifier_refusal_message(member: &str, value: &str, max_len: usize) -> String {
    match identifier_wording(member) {
        IdentifierWording::Subject(subject) => {
            format!("Invalid {subject}:  {value}")
        }
        IdentifierWording::SubjectForAValueThatIsNoToken(subject)
            if !is_an_identifier_token(value, max_len) =>
        {
            format!("Invalid {subject}:  {value}")
        }
        _ => not_a_valid_identifier_message(member),
    }
}

/// Refuse a parameter group NAME outside the rule the API publishes for it, worded the way
/// this front door words that member.
///
/// The rule is the shared one every view of this front door holds a parameter group name to
/// ([`validate_parameter_group_name`]: "from 1 to 255 letters or numbers. The first
/// character must be a letter. Cannot end with a hyphen or contain two consecutive
/// hyphens"). What is this crate's own is the WORDING — a cluster parameter group's name is
/// refused by its SUBJECT, the other parameter-group members by the sentence pair that
/// states the rule — so the verdict comes from the shared rule and the sentence from
/// [`identifier_refusal_message`], the one place every identifier member of this service is
/// worded from.
pub fn check_parameter_group_name(member: &str, value: &str) -> Result<(), String> {
    if validate_parameter_group_name(member, value).is_ok() {
        return Ok(());
    }
    Err(identifier_refusal_message(
        member,
        value,
        MAX_PARAMETER_GROUP_NAME_LEN,
    ))
}

/// The longest `DBSubnetGroupName` this front door accepts, as that member documents it:
/// "Must contain no more than 255 letters, numbers, periods, underscores, spaces, or
/// hyphens."
pub const MAX_DB_SUBNET_GROUP_NAME_LEN: usize = 255;

/// Refuse a `DBSubnetGroupName` outside the constraints its member documents — "Must contain
/// no more than 255 letters, numbers, periods, underscores, spaces, or hyphens. ... First
/// character must be a letter."
///
/// The RULE is this member's own: its alphabet is WIDER than the one the identifier members
/// share ([`check_identifier`]), admitting periods, underscores and spaces as well. The
/// WORDING is not — it comes from [`identifier_refusal_message`], the one place every named
/// member of this front door is worded from, so this member cannot drift from its neighbours
/// into a sentence of the emulator's own.
///
/// The value is echoed as the REQUEST spelled it: the refusal is about the value the caller
/// sent, not about the folded spelling the group would have been stored under ("This value is
/// stored as a lowercase string"), and the rule itself does not look at case.
///
/// The caller answers this with `InvalidParameterValue`, the Query API common error a value
/// outside its member's published constraints is reported with.
pub fn check_db_subnet_group_name(value: &str) -> Result<(), String> {
    if db_subnet_group_name_is_well_formed(value) {
        return Ok(());
    }
    Err(identifier_refusal_message(
        "DBSubnetGroupName",
        value,
        MAX_DB_SUBNET_GROUP_NAME_LEN,
    ))
}

/// The constraint walk behind [`check_db_subnet_group_name`]: a value of 1 to
/// [`MAX_DB_SUBNET_GROUP_NAME_LEN`] characters, drawn from the letters, numbers, periods,
/// underscores, spaces and hyphens the member names, whose first character is a letter.
pub(super) fn db_subnet_group_name_is_well_formed(value: &str) -> bool {
    let length = value.chars().count();
    (1..=MAX_DB_SUBNET_GROUP_NAME_LEN).contains(&length)
        && value.starts_with(|c: char| c.is_ascii_alphabetic())
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | ' ' | '-'))
}

/// Whether `value` is written as an identifier TOKEN at all: it begins with an ASCII letter,
/// carries only the letters, digits and hyphens an identifier is drawn from, and is no
/// longer than `max_len` characters — the clauses a value has to satisfy to be an identifier
/// of its member's shape AT ALL.
///
/// This is the clause whose refusal is worded by the member's subject rather than by the
/// sentence pair (see [`check_identifier`]). It says nothing about the two HYPHEN rules,
/// which a value of this shape can still break.
pub(super) fn is_an_identifier_token(value: &str, max_len: usize) -> bool {
    value.starts_with(|c: char| c.is_ascii_alphabetic())
        && is_drawn_from_the_identifier_alphabet(value)
        && value.chars().count() <= max_len
}

/// Whether every character of `value` is one an identifier of this front door is WRITTEN IN:
/// the ASCII letters, the digits and the hyphen, the alphabet every identifier member states
/// ("must contain only ASCII letters, digits, and hyphens").
///
/// A value with no characters at all is drawn from no alphabet: there is nothing in it to be
/// inside or outside this one.
pub(super) fn is_drawn_from_the_identifier_alphabet(value: &str) -> bool {
    !value.is_empty() && value.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// The constraint walk behind [`check_identifier`]: whether `value` satisfies every clause
/// the identifier members state — that it is an identifier token at all
/// ([`is_an_identifier_token`]: the leading letter, the alphabet and the member's own length
/// bound) and the two hyphen rules. WHICH clause failed is what settles the wording of the
/// refusal, which is why [`check_identifier`] asks the token clause again.
pub(super) fn identifier_is_well_formed(value: &str, max_len: usize) -> bool {
    is_an_identifier_token(value, max_len) && !value.ends_with('-') && !value.contains("--")
}

/// Refuse a `MaxRecords` outside the range every describe operation documents.
///
/// The caller answers this with `InvalidParameterValue` — the Query API common error Amazon
/// RDS itself answers a `MaxRecords` outside the documented window with ("Constraints:
/// Minimum 20, maximum 100" is a constraint on the VALUE of a parameter) — rather than with
/// a synthetic `ValidationException`, because the error code is what a client branches on.
pub fn check_max_records(max_records: Option<i32>) -> Result<usize, String> {
    check_max_records_in(max_records, &MAX_RECORDS_RANGE)
}

/// Refuse a `MaxRecords` outside `range`, for the operations whose own member documents
/// a different bound than [`MAX_RECORDS_RANGE`] — `DescribeOrderableDBInstanceOptions`
/// documents "Minimum 20, maximum 1000". The default page size and the wording of the
/// refusal stay here, shared by every describe operation.
///
/// The message is built from the request and the member's own documented window: the value
/// rejected, the member it was sent for and the bounds it must lie between, in the wording
/// Amazon RDS states that refusal with, so a caller can fix the request from the text alone.
pub fn check_max_records_in(
    max_records: Option<i32>,
    range: &std::ops::RangeInclusive<i32>,
) -> Result<usize, String> {
    match max_records {
        None => Ok(DEFAULT_MAX_RECORDS),
        Some(value) if range.contains(&value) => Ok(value as usize),
        Some(value) => Err(format!(
            "Invalid value {value} for MaxRecords. Must be between {} and {}",
            range.start(),
            range.end()
        )),
    }
}

/// Refuse a describe request carrying more filter values than [`MAX_FILTER_TERMS`].
///
/// The scan is the product of the stored record count and the filter terms, and it
/// runs with this service's one state lock held; the record count is capped by the
/// per-region quotas, and this caps the other factor.
pub fn check_filter_terms(filters: &[crate::ops::types::Filter]) -> Result<(), String> {
    let terms: usize = filters.iter().map(|filter| filter.values.len()).sum();
    if terms > MAX_FILTER_TERMS {
        return Err(format!(
            "Filters carries {terms} values: this emulator serves at most {MAX_FILTER_TERMS}"
        ));
    }
    Ok(())
}

/// Emulator resource guard, NOT an AWS quota: the most entries this emulator accepts in a
/// caller-sized list whose length the model publishes no `@length` for.
///
/// The per-entry work such a list drives runs with this service's one state lock held, so
/// the count is the caller's to choose and has to be capped. It is comfortably above the
/// largest useful request: `ValuesToAdd` / `ValuesToRemove` cannot usefully carry more than
/// [`MAX_SNAPSHOT_SHARED_ACCOUNTS`] account ids plus [`SNAPSHOT_ATTRIBUTE_ALL`]. The check
/// itself is [`check_request_list_len`], the one this store already states that rule with.
pub const MAX_COLLECTION_ENTRIES: usize = 50;

/// How many security group memberships one option of an option group may carry.
///
/// `OptionConfiguration$DBSecurityGroupMemberships` and
/// `OptionConfiguration$VpcSecurityGroupMemberships` publish no bound, and their values
/// are STORED, so they are capped for the same reason as [`MAX_FILTER_TERMS`]: request
/// data that enters the store has to be bounded. Generous next to the five security
/// groups AWS lets one DB instance carry.
pub const MAX_OPTION_SECURITY_GROUPS: usize = 32;

/// How long a text value a `ModifyOptionGroup` request may store: the value of an
/// option setting, or an `OptionVersion`. Neither member publishes a bound and both are
/// stored, so this emulator caps them.
pub const MAX_OPTION_TEXT_LEN: usize = 1024;

/// Refuse stored request text longer than [`MAX_OPTION_TEXT_LEN`], naming the member
/// and the bound it broke.
pub fn check_option_text(member: &str, value: &str) -> Result<(), String> {
    let length = value.chars().count();
    if length > MAX_OPTION_TEXT_LEN {
        return Err(format!(
            "{member} carries {length} characters: this emulator stores at most \
             {MAX_OPTION_TEXT_LEN}"
        ));
    }
    Ok(())
}

/// Refuse a `Tags` list this emulator will not store, for a member that hands them over as
/// an `Option`: the rule is [`check_tags`]'s, stated once for this store.
///
/// `TagList` carries no `@length`, so the list a caller sends is the caller's to size; it
/// is stored on a record, so the count and each entry are bounded before any of it is
/// kept. `Err` carries the message, naming the member and the bound it broke.
pub fn check_tag_list(tags: Option<&Vec<Tag>>) -> Result<(), String> {
    match tags {
        None => Ok(()),
        Some(tags) => check_tags(tags),
    }
}

/// Refuse a security group membership list longer than [`MAX_OPTION_SECURITY_GROUPS`],
/// and any entry that is not of the form a VPC security group id takes.
///
/// A DB SECURITY GROUP name is not checked here: that member carries no identifier pattern
/// at all, so a list of group names goes through [`check_db_security_group_names`].
pub fn check_security_group_memberships(member: &str, values: &[String]) -> Result<(), String> {
    if values.len() > MAX_OPTION_SECURITY_GROUPS {
        return Err(format!(
            "{member} carries {} entries: this emulator stores at most \
             {MAX_OPTION_SECURITY_GROUPS}",
            values.len()
        ));
    }
    for value in values {
        // A VPC security group id is drawn from the letters/numbers/hyphens alphabet the
        // identifier members share.
        check_identifier(member, value, 255)?;
    }
    Ok(())
}

/// How many entries one `ModifyOptionGroup` request may name in `OptionsToInclude`,
/// `OptionsToRemove`, or in one option configuration's `OptionSettings`.
///
/// None of those members publishes a bound, and the work a request costs is the PRODUCT
/// of its option count and its settings count, so each factor is capped BEFORE any
/// per-entry work runs — the same reason [`MAX_FILTER_TERMS`] caps a describe's filter
/// terms. The bound is generous: the whole catalogue publishes fewer options than this
/// for every engine together, and no option publishes more settings than this, so a
/// request past it is asking for options and settings that do not exist.
pub const MAX_OPTIONS_PER_REQUEST: usize = 64;

/// Refuse an option or option-settings list longer than [`MAX_OPTIONS_PER_REQUEST`],
/// naming the member and the bound it broke.
pub fn check_option_list_len(member: &str, len: usize) -> Result<(), String> {
    if len > MAX_OPTIONS_PER_REQUEST {
        return Err(format!(
            "{member} carries {len} entries: this emulator serves at most \
             {MAX_OPTIONS_PER_REQUEST} per request"
        ));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// The reference catalogs this front door reports
//
// `DescribeCertificates` and `DescribeEventCategories` report what the service
// PUBLISHES rather than what a caller created, so their source is a catalog rather than
// the store above. Each catalog below names where its values come from, and every
// handler projects them through one of the `to_wire` functions here, so no two handlers
// can disagree about a CA certificate or an event category. (The DB engine version
// catalogue is the same kind of reference data and lives in
// `crate::ops::describe_db_engine_versions`, which owns it and lends it to
// `DescribeOrderableDBInstanceOptions`.)
//
// This front door serves the RDS, Amazon DocumentDB and Amazon Neptune control planes —
// the three models that share its endpoint prefix, signing name, protocol and API
// version (see `src/service.rs`) — so the catalogs cover all three, as AWS's own `rds`
// endpoint does.
// ---------------------------------------------------------------------------

/// The longest `SubscriptionName` this service accepts: "Constraints: The name must be
/// less than 255 characters" (`CreateEventSubscriptionMessage$SubscriptionName`), which
/// the model itself does not express.
pub const MAX_SUBSCRIPTION_NAME_LEN: usize = 254;

/// How many `EventCategories` entries one request may carry.
///
/// The member publishes no bound and every entry is STORED, so it is capped for the same
/// reason as [`MAX_FILTER_TERMS`]: request data that enters the store has to be bounded.
/// Generous next to the fourteen categories the largest published source type has.
pub const MAX_EVENT_CATEGORIES_PER_REQUEST: usize = 32;

/// The longest `EventCategories` entry this service stores. The published categories are
/// short phrases — the longest, `security patching`, is 17 characters — and a source type
/// this emulator publishes no category map for cannot have its entries resolved, so their
/// length is what bounds them.
pub const MAX_EVENT_CATEGORY_LEN: usize = 64;

/// How many `SourceIds` entries one request may carry.
///
/// Each entry is resolved against the stored resources of its source type, so the scan is
/// the PRODUCT of this count and the per-region record quota, under this service's one
/// state lock: this caps the factor the caller chooses, exactly as [`check_filter_terms`]
/// does for a describe. Generous next to the forty DB instances a region may hold.
pub const MAX_SOURCE_IDS_PER_REQUEST: usize = 64;

/// The longest source identifier this service stores: the bound the identifier members
/// of this service publish for the resources a source identifier names
/// (`DBInstanceIdentifier`, `DBSnapshotIdentifier`, `DBClusterIdentifier` — 255).
pub const MAX_SOURCE_ID_LEN: usize = 255;

/// How many source identifiers one subscription may hold at all.
///
/// AWS publishes no per-subscription source-identifier quota, so this is THIS emulator's
/// store guard rather than a modelled limit, and the 400 a handler refuses a further add
/// with is this service's own refusal rather than a modelled fault.
///
/// `CreateEventSubscription` already bounds the list it stores at
/// [`MAX_SOURCE_IDS_PER_REQUEST`]; a subscription whose sources are added one call at a
/// time has to be bounded by the same count, or the stored list grows without bound for
/// the source types this service resolves nothing against.
pub const MAX_SOURCE_IDS_PER_SUBSCRIPTION: usize = MAX_SOURCE_IDS_PER_REQUEST;

/// How many tags one resource may carry: Amazon RDS's published tag quota ("Tags per
/// resource": 50). Tags are stored request data, so the bound is enforced rather than
/// documented.
pub const MAX_TAGS_PER_RESOURCE: usize = 50;

/// The longest tag key AWS accepts: "Tag keys ... maximum length: 128 Unicode characters"
/// (Tagging AWS resources).
pub const MAX_TAG_KEY_LEN: usize = 128;

/// The longest tag value AWS accepts: "maximum length: 256 Unicode characters".
pub const MAX_TAG_VALUE_LEN: usize = 256;

/// Refuse a request list longer than `max`, naming the member, the count and the bound it
/// broke — for the members that publish no bound of their own and whose entries are
/// stored or scanned.
pub fn check_request_list_len(member: &str, len: usize, max: usize) -> Result<(), String> {
    if len > max {
        return Err(format!(
            "{member} carries {len} entries: this emulator serves at most {max}"
        ));
    }
    Ok(())
}

/// Refuse stored request text longer than `max`, naming the member and the bound it broke.
pub fn check_stored_text(member: &str, value: &str, max: usize) -> Result<(), String> {
    let length = value.chars().count();
    if length > max {
        return Err(format!(
            "{member} carries {length} characters: this emulator stores at most {max}"
        ));
    }
    Ok(())
}

/// Refuse a `Tags` list this service will not store: more tags than one resource may
/// carry, a key or value past AWS's published tag lengths, or a key or value carrying a
/// control character ([`check_no_control_characters`]). Every tag a create stores is
/// request data, so all of those are checked before the store is touched.
///
/// The rules `Tag$Key` documents for the key ITSELF — that a key is required, and that
/// neither key nor value may carry a reserved prefix — belong to a caller's own tag write
/// and live in [`tags::check_tags_to_write`]: the tags a create carries include the ones
/// another service of this emulator assigns to a resource it provisions, which AWS assigns
/// under exactly those reserved prefixes.
pub fn check_tags(tags: &[Tag]) -> Result<(), String> {
    check_request_list_len("Tags", tags.len(), MAX_TAGS_PER_RESOURCE)?;
    for tag in tags {
        if let Some(key) = &tag.key {
            check_stored_text("Tags.Key", key, MAX_TAG_KEY_LEN)?;
            check_no_control_characters(key)?;
        }
        if let Some(value) = &tag.value {
            check_stored_text("Tags.Value", value, MAX_TAG_VALUE_LEN)?;
            check_no_control_characters(value)?;
        }
    }
    Ok(())
}

/// How Amazon RDS refuses text carrying a CONTROL CHARACTER: one fixed sentence, which is why
/// it is a constant — it names neither the member nor the character, so the same text answers
/// every such request.
pub const CONTROL_CHARACTERS_MESSAGE: &str =
    "The input isn't valid. Input can't contain control characters.";

/// Refuse caller-supplied text carrying a control character.
///
/// A tag is text a client hands over and this service hands BACK, on a wire whose documents
/// carry no control character at all: Amazon RDS accepts none in such a value and answers
/// [`CONTROL_CHARACTERS_MESSAGE`] instead of storing it — a value that went in would come back
/// out of every later read of the resource, in a response body a client cannot parse. The test
/// is Unicode's own (`char::is_control`, the `Cc` category), so the C0 range, the delete
/// character and the C1 range are all refused, whichever of them the text carries, while every
/// printable character — of any script — is text this service stores unchanged.
///
/// The caller answers it with the Query API's `InvalidParameterValue`: it is the value of a
/// parameter that cannot be served.
pub fn check_no_control_characters(value: &str) -> Result<(), String> {
    if value.chars().any(char::is_control) {
        return Err(CONTROL_CHARACTERS_MESSAGE.to_string());
    }
    Ok(())
}

/// The name Amazon RDS gives the event-subscription name PARAMETER where it refuses a blank
/// one: the API's own subject for it ("Subscription Identifier"), which is not the wire
/// member's spelling — a blank-parameter refusal states the parameter, not the member.
const SUBSCRIPTION_IDENTIFIER_PARAMETER: &str = "Subscription Identifier";

/// Refuse a `SubscriptionName` outside the constraint its member documents, naming the
/// member and the bound it broke.
///
/// A PRESENT but blank value is a different refusal from a value past the ceiling, and
/// carries the sentence this front door answers every blank required parameter with
/// ([`check_not_empty`]) over the parameter's own subject: a caller that sent nothing is told
/// the parameter is missing, not that it is too long.
pub fn check_subscription_name(name: &str) -> Result<(), String> {
    check_not_empty(SUBSCRIPTION_IDENTIFIER_PARAMETER, name)?;
    let length = name.chars().count();
    if length > MAX_SUBSCRIPTION_NAME_LEN {
        return Err(format!(
            "SubscriptionName must be less than {} characters; got {length}",
            MAX_SUBSCRIPTION_NAME_LEN + 1
        ));
    }
    Ok(())
}

/// Refuse an `SnsTopicArn` that is not an Amazon SNS topic ARN:
/// `arn:<partition>:sns:<region>:<account>:<topic name>`, the form
/// "`SnsTopicArn` — The Amazon Resource Name (ARN) of the SNS topic created for event
/// notification" takes.
///
/// Only the FORM is checked here. Whether a topic of that ARN exists is Amazon SNS's state,
/// which is asked of that service itself ([`sns_topic_is_absent`], the modelled
/// `SNSTopicArnNotFoundFault`). A value that is not an SNS topic ARN names no topic whatever
/// SNS holds, which is what the modelled `SNSInvalidTopicFault` says.
pub fn check_sns_topic_arn(arn: &str) -> Result<(), String> {
    let malformed = || {
        format!(
            "invalid value {arn} for SnsTopicArn: expected an Amazon SNS topic ARN of the \
             form arn:aws:sns:<region>:<account>:<topic name>"
        )
    };
    let fields: Vec<&str> = arn.split(':').collect();
    let [prefix, partition, service, region, account, topic] = fields[..] else {
        return Err(malformed());
    };
    if prefix != "arn"
        || partition.is_empty()
        || service != "sns"
        || account.is_empty()
        || !account.bytes().all(|b| b.is_ascii_digit())
        || topic.is_empty()
    {
        return Err(malformed());
    }
    check_region(region).map_err(|_| malformed())?;
    Ok(())
}
