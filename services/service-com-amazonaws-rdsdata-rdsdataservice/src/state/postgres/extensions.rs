// SPDX-License-Identifier: CC0-1.0

//! The statements that install an EXTENSION into a database of this data plane's cluster and
//! take one out again, and the sentences PostgreSQL refuses each of them with.
//!
//! An extension belongs to a DATABASE, so these are planned as statements of the database
//! ([`plan_extension`]) and recorded in the catalog every surface of the cluster reads an
//! install back from (`::service_common::pg_extensions`).

use super::*;

/// The plan of a statement that installs or drops an EXTENSION, and `None` for every statement
/// that is not one.
///
/// PostgreSQL installs an extension INTO A DATABASE — "the extension is installed in the
/// current database" — resolving the name against the control files the server's installation
/// ships, so a name it has none for is not available and a name it has is installed at the
/// version that file declares. Which names a resource of this emulator ships is stated once
/// ([`::service_common::pg_extensions`]), and the record of the ones installed lives IN the
/// database, under that module's catalog table: the backing this data plane writes is the
/// cluster's own (`crate::state::Database::open`), so an extension installed through this door
/// is one a session on the cluster's engine endpoints reads back, and the other way round.
///
/// Planned as a statement OF THE DATABASE, like a schema is and for the same reason: an
/// extension installed inside a transaction travels with that transaction's copy of the
/// database and lands when it commits.
///
/// `Err` is the sentence PostgreSQL refuses the statement with, worded from what the database
/// holds — an extension it already has, one the server does not ship, a requirement that is not
/// installed, an extension it does not have, or one another installed extension requires.
pub(super) fn plan_extension(statement: &Statement, catalog: &Catalog<'_>) -> Result<Option<Plan>, SqlError> {
    use ::service_common::pg_extensions as extensions;

    match statement {
        Statement::CreateExtension {
            name,
            if_not_exists,
            cascade,
            schema,
            version,
            ..
        } => {
            let named = name.value.clone();
            let installed = (catalog.installed_extensions)();
            if installed.contains(&named) {
                // `IF NOT EXISTS` is the idempotent form: PostgreSQL answers a notice and
                // installs nothing, which is a statement that changes nothing here.
                if *if_not_exists {
                    return Ok(Some(definition_plan(
                        extensions::CREATE_EXTENSION_CATALOG.to_string(),
                        Vec::new(),
                        Vec::new(),
                    )));
                }
                return Err(SqlError::Engine(extension_already_exists(&named)));
            }
            let Some(entry) = extensions::extension(&named) else {
                return Err(SqlError::Engine(extension_is_not_available(&named)));
            };
            // What has to be installed before it: `CASCADE` is what lets this statement
            // install them, and without it PostgreSQL refuses and names the one that is
            // missing.
            let required = extensions::required_extensions(entry, &installed);
            if let Some(missing) = required.first() {
                if !*cascade {
                    return Err(SqlError::Engine(required_extension_missing(missing.name)));
                }
            }
            // An extension's objects go in the schema the statement names, and in the one a
            // client's own objects are in where it names none.
            let namespace = schema
                .as_ref()
                .map_or(extensions::DEFAULT_EXTENSION_SCHEMA, |schema| {
                    schema.value.as_str()
                });
            let mut follow_on: Vec<String> = required
                .iter()
                .map(|install| record_extension(install.name, catalog.user, namespace, install.version))
                .collect();
            // A `VERSION` clause names the version of the extension the STATEMENT is for; the
            // requirements a `CASCADE` installs are installed at the version each declares.
            let installing = version
                .as_ref()
                .map_or(entry.version, |version| version.value.as_str());
            follow_on.push(record_extension(
                entry.name,
                catalog.user,
                namespace,
                installing,
            ));
            Ok(Some(definition_plan(
                extensions::CREATE_EXTENSION_CATALOG.to_string(),
                follow_on,
                Vec::new(),
            )))
        }
        Statement::DropExtension {
            names,
            if_exists,
            cascade_or_restrict,
        } => {
            let cascade = matches!(
                cascade_or_restrict,
                Some(sqlparser::ast::ReferentialAction::Cascade)
            );
            let installed = (catalog.installed_extensions)();
            let mut follow_on = Vec::new();
            for name in names {
                let named = name.value.clone();
                if !installed.contains(&named) {
                    // `IF EXISTS` is this statement's idempotent form, as it is for a drop of
                    // any other object: PostgreSQL answers a notice and drops nothing.
                    if *if_exists {
                        continue;
                    }
                    return Err(SqlError::Engine(extension_does_not_exist(&named)));
                }
                // An extension another INSTALLED extension requires is not dropped on its own:
                // PostgreSQL refuses it unless the drop says to take the dependents with it.
                let dependents: Vec<&str> = installed
                    .iter()
                    .filter(|candidate| {
                        extensions::extension(candidate).is_some_and(|entry| {
                            entry.requires.iter().any(|required| *required == named)
                        })
                    })
                    .map(String::as_str)
                    .collect();
                if !dependents.is_empty() && !cascade {
                    return Err(SqlError::Engine(extension_has_dependents(&named)));
                }
                for dependent in dependents {
                    follow_on.push(forget_extension(dependent));
                }
                follow_on.push(forget_extension(&named));
            }
            Ok(Some(definition_plan(
                extensions::CREATE_EXTENSION_CATALOG.to_string(),
                follow_on,
                Vec::new(),
            )))
        }
        _ => Ok(None),
    }
}

