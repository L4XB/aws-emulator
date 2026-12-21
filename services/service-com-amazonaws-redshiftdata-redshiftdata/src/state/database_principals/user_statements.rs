// SPDX-License-Identifier: CC0-1.0

//! The USER family of this dialect's authorization vocabulary — `CREATE USER`,
//! `ALTER USER` and `DROP USER` — read from the token stream and applied to the
//! database's catalogue of principals.
//!
//! A database user is a PRINCIPAL of the database exactly as a group is: it is
//! granted privileges, it joins groups, and the database's own catalog lists it
//! ([`super::Principals`]). None of that is work for a SQL engine — a user is not
//! a relation — so these statements are read here and applied to that catalogue,
//! exactly as the group family is ([`super::read_tokens`]).
//!
//! The reading is the DIALECT's and never a text scan: the parser models the
//! family no more than it models `LOCK`, so the forms are read off the token
//! stream the dialect's own tokenizer produced — a keyword inside a string
//! literal or a comment starts no statement.
//!
//! Source for every grammar and every bound below: the Amazon Redshift *SQL
//! reference* entries for `CREATE USER`, `ALTER USER` and `DROP USER`, and — for
//! the wording of a refusal, which Amazon Redshift takes from the PostgreSQL
//! server it is derived from — PostgreSQL's own sentences for a user or a group a
//! statement names.
//!
//! What the catalogue records of one is what a surface of this database
//! publishes: the user's name and the identifier it is given, which its catalog
//! reports, and whether it is a SUPERUSER, which `CREATEUSER` grants. The
//! PASSWORD a statement names is read so the warehouse's own rule for one can be
//! applied, and is then DROPPED: this emulator holds no password for any account
//! (the warehouse's own control plane does, and it never publishes one), and the
//! catalog reports every user's as masked whoever reads it. The clauses that name
//! a session default, a connection limit, a session timeout, a syslog access
//! level or an external id are admitted by the grammar and record nothing,
//! because no catalog this warehouse publishes reports them.

use ::service_common::sql_wire_planes::sql_engine::EngineErrorKind;
use sqlparser::tokenizer::Token;

use super::{
    bound_reached, folded, is_keyword, name_list, no_such_group, no_such_user, single_name,
    Principal, PrincipalRefusal, PrincipalStatement, Principals, MAX_DATABASE_USERS,
    MAX_MEMBERS_PER_GROUP,
};

/// What a `CREATE USER` or an `ALTER USER` sets the account's password to.
#[derive(Clone, PartialEq, Eq)]
pub enum UserPassword {
    /// `PASSWORD '<password>'`: a password the account signs in with, as the
    /// statement wrote it — a clear-text one or one of the hashed forms the
    /// reference admits. Carried only as far as the rule for a password is
    /// applied to it; nothing records it.
    Set(String),
    /// `PASSWORD DISABLE`: "disables user access to the database" by password —
    /// an account with no password at all, which can then be signed in to only
    /// through federated credentials.
    Disabled,
}

/// Written by hand so the password itself is never rendered: a statement about an
/// account is debugged, traced and compared in tests, and none of those is a
/// place for the secret it carried.
impl std::fmt::Debug for UserPassword {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Set(_) => formatter.write_str("Set(..)"),
            Self::Disabled => formatter.write_str("Disabled"),
        }
    }
}

/// The fewest characters a password this warehouse accepts is made of.
///
/// Source: the Amazon Redshift `CREATE USER` reference, whose password
/// constraints state that a password "must be 8 to 64 characters in length".
const MIN_PASSWORD_CHARACTERS: usize = 8;

impl Principals {
    /// `CREATE USER`: the database holds the account from here on, in the groups
    /// the statement put it in.
    ///
    /// Nothing is created unless the whole statement can be: a name the database
    /// already holds, a password the warehouse's rule refuses and a group the
    /// database does not hold each leave the catalogue as it was.
    pub(super) fn create_user(
        &mut self,
        name: &str,
        password: &UserPassword,
        superuser: bool,
        groups: &[String],
    ) -> Result<(), PrincipalRefusal> {
        if self.holds_user(name) {
            return Err(duplicate_user(name));
        }
        refused_password(password)?;
        if let Some(missing) = groups.iter().find(|group| !self.holds_group(group)) {
            return Err(no_such_group(missing));
        }
        if self.users.len() >= MAX_DATABASE_USERS {
            return Err(bound_reached(format!(
                "a database holds at most {MAX_DATABASE_USERS} database users"
            )));
        }
        for group in groups {
            let held = self
                .groups
                .get(&folded(group))
                .map_or(0, |group| group.members.len());
            if held >= MAX_MEMBERS_PER_GROUP {
                return Err(bound_reached(format!(
                    "a group holds at most {MAX_MEMBERS_PER_GROUP} members"
                )));
            }
        }
        let _created = self.record_user(name, superuser);
        for group in groups {
            if let Some(held) = self.groups.get_mut(&folded(group)) {
                held.members.insert(folded(name));
            }
        }
        Ok(())
    }

