// SPDX-License-Identifier: CC0-1.0

//! The dimension GROUPS a resource's load can be aggregated by: which groups Performance
//! Insights publishes for a `ServiceType`, and the dimensions within each.
//!
//! One catalog, read by both operations that name a group:
//!
//! * `ListAvailableResourceDimensions` ENUMERATES it — "retrieve the dimensions that can be
//!   queried for each specified metric type on a specified DB instance" — filtered by the
//!   request's `ServiceType`;
//! * `GetResourceMetrics` is judged AGAINST it: `MetricQuery.GroupBy` must name a group the
//!   addressed data source publishes, and a request naming anything else — a group the
//!   service has no such name for, one it publishes only for the other `ServiceType`, or a
//!   dimension name presented as a group — is refused with the modelled
//!   `InvalidArgumentException` under [`UNKNOWN_GROUP_MESSAGE`] rather than answered with a
//!   series under a key the real service would never return.
//!
//! Which ATTRIBUTES of a session each group's dimensions read is a different question, and
//! the one the activity projection answers ([`super::activity::group_dimensions`]): a group
//! this catalog publishes whose dimensions nothing this emulator's engines record holds no
//! key, which is the honest report of an attribute no session here has rather than a
//! refusal.

/// Which `ServiceType` values a dimension group is available for.
///
/// The model documents availability per ENGINE; a request names only a `ServiceType`, and a
/// `ServiceType` that does not own the addressed data source has already been refused by the
/// time the catalog is read, so `RDS` means "available on some engine other than Amazon
/// DocumentDB" and `DOCDB` means "available on Amazon DocumentDB".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Availability {
    /// Documented for Amazon DocumentDB as well as for other engines, or documented with no
    /// engine restriction at all.
    EveryServiceType,
    /// Documented as "all engines except Amazon DocumentDB", or for a named Aurora/RDS
    /// engine.
    RdsOnly,
    /// Documented as "only Amazon DocumentDB".
    DocDbOnly,
}

/// One dimension group of the published catalog, with the dimensions it holds.
#[derive(Debug)]
pub struct DimensionGroupSpec {
    /// The group name, as `DimensionGroup.Group` documents it.
    pub group: &'static str,
    /// The engines, as a `ServiceType`, this group is documented for.
    availability: Availability,
    /// The group's dimensions, as `DimensionGroup.Dimensions` documents them, in
    /// lexicographic order.
    pub dimensions: &'static [&'static str],
}

impl DimensionGroupSpec {
    /// Whether this group is available for a request's `ServiceType`. An unmodelled service
    /// type reaches neither arm: the validation stage refuses a value outside the
    /// `ServiceType` enum before any handler runs.
    pub fn is_available_for(&self, service_type: &str) -> bool {
        match self.availability {
            Availability::EveryServiceType => true,
            Availability::RdsOnly => service_type == "RDS",
            Availability::DocDbOnly => service_type == "DOCDB",
        }
    }

    /// Whether `name` is one of this group's own dimensions.
    ///
    /// What `DimensionGroup.Dimensions` is judged by: the member is "a list of specific
    /// dimensions from a dimension group", so a name this group does not hold — one of
    /// another group, or no dimension at all — names no dimension the request could be
    /// answered for, whatever else the catalog publishes.
    pub fn holds_dimension(&self, name: &str) -> bool {
        self.dimensions.contains(&name)
    }
}

/// The group `group` names on a data source of `service_type`, or `None` for a name that
/// service type publishes no group under.
#[must_use]
pub fn published_group(
    service_type: &str,
    group: &str,
) -> Option<&'static DimensionGroupSpec> {
    DIMENSION_GROUP_CATALOG
        .iter()
        .find(|spec| spec.group == group && spec.is_available_for(service_type))
}

/// Whether `name` is a DIMENSION of some group this service publishes for `service_type`.
///
/// The catalog's groups hold every dimension the model documents, so their union is the
/// dimension vocabulary of a data source of that service type — the names
/// `ListAvailableResourceDimensions` enumerates for it, and the only names a request may
/// select activity by ([`super::metric_filters`]). A name the catalog holds only for the
/// OTHER service type is not one of them, the same scoping [`published_group`] applies to a
/// group name.
#[must_use]
pub fn published_dimension(service_type: &str, name: &str) -> bool {
    DIMENSION_GROUP_CATALOG
        .iter()
        .filter(|spec| spec.is_available_for(service_type))
        .any(|spec| spec.dimensions.contains(&name))
}

