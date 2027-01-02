// SPDX-License-Identifier: CC0-1.0

//! The data tables of an instance: the records the data-table plane keeps, how an operation
//! resolves the one a request addresses, and the rules the NAME a request names a table or one of
//! its attributes by is held to.
//!
//! One concern, so one file. The store hangs off the instance the tables belong to, the same way
//! every other resource inside an instance is kept, so an instance's delete drops its tables with
//! it. `CreateDataTable` writes a record here and `DescribeDataTable` projects it back
//! ([`DataTableRecord::to_data_table`]); the ATTRIBUTES and VALUES a table holds are the plane's
//! own, and the operations that record them are scaffolds of their own, so a table is stored with
//! neither — "A table with no attributes and values is a valid state for a table"
//! (`CreateDataTable`).
//!
//! A request addresses a table by the identifier this service minted for it or by the table's
//! ARN, with or without a version alias ([`InstanceRecord::data_table_addressed`]), and an
//! instance that holds no such table is what makes an operation report it missing.

use std::collections::BTreeMap;
use std::time::SystemTime;

use super::{tags_out, to_date_time, InstanceRecord};
use crate::ops::types::{DataTable, DataTableLockVersion};

/// How many data tables one instance holds before a create is refused: "The number of tables per
/// instance is limited to 100 per instance" (`CreateDataTable`) — the service's own published
/// quota rather than a bound this emulator chose, released by deleting a table or the instance.
pub const DATA_TABLES_PER_INSTANCE_QUOTA: usize = 100;

/// The ARN segment a data table of an instance hangs off its instance's own ARN under, the way
/// every other resource inside an instance is addressed ([`data_table_arn`]).
pub const DATA_TABLE_SEGMENT: &str = "data-table";

/// `<instance ARN>/data-table/<id>`: the ARN this service publishes for a data table, which hangs
/// off the instance's own ARN as every other resource of an instance does. It names the table
/// itself and carries no version alias, as the members reporting it state ("The Amazon Resource
/// Name (ARN) for the created data table. Does not include the version alias.").
#[must_use]
pub fn data_table_arn(instance_arn: &str, data_table_id: &str) -> String {
    format!("{instance_arn}/{DATA_TABLE_SEGMENT}/{data_table_id}")
}

/// The separator a version ALIAS follows a table's identifier or ARN after, and the aliases this
/// service publishes for a table: `$LATEST` and `$SAVED` are the two the model names as the
/// service's own (`DataTable$Version` — "a unique identifier and alias for customer managed
/// versions (not $LATEST or $SAVED)"), and `DescribeDataTable$DataTableId` states that a label
/// carrying no alias addresses the table "identical to providing the $LATEST alias".
///
/// An alias naming a customer managed VERSION addresses a version of the table rather than the
/// table, and a table this service holds has none until the plane that publishes one writes it,
/// so a label carrying one addresses nothing.
const VERSION_ALIAS_SEPARATOR: char = ':';
/// See [`VERSION_ALIAS_SEPARATOR`].
pub const TABLE_VERSION_ALIASES: [&str; 2] = ["$LATEST", "$SAVED"];

/// One data table of an instance, as this service records it.
///
/// It carries the properties a create sets and the reads of a table report; the attributes and
/// values a table holds are the data-table plane's own, and the operations that record them are
/// scaffolds of their own.
#[derive(Debug, Clone)]
pub struct DataTableRecord {
    /// `DataTableId`: this table's identifier, and this record's key in the instance.
    pub id: String,
    /// `Arn`: the table's own ARN ([`data_table_arn`]).
    pub arn: String,
    /// `Name`: the name the table was created with, kept as the request spelled it — only the
    /// COMPARISON of two names ignores case and surrounding whitespace
    /// ([`comparable_data_table_name`]).
    pub name: String,
    /// `Description`: the optional description, as given.
    pub description: Option<String>,
    /// `TimeZone`: the IANA timezone identifier the table resolves time based values in, kept
    /// verbatim — the modelled `TimeZone` is an unconstrained string, so the store is what any
    /// later read reports.
    pub time_zone: String,
    /// `ValueLockLevel`: the level concurrent value edits are locked on, one of the values the
    /// modelled enum admits.
    pub value_lock_level: String,
    /// `Status`: the table's status, one of the values the modelled enum admits.
    pub status: String,
    /// The table-level lock version, "used for optimistic locking and table versioning. Changes
    /// with each update to the table's metadata or structure"
    /// (`DataTableLockVersion$DataTable`): an opaque token this service mints afresh for every
    /// write of the record, so a caller holding an older one can tell the table moved on.
    pub lock_version: String,
    pub tags: BTreeMap<String, String>,
    pub created_time: SystemTime,
    pub last_modified_time: SystemTime,
    pub last_modified_region: String,
}