    /// `ALTER USER`: what the statement changes about an account the database
    /// already holds — whether it is a superuser, its password, and its name.
    ///
    /// A renamed account keeps everything it held: its identifier, the groups it
    /// belongs to and the privileges granted to it, under the new name.
    pub(super) fn alter_user(
        &mut self,
        name: &str,
        password: Option<&UserPassword>,
        superuser: Option<bool>,
        renamed: Option<&str>,
    ) -> Result<(), PrincipalRefusal> {
        if !self.holds_user(name) {
            return Err(no_such_user(name));
        }
        if let Some(renamed) = renamed.filter(|renamed| !renamed.eq_ignore_ascii_case(name)) {
            if self.holds_user(renamed) {
                return Err(duplicate_user(renamed));
            }
        }
        if let Some(password) = password {
            refused_password(password)?;
        }
        if let (Some(superuser), Some(held)) = (superuser, self.users.get_mut(&folded(name))) {
            held.superuser = superuser;
        }
        if let Some(renamed) = renamed {
            self.rename_user(name, renamed);
        }
        Ok(())
    }

    /// `DROP USER`: the account is gone, and so are the privileges granted to it
    /// and the groups it belonged to — nothing may be granted to a principal the
    /// database no longer has.
    ///
    /// The whole statement, or none of it: a statement naming an account the
    /// database does not hold drops nothing at all, which is what the warehouse
    /// does with a statement it refuses. `IF EXISTS` makes a name the database
    /// holds none of no error, so such a statement drops the rest.
    pub(super) fn drop_users(
        &mut self,
        names: &[String],
        if_exists: bool,
    ) -> Result<(), PrincipalRefusal> {
        if !if_exists {
            if let Some(missing) = names.iter().find(|name| !self.holds_user(name)) {
                return Err(no_such_user(missing));
            }
        }
        for name in names {
            self.users.remove(&folded(name));
            self.granted
                .remove(&Principal::User(name.to_string()).key());
            for group in self.groups.values_mut() {
                group.members.remove(&folded(name));
            }
        }
        Ok(())
    }

    /// Move the account `name` to `renamed`, with its identifier, its group
    /// memberships and the privileges granted to it.
    fn rename_user(&mut self, name: &str, renamed: &str) {
        let Some(mut held) = self.users.remove(&folded(name)) else {
            return;
        };
        held.name = renamed.to_string();
        self.users.insert(folded(renamed), held);
        for group in self.groups.values_mut() {
            if group.members.remove(&folded(name)) {
                group.members.insert(folded(renamed));
            }
        }
        if let Some(privileges) = self
            .granted
            .remove(&Principal::User(name.to_string()).key())
        {
            self.granted
                .insert(Principal::User(renamed.to_string()).key(), privileges);
        }
    }
}

/// Why the warehouse refuses the password a statement names, and `Ok` for one it
/// accepts.
fn refused_password(password: &UserPassword) -> Result<(), PrincipalRefusal> {
    let UserPassword::Set(password) = password else {
        // "PASSWORD DISABLE" names no password, so there is no rule for one to
        // meet.
        return Ok(());
    };
    if password.chars().count() < MIN_PASSWORD_CHARACTERS {
        return Err(PrincipalRefusal::new(
            EngineErrorKind::DataError,
            format!("password must contain at least {MIN_PASSWORD_CHARACTERS} characters"),
        ));
    }
    Ok(())
}

/// PostgreSQL's sentence for an account the database already holds, which is what
/// Amazon Redshift answers a statement that would create a second of one with.
fn duplicate_user(name: &str) -> PrincipalRefusal {
    PrincipalRefusal::new(
        EngineErrorKind::DuplicateObject,
        format!("user \"{name}\" already exists"),
    )
}

