// SPDX-License-Identifier: CC0-1.0

//! The resource a caller-supplied `ResourceArn` names, and the tags stored on it.
//!
//! A tag operation addresses its target by ARN rather than by the `AwsAccountId` and
//! typed-id path labels every other operation of this service takes
//! (`smithy_query(query="operation", operation="ListTagsForResource")`: `ResourceArn` is
//! the one `@httpLabel` of `/resources/{ResourceArn}/tags`), so reading an ARN into the
//! record it names lives here, in one place every tag operation shares: the same string
//! has to resolve to the same record, and be refused the same way, whichever of them
//! took it.
//!
//! Because no tag operation carries an account label, it is the ARN itself that says
//! which account's resource is addressed — the account and the Region it names. So the
//! record is selected by the account field, and the candidate's own stored ARN is then
//! compared in full, the way every other ARN-resolving read of this store works
//! ([`ComAmazonawsQuicksightQuicksight20180401State::data_set_by_arn`]): an ARN that
//! differs anywhere else — another partition, another Region, another service — addresses
//! nothing here.
//!
//! WHICH resources carry tags is what the creates of this service persist AND what a tag
//! write puts there afterwards: a create whose input has a `Tags` member stores that list
//! on the record it writes, a tag write edits that very list in place, and the tag read
//! reports it — one list per resource, so a resource's tags cannot disagree with whatever
//! last wrote them. An ARN of this service naming a kind this store holds no record of
//! ([`TaggedResourceKind::Other`]) resolves to no resource at all.

use super::*;

/// The vendor field of this service's own ARNs: the service namespace
/// [`quicksight_arn`] writes into every ARN this store mints.
pub const ARN_SERVICE: &str = "quicksight";

/// The ARN segment of a Q topic, as [`topic_arn`] writes it.
const TOPIC_ARN_SEGMENT: &str = "topic";

/// The ARN segment of a namespace, as [`namespace_arn`] writes it.
const NAMESPACE_ARN_SEGMENT: &str = "namespace";

/// The ARN segment of a user, as [`user_arn`] writes it.
const USER_ARN_SEGMENT: &str = "user";

/// The resource one `ResourceArn` names, as [`parse_tagged_resource`] read it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TaggedResource<'a> {
    /// The ARN exactly as the caller wrote it: what a refusal names the resource by, and
    /// what a candidate record's own ARN is compared against.
    pub arn: &'a str,
    /// The account the ARN names, which is the account that owns the resource.
    pub aws_account_id: &'a str,
    /// The Region the ARN names, which is the Region the resource lives in.
    pub region: &'a str,
    /// Which kind of resource the ARN's resource portion addresses, and the identifiers
    /// that name it inside the account.
    pub kind: TaggedResourceKind<'a>,
}

