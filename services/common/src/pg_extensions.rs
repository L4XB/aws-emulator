// SPDX-License-Identifier: CC0-1.0

//! The EXTENSIONS a PostgreSQL-compatible resource of this emulator ships, and the catalog a
//! database records the ones installed in it in — one reading, for every surface that answers
//! for such a resource.
//!
//! `CREATE EXTENSION <name>` installs an extension INTO A DATABASE: the server resolves the
//! name against the control files its installation ships, and a name it has none for is not
//! available. So which names an installation has is a fact about the SERVER, and the list below
//! is that fact stated once — the engine endpoints a client dials and the HTTP data planes that
//! run a statement for it both resolve a name against it, so the doors of one resource cannot
//! disagree about which extensions it has.
//!
//! WHERE an install is recorded is the DATABASE: "the extension is installed in the current
//! database", so installing one in a database does not install it in another. Every surface
//! writes that record into the one backing the database is held in
//! ([`super::cluster_sql_volumes`]), under the catalog table below — so an extension installed
//! through one door is an extension the next statement on any other door reads back.
//!
//! Source: the extension lists Amazon RDS and Amazon Aurora publish for their PostgreSQL
//! engines ("Extension versions for Amazon RDS for PostgreSQL" and the Aurora PostgreSQL
//! release notes), with each default version and each `comment` as that extension's own control
//! file declares them.

/// One extension a PostgreSQL-compatible resource of this emulator ships.
#[derive(Debug, Clone, Copy)]
pub struct Extension {
    /// The name `CREATE EXTENSION` installs it under.
    pub name: &'static str,
    /// The version its control file declares as the default, which is what
    /// `pg_extension.extversion` reports for an install that names no version.
    pub version: &'static str,
    /// The one-line description its control file declares, which is what
    /// `pg_available_extensions.comment` reports for it.
    pub comment: &'static str,
    /// The extensions it requires, which `CASCADE` installs with it.
    pub requires: &'static [&'static str],
}

/// The extensions these resources ship, which is what `CREATE EXTENSION` can install.
///
/// A name this list does not carry is one the installation has no control file for, which is
/// the condition PostgreSQL answers `extension "<name>" is not available` to.
pub const EXTENSIONS: &[Extension] = &[
    Extension {
        name: "plpgsql",
        version: "1.0",
        comment: "PL/pgSQL procedural language",
        requires: &[],
    },
    Extension {
        name: "aws_commons",
        version: "1.2",
        comment: "Common data types across AWS services and their functions",
        requires: &[],
    },
    // The two integrations whose functions live in these extensions: `aws_s3` imports and
    // exports S3 objects, `aws_lambda` invokes a function, and AWS documents both as
    // requiring `aws_commons`.
    Extension {
        name: "aws_s3",
        version: "1.1",
        comment: "AWS S3 extension for importing data from S3",
        requires: &["aws_commons"],
    },
    Extension {
        name: "aws_lambda",
        version: "1.0",
        comment: "AWS Lambda Postgres integration",
        requires: &["aws_commons"],
    },
    Extension {
        name: "pgcrypto",
        version: "1.3",
        comment: "cryptographic functions",
        requires: &[],
    },
    // The AUDIT extension: the one whose classes of statement a session logs are set through
    // its own namespaced parameters (`pgaudit.log` and the rest), which a client configures
    // through the resource's parameter group and reads back through the session.
    Extension {
        name: "pgaudit",
        version: "16.0",
        comment: "provides auditing functionality",
        requires: &[],
    },
    Extension {
        name: "uuid-ossp",
        version: "1.1",
        comment: "generate universally unique identifiers (UUIDs)",
        requires: &[],
    },
    Extension {
        name: "hstore",
        version: "1.8",
        comment: "data type for storing sets of (key, value) pairs",
        requires: &[],
    },
    Extension {
        name: "citext",
        version: "1.6",
        comment: "data type for case-insensitive character strings",
        requires: &[],
    },
    Extension {
        name: "ltree",
        version: "1.2",
        comment: "data type for hierarchical tree-like structures",
        requires: &[],
    },
    Extension {
        name: "pg_trgm",
        version: "1.6",
        comment: "text similarity measurement and index searching based on trigrams",
        requires: &[],
    },
    Extension {
        name: "btree_gin",
        version: "1.3",
        comment: "support for indexing common datatypes in GIN",
        requires: &[],
    },
    Extension {
        name: "btree_gist",
        version: "1.7",
        comment: "support for indexing common datatypes in GiST",
        requires: &[],
    },
    Extension {
        name: "tablefunc",
        version: "1.0",
        comment: "functions that manipulate whole tables, including crosstab",
        requires: &[],
    },
    Extension {
        name: "pg_stat_statements",
        version: "1.10",
        comment: "track planning and execution statistics of all SQL statements executed",
        requires: &[],
    },
    Extension {
        name: "vector",
        version: "0.8.0",
        comment: "vector data type and ivfflat and hnsw access methods",
        requires: &[],
    },
];

/// The extensions these resources ship, in the order they publish them; see [`EXTENSIONS`].
#[must_use]
pub fn available_extensions() -> &'static [Extension] {
    EXTENSIONS
}

