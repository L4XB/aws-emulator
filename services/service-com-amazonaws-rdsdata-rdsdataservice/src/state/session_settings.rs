// SPDX-License-Identifier: CC0-1.0

//! The CONFIGURATION PARAMETERS one session of this data plane has SET.
//!
//! A statement reaches the database through a session, and a session carries the server's
//! configuration parameters: `SET <parameter> TO <value>` changes one of them for that
//! session, `current_setting(<parameter>)` reads it back and the clock readings that are the
//! session's LOCAL time follow the zone it holds. Both engines behind this API run such a
//! statement — it changes no row and returns no result set — so it is run here too rather
//! than handed to the engine behind this data plane, which has no such statement.
//!
//! WHAT THE SERVER IS CONFIGURED WITH: a session that has set nothing of its own still reads
//! the parameters the CLUSTER runs with, which are the ones its DB cluster parameter group
//! sets ([`SessionSettings::configured_with`], fed by [`super::preconditions::Admitted`] from
//! the control plane that owns the cluster). So the two layers a reader goes through are the
//! session's own `SET` first and the cluster's configuration under it
//! ([`SessionSettings::in_force`]) — the same order the wire endpoints of these clusters read
//! a parameter in (`service_common::pg_session_parameters` holds the values a server of this
//! emulator answers for itself, under both).
//!
//! WHOSE session it is: a call quoting a `transactionId` runs inside the session that
//! transaction holds, so a parameter one of its statements sets is in force for every later
//! statement of it; a call that quotes none is its own session, which ends when the call is
//! answered ([`super::Cluster::run_committed`] opens a fresh one for each). That is what the
//! settings travel with — the copy of the database a transaction writes into
//! ([`super::Database::snapshot`]), never the cluster's committed database.
//!
//! BOUNDED: a session holds at most [`MAX_SESSION_SETTINGS`] parameters, so a stream of
//! `SET`s naming fresh parameters cannot grow it without limit, and each value is bounded by
//! the engine's own value limit, the statement carrying it having been read by the parser
//! first. The configuration under it is bounded too: it is what the cluster's group carries,
//! read in a bounded number of pages ([`super::preconditions`]). Nothing here holds a lock
//! while a statement runs: the record is its own small lock, taken to read or write one
//! parameter and released at once.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

use super::SqlError;

/// How many configuration parameters one session may hold.
///
/// The same bound the native wire planes of this tree hold a session to
/// (`::service_common::sql_wire_planes::session`), well above the handful a client sets on a
/// connection.
pub(super) const MAX_SESSION_SETTINGS: usize = 64;

/// The configuration parameter whose value is the zone a session reads its local clock in,
/// named where every PostgreSQL surface of this emulator names it.
const TIME_ZONE_PARAMETER: &str = "TimeZone";

/// The parameters one session has SET, shared with the connection's own functions so a
/// `current_setting()` and a clock reading answer what the session holds NOW — over the
/// parameters the CLUSTER is configured with, which a session that set none of its own reads.
#[derive(Debug, Clone, Default)]
pub(super) struct SessionSettings {
    /// What THIS session's own statements have `SET`.
    set: Arc<Mutex<BTreeMap<String, String>>>,
    /// What the CLUSTER is configured with: the parameters its DB cluster parameter group
    /// sets, as the control plane that owns the cluster answered them. Empty for a cluster no
    /// control plane answered about, which is configured with nothing this service can read.
    configured: Arc<Mutex<BTreeMap<String, String>>>,
}

impl SessionSettings {
    /// Hold `value` for the parameter `name` for the rest of this session.
    ///
    /// A parameter already held is replaced, so re-setting one costs no room; one past the
    /// bound is refused as this emulator's own capacity, the statement having asked for more
    /// than a session holds.
    pub(super) fn set(&self, name: &str, value: &str) -> Result<(), SqlError> {
        let mut held = self.set.lock().unwrap_or_else(PoisonError::into_inner);
        let known = held.keys().any(|parameter| parameter.eq_ignore_ascii_case(name));
        if !known && held.len() >= MAX_SESSION_SETTINGS {
            return Err(SqlError::Capacity(format!(
                "this emulator holds at most {MAX_SESSION_SETTINGS} session settings at a time"
            )));
        }
        let key = held
            .keys()
            .find(|parameter| parameter.eq_ignore_ascii_case(name))
            .cloned()
            .unwrap_or_else(|| name.to_string());
        held.insert(key, value.to_string());
        Ok(())
    }