impl DataTableRecord {
    /// The modelled `DataTableLockVersion` a read or a write of this table reports: the
    /// table-level token this record holds, and nothing for the levels below it — an ATTRIBUTE, a
    /// record of primary values and a single value each carry their own lock version, and this
    /// table holds none of those until the plane that records them writes one.
    #[must_use]
    pub fn to_lock_version(&self) -> DataTableLockVersion {
        DataTableLockVersion {
            data_table: Some(self.lock_version.clone()),
            attribute: None,
            primary_values: None,
            value: None,
        }
    }

    /// The modelled `DataTable` shape a read of this table reports.
    ///
    /// `Version` and `VersionDescription` name "a unique identifier and alias for customer managed
    /// versions (not $LATEST or $SAVED)", and a table carries one only once a caller has published
    /// such a version, so a table that has none reports none.
    #[must_use]
    pub fn to_data_table(&self) -> DataTable {
        DataTable {
            name: self.name.clone(),
            id: self.id.clone(),
            arn: self.arn.clone(),
            time_zone: self.time_zone.clone(),
            description: self.description.clone(),
            value_lock_level: Some(self.value_lock_level.clone()),
            lock_version: Some(self.to_lock_version()),
            version: None,
            version_description: None,
            status: Some(self.status.clone()),
            created_time: Some(to_date_time(self.created_time)),
            last_modified_time: to_date_time(self.last_modified_time),
            last_modified_region: Some(self.last_modified_region.clone()),
            tags: tags_out(&self.tags),
        }
    }
}

impl InstanceRecord {
    /// The table `data_table_id` names in this instance, or `None` when this instance holds no
    /// table under that identifier.
    ///
    /// A pure read of the store, so an operation that addresses a table reports it missing
    /// exactly while the store holds none under the identifier the request carried.
    #[must_use]
    pub fn data_table(&self, data_table_id: &str) -> Option<&DataTableRecord> {
        self.data_tables.get(data_table_id)
    }

    /// The table `label` ADDRESSES in this instance, whichever way the request spelled it: the
    /// identifier this service minted, the table's ARN, or either of those followed by one of the
    /// version aliases this service publishes — "Must also accept the table ARN with or without a
    /// version alias. If no alias is provided, the default behavior is identical to providing the
    /// $LATEST alias" (`DescribeDataTable$DataTableId`).
    ///
    /// The alias is read as what follows the identifier or the ARN the label OPENS with, so
    /// nothing has to take an ARN apart to find the one `:` that separates it — the separators
    /// inside an ARN belong to the ARN. Every operation that addresses a table resolves it here,
    /// so one spelling cannot resolve for one of them and not for another.
    #[must_use]
    pub fn data_table_addressed(&self, label: &str) -> Option<&DataTableRecord> {
        if let Some(record) = self.data_tables.get(label) {
            return Some(record);
        }
        self.data_tables
            .values()
            .find(|record| addresses(label, &record.id) || addresses(label, &record.arn))
    }

