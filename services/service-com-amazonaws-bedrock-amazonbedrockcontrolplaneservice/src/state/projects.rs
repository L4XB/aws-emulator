// SPDX-License-Identifier: CC0-1.0

//! The PROJECT family: the workload boundary `ops/create_project.rs` mints and
//! `ops/get_project.rs` reads back, with the ARN it is addressed by, the id it is minted
//! under and the one projection every project-returning operation reports it through. The
//! statuses it can hold, its quota and its refusal sentences live in [`limits`], beside
//! every other quota and status value of this service.
//!
//! One file for the family because every operation that returns a project returns the SAME
//! field set — the model says so: "the same field set every project-returning operation
//! uses: create, get, update, and archive all return the full project, and list returns one
//! per project" (`smithy_query(query="shape",shape="ProjectSummary")`) — so the record, the
//! lookups over it and the projection of it belong together rather than in one operation's
//! file.

use super::*;

/// The ARN resource type a project is named by: `ProjectArn` spells it
/// `…:project/<id>` (`smithy_query(query="operation",operation="CreateProject")`).
pub const PROJECT_RESOURCE_TYPE: &str = "project";

/// What a generated project id starts with.
///
/// `ProjectResourceId` is documented as "the account's default project uses `default`; a
/// named project's generated ID starts with `proj_`"
/// (`smithy_query(query="shape",shape="ProjectResourceId")`).
pub const PROJECT_ID_PREFIX: &str = "proj_";

/// The `ProjectResourceId` of the account's DEFAULT project.
///
/// `ProjectResourceId` documents it: "the account's default project uses `default`; a named
/// project's generated ID starts with `proj_`"
/// (`smithy_query(query="shape",shape="ProjectResourceId")`), and `TaggableResourcesArn`
/// spells a project ARN as `:project/(proj_[a-z2-7]{20}|default)$` — so the account HOLDS this
/// project without any call having created it, which is why it is a constant here rather than
/// a record a create mints.
pub const DEFAULT_PROJECT_ID: &str = "default";

/// How many characters a generated project id carries after [`PROJECT_ID_PREFIX`].
///
/// `TaggableResourcesArn` admits a project ARN as `:project/(proj_[a-z2-7]{20}|default)$`
/// (`smithy_query(query="shape",shape="TooManyTagsException")`), which is the one place the
/// model states the generated id's SHAPE: twenty characters out of `[a-z2-7]`.
const PROJECT_ID_SUFFIX_WIDTH: usize = 20;

/// The characters a generated project id's suffix is drawn from, in the order
/// `[a-z2-7]` names them — the alphabet that pattern admits.
const PROJECT_ID_DIGITS: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";

/// The ARN of the project `id` in `region`:
/// `arn:aws:bedrock:<region>:<account>:project/<id>`, as `ProjectArn`
/// (`^arn:aws(-[^:]+)?:bedrock:[0-9a-z-]{1,20}:[0-9]{12}:project/[a-zA-Z0-9_-]+$`) spells
/// it.
#[must_use]
pub fn project_arn(region: &str, id: &str) -> String {
    ::engine::emulator_arn("bedrock", region, &format!("{PROJECT_RESOURCE_TYPE}/{id}"))
}

/// What this service answers as its `ResourceNotFoundException` message for a
/// `projectIdentifier` that names no project of this account.
///
/// The sentence ([`PROJECT_NOT_FOUND`]) belongs to the resource rather than to the
/// operation that reported it missing, so a project reports itself absent the same way
/// whichever member carried its identifier.
#[must_use]
pub fn project_not_found_message() -> String {
    PROJECT_NOT_FOUND.to_string()
}

/// One stored project: the identity `CreateProject` minted, the display name and the
/// data-retention mode that request named, and the lifecycle a later archive moves.
///
/// `status` is `&'static str` for the reason [`PromptRouter::status`] is: it is one of the
/// two values this emulator mints ([`PROJECT_STATUS_ACTIVE`], [`PROJECT_STATUS_ARCHIVED`])
/// rather than anything a request chooses.
#[derive(Debug, Clone)]
pub struct ProjectRecord {
    /// The `ProjectArn` this project is addressed by, minted by [`project_arn`].
    pub arn: String,
    /// `ProjectResourceId` — the resource half of that ARN, so both spellings of a
    /// `ProjectIdentifier` name this one record.
    pub id: String,
    /// `name`, as the request that last named it spelled it. Project names "do not have to
    /// be unique", so this is no index into the store.
    pub name: String,
    /// The region the ARN carries, so a project is only ever read in the region it was
    /// created in.
    pub region: String,
    /// `ProjectStatus`; [`PROJECT_STATUS_ACTIVE`] for every project a create mints.
    pub status: &'static str,
    /// `dataRetention.mode` — the project-scope `DataRetentionMode` in force, which is
    /// [`PROJECT_DATA_RETENTION_MODE_INHERIT`] while no request has set one.
    pub data_retention_mode: String,
    /// The tags the create carried, which is the ONE copy of this project's tags: a
    /// tagging call reaches this very list ([`TaggedResource::Project`]).
    pub tags: Vec<Tag>,
    /// When the project was created.
    pub created_at: SystemTime,
    /// When it was archived, absent while it is [`PROJECT_STATUS_ACTIVE`].
    pub archived_at: Option<SystemTime>,
}

