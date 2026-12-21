// SPDX-License-Identifier: CC0-1.0

//! What a PROJECT's identity and membership follow from: the domain unit it hangs under,
//! the uniqueness of its name inside its domain, the type it reports, and the order and the
//! principals its memberships are reported with.
//!
//! A concern of its own, so it lives in its own module beside `state.rs`; everything it
//! declares is re-exported there, so a handler reaches it as `crate::state::…` like the rest
//! of the store.

use super::{
    membership_key, Domain, MemberKind, Membership, Project, DESIGNATION_PROJECT_OWNER,
    SORT_FIELD_NAME,
};

/// The project of `domain` that already holds `name`, if any — ignoring `except`, the
/// project the name is being given TO, so a rename to the name a project already holds is
/// not a conflict with itself.
///
/// A RENAME must not collide: the recorded answer to an `UpdateProject` that renames a
/// project onto a name another project of the domain holds is the modelled
/// `ConflictException` (`smithy_query(query="operation",operation="UpdateProject")` declares
/// it, httpError 409) naming that project. Nothing is said here about a CREATE, which this
/// service admits whatever name another project holds, as the recorded creates are answered.
/// The comparison is over a `BTreeMap` bounded by [`super::MAX_PROJECTS_PER_DOMAIN`] — the
/// trade every lookup in this store makes: one rule every handler shares, rather than a
/// second index to keep in step.
#[must_use]
pub fn project_named<'a>(
    domain: &'a Domain,
    name: &str,
    except: Option<&str>,
) -> Option<&'a Project> {
    domain
        .projects
        .values()
        .find(|project| project.name == name && except.is_none_or(|id| project.id != id))
}

/// The `ConflictException` message a rename onto a name another project of the domain
/// already holds is answered with.
///
/// Fixed text plus the id of the project that holds the name, read off the store: a client
/// is told WHICH project it collided with, which is the one thing the refusal carries beyond
/// the fact of the collision.
#[must_use]
pub fn project_name_conflict_message(project_id: &str) -> String {
    format!("Conflict with project {project_id}")
}

/// The `projectType` a project reports: `CLOSED` for a project created FROM a project
/// profile, and the version of the domain it lives in for one created without.
///
/// RECORDED behaviour throughout: the member is declared on no shape that reports a project
/// (`smithy_query(query="operation",operation="GetProject,CreateProject,UpdateProject")`
/// names `projectCategory` and no `projectType`), so its value set is recorded rather than
/// modelled, and what the live wire reports is the KIND of project it is. A project created
/// from a project profile — the profile-backed project a `projectProfileId` names, which
/// provisions the environments the profile configures — is reported
/// [`PROJECT_TYPE_CLOSED`]. A project created without one is reported as the version of the
/// domain it runs at, which is the only kind of project such a domain holds — `DomainVersion`
/// (V1 | V2, `smithy_query(query="shape",shape="DomainVersion")`) is the only version this
/// model declares, and a project exists inside exactly one domain.
///
/// The member is one the live wire renders and this model snapshot does not declare, so it
/// is written at the protocol seam (`crate::service::recorded_response_members`) from the
/// value resolved here.
#[must_use]
pub fn project_type(domain: &Domain, project: &Project) -> String {
    if project.project_profile_id.is_some() {
        PROJECT_TYPE_CLOSED.to_string()
    } else {
        domain.domain_version.clone()
    }
}

/// The `projectType` a project created from a project profile reports (recorded
/// behaviour; see [`project_type`]).
pub const PROJECT_TYPE_CLOSED: &str = "CLOSED";

/// The membership the user that CREATED a project holds in it: the owner designation, for
/// the DataZone user the project is attributed to.
///
/// AWS gives the creator of a project the owner designation as the project is created, so
/// the membership exists from the instant the project does rather than having to be added by
/// a later call — which is what lets an authorisation view built on project membership find
/// an owner, and a client remove or re-designate the creator's membership.
#[must_use]
pub fn creator_membership(user_profile_id: &str) -> (String, Membership) {
    (
        membership_key(MemberKind::User, user_profile_id),
        Membership {
            kind: MemberKind::User,
            identifier: user_profile_id.to_string(),
            designation: DESIGNATION_PROJECT_OWNER.to_string(),
            added_seq: 0,
        },
    )
}

/// The id a listing reports the USER a membership names by: the `UserProfileId` of the
/// profile `domain` holds for that principal, or the identifier as given when the domain
/// holds none.
///
/// A membership may be added by any `UserIdentifier` — a profile id, an IAM ARN or a
/// principal name (`smithy_query(query="shape",shape="UserIdentifier")`) — while a project
/// member is reported by the DataZone USER it is, which is that user's profile id. The
/// profile is resolved through the domain's own accessor ([`Domain::user_profile`]), so the
/// user a membership reports is the very user `GetUserProfile` answers for that identity.
#[must_use]
pub fn member_user_id(domain: &Domain, identifier: &str) -> String {
    domain
        .user_profile(identifier, None, None)
        .map(|profile| profile.id.clone())
        .unwrap_or_else(|| identifier.to_string())
}

impl Project {
    /// Store `membership` under `key`, keeping the order the project's memberships were
    /// ADDED in: a membership that replaces one already held keeps that one's place, so
    /// re-designating a member does not move it.
    pub fn put_membership(&mut self, key: String, mut membership: Membership) {
        membership.added_seq = match self.memberships.get(&key) {
            Some(held) => held.added_seq,
            None => self
                .memberships
                .values()
                .map(|held| held.added_seq + 1)
                .max()
                .unwrap_or(0),
        };
        self.memberships.insert(key, membership);
    }

    /// This project's memberships in the order a listing reports them, as
    /// `(cursor, membership)` pairs: the cursor is the value the order runs over, which is
    /// what a page token names a page's end by.
    ///
    /// `sort_by` is the listing's own `sortBy`: [`SORT_FIELD_NAME`] — the only member
    /// `SortFieldProject` declares — orders by the member identifier, the only name this
    /// emulator holds for a principal. A listing that names no field reports the memberships
    /// in the order they were added, the creator's owner membership first, which is the
    /// order AWS answers a project's members in.
    #[must_use]
    pub fn memberships_in_order(&self, sort_by: Option<&str>) -> Vec<(String, &Membership)> {
        match sort_by {
            Some(SORT_FIELD_NAME) => self
                .memberships
                .iter()
                .map(|(key, membership)| (key.clone(), membership))
                .collect(),
            // Zero-padded so the cursor orders the same way the sequence does, whichever
            // the page walk compares.
            _ => {
                let mut by_sequence: Vec<(String, &Membership)> = self
                    .memberships
                    .values()
                    .map(|membership| (format!("{:020}", membership.added_seq), membership))
                    .collect();
                by_sequence.sort_by(|a, b| a.0.cmp(&b.0));
                by_sequence
            }
        }
    }
}