    /// The identifier of the table of this instance whose name is `name`, or `None` when the
    /// instance holds none — the lookup a create makes to keep a name unique inside its instance
    /// ("Must be unique for the instance using case-insensitive comparison",
    /// `CreateDataTable$Name`), so two names that are the same name to this service
    /// ([`comparable_data_table_name`]) cannot both be stored.
    #[must_use]
    pub fn data_table_id_named(&self, name: &str) -> Option<&str> {
        let wanted = comparable_data_table_name(name);
        self.data_tables
            .values()
            .find(|record| comparable_data_table_name(&record.name) == wanted)
            .map(|record| record.id.as_str())
    }
}

/// Whether `label` addresses the table whose identifier or ARN is `base`: that value itself, or
/// that value followed by one of the version aliases this service publishes for a table
/// ([`TABLE_VERSION_ALIASES`]).
fn addresses(label: &str, base: &str) -> bool {
    let Some(alias) = label.strip_prefix(base) else {
        return false;
    };
    match alias.strip_prefix(VERSION_ALIAS_SEPARATOR) {
        Some(alias) => TABLE_VERSION_ALIASES.contains(&alias),
        None => alias.is_empty(),
    }
}

/// The form two data table names are COMPARED by: the name with its surrounding whitespace
/// trimmed ("Whitespace must be trimmed first") and its case folded away ("Must be unique for the
/// instance using case-insensitive comparison") — both of `CreateDataTable$Name`.
///
/// One function, so every operation that judges whether an instance already holds a name judges
/// it alike: two names that differ only in case or in surrounding whitespace are one name here.
#[must_use]
pub fn comparable_data_table_name(name: &str) -> String {
    name.trim().to_lowercase()
}

/// The prefixes a table or attribute name may not open with, matched case-insensitively
/// ([`is_reserved_data_table_name`]): "Must not start with the reserved case insensitive values
/// 'connect:' and 'aws:'" (`CreateDataTable$Name`, `CreateDataTableAttribute$AttributeName`).
/// Spelled in lower case, which is the case a name is folded to before it is matched.
pub const RESERVED_DATA_TABLE_NAME_PREFIXES: [&str; 2] = ["connect:", "aws:"];

/// Whether `name` opens with one of the prefixes this plane keeps for its own names
/// ([`RESERVED_DATA_TABLE_NAME_PREFIXES`]), judged on the name with its surrounding whitespace
/// trimmed and without regard to case.
#[must_use]
pub fn is_reserved_data_table_name(name: &str) -> bool {
    let folded = comparable_data_table_name(name);
    RESERVED_DATA_TABLE_NAME_PREFIXES
        .iter()
        .any(|prefix| folded.starts_with(prefix))
}

/// Whether `name` is a value a data table's NAME member admits: the name with its surrounding
/// whitespace trimmed satisfies every requirement its shape declares ([`admits_attribute_name`]),
/// because the count is of the trimmed name — "have 1-127 characters. Whitespace must be trimmed
/// first" (`CreateDataTable$Name`).
///
/// So a name that is nothing but whitespace carries no characters at all and is not one the member
/// admits, however long it is. The member's own bounds are applied to the value as SENT by the
/// request boundary; this is the part of the requirement the published expression cannot state.
#[must_use]
pub fn admits_data_table_name(name: &str) -> bool {
    admits_attribute_name(name.trim())
}

/// The modelled `@length` maximum and the `@pattern` of
/// `com.amazonaws.connect#DataTableDescription`, the shape every DESCRIPTION of this plane targets
/// (`smithy_query(query="shape",shape="DataTableDescription")` -> length min 0 max 250, pattern
/// `^[\P{C}\r\n\t]+$`), as the model PUBLISHES the expression.
///
/// The on-disk snapshot carries that expression with every backslash escaped a second time, so the
/// trait the request boundary would apply admits a literal backslash and the four characters of
/// `P{C}` where the published expression admits every non-control character. The member is
/// therefore withheld from the boundary walk (`skip_validation` in
/// `crate::ops::types::create_data_table_types`) and held to the published expression here
/// ([`admits_data_table_description`]) — the same reading
/// `crate::ops::types::quick_connect_boundary` states for the phone destination's expression.
pub const DATA_TABLE_DESCRIPTION_MAX_LENGTH: i64 = 250;
/// See [`DATA_TABLE_DESCRIPTION_MAX_LENGTH`].
pub const DATA_TABLE_DESCRIPTION_PATTERN: &str = r"^[\P{C}\r\n\t]+$";