    /// The value this session SET for `name`, and `None` for a parameter it has not set —
    /// whose value is then the cluster's configuration, and under that the server's own
    /// ([`Self::in_force`]).
    ///
    /// Compared without regard to case, which is how a configuration parameter's name is
    /// read.
    pub(super) fn value(&self, name: &str) -> Option<String> {
        held_value(&self.set, name)
    }

    /// Record what the CLUSTER is configured with: the parameters its DB cluster parameter
    /// group sets, replacing what a previous call resolved.
    ///
    /// The record is shared with the connection's own functions, so a parameter the group sets
    /// between two calls is what the next statement reads.
    pub(super) fn configured_with(&self, parameters: &BTreeMap<String, String>) {
        self.configured
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone_from(parameters);
    }

    /// Every parameter the cluster is configured with, for a session opened on a COPY of this
    /// database ([`super::Database::snapshot`]), which is a session of the same server.
    pub(super) fn configured(&self) -> BTreeMap<String, String> {
        self.configured
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// The value IN FORCE for `name`: what this session has `SET`, else what the cluster is
    /// configured with, and `None` for a parameter neither holds — whose value is then the
    /// server's own ([`::service_common::pg_session_parameters`]).
    ///
    /// What a reader of a configuration parameter answers from, because that is the order a
    /// server resolves one in: a session's own `SET` overrides the configuration it started
    /// from, and the configuration overrides nothing the session set.
    pub(super) fn in_force(&self, name: &str) -> Option<String> {
        self.value(name)
            .or_else(|| held_value(&self.configured, name))
    }

    /// The TIME ZONE this session reads its local clock in: the zone it has set, and the
    /// server's own where it has set none.
    pub(super) fn zone(&self) -> String {
        self.in_force(TIME_ZONE_PARAMETER).unwrap_or_else(|| {
            ::service_common::pg_session_parameters::session_parameter(TIME_ZONE_PARAMETER)
                .unwrap_or(::service_common::sql_dialect_time::UTC_ZONE)
                .to_string()
        })
    }

    /// Every parameter this session holds, for a session that CONTINUES this one — the copy
    /// of the database a transaction writes into, which its own later statements run against.
    pub(super) fn held(&self) -> BTreeMap<String, String> {
        self.set
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Carry the parameters of the session `held` came from into this one.
    pub(super) fn carry_over(&self, held: BTreeMap<String, String>) {
        *self.set.lock().unwrap_or_else(PoisonError::into_inner) = held;
    }

    /// Begin a NEW session on this connection: a parameter an earlier call set is not in
    /// force for a call of its own, so the session it opens starts at the server's own
    /// values.
    pub(super) fn opened_afresh(&self) {
        self.set
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
    }
}

/// The value `held` carries for `name`, compared without regard to case, which is how a
/// configuration parameter's name is read.
fn held_value(held: &Mutex<BTreeMap<String, String>>, name: &str) -> Option<String> {
    held.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .find(|(parameter, _)| parameter.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a session holds the parameters it has SET — read back without regard to the
    /// case of the name, replaced when set again, carried into a session that continues it
    /// and gone from one opened afresh — and the zone it reads its clock in is the one it
    /// holds, the server's own until it sets one.
    #[test]
    fn a_session_holds_the_parameters_it_has_set() {
        let session = SessionSettings::default();
        assert_eq!(
            session.zone(),
            "UTC",
            "case \"a session that has set nothing\": expected the server's own zone, got {:?}",
            session.zone()
        );
        assert_eq!(
            session.value("TimeZone"),
            None,
            "case \"a session that has set nothing\": expected no parameter of its own"
        );

        session.set("TimeZone", "Asia/Kolkata").expect("the SET runs");
        // (case, the name the reader asks for, the value it must answer)
        for (case, asked, expected) in [
            ("the name as it was set", "TimeZone", Some("Asia/Kolkata")),
            ("the same name in another case", "timezone", Some("Asia/Kolkata")),
            ("a parameter it has not set", "DateStyle", None),
        ] {
            let read = session.value(asked);
            assert_eq!(
                read.as_deref(),
                expected,
                "case {case:?}: expected {expected:?}, got {read:?}"
            );
        }
        assert_eq!(
            session.zone(),
            "Asia/Kolkata",
            "case \"a session that set its zone\": expected the zone it set"
        );

        // Set again under another spelling of the same name: one parameter, the newer value.
        session.set("timezone", "Europe/Berlin").expect("the SET runs");
        assert_eq!(
            session.held().len(),
            1,
            "case \"the same parameter set twice\": expected one parameter, got {:?}",
            session.held()
        );
        assert_eq!(
            session.zone(),
            "Europe/Berlin",
            "case \"the same parameter set twice\": expected the newer value"
        );

        // A session that CONTINUES this one holds what it holds; one opened afresh holds
        // nothing of it.
        let carried = SessionSettings::default();
        carried.carry_over(session.held());
        assert_eq!(
            carried.zone(),
            "Europe/Berlin",
            "case \"a session continuing another\": expected the zone it carried over"
        );
        carried.opened_afresh();
        assert_eq!(
            carried.zone(),
            "UTC",
            "case \"a session opened afresh\": expected the server's own zone"
        );
    }

    /// RULE: a session holds at most [`MAX_SESSION_SETTINGS`] parameters, so a statement
    /// asking for one past that is refused — while setting a parameter it already holds is
    /// always served.
    #[test]
    fn a_session_holds_a_bounded_number_of_parameters() {
        let session = SessionSettings::default();
        for index in 0..MAX_SESSION_SETTINGS {
            session
                .set(&format!("parameter_{index}"), "on")
                .unwrap_or_else(|error| panic!("case \"parameter {index}\": expected it held, got {error:?}"));
        }
        let refused = session.set("one_too_many", "on");
        assert!(
            refused.is_err(),
            "case \"a parameter past the bound\": expected the refusal, got {refused:?}"
        );
        assert!(
            session.set("parameter_0", "off").is_ok(),
            "case \"a parameter it already holds\": expected it served at the bound"
        );
        assert_eq!(
            session.value("parameter_0").as_deref(),
            Some("off"),
            "case \"a parameter it already holds\": expected the newer value"
        );
    }

    /// RULE: the value a configuration parameter is IN FORCE with is the one this session
    /// `SET`, else the one the CLUSTER is configured with, and nothing for a parameter
    /// neither holds — whichever parameter it is, read under a name compared without regard
    /// to case, and kept for a session opened on a copy of the same server.
    ///
    /// The rows span what the rule generalises over: a parameter only the configuration
    /// holds, one the session set over the configuration, one of an extension's dotted
    /// namespace, one whose own value the session's clock is read in, and one nothing holds.
    #[test]
    fn a_parameter_in_force_is_the_sessions_own_over_the_clusters_configuration() {
        let session = SessionSettings::default();
        session.configured_with(&BTreeMap::from([
            ("pgaudit.log".to_string(), "none".to_string()),
            ("search_path".to_string(), "public".to_string()),
            ("TimeZone".to_string(), "Asia/Kolkata".to_string()),
        ]));
        session.set("search_path", "audit,public").expect("the SET runs");

        // (case, the name the reader asks for, the value in force for it)
        let rows: &[(&str, &str, Option<&str>)] = &[
            ("a parameter only the configuration sets", "pgaudit.log", Some("none")),
            ("the same name in another case", "PGAudit.Log", Some("none")),
            ("a parameter the session set over it", "search_path", Some("audit,public")),
            ("a parameter nothing holds", "pgaudit.log_level", None),
        ];
        for (case, asked, expected) in rows {
            let read = session.in_force(asked);
            assert_eq!(
                read.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?} for {asked:?}, got {read:?}"
            );
        }
        assert_eq!(
            session.zone(),
            "Asia/Kolkata",
            "case \"the zone the configuration sets\": expected it read in that zone, got {:?}",
            session.zone()
        );

        // A session opened on a COPY of the same database is a session of the same server, so
        // it is configured the same way; a session opened AFRESH keeps that configuration too,
        // because it is the server's and not the session's.
        let copy = SessionSettings::default();
        copy.configured_with(&session.configured());
        copy.carry_over(session.held());
        copy.opened_afresh();
        assert_eq!(
            copy.in_force("pgaudit.log").as_deref(),
            Some("none"),
            "case \"a session opened afresh on a copy\": expected the cluster's configuration, \
             got {:?}",
            copy.in_force("pgaudit.log")
        );
        assert_eq!(
            copy.in_force("search_path").as_deref(),
            Some("public"),
            "case \"a parameter the earlier session had set\": expected the configuration's own \
             value, got {:?}",
            copy.in_force("search_path")
        );
    }
}