/// `CREATE USER`, `ALTER USER` and `DROP USER`, read from the token stream.
///
/// `None` for every other statement, and for one of these three whose form this
/// grammar does not admit: the engine is then what reports on it, rather than
/// this module guessing what it meant.
#[must_use]
pub(super) fn read_tokens(tokens: &[Token]) -> Option<PrincipalStatement> {
    let first = tokens.first()?;
    if !is_keyword(tokens.get(1)?, "user") {
        return None;
    }
    let rest = &tokens[2..];
    if is_keyword(first, "create") {
        return create_user(rest);
    }
    if is_keyword(first, "alter") {
        return alter_user(rest);
    }
    if is_keyword(first, "drop") {
        return drop_user(rest);
    }
    None
}

/// `CREATE USER <name> [ WITH ] PASSWORD { '<password>' | DISABLE } [ <option> …
/// ]`.
fn create_user(tokens: &[Token]) -> Option<PrincipalStatement> {
    let (name, rest) = single_name(tokens)?;
    let read = user_options(optional_with(rest))?;
    // The password clause is not optional in this grammar, and `RENAME TO`
    // belongs to `ALTER USER` alone: a statement naming neither as the reference
    // writes it is not this statement.
    let password = read.password?;
    if read.renamed.is_some() {
        return None;
    }
    Some(PrincipalStatement::CreateUser {
        name,
        password,
        // "CREATEUSER … creates a superuser with all database privileges",
        // and `NOCREATEUSER` — the default — "creates a user with the specified
        // user name".
        superuser: read.superuser.unwrap_or(false),
        groups: read.groups,
    })
}

/// `ALTER USER <name> [ WITH ] <option> [, …]`.
fn alter_user(tokens: &[Token]) -> Option<PrincipalStatement> {
    let (name, rest) = single_name(tokens)?;
    let read = user_options(optional_with(rest))?;
    // `IN GROUP` belongs to `CREATE USER` alone, and a statement naming no option
    // at all is not this statement.
    if !read.groups.is_empty() || read.clauses == 0 {
        return None;
    }
    Some(PrincipalStatement::AlterUser {
        name,
        password: read.password,
        superuser: read.superuser,
        renamed: read.renamed,
    })
}

/// `DROP USER [ IF EXISTS ] <name> [, …]`.
fn drop_user(tokens: &[Token]) -> Option<PrincipalStatement> {
    let if_exists = tokens.first().is_some_and(|token| is_keyword(token, "if"))
        && tokens.get(1).is_some_and(|token| is_keyword(token, "exists"));
    let named = if if_exists { &tokens[2..] } else { tokens };
    let (names, rest) = name_list(named)?;
    rest.is_empty()
        .then_some(PrincipalStatement::DropUser { names, if_exists })
}

/// Step over the `WITH` the grammar writes before the options as optional.
fn optional_with(tokens: &[Token]) -> &[Token] {
    match tokens.first() {
        Some(token) if is_keyword(token, "with") => &tokens[1..],
        _ => tokens,
    }
}

/// What the options of one statement of this family named, of the facts this
/// catalogue records.
#[derive(Debug, Default)]
struct UserOptions {
    /// `PASSWORD { '<password>' | DISABLE }`.
    password: Option<UserPassword>,
    /// `CREATEUSER` / `NOCREATEUSER`.
    superuser: Option<bool>,
    /// `IN GROUP <group> [, …]`.
    groups: Vec<String>,
    /// `RENAME TO <new name>`.
    renamed: Option<String>,
    /// How many option clauses were read at all, so a statement naming none can
    /// be told from one naming only clauses this catalogue records nothing of.
    clauses: usize,
}

/// Read every option clause of one statement of this family, and `None` for a
/// text carrying anything this grammar does not admit.
fn user_options(tokens: &[Token]) -> Option<UserOptions> {
    let mut read = UserOptions::default();
    let mut rest = tokens;
    while !rest.is_empty() {
        // "option [, …]": the separator is optional, as the reference writes the
        // options of a `CREATE USER` without one.
        if read.clauses > 0 && matches!(rest.first(), Some(Token::Comma)) {
            rest = &rest[1..];
            continue;
        }
        let tail = one_option(rest, &mut read)?;
        // Every clause consumes at least the keyword that names it; a reading
        // that consumed nothing would be read again for ever.
        if tail.len() >= rest.len() {
            return None;
        }
        rest = tail;
        read.clauses = read.clauses.saturating_add(1);
    }
    Some(read)
}