/// Whether `description` is a value a data table's DESCRIPTION member admits: the description with
/// its surrounding whitespace trimmed ("have 0-250 characters. Whitespace must be trimmed first",
/// `CreateDataTable$Description`) is inside the `@length` maximum its shape declares and matches
/// the expression that shape publishes ([`DATA_TABLE_DESCRIPTION_PATTERN`]).
///
/// The expression admits at least one character, so a description carrying none — one that is
/// empty or nothing but whitespace — is not one the member admits. The expression is run by the
/// one engine every request of this tree is held to a `@pattern` by
/// (`service_common::unapplied_patterns::modelled_pattern_admits`), so a description this service
/// admits is exactly one the request boundary would have admitted had the snapshot spelled the
/// expression as published.
#[must_use]
pub fn admits_data_table_description(description: &str) -> bool {
    let description = description.trim();
    let length = i64::try_from(description.chars().count()).unwrap_or(i64::MAX);
    length <= DATA_TABLE_DESCRIPTION_MAX_LENGTH
        && ::service_common::unapplied_patterns::modelled_pattern_admits(
            DATA_TABLE_DESCRIPTION_PATTERN,
            description,
        )
}

/// The modelled `@length` bounds and `@pattern` of `com.amazonaws.connect#DataTableName`, the
/// shape every attribute NAME of this plane targets
/// (`smithy_query(query="shape",shape="AttributeNameList,DataTableName")` -> the list's member
/// targets `DataTableName`, length min 1 max 127, pattern
/// `^[\p{L}\p{Z}\p{N}\-_.:=@'|]+$`).
///
/// They are the requirements the refusal below STATES as well as the ones it applies, so the
/// sentence and the check cannot drift: a name is admitted exactly while it satisfies all three.
pub const DATA_TABLE_NAME_MIN_LENGTH: i64 = 1;
/// See [`DATA_TABLE_NAME_MIN_LENGTH`].
pub const DATA_TABLE_NAME_MAX_LENGTH: i64 = 127;
/// See [`DATA_TABLE_NAME_MIN_LENGTH`].
pub const DATA_TABLE_NAME_PATTERN: &str = r"^[\p{L}\p{Z}\p{N}\-_.:=@'|]+$";

/// Whether `name` is a value an attribute-name member admits: inside the `@length` bounds its
/// shape declares and matching the expression it declares.
///
/// The length is counted in CHARACTERS, as a Smithy `@length` on a string is
/// (`aws_smithy_schema_server::constraints`), and the expression is run as the MODEL writes it,
/// by the one engine every request of this tree is held to a `@pattern` by
/// (`service_common::unapplied_patterns::modelled_pattern_admits`) — so a name this service
/// admits is exactly one the request boundary would have admitted.
#[must_use]
pub fn admits_attribute_name(name: &str) -> bool {
    let length = i64::try_from(name.chars().count()).unwrap_or(i64::MAX);
    (DATA_TABLE_NAME_MIN_LENGTH..=DATA_TABLE_NAME_MAX_LENGTH).contains(&length)
        && ::service_common::unapplied_patterns::modelled_pattern_admits(
            DATA_TABLE_NAME_PATTERN,
            name,
        )
}