/// How every project-returning operation reports a stored project: the field set
/// `ProjectSummary` declares, rendered once here so a create, a read, an update, an archive
/// and a listing cannot report one project five ways.
#[derive(Debug, Clone)]
pub struct ProjectView {
    /// `id`.
    pub id: String,
    /// `arn`.
    pub arn: String,
    /// `name`.
    pub name: String,
    /// `status`.
    pub status: String,
    /// `createdAt`.
    pub created_at: ::aws_smithy_types::DateTime,
    /// `archivedAt`, absent while the project has not been archived.
    pub archived_at: Option<::aws_smithy_types::DateTime>,
    /// `dataRetention`.
    pub data_retention: ProjectDataRetention,
}

/// The projection of a stored project onto the field set every project-returning operation
/// reports.
#[must_use]
pub fn project_view(record: &ProjectRecord) -> ProjectView {
    ProjectView {
        id: record.id.clone(),
        arn: record.arn.clone(),
        name: record.name.clone(),
        status: record.status.to_string(),
        created_at: date_time(record.created_at),
        archived_at: record.archived_at.map(date_time),
        data_retention: ProjectDataRetention {
            mode: record.data_retention_mode.clone(),
        },
    }
}

/// A generated project id's suffix: [`PROJECT_ID_SUFFIX_WIDTH`] characters of
/// [`PROJECT_ID_DIGITS`].
///
/// The bits come from the one draw every minted id of this service is drawn from
/// ([`minted_digest`]). Each byte of it selects one character, and the alphabet is exactly
/// 32 long, so every character is drawn with the same weight.
fn project_id_suffix(ordinal: u64, now: SystemTime) -> String {
    minted_digest(ordinal, now)
        .iter()
        .take(PROJECT_ID_SUFFIX_WIDTH)
        .map(|byte| char::from(PROJECT_ID_DIGITS[usize::from(byte % 32)]))
        .collect()
}

impl ComAmazonawsBedrockAmazonbedrockcontrolplaneserviceState {
    /// Mint the `ProjectResourceId` of a project being created in `region`: the
    /// `proj_`-prefixed form `ProjectResourceId` documents, unique within this store.
    ///
    /// The draw is repeated until the ARN it spells names no project this store already
    /// holds, so the id is unique by construction rather than by the odds; each attempt
    /// takes a fresh mint ordinal, so the loop ends on the next draw.
    pub fn mint_project_id(&mut self, region: &str, now: SystemTime) -> String {
        loop {
            self.minted_projects += 1;
            let id = format!(
                "{PROJECT_ID_PREFIX}{}",
                project_id_suffix(self.minted_projects, now)
            );
            if !self.projects.contains_key(&project_arn(region, &id)) {
                return id;
            }
        }
    }

    /// The `ProjectArn` a `ProjectIdentifier` names: the identifier itself when it is the
    /// ARN of a stored project OF THIS REGION, otherwise the ARN the project of that
    /// `ProjectResourceId` carries in `region`.
    ///
    /// The identifier's pattern admits that ARN or a bare project id
    /// (`smithy_query(query="operation",operation="GetProject")`), so both spellings
    /// address the same project. Either spelling resolves only to a project of `region`:
    /// the ARN carries a region, so one naming another region names another
    /// account-region's project — which is why the stored record's own region is compared
    /// here, exactly as [`Self::inference_profile_arn_of`] compares it.
    #[must_use]
    pub fn project_arn_of(&self, identifier: &str, region: &str) -> Option<String> {
        if let Some(record) = self.projects.get(identifier) {
            return (record.region == region).then(|| identifier.to_string());
        }
        let spelled = project_arn(region, identifier);
        self.projects.contains_key(&spelled).then_some(spelled)
    }

    /// The project a `ProjectIdentifier` names.
    #[must_use]
    pub fn project(&self, identifier: &str, region: &str) -> Option<&ProjectRecord> {
        let arn = self.project_arn_of(identifier, region)?;
        self.projects.get(&arn)
    }

    /// Whether `identifier` names a project of this account in `region` — the SCOPE a
    /// project-scoped call is taken under.
    ///
    /// An operation that carries an OPTIONAL `projectIdentifier` beside what it reads is
    /// scoped to that project, so the scope has to resolve before the call is served: the
    /// account's own projects ([`Self::project`]) and the default project every account holds
    /// ([`DEFAULT_PROJECT_ID`]), in either spelling the identifier admits — the bare id, and
    /// the `project/<id>` ARN, which names the project of the region it carries.
    #[must_use]
    pub fn project_scope_exists(&self, identifier: &str, region: &str) -> bool {
        identifier == DEFAULT_PROJECT_ID
            || identifier == project_arn(region, DEFAULT_PROJECT_ID)
            || self.project(identifier, region).is_some()
    }
}