/// Read ONE option clause, recording what it names, and report what follows it.
fn one_option<'a>(tokens: &'a [Token], read: &mut UserOptions) -> Option<&'a [Token]> {
    let first = tokens.first()?;
    // `PASSWORD { '<password>' | DISABLE } [ VALID UNTIL '<expiration>' ]`, the
    // expiry of which `ALTER USER` writes as part of the clause.
    if is_keyword(first, "password") {
        let (password, rest) = named_password(&tokens[1..])?;
        read.password = Some(password);
        return Some(valid_until(rest).unwrap_or(rest));
    }
    // "CREATEDB … allows the new user account to create databases", and its
    // negation. Whether an account may create one is not a fact any statement of
    // this emulator's warehouses is decided by, so the clause records nothing.
    if is_keyword(first, "createdb") || is_keyword(first, "nocreatedb") {
        return Some(&tokens[1..]);
    }
    if is_keyword(first, "createuser") {
        read.superuser = Some(true);
        return Some(&tokens[1..]);
    }
    if is_keyword(first, "nocreateuser") {
        read.superuser = Some(false);
        return Some(&tokens[1..]);
    }
    // `SYSLOG ACCESS { RESTRICTED | UNRESTRICTED }`.
    if is_keyword(first, "syslog") && is_keyword(tokens.get(1)?, "access") {
        let level = tokens.get(2)?;
        if !is_keyword(level, "restricted") && !is_keyword(level, "unrestricted") {
            return None;
        }
        return Some(&tokens[3..]);
    }
    // `IN GROUP <group> [, …]`: "specifies the name of an existing group that
    // the user belongs to".
    if is_keyword(first, "in") && is_keyword(tokens.get(1)?, "group") {
        let (groups, rest) = name_list(&tokens[2..])?;
        read.groups.extend(groups);
        return Some(rest);
    }
    // `VALID UNTIL '<abstime>'` written as an option of its own, which is how
    // `CREATE USER` writes it.
    if is_keyword(first, "valid") {
        return valid_until(tokens);
    }
    // `CONNECTION LIMIT { <limit> | UNLIMITED }`.
    if is_keyword(first, "connection") && is_keyword(tokens.get(1)?, "limit") {
        let limit = tokens.get(2)?;
        if !matches!(limit, Token::Number(..)) && !is_keyword(limit, "unlimited") {
            return None;
        }
        return Some(&tokens[3..]);
    }
    // `SESSION TIMEOUT <limit>`, and the `RESET SESSION TIMEOUT` that takes it
    // back off, which `ALTER USER` writes.
    if is_keyword(first, "session") && is_keyword(tokens.get(1)?, "timeout") {
        if !matches!(tokens.get(2)?, Token::Number(..)) {
            return None;
        }
        return Some(&tokens[3..]);
    }
    if is_keyword(first, "reset") {
        if is_keyword(tokens.get(1)?, "session")
            && tokens.get(2).is_some_and(|token| is_keyword(token, "timeout"))
        {
            return Some(&tokens[3..]);
        }
        // `RESET <parameter>`: the session default this account would have been
        // given, which this catalogue records none of either way.
        let (_parameter, rest) = single_name(&tokens[1..])?;
        return Some(rest);
    }
    // `SET <parameter> { TO | = } { <value> | DEFAULT }`.
    if is_keyword(first, "set") {
        let (_parameter, rest) = single_name(&tokens[1..])?;
        let rest = match rest.first()? {
            Token::Eq => &rest[1..],
            token if is_keyword(token, "to") => &rest[1..],
            _ => return None,
        };
        let _value = rest.first()?;
        return Some(&rest[1..]);
    }
    // `EXTERNALID '<external id>'`, the identity-provider identifier the account
    // is federated under.
    if is_keyword(first, "externalid") {
        let _external_id = tokens.get(1)?;
        return Some(&tokens[2..]);
    }
    // `RENAME TO <new name>`.
    if is_keyword(first, "rename") && is_keyword(tokens.get(1)?, "to") {
        let (renamed, rest) = single_name(&tokens[2..])?;
        read.renamed = Some(renamed);
        return Some(rest);
    }
    None
}