/// The requirement a refusal of an attribute-name LIST states: every requirement that list's
/// element shape declares, nested inside `Member must satisfy constraint: [ … ]`.
///
/// A constraint one of a collection's ELEMENTS breaks is reported at the COLLECTION member, with
/// the element shape's WHOLE set rather than only the requirement the value broke — one request
/// is one validation error about one member, however many of that member's entries or rules it
/// broke. Both the nesting and each requirement sentence are the shared ones
/// (`service_common::validation_message::element_set_requirement` over
/// `service_common::validation_message::requirement`), and the order is the one those clauses
/// state: the `@length` maximum, then its minimum, then the `@pattern` — quoted as the expression
/// this service publishes, without the pair of anchors the model writes around it to make it a
/// whole-value match (`service_common::validation::unanchored`), while the CHECK above runs the
/// model's expression as written.
#[must_use]
pub fn attribute_name_requirement() -> String {
    ::service_common::validation_message::element_set_requirement(&[
        ::service_common::validation_message::requirement(
            ::aws_smithy_schema_server::constraints::ViolationKind::MaxLength(
                DATA_TABLE_NAME_MAX_LENGTH,
            ),
        ),
        ::service_common::validation_message::requirement(
            ::aws_smithy_schema_server::constraints::ViolationKind::MinLength(
                DATA_TABLE_NAME_MIN_LENGTH,
            ),
        ),
        ::service_common::validation_message::requirement(
            ::aws_smithy_schema_server::constraints::ViolationKind::Pattern(
                ::service_common::validation::unanchored(DATA_TABLE_NAME_PATTERN),
            ),
        ),
    ])
}