/// The extension `name` names among the ones these resources ship.
///
/// PostgreSQL resolves an extension by the name of its control file, which is case-sensitive,
/// so this is an exact match.
#[must_use]
pub fn extension(name: &str) -> Option<&'static Extension> {
    EXTENSIONS.iter().find(|entry| entry.name == name)
}

/// The extensions `entry` requires that `installed` does not already carry, deepest first —
/// what a `CASCADE` installs ahead of the extension the statement names, and what a statement
/// without one is refused for.
#[must_use]
pub fn required_extensions(entry: &Extension, installed: &[String]) -> Vec<Extension> {
    let mut order = Vec::new();
    collect_requirements(entry, installed, &mut order);
    order
}

/// The walk behind [`required_extensions`]: an extension's own requirements come before it, and
/// one already installed or already queued is not queued again.
fn collect_requirements(entry: &Extension, installed: &[String], order: &mut Vec<Extension>) {
    for required in entry.requires {
        if installed.iter().any(|known| known == required)
            || order.iter().any(|queued: &Extension| queued.name == *required)
        {
            continue;
        }
        if let Some(required) = extension(required) {
            collect_requirements(required, installed, order);
            order.push(*required);
        }
    }
}

/// `pg_extension`, as a database of this emulator keeps it: one row per extension installed in
/// THAT database, which is where a client reads them back from.
pub const EXTENSION_CATALOG: &str = "pg_extension";

/// The statement that brings that catalog into existence, run before the first row is written
/// into it.
pub const CREATE_EXTENSION_CATALOG: &str = "CREATE TABLE IF NOT EXISTS pg_extension (\
     oid integer PRIMARY KEY, extname text NOT NULL, extowner text NOT NULL, \
     extnamespace text NOT NULL, extversion text NOT NULL)";

/// And the one that writes a row into it: the extension's name, its owner, the schema its
/// objects went in and the version installed — the columns [`EXTENSION_CATALOG_COLUMNS`] names,
/// in that order.
pub const RECORD_EXTENSION: &str = "INSERT INTO pg_extension \
     (oid, extname, extowner, extnamespace, extversion) VALUES (NULL, ?, ?, ?, ?)";

/// The columns of that catalog, for a surface that renders the row it writes rather than
/// sending it as parameters.
pub const EXTENSION_CATALOG_COLUMNS: &str = "oid, extname, extowner, extnamespace, extversion";

/// The schema an extension's objects go in when the statement names none, which is the schema a
/// client's own objects are in.
pub const DEFAULT_EXTENSION_SCHEMA: &str = "public";

/// The extension every PostgreSQL database is created with.
///
/// `CREATE DATABASE` copies `template1`, which carries the procedural language, so a client
/// reads it back from the catalog of a database nobody has installed anything in.
pub const PRE_INSTALLED_EXTENSION: &str = "plpgsql";

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: an extension these resources ship is resolved by the name its control file
    /// carries, with the version and the requirements that file declares; a name no control
    /// file carries resolves to nothing.
    ///
    /// The rows span what the rule generalises over: an extension with no requirements, one
    /// that requires another, the one every database is created with, the audit extension
    /// whose parameters a session reads, and a name the installation does not ship.
    #[test]
    fn an_extension_is_resolved_by_the_name_its_control_file_carries() {
        // (case, the name asked for, the version it installs at, what it requires)
        let rows: &[(&str, &str, Option<&str>, &[&str])] = &[
            ("an extension with no requirements", "pgcrypto", Some("1.3"), &[]),
            ("one that requires another", "aws_s3", Some("1.1"), &["aws_commons"]),
            (
                "the one every database is created with",
                PRE_INSTALLED_EXTENSION,
                Some("1.0"),
                &[],
            ),
            ("the audit extension", "pgaudit", Some("16.0"), &[]),
            ("a name no control file carries", "not_an_extension", None, &[]),
        ];
        for (case, asked, version, requires) in rows {
            let found = extension(asked);
            assert_eq!(
                found.map(|entry| entry.version),
                *version,
                "case {case:?}: expected {asked:?} at {version:?}, got {:?}",
                found.map(|entry| entry.version)
            );
            if let Some(found) = found {
                assert_eq!(
                    found.requires, *requires,
                    "case {case:?}: expected {asked:?} to require {requires:?}, got {:?}",
                    found.requires
                );
            }
        }
    }

    /// RULE: the requirements a `CASCADE` installs are the ones the extension declares that the
    /// database does not already hold, each before the extension that needs it.
    #[test]
    fn the_requirements_to_install_are_the_ones_the_database_does_not_hold() {
        let needs = extension("aws_s3").expect("the list carries aws_s3");
        let nothing_installed: Vec<String> = Vec::new();
        let missing = required_extensions(needs, &nothing_installed);
        assert_eq!(
            missing.iter().map(|entry| entry.name).collect::<Vec<_>>(),
            vec!["aws_commons"],
            "case \"a database holding nothing\": expected the requirement first, got {:?}",
            missing.iter().map(|entry| entry.name).collect::<Vec<_>>()
        );
        let already = vec!["aws_commons".to_string()];
        assert!(
            required_extensions(needs, &already).is_empty(),
            "case \"a database already holding the requirement\": expected nothing to install"
        );
    }
}