/// The password a `PASSWORD` clause names: a literal, or the `DISABLE` that
/// names none.
fn named_password(tokens: &[Token]) -> Option<(UserPassword, &[Token])> {
    match tokens.first()? {
        Token::SingleQuotedString(password) => {
            Some((UserPassword::Set(password.clone()), &tokens[1..]))
        }
        token if is_keyword(token, "disable") => Some((UserPassword::Disabled, &tokens[1..])),
        _ => None,
    }
}

/// `VALID UNTIL '<abstime>'`: when the password stops being one. A password this
/// emulator holds none of has no expiry to record, so the clause is read and
/// records nothing.
fn valid_until(tokens: &[Token]) -> Option<&[Token]> {
    if !is_keyword(tokens.first()?, "valid") || !is_keyword(tokens.get(1)?, "until") {
        return None;
    }
    match tokens.get(2)? {
        Token::SingleQuotedString(_) => Some(&tokens[3..]),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{apply, read, Database};
    use super::*;
    use std::collections::BTreeSet;

    /// RULE: every form of the user family the reference writes is READ, and what
    /// it asks for is applied to the catalogue — which is what the next statement
    /// of the family, and every privilege check, then reads.
    ///
    /// The rows span the class the grammar generalises over: the password form
    /// (`DISABLE`, a clear-text literal), the optional `WITH`, and each option
    /// clause the reference admits — the ones this catalogue records (the
    /// superuser flag, the groups the account joins) beside the ones it does not
    /// (a database-creation flag, a syslog access level, a password expiry, a
    /// connection limit, a session timeout, a session default, an external id).
    #[test]
    fn the_user_family_is_read_and_applied() {
        let mut held = Principals::new();
        for sql in [
            "CREATE GROUP tagreaders",
            "CREATE GROUP loaders",
            // The form a federated login is provisioned with: no password at all.
            "create user tagreader password disable",
            // A clear-text password, the optional WITH, and the groups the
            // account joins as it is created.
            "CREATE USER analyst WITH PASSWORD 'Analyst1pass' IN GROUP tagreaders, loaders",
            // Every option clause of `CREATE USER`, together.
            "CREATE USER loader PASSWORD 'Loader12pass' CREATEDB NOCREATEUSER SYSLOG ACCESS \
             RESTRICTED IN GROUP loaders VALID UNTIL '2030-01-01' CONNECTION LIMIT 5 \
             SESSION TIMEOUT 3600 EXTERNALID 'idp-abc'",
            // A superuser, which is the one account flag this catalogue records.
            "CREATE USER opsadmin PASSWORD 'Opsadmin1pass' CREATEUSER CONNECTION LIMIT UNLIMITED",
            // Every option clause of `ALTER USER`, which writes them separated.
            "ALTER USER loader CONNECTION LIMIT 10, SESSION TIMEOUT 1800, SYSLOG ACCESS \
             UNRESTRICTED, NOCREATEDB",
            "ALTER USER loader PASSWORD 'Loader34pass' VALID UNTIL '2031-01-01'",
            "ALTER USER loader SET search_path TO public",
            "ALTER USER loader RESET search_path",
            "ALTER USER loader RESET SESSION TIMEOUT",
            "ALTER USER loader PASSWORD DISABLE",
            // A rename carries the account's memberships and privileges with it.
            "GRANT USAGE ON SCHEMA reporting TO analyst",
            "ALTER USER analyst RENAME TO reader",
            // And a drop takes the account out of every one of them.
            "CREATE USER scratch PASSWORD 'Scratch1pass' IN GROUP loaders",
            "DROP USER scratch",
            "DROP USER IF EXISTS scratch, nosuchuser",
        ] {
            assert_eq!(
                apply(&mut held, sql),
                Ok(()),
                "case {sql:?}: the statement must be carried out"
            );
        }
        for (case, name, expected) in [
            ("a user created with no password", "TAGREADER", true),
            ("a user created with a password", "loader", true),
            ("a renamed user, under its new name", "reader", true),
            ("a renamed user, under its old name", "analyst", false),
            ("a dropped user", "scratch", false),
        ] {
            assert_eq!(
                held.holds_user(name),
                expected,
                "case {case:?}: expected the catalogue to hold {name:?}: {expected}"
            );
        }
        assert!(
            held.groups_of("tagreader").is_empty(),
            "case the groups: an account created without IN GROUP belongs to none"
        );
        assert_eq!(
            held.groups_of("loader"),
            BTreeSet::from(["loaders".to_string()]),
            "case the groups: `IN GROUP` puts the account in exactly the groups it names"
        );
        assert_eq!(
            held.groups_of("reader"),
            BTreeSet::from(["loaders".to_string(), "tagreaders".to_string()]),
            "case the groups: a renamed account keeps every group it belonged to"
        );
        assert!(
            held.groups_of("scratch").is_empty(),
            "case the groups: a dropped account belongs to none"
        );
        assert!(
            held.may_use_schema("reporting", &["reader".to_string()], &BTreeSet::new()),
            "case the privileges: a renamed account keeps what was granted to it"
        );
        assert!(
            !held.may_use_schema("reporting", &["analyst".to_string()], &BTreeSet::new()),
            "case the privileges: nothing is held under the name it was renamed from"
        );
        let superusers: Vec<String> = held
            .users()
            .into_iter()
            .filter(|user| user.superuser)
            .map(|user| user.name)
            .collect();
        assert_eq!(
            superusers,
            vec!["opsadmin".to_string()],
            "case the flags: exactly the account created with CREATEUSER is a superuser"
        );
    }

    /// RULE: an account the catalogue already holds, one it does not, a group it
    /// does not, and a password shorter than the warehouse accepts are each
    /// refused in the warehouse's own words, and change nothing.
    #[test]
    fn a_user_statement_the_warehouse_refuses_changes_nothing() {
        let mut held = Principals::new();
        for sql in [
            "CREATE GROUP tagreaders",
            "CREATE USER tagreader PASSWORD DISABLE",
        ] {
            assert_eq!(apply(&mut held, sql), Ok(()), "case {sql:?}: the setup runs");
        }
        for (sql, expected) in [
            (
                "CREATE USER tagreader PASSWORD DISABLE",
                "user \"tagreader\" already exists",
            ),
            (
                "CREATE USER TagReader PASSWORD DISABLE",
                "user \"TagReader\" already exists",
            ),
            (
                "CREATE USER joiner PASSWORD DISABLE IN GROUP nosuchgroup",
                "group \"nosuchgroup\" does not exist",
            ),
            (
                "ALTER USER nosuchuser PASSWORD DISABLE",
                "user \"nosuchuser\" does not exist",
            ),
            ("DROP USER nosuchuser", "user \"nosuchuser\" does not exist"),
            (
                "DROP USER tagreader, nosuchuser",
                "user \"nosuchuser\" does not exist",
            ),
            // The documented password rule: "must be 8 to 64 characters in
            // length", refused with the sentence the warehouse states.
            (
                "CREATE USER shortpw PASSWORD 'Abc123!'",
                "password must contain at least 8 characters",
            ),
            (
                "ALTER USER tagreader PASSWORD 'short'",
                "password must contain at least 8 characters",
            ),
        ] {
            let refused = apply(&mut held, sql);
            assert_eq!(
                refused.as_ref().err().map(|refusal| refusal.message.clone()),
                Some(expected.to_string()),
                "case {sql:?}: expected the refusal {expected:?}, got {refused:?}"
            );
        }
        assert!(
            !held.holds_user("shortpw") && !held.holds_user("joiner"),
            "case the catalogue: a refused CREATE USER created nothing"
        );
        assert!(
            held.holds_user("tagreader"),
            "case the catalogue: a refused DROP USER dropped nothing at all"
        );
    }

    /// RULE: a password a statement names is read only so the rule for one can be
    /// applied to it — nothing renders it and nothing records it.
    #[test]
    fn a_password_is_never_rendered() {
        let secret = "Nevershown1pass";
        let statement = read(&format!("CREATE USER vault PASSWORD '{secret}'"))
            .expect("case the reading: the statement must be read");
        let rendered = format!("{statement:?}");
        assert!(
            !rendered.contains(secret),
            "case the rendering: a rendered statement must not carry the password, got \
             {rendered:?}"
        );
        let mut held = Principals::new();
        assert_eq!(held.apply(&statement, &Database), Ok(()));
        let recorded = format!("{:?}", held.users());
        assert!(
            !recorded.contains(secret),
            "case the catalogue: the recorded account must not carry the password, got \
             {recorded:?}"
        );
    }
}