/// The kind of resource an ARN's resource portion addresses, with the identifiers that
/// name it inside its account.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaggedResourceKind<'a> {
    /// `datasource/<DataSourceId>` — a [`DataSourceRecord`]'s tags.
    DataSource(&'a str),
    /// `dataset/<DataSetId>` — a [`DataSetRecord`]'s tags.
    DataSet(&'a str),
    /// `dashboard/<DashboardId>` — a [`DashboardRecord`]'s tags.
    Dashboard(&'a str),
    /// `theme/<ThemeId>` — a [`ThemeRecord`]'s tags.
    Theme(&'a str),
    /// `folder/<FolderId>` — a [`FolderRecord`]'s tags.
    Folder(&'a str),
    /// `topic/<TopicId>` — a [`TopicRecord`]'s tags.
    Topic(&'a str),
    /// `custompermissions/<CustomPermissionsName>` — a [`CustomPermissionsRecord`]'s tags.
    CustomPermissions(&'a str),
    /// `namespace/<Namespace>` — a [`NamespaceRecord`]'s tags.
    Namespace(&'a str),
    /// `user/<Namespace>/<UserName>` — a [`UserRecord`]'s tags. A user is addressed by
    /// the namespace it lives in and its name there, and that name may itself carry a
    /// `/` (the session name a federated registration adds), so everything after the
    /// namespace is the name.
    User {
        namespace: &'a str,
        user_name: &'a str,
    },
    /// An ARN of this service whose resource portion names something this store holds no
    /// record of — a kind no create of this crate persists yet, or no kind of QuickSight
    /// resource at all. There is nothing to read, so such an ARN addresses no resource.
    Other,
}

/// Read `resource_arn` as the ARN of a resource of this service.
///
/// The six ARN fields come from [`::service_common::arn::parse_of`], the one parse of a
/// caller-supplied ARN, narrowed to this service's vendor namespace — so what counts as
/// an ARN, and whose resource it names, is what every other service of this emulator
/// says. Only the resource PORTION is read here, because its shape is this service's own.
///
/// `None` for a value that is not an ARN of this service at all: a string that is no ARN,
/// or an ARN of another vendor. Such a value names nothing in this service's namespace
/// whatever this store holds, so a caller is told it sent a bad parameter rather than
/// that a resource is missing.
#[must_use]
pub fn parse_tagged_resource(resource_arn: &str) -> Option<TaggedResource<'_>> {
    let arn = ::service_common::arn::parse_of(resource_arn, ARN_SERVICE)?;
    Some(TaggedResource {
        arn: resource_arn,
        aws_account_id: arn.account,
        region: arn.region,
        kind: tagged_resource_kind(arn.resource),
    })
}

/// The kind of resource the resource portion `resource` of an ARN of this service
/// addresses — [`TaggedResourceKind::Other`] when it names none this store holds.
fn tagged_resource_kind(resource: &str) -> TaggedResourceKind<'_> {
    let Some((segment, rest)) = resource.split_once('/') else {
        return TaggedResourceKind::Other;
    };
    match segment {
        DATA_SOURCE_ARN_SEGMENT => TaggedResourceKind::DataSource(rest),
        DATA_SET_ARN_SEGMENT => TaggedResourceKind::DataSet(rest),
        DASHBOARD_ARN_SEGMENT => TaggedResourceKind::Dashboard(rest),
        THEME_ARN_SEGMENT => TaggedResourceKind::Theme(rest),
        FOLDER_ARN_SEGMENT => TaggedResourceKind::Folder(rest),
        TOPIC_ARN_SEGMENT => TaggedResourceKind::Topic(rest),
        CUSTOM_PERMISSIONS_ARN_SEGMENT => TaggedResourceKind::CustomPermissions(rest),
        NAMESPACE_ARN_SEGMENT => TaggedResourceKind::Namespace(rest),
        USER_ARN_SEGMENT => match rest.split_once('/') {
            Some((namespace, user_name)) => TaggedResourceKind::User {
                namespace,
                user_name,
            },
            // A user is addressed by its namespace AND its name, so a resource portion
            // carrying only one of them names no user.
            None => TaggedResourceKind::Other,
        },
        _ => TaggedResourceKind::Other,
    }
}

impl TaggedResource<'_> {
    /// The resource kind a refusal about this resource names, spelled as this service's
    /// own shape for it is — the same words every other refusal of this crate uses for a
    /// resource of that kind.
    ///
    /// An ARN that addresses no kind this store holds is named by the bare resource kind
    /// ([`RESOURCE`]), as an unresolvable ARN is wherever this service reports one.
    #[must_use]
    pub fn kind_name(&self) -> &'static str {
        match self.kind {
            TaggedResourceKind::DataSource(_) => "DataSource",
            TaggedResourceKind::DataSet(_) => "DataSet",
            TaggedResourceKind::Dashboard(_) => "Dashboard",
            TaggedResourceKind::Theme(_) => "Theme",
            TaggedResourceKind::Folder(_) => "Folder",
            TaggedResourceKind::Topic(_) => "Topic",
            TaggedResourceKind::CustomPermissions(_) => "CustomPermissions",
            TaggedResourceKind::Namespace(_) => "Namespace",
            TaggedResourceKind::User { .. } => "User",
            TaggedResourceKind::Other => RESOURCE,
        }
    }

    /// The `ExceptionResourceType` a refusal about this resource reports, and `None` for
    /// a kind the model's enum has no member for — a dashboard, a theme, a folder and a
    /// topic among them, so nothing is reported that the enum does not declare.
    /// Source: smithy_query(query="shape", shape="ExceptionResourceType").
    #[must_use]
    pub fn exception_resource_type(&self) -> Option<&'static str> {
        match self.kind {
            TaggedResourceKind::DataSource(_) => Some("DATA_SOURCE"),
            TaggedResourceKind::DataSet(_) => Some("DATA_SET"),
            TaggedResourceKind::Namespace(_) => Some(EXCEPTION_RESOURCE_TYPE_NAMESPACE),
            TaggedResourceKind::User { .. } => Some(EXCEPTION_RESOURCE_TYPE_USER),
            TaggedResourceKind::Dashboard(_)
            | TaggedResourceKind::Theme(_)
            | TaggedResourceKind::Folder(_)
            | TaggedResourceKind::Topic(_)
            | TaggedResourceKind::CustomPermissions(_)
            | TaggedResourceKind::Other => None,
        }
    }
}

impl ComAmazonawsQuicksightQuicksight20180401State {
    /// The tags stored on the resource a `ResourceArn` named, as
    /// [`parse_tagged_resource`] read it, or `None` when this store holds no such
    /// resource as of `now`.
    ///
    /// One lookup per kind, through the same records every other read of that kind
    /// answers from, so what a tag read reports is the very list the resource's own
    /// create persisted. A resource carrying no tags answers with an EMPTY list — it
    /// exists and has none — which is what separates it from the `None` a resource this
    /// store does not hold earns.
    pub fn tags_of(&self, resource: &TaggedResource<'_>, now: SystemTime) -> Option<&[Tag]> {
        let account = resource.aws_account_id;
        let key = |id: &str| (account.to_string(), id.to_string());
        let names = |candidate: &str| candidate == resource.arn;
        match resource.kind {
            TaggedResourceKind::DataSource(id) => self
                .data_sources
                .get(&key(id))
                .filter(|record| names(&record.arn))
                .map(|record| record.tags.as_slice()),
            TaggedResourceKind::DataSet(id) => self
                .data_sets
                .get(&key(id))
                .filter(|record| names(&record.arn))
                .map(|record| record.tags.as_slice()),
            TaggedResourceKind::Dashboard(id) => self
                .dashboard(account, id)
                .filter(|record| names(&record.arn))
                .map(|record| record.tags.as_slice()),
            TaggedResourceKind::Theme(id) => self
                .themes
                .get(&key(id))
                .filter(|record| names(&record.arn))
                .map(|record| record.tags.as_slice()),
            TaggedResourceKind::Folder(id) => self
                .folder(account, id)
                .filter(|record| names(&record.arn))
                .map(|record| record.tags.as_slice()),
            TaggedResourceKind::Topic(id) => self
                .topics
                .get(&key(id))
                .filter(|record| names(&record.arn))
                .map(|record| record.tags.as_slice()),
            TaggedResourceKind::CustomPermissions(name) => self
                .custom_permissions
                .get(&key(name))
                .filter(|record| names(&record.arn))
                .map(|record| record.tags.as_slice()),
            // A namespace is read the way every namespace read of this store reads one:
            // the stored record only until the deletion the clock owes it falls due, and
            // the namespace every account already has even though no create minted it —
            // which nothing ever tagged, so it answers with no tags rather than with a
            // miss.
            TaggedResourceKind::Namespace(name) => self
                .namespace_at(account, name, now)
                .filter(|record| names(&record.arn))
                .map(|record| record.tags.as_slice())
                .or_else(|| (name == DEFAULT_NAMESPACE).then_some(&[][..])),
            TaggedResourceKind::User {
                namespace,
                user_name,
            } => self
                .user(account, namespace, user_name)
                .filter(|record| names(&record.arn))
                .map(|record| record.tags.as_slice()),
            TaggedResourceKind::Other => None,
        }
    }

    /// The very tag list [`Self::tags_of`] reports, borrowed for writing — `None` when
    /// this store holds no such resource as of `now`.
    ///
    /// A tag write lands on the record the resource's own create wrote, selected the same
    /// way the read selects it, so a tag write and a tag read cannot disagree about which
    /// record an ARN names.
    pub fn tags_of_mut(
        &mut self,
        resource: &TaggedResource<'_>,
        now: SystemTime,
    ) -> Option<&mut Vec<Tag>> {
        let account = resource.aws_account_id;
        let key = |id: &str| (account.to_string(), id.to_string());
        let arn = resource.arn;
        let names = |candidate: &str| candidate == arn;
        match resource.kind {
            TaggedResourceKind::DataSource(id) => self
                .data_sources
                .get_mut(&key(id))
                .filter(|record| names(&record.arn))
                .map(|record| &mut record.tags),
            TaggedResourceKind::DataSet(id) => self
                .data_sets
                .get_mut(&key(id))
                .filter(|record| names(&record.arn))
                .map(|record| &mut record.tags),
            TaggedResourceKind::Dashboard(id) => self
                .dashboards
                .get_mut(&key(id))
                .filter(|record| names(&record.arn))
                .map(|record| &mut record.tags),
            TaggedResourceKind::Theme(id) => self
                .themes
                .get_mut(&key(id))
                .filter(|record| names(&record.arn))
                .map(|record| &mut record.tags),
            TaggedResourceKind::Folder(id) => self
                .folders
                .get_mut(&key(id))
                .filter(|record| names(&record.arn))
                .map(|record| &mut record.tags),
            TaggedResourceKind::Topic(id) => self
                .topics
                .get_mut(&key(id))
                .filter(|record| names(&record.arn))
                .map(|record| &mut record.tags),
            TaggedResourceKind::CustomPermissions(name) => self
                .custom_permissions
                .get_mut(&key(name))
                .filter(|record| names(&record.arn))
                .map(|record| &mut record.tags),
            TaggedResourceKind::Namespace(name) => {
                self.namespace_tags_mut(account, name, resource.region, arn, now)
            }
            TaggedResourceKind::User {
                namespace,
                user_name,
            } => self
                .users
                .get_mut(&(
                    account.to_string(),
                    namespace.to_string(),
                    user_name.to_string(),
                ))
                .filter(|record| names(&record.arn))
                .map(|record| &mut record.tags),
            TaggedResourceKind::Other => None,
        }
    }

    /// The tag list of the namespace an ARN names, borrowed for writing.
    ///
    /// A stored namespace is reached the way every namespace read of this store reaches
    /// one: only until the deletion the clock owes it falls due. The namespace every
    /// account already has was minted by no create, so there is no record to write on
    /// until something writes to it — and since it exists, a write to it is a write to a
    /// resource that is there, so the first one materialises the record the account has
    /// always had, described exactly as [`Self::namespace_info`] describes it.
    fn namespace_tags_mut(
        &mut self,
        aws_account_id: &str,
        name: &str,
        region: &str,
        arn: &str,
        now: SystemTime,
    ) -> Option<&mut Vec<Tag>> {
        let key = (aws_account_id.to_string(), name.to_string());
        match self.namespaces.get(&key) {
            // A namespace whose deletion fell due is gone, and a record whose own ARN
            // differs is another resource; neither is what this ARN addresses.
            Some(record) if record.is_deleted_at(now) || record.arn != arn => return None,
            Some(_) => {}
            None if name == DEFAULT_NAMESPACE => {
                let record = default_namespace(region, aws_account_id);
                // The ARN the account's own default namespace is known by, compared in
                // full the way a stored record's is: an ARN differing anywhere else —
                // another partition, another Region — addresses nothing here.
                if record.arn != arn {
                    return None;
                }
                self.namespaces.insert(key.clone(), record);
            }
            None => return None,
        }
        self.namespaces.get_mut(&key).map(|record| &mut record.tags)
    }
}

/// Writes `written` onto the tag list `stored` the way a tag write is documented to land:
/// a key the resource does not carry is APPENDED to its list, and a key it already carries
/// keeps its place while the new value REPLACES the previous one. Within one write, a key
/// repeated twice is the later pair's value, for the same reason.
pub fn write_tags(stored: &mut Vec<Tag>, written: &[Tag]) {
    for tag in written {
        match stored.iter_mut().find(|held| held.key == tag.key) {
            Some(held) => held.value.clone_from(&tag.value),
            None => stored.push(tag.clone()),
        }
    }
}

/// Removes from `stored` every tag whose key `keys` names, answering how many went.
///
/// A key the resource does not carry removes nothing: the request asked for that key not
/// to be on the resource, and it is not.
pub fn remove_tags(stored: &mut Vec<Tag>, keys: &[String]) -> usize {
    let before = stored.len();
    stored.retain(|tag| !keys.iter().any(|key| key == &tag.key));
    before - stored.len()
}

/// How many tags one resource may carry before a tag write is refused with the modelled
/// `LimitExceededException`: the allowance `TagResource` states — "You can associate as
/// many as 50 tags with a resource" — which is tighter than the 200 entries one request's
/// `TagList` may carry, so it bounds the list the resource ends up with rather than the
/// request.
/// Source: smithy_query(query="doc", shape="TagResource").
pub const MAX_TAGS_PER_RESOURCE: usize = 50;

/// How many tags the resource would carry if `written` landed on `stored` — what
/// [`MAX_TAGS_PER_RESOURCE`] is checked against, counted before anything is written so a
/// refused write leaves the resource exactly as it was.
///
/// A key the resource already carries replaces a value rather than adding a tag, so it
/// does not grow the list; only keys new to the resource do, each counted once however
/// often the request repeats it.
#[must_use]
pub fn tag_count_after(stored: &[Tag], written: &[Tag]) -> usize {
    let mut added: Vec<&str> = Vec::new();
    for tag in written {
        let held = stored.iter().any(|held| held.key == tag.key);
        if !held && !added.contains(&tag.key.as_str()) {
            added.push(tag.key.as_str());
        }
    }
    stored.len() + added.len()
}

/// The tag-key namespaces AWS and QuickSight keep for themselves: a key under one of them
/// is applied by the service, not by a caller, so a caller's tag write may not name one.
/// Each is compared case-insensitively, as a namespace is reserved however it is spelled.
pub const RESERVED_TAG_PREFIXES: &[&str] = &["aws:", "quicksight:"];

/// Whether `key` is a tag key a caller may write: one outside the reserved namespaces
/// ([`RESERVED_TAG_PREFIXES`]).
///
/// The model declares no `@pattern` for `TagKey` — only its length, which is refused
/// before a handler runs — so the namespaces a key may not open with are the rule the
/// service states, checked here where every tag write shares it.
#[must_use]
pub fn tag_key_is_admissible(key: &str) -> bool {
    !RESERVED_TAG_PREFIXES.iter().any(|reserved| {
        key.get(..reserved.len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(reserved))
    })
}

/// Whether any key of `tags` is in a namespace a caller may not write in
/// ([`tag_key_is_admissible`]) — what a tag write is refused for, whichever of its pairs
/// carries it.
#[must_use]
pub fn names_reserved_tag_key(tags: &[Tag]) -> bool {
    tags.iter().any(|tag| !tag_key_is_admissible(&tag.key))
}