/// The statement the ENGINE runs to record one installed extension in the database's own
/// extension catalog, which is where every surface of the cluster reads it back from.
pub(super) fn record_extension(name: &str, owner: &str, namespace: &str, version: &str) -> String {
    format!(
        "INSERT INTO {catalog} ({columns}) VALUES (NULL, {name}, {owner}, {namespace}, {version})",
        catalog = ::service_common::pg_extensions::EXTENSION_CATALOG,
        columns = ::service_common::pg_extensions::EXTENSION_CATALOG_COLUMNS,
        name = catalog::quoted_literal(name),
        owner = catalog::quoted_literal(owner),
        namespace = catalog::quoted_literal(namespace),
        version = catalog::quoted_literal(version),
    )
}

/// And the one it runs to take an extension out of that catalog again.
pub(super) fn forget_extension(name: &str) -> String {
    format!(
        "DELETE FROM {catalog} WHERE extname = {name}",
        catalog = ::service_common::pg_extensions::EXTENSION_CATALOG,
        name = catalog::quoted_literal(name),
    )
}

/// How PostgreSQL states that an extension a statement would install is already installed in
/// the database, under the SQLSTATE of a duplicate object.
pub(super) fn extension_already_exists(name: &str) -> String {
    postgresql_error(
        &format!("extension \"{name}\" already exists"),
        SQLSTATE_DUPLICATE_OBJECT,
    )
}

/// And that the server's installation ships no such extension at all, under the SQLSTATE of a
/// feature it does not have.
pub(super) fn extension_is_not_available(name: &str) -> String {
    postgresql_error(
        &format!("extension \"{name}\" is not available"),
        SQLSTATE_FEATURE_NOT_SUPPORTED,
    )
}

/// And that an extension the statement's own needs is not installed, which a `CASCADE` is what
/// installs.
pub(super) fn required_extension_missing(name: &str) -> String {
    postgresql_error(
        &format!("required extension \"{name}\" is not installed"),
        SQLSTATE_UNDEFINED_OBJECT,
    )
}

/// And that an extension a drop names is not one the database has.
pub(super) fn extension_does_not_exist(name: &str) -> String {
    postgresql_error(
        &format!("extension \"{name}\" does not exist"),
        SQLSTATE_UNDEFINED_OBJECT,
    )
}

/// And that another installed extension requires it, which a drop takes with it only when it
/// says so: PostgreSQL's own sentence, closed with the hint it closes it with.
pub(super) fn extension_has_dependents(name: &str) -> String {
    postgresql_error(
        &format!(
            "cannot drop extension {name} because other objects depend on it; \
             Hint: {DROP_CASCADE_HINT}"
        ),
        SQLSTATE_DEPENDENT_OBJECTS_REMAIN,
    )
}
