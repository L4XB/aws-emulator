// SPDX-License-Identifier: CC0-1.0

//! WHICH SQL functions a statement running on one of this service's databases
//! may call: an ALLOW-LIST, so a function nothing here considered is refused.
//!
//! The engine behind a database is a real SQL engine, and the functions it
//! publishes are not all computation over the values in that database: some of
//! them reach the HOST — the engine's own code loader, the shell's file
//! functions — and a later engine build may publish another. A list of the ones
//! to refuse would admit every one of those it has not been told about, so what
//! decides is a list of the ones a statement MAY call, and everything else is
//! refused by the engine's authorizer ([`super::authorize`]).
//!
//! Two lists make it up, and neither is written twice: the functions every
//! confined SQLite database of this emulator publishes
//! ([`::service_common::sqlite_confinement::PERMITTED_SQL_FUNCTIONS`], which
//! deliberately omits the host-reaching ones), and the ones THIS service
//! registers on every database's connection because the data warehouse has them
//! and the engine does not ([`INSTALLED_FUNCTIONS`]).

use super::character_width;

/// Whether a statement on one of this service's databases may call
/// `function_name`.
///
/// Compared case-INSENSITIVELY, because a SQL function name is: a statement may
/// spell one in any case and the engine resolves the same function, so the
/// policy has to read it the same way.
pub(super) fn permitted(function_name: &str) -> bool {
    // The host-reaching names this service refuses by name as well, so a name
    // that ever reached either list is still refused.
    if super::DENIED_SQL_FUNCTIONS
        .iter()
        .any(|denied| function_name.eq_ignore_ascii_case(denied))
    {
        return false;
    }
    ::service_common::sqlite_confinement::sql_function_is_permitted(function_name)
        || INSTALLED_FUNCTIONS
            .iter()
            .any(|installed| function_name.eq_ignore_ascii_case(installed))
}

/// The functions THIS service registers on a database's connection, each one a
/// function the data warehouse publishes and the engine does not.
///
/// One entry per name an installer registers:
/// [`super::functions::install`] and [`super::functions::bind_session`], the
/// string, hash, null-handling, clock and session functions;
/// [`super::date_parts::install`], the ones whose first argument is a date-part
/// keyword; [`super::warehouse_types::install`], the geometric and currency
/// types' constructors; [`super::semi_structured::install`], the
/// semi-structured type's; [`super::load_counters::install`], what the last load
/// of a connection reports; and [`super::character_width::install`], the width a
/// character column declares.
const INSTALLED_FUNCTIONS: &[&str] = &[
    // `super::functions`: the hashes.
    "md5",
    "sha",
    "sha1",
    "sha2",
    // The string functions.
    "len",
    "left",
    "right",
    "repeat",
    "replicate",
    "lpad",
    "rpad",
    "reverse",
    "strpos",
    "charindex",
    "split_part",
    "initcap",
    "btrim",
    // The null-handling functions.
    "nvl",
    "nvl2",
    // The clock.
    "getdate",
    "now",
    // The niladic SESSION functions, bound before each statement runs, and the
    // leader-node context function bound with them.
    "current_user",
    "session_user",
    "current_database",
    "current_schema",
    "current_namespace",
    // `super::date_parts`: the functions a date part is the first argument of.
    "datediff",
    "dateadd",
    "date_part",
    // `super::warehouse_types`: the geometric types' constructors, and the
    // currency type's.
    "point",
    "lseg",
    "box",
    "path",
    "polygon",
    "circle",
    "money",
    // `super::semi_structured`: the semi-structured type's constructor.
    "super",
    // `super::load_counters`: what the connection's last `COPY` loaded.
    "pg_last_copy_count",
    // `super::character_width`: the constraint a value written into a character
    // column passes through, which carries the width that column declares.
    character_width::WIDTH_FUNCTION,
    // The SERVER functions a NATIVE session's own front end registers on this
    // connection before it runs a statement
    // (`::service_common::sql_wire_planes::sql_engine::install_server_functions`),
    // each answering from that session's own view: which server it is, which
    // database and user the session is on, the id it was given, the row id its
    // last insert minted, and the value it holds for a configuration parameter.
    // The session functions above are the rest of that set.
    "version",
    "database",
    "current_catalog",
    "current_role",
    "user",
    "connection_id",
    "last_insert_id",
    "lastval",
    "current_setting",
];

#[cfg(test)]
mod tests {
    use super::*;

    /// Every function an installer registers is one a statement may call, and
    /// the engine's own host-reaching functions are not — whichever case a
    /// statement spells either in.
    #[test]
    fn only_a_listed_function_is_permitted() {
        for (case, name, expected) in [
            ("a warehouse function of this service", "split_part", true),
            ("the same name in upper case", "SPLIT_PART", true),
            ("a session function", "current_user", true),
            ("a type constructor", "money", true),
            ("a core engine function", "substr", true),
            ("an aggregate", "count", true),
            // The engine's own code loader and the shell's file functions,
            // which no client of an emulated database needs.
            ("the engine's code loader", "load_extension", false),
            ("a file reader", "readfile", false),
            ("a file writer", "writefile", false),
            // A name no list carries, which is what a later engine build's new
            // function is.
            ("a function nothing listed", "unlisted_function", false),
        ] {
            assert_eq!(
                permitted(name),
                expected,
                "case {case:?}: expected permitted({name:?}) to be {expected}"
            );
        }
    }

    /// Every name an installer registers is permitted, read off the list the
    /// authorizer answers from — so a function this service adds cannot be
    /// registered and then refused.
    #[test]
    fn every_installed_function_is_permitted() {
        for installed in INSTALLED_FUNCTIONS {
            assert!(
                permitted(installed),
                "case {installed:?}: a function this service installs must be callable"
            );
        }
    }
}