/// The position — counted from one, the way the validation layer counts a collection's entries —
/// of the first evaluation set of `sets` carrying an attribute name its member does not admit, or
/// `None` when every name of every set is one it admits.
///
/// The first one alone, because the envelope states ONE validation error: the refusal names the
/// set the caller has to correct, and a set is named once however many of its names broke a rule.
#[must_use]
pub fn attribute_names_refusal<'name>(
    sets: impl IntoIterator<Item = &'name [String]>,
) -> Option<usize> {
    sets.into_iter()
        .position(|names| names.iter().any(|name| !admits_attribute_name(name)))
        .map(|position| position + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: an attribute name is admitted exactly while it satisfies every requirement its
    /// element shape declares, and the refusal of a list carrying one that does not names the
    /// whole set of them.
    ///
    /// The rows span both ends of the published bound and one past each, a name the published
    /// expression admits that the issue did not cite (one carrying punctuation the class names),
    /// and one it refuses.
    #[test]
    fn an_attribute_name_satisfies_every_requirement_its_shape_declares() {
        let at_length = |count: usize| "a".repeat(count);
        let maximum = usize::try_from(DATA_TABLE_NAME_MAX_LENGTH).expect("a positive maximum");
        let minimum = usize::try_from(DATA_TABLE_NAME_MIN_LENGTH).expect("a positive minimum");
        // (case, the name, whether the member admits it)
        let rows: Vec<(&str, String, bool)> = vec![
            ("a name at the minimum length", at_length(minimum), true),
            ("a name at the maximum length", at_length(maximum), true),
            ("a name one past the maximum", at_length(maximum + 1), false),
            ("a name far past the maximum", at_length(maximum * 8), false),
            ("an empty name", String::new(), false),
            // The published expression names letters, separators, numbers and this punctuation:
            // `- _ . : = @ ' |`.
            ("a name of letters and spaces", "price per unit".to_string(), true),
            ("a name carrying the published punctuation", "a-b_c.d:e=f@g'h|i".to_string(), true),
            ("a name of digits", "2026".to_string(), true),
            ("a name carrying punctuation the expression does not name", "price!".to_string(), false),
            ("a name carrying a slash", "a/b".to_string(), false),
        ];

        for (case, name, admitted) in rows {
            assert_eq!(
                admits_attribute_name(&name),
                admitted,
                "case {case:?}: expected admitted={admitted}, got {}",
                admits_attribute_name(&name)
            );
        }

        let stated = attribute_name_requirement();
        let expected = "Member must satisfy constraint: [Member must have length less than or \
                        equal to 127, Member must have length greater than or equal to 1, Member \
                        must satisfy regular expression pattern: [\\p{L}\\p{Z}\\p{N}\\-_.:=@'|]+]";
        assert_eq!(
            stated, expected,
            "the refusal states every requirement the element shape declares: expected \
             {expected:?}, got {stated:?}"
        );
    }

    /// RULE: the refusal names the FIRST set whose names break a rule, counted from one, and a
    /// request whose every name is admitted is not refused at all.
    #[test]
    fn the_refusal_names_the_first_set_the_member_does_not_admit() {
        let long = "a".repeat(usize::try_from(DATA_TABLE_NAME_MAX_LENGTH).unwrap_or(127) + 1);
        let good: Vec<String> = vec!["price".to_string()];
        let bad: Vec<String> = vec!["price".to_string(), long];
        /// (case, the sets of attribute names, the set position the refusal names).
        type Row = (&'static str, Vec<Vec<String>>, Option<usize>);
        let rows: Vec<Row> = vec![
            ("one set of admitted names", vec![good.clone()], None),
            ("no set at all", Vec::new(), None),
            ("the only set", vec![bad.clone()], Some(1)),
            (
                "the second of two sets",
                vec![good.clone(), bad.clone()],
                Some(2),
            ),
            (
                "the third of three sets, with the first two admitted",
                vec![good.clone(), good.clone(), bad.clone()],
                Some(3),
            ),
            (
                "two offending sets, of which the first is named",
                vec![bad.clone(), good.clone(), bad.clone()],
                Some(1),
            ),
        ];

        for (case, sets, position) in rows {
            let actual = attribute_names_refusal(sets.iter().map(Vec::as_slice));
            assert_eq!(
                actual, position,
                "case {case:?}: expected {position:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a table's name is judged after its surrounding whitespace is trimmed, so a name that
    /// is nothing but whitespace carries no characters and is not one the member admits, while one
    /// whose TRIMMED form is inside the bound is.
    ///
    /// The rows span the published bound on the trimmed name — at each end and one past each —
    /// and names padded with every kind of surrounding whitespace.
    #[test]
    fn a_table_name_is_judged_on_its_trimmed_value() {
        let at_length = |count: usize| "a".repeat(count);
        let maximum = usize::try_from(DATA_TABLE_NAME_MAX_LENGTH).expect("a positive maximum");
        let minimum = usize::try_from(DATA_TABLE_NAME_MIN_LENGTH).expect("a positive minimum");
        // (case, the name as the request spelled it, whether the member admits it)
        let rows: Vec<(&str, String, bool)> = vec![
            ("a name at the minimum length", at_length(minimum), true),
            ("a name at the maximum length", at_length(maximum), true),
            (
                "a name one past the maximum",
                at_length(maximum + 1),
                false,
            ),
            (
                "a padded name whose trimmed form is at the maximum",
                format!("  {}  ", at_length(maximum)),
                true,
            ),
            (
                "a padded name whose trimmed form is one past the maximum",
                format!("  {}  ", at_length(maximum + 1)),
                false,
            ),
            ("an empty name", String::new(), false),
            ("a name of one space", " ".to_string(), false),
            ("a name of nothing but spaces", "     ".to_string(), false),
            ("a name of a tab", "\t".to_string(), false),
            ("a name of a newline", "\n".to_string(), false),
            (
                "a name padded with spaces",
                "  price per unit  ".to_string(),
                true,
            ),
            ("a name of letters and spaces", "price per unit".to_string(), true),
            ("a name of digits", "2026".to_string(), true),
            (
                "a name carrying punctuation the expression does not name",
                "price!".to_string(),
                false,
            ),
        ];

        for (case, name, admitted) in rows {
            let actual = admits_data_table_name(&name);
            assert_eq!(
                actual, admitted,
                "case {case:?}: expected admitted={admitted}, got {actual}"
            );
        }
    }

    /// RULE: two names are the same name to an instance when they differ only in case or in
    /// surrounding whitespace, and a name opening with one of the prefixes this plane keeps for
    /// its own names is refused however it is cased or padded.
    #[test]
    fn names_compare_without_case_or_surrounding_whitespace() {
        // (case, one name, the other, whether they are one name to this service)
        let pairs: [(&str, &str, &str, bool); 6] = [
            ("the same name twice", "prices", "prices", true),
            ("the same name in another case", "Prices", "pRICEs", true),
            ("the same name padded", "  prices", "prices\t", true),
            ("the same name padded and cased", " PRICES ", "prices", true),
            ("two different names", "prices", "price", false),
            ("a name that differs inside", "price list", "pricelist", false),
        ];
        for (case, one, other, same) in pairs {
            let actual = comparable_data_table_name(one) == comparable_data_table_name(other);
            assert_eq!(
                actual, same,
                "case {case:?}: expected same={same}, got {actual}"
            );
        }

        // (case, the name, whether it opens with a prefix this plane keeps)
        let rows: [(&str, &str, bool); 9] = [
            ("a plain name", "prices", false),
            ("the reserved service prefix", "connect:prices", true),
            ("the reserved service prefix cased", "CoNnEcT:prices", true),
            ("the reserved service prefix padded", "  connect:prices", true),
            ("the reserved cloud prefix", "aws:prices", true),
            ("the reserved cloud prefix cased", "AWS:prices", true),
            ("the prefix without its separator", "connect", false),
            ("the prefix inside the name", "my:connect:prices", false),
            ("a name opening with another prefix", "azure:prices", false),
        ];
        for (case, name, reserved) in rows {
            let actual = is_reserved_data_table_name(name);
            assert_eq!(
                actual, reserved,
                "case {case:?}: expected reserved={reserved}, got {actual}"
            );
        }
    }

    /// RULE: a description is admitted exactly while its trimmed value is inside the `@length`
    /// maximum its shape declares and matches the expression that shape PUBLISHES — every
    /// non-control character, plus a carriage return, a line feed and a tab.
    ///
    /// The rows span the published bound (at it, one past it, far past it, padded either side of
    /// it) and the character classes the expression names: ordinary text the snapshot's
    /// double-escaped expression would refuse, punctuation, a letter outside ASCII, the three
    /// whitespace characters the class names, and a control character it does not.
    #[test]
    fn a_description_is_held_to_the_expression_its_shape_publishes() {
        let at_length = |count: usize| "a".repeat(count);
        let maximum =
            usize::try_from(DATA_TABLE_DESCRIPTION_MAX_LENGTH).expect("a positive maximum");
        // (case, the description, whether the member admits it)
        let rows: Vec<(&str, String, bool)> = vec![
            (
                "a description of ordinary text",
                "What one unit costs, by region".to_string(),
                true,
            ),
            (
                "a description carrying punctuation",
                "Prices (2026) — per unit; see #notes!".to_string(),
                true,
            ),
            (
                "a description carrying a letter outside ASCII",
                "Préstamos por región".to_string(),
                true,
            ),
            (
                "a description carrying the line feed the class names",
                "One line\nand another".to_string(),
                true,
            ),
            (
                "a description carrying the carriage return and the tab the class names",
                "One line\r\n\tand another".to_string(),
                true,
            ),
            (
                "a description carrying a control character the class does not name",
                "a\u{7}b".to_string(),
                false,
            ),
            ("a description at the maximum length", at_length(maximum), true),
            (
                "a description one past the maximum",
                at_length(maximum + 1),
                false,
            ),
            (
                "a description far past the maximum",
                at_length(maximum * 4),
                false,
            ),
            (
                "a padded description whose trimmed form is at the maximum",
                format!("  {}  ", at_length(maximum)),
                true,
            ),
            (
                "a padded description whose trimmed form is one past the maximum",
                format!("  {}  ", at_length(maximum + 1)),
                false,
            ),
            ("an empty description", String::new(), false),
            (
                "a description of nothing but whitespace",
                "   \t  ".to_string(),
                false,
            ),
        ];

        for (case, description, admitted) in rows {
            let actual = admits_data_table_description(&description);
            assert_eq!(
                actual, admitted,
                "case {case:?}: expected admitted={admitted}, got {actual}"
            );
        }
    }
}