/// The sentence a request naming a DIMENSION the addressed data source does not publish is
/// refused with, under the modelled `InvalidArgumentException` (HTTP 400).
///
/// Entirely FIXED text, as the service words it: it states that the dimension is not a known
/// one and takes nothing from the request — not the name it did not recognise, not the group
/// it was named under, not the data source — so one sentence answers every name that is no
/// dimension, whatever its form and whichever member carried it: an entry of a
/// `DimensionGroup.Dimensions` list, or a key of a `Filter`
/// ([`super::metric_filters`]). The same shape as [`UNKNOWN_GROUP_MESSAGE`] beside it.
pub const UNKNOWN_DIMENSION_MESSAGE: &str = "The specified dimension is not a known dimension";

/// The sentence a `GroupBy.Group` naming no group of the addressed data source is refused
/// with, under the modelled `InvalidArgumentException` (HTTP 400).
///
/// Entirely FIXED text, as the service words it: it states that the group is not a known one
/// and takes nothing from the request — not the value it did not recognise, not the data
/// source, not the service type — so one sentence answers every name that is not a group of
/// the addressed resource.
pub const UNKNOWN_GROUP_MESSAGE: &str = "The specified group is not a known group";

/// The dimension groups Performance Insights publishes for a DB load metric, and the
/// dimensions within each.
///
/// SOURCE: this service's own model documentation, both halves of it —
///
/// ```text
/// smithy_query(query="doc",shape="DimensionGroup",member="Group")
/// smithy_query(query="doc",shape="DimensionGroup",member="Dimensions")
/// ```
///
/// — the first naming every group and the engines it is permitted on, the second naming every
/// dimension. A group is listed here with the dimensions that documentation gives it, and
/// with the availability its own entry states: "only Amazon DocumentDB" is
/// [`Availability::DocDbOnly`], "all engines except Amazon DocumentDB" and an entry naming
/// only Aurora/RDS engines is [`Availability::RdsOnly`], and an entry that names Amazon
/// DocumentDB among others or restricts nothing ("all engines") is
/// [`Availability::EveryServiceType`].
///
/// Two consequences of reading the documentation rather than guessing around it:
///
/// * `db.plans` is NOT here. The group is documented, but the `Dimensions` list gives it no
///   dimension, so the emulator has nothing to report within it and says nothing about it
///   rather than publishing an empty group.
/// * `db.session_type` is `RDS`, from its group entry ("only Aurora PostgreSQL and RDS
///   PostgreSQL"), even though its dimension entry (`db.session_type.name`) says "only Amazon
///   DocumentDB". The two sentences disagree in AWS's own model; group availability is
///   decided by the group's entry, which is what the enumerating operation reports.
///
/// Held in lexicographic order by group name, so a paged answer visits each (metric type,
/// group) pair exactly once and a cursor's offset keeps its meaning across pages.
pub const DIMENSION_GROUP_CATALOG: &[DimensionGroupSpec] = &[
    DimensionGroupSpec {
        group: "db",
        availability: Availability::EveryServiceType,
        dimensions: &["db.name"],
    },
    DimensionGroupSpec {
        group: "db.application",
        availability: Availability::EveryServiceType,
        dimensions: &["db.application.name"],
    },
    DimensionGroupSpec {
        group: "db.blocking_object",
        availability: Availability::EveryServiceType,
        dimensions: &[
            "db.blocking_object.id",
            "db.blocking_object.type",
            "db.blocking_object.value",
        ],
    },
    DimensionGroupSpec {
        group: "db.blocking_session",
        availability: Availability::EveryServiceType,
        dimensions: &["db.blocking_session.id"],
    },
    DimensionGroupSpec {
        group: "db.blocking_sql",
        availability: Availability::EveryServiceType,
        dimensions: &["db.blocking_sql.id", "db.blocking_sql.sql"],
    },
    DimensionGroupSpec {
        group: "db.host",
        availability: Availability::EveryServiceType,
        dimensions: &["db.host.id", "db.host.name"],
    },
    DimensionGroupSpec {
        group: "db.query",
        availability: Availability::DocDbOnly,
        dimensions: &[
            "db.query.db_id",
            "db.query.id",
            "db.query.statement",
            "db.query.tokenized_id",
        ],
    },
    DimensionGroupSpec {
        group: "db.query_tokenized",
        availability: Availability::DocDbOnly,
        dimensions: &[
            "db.query.tokenized.db_id",
            "db.query.tokenized.id",
            "db.query.tokenized.statement",
        ],
    },
    DimensionGroupSpec {
        group: "db.session_type",
        availability: Availability::RdsOnly,
        dimensions: &["db.session_type.name"],
    },
    DimensionGroupSpec {
        group: "db.sql",
        availability: Availability::RdsOnly,
        dimensions: &[
            "db.sql.db_id",
            "db.sql.id",
            "db.sql.statement",
            "db.sql.tokenized_id",
        ],
    },
    DimensionGroupSpec {
        group: "db.sql_tokenized",
        availability: Availability::RdsOnly,
        dimensions: &[
            "db.sql_tokenized.db_id",
            "db.sql_tokenized.id",
            "db.sql_tokenized.statement",
        ],
    },
    DimensionGroupSpec {
        group: "db.user",
        availability: Availability::RdsOnly,
        dimensions: &["db.user.id", "db.user.name"],
    },
    DimensionGroupSpec {
        group: "db.wait_event",
        availability: Availability::RdsOnly,
        dimensions: &["db.wait_event.name", "db.wait_event.type"],
    },
    DimensionGroupSpec {
        group: "db.wait_event_type",
        availability: Availability::RdsOnly,
        dimensions: &["db.wait_event_type.name"],
    },
    DimensionGroupSpec {
        group: "db.wait_state",
        availability: Availability::DocDbOnly,
        dimensions: &["db.wait_state.name"],
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a group is published for the `ServiceType` its own documentation names, and for
    /// no other — so a name outside the catalog, and a name the catalog holds for the OTHER
    /// service type, is no group of the addressed data source.
    #[test]
    fn a_group_is_published_for_the_service_type_its_entry_names() {
        // The rows span the classes a `Group` value falls in: a group both service types
        // publish, one each publishes alone, a dimension name presented as a group, a
        // group name with no prefix, a misspelling, and the empty value.
        let rows: &[(&str, bool, bool)] = &[
            // (the value, published for RDS, published for DOCDB)
            ("db", true, true),
            ("db.host", true, true),
            ("db.wait_event", true, false),
            ("db.wait_event_type", true, false),
            ("db.sql", true, false),
            ("db.user", true, false),
            ("db.query", false, true),
            ("db.wait_state", false, true),
            ("db.wait_event.name", false, false),
            ("wait_event", false, false),
            ("db.nonexistent_group", false, false),
            ("DB.WAIT_EVENT", false, false),
            ("", false, false),
        ];
        for (group, on_rds, on_docdb) in rows {
            for (service_type, published) in [("RDS", on_rds), ("DOCDB", on_docdb)] {
                let found = published_group(service_type, group);
                assert_eq!(
                    found.is_some(),
                    *published,
                    "case the group {group:?} on {service_type}: expected published = \
                     {published}, got {:?}",
                    found.map(|spec| spec.group)
                );
            }
        }
    }

    /// RULE: a published group carries the dimensions its own documentation gives it, which
    /// is what both the enumerating operation reports and a grouped series is keyed by.
    #[test]
    fn a_published_group_carries_its_documented_dimensions() {
        let rows: &[(&str, &str, &[&str])] = &[
            ("RDS", "db.wait_event", &["db.wait_event.name", "db.wait_event.type"]),
            ("RDS", "db.wait_event_type", &["db.wait_event_type.name"]),
            ("RDS", "db.user", &["db.user.id", "db.user.name"]),
            ("DOCDB", "db.wait_state", &["db.wait_state.name"]),
        ];
        for (service_type, group, dimensions) in rows {
            let spec = published_group(service_type, group)
                .unwrap_or_else(|| panic!("case {group}: it is published for {service_type}"));
            assert_eq!(
                spec.dimensions, *dimensions,
                "case the group {group} on {service_type}: expected its documented \
                 dimensions, got {:?}",
                spec.dimensions
            );
        }
    }
}
