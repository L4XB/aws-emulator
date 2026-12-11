// SPDX-License-Identifier: CC0-1.0

//! Engine state for the business plans of this service.
//!
//! One stored record per plan, per item of a plan, per association an item carries,
//! per submission task the plan started, per change its history records, and one
//! settings record per catalog — so `CreateBusinessPlan`, `GetBusinessPlan`,
//! `UpdateBusinessPlan`, `CancelBusinessPlan`, `ListBusinessPlans`, the item
//! operations, the association operations, the submission-task operations,
//! `ListBusinessPlanHistory` and the two settings operations all read and write ONE
//! copy of each resource.
//!
//! The helpers beside the records — id and ARN minting, the record-to-modelled-shape
//! projections, the pagination cursor codec, the plan-year rule, the refusal
//! builders — are shared by those handlers rather than duplicated per operation.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, SystemTime};

use ::aws_smithy_types::{DateTime, Document};

use crate::ops::types::{
    AssociationSummary, BusinessPlanErrorDetail, BusinessPlanHistoryAttributeChange,
    BusinessPlanHistoryEntry, BusinessPlanItemSummary, BusinessPlanSubmissionTask,
    BusinessPlanSummary, BusinessValidationError, FieldValidationError, ValidationError,
    ValidationException,
};

use super::{
    not_found_message, partition_for, ComAmazonawsPartnercentralaccountPartnercentralaccountState,
    ARN_NAMESPACE, ID_BODY_LEN, MAX_PAGE_SIZE, PAGE_TOKEN_PREFIX,
};

/// `BusinessPlanStatus` values (`BUSINESS_PLAN_STATUS_VALUES`): the status a plan is
/// created in.
pub const PLAN_DRAFT: &str = "DRAFT";
/// The status a plan carries while AWS reviews a submission of it.
pub const PLAN_IN_REVIEW: &str = "IN_REVIEW";
/// The status an approved plan carries.
pub const PLAN_ACTIVE: &str = "ACTIVE";
/// The final status a cancelled plan carries.
pub const PLAN_CANCELED: &str = "CANCELED";
/// The final status a plan carries once its end date passed while it was
/// [`PLAN_ACTIVE`].
pub const PLAN_COMPLETED: &str = "COMPLETED";

/// `BusinessPlanItemType` values (`BUSINESS_PLAN_ITEM_TYPE_VALUES`).
pub const ITEM_TYPE_GOAL: &str = "GOAL";
/// A key performance indicator item.
pub const ITEM_TYPE_KPI: &str = "KPI";
/// A programme run during the plan year.
pub const ITEM_TYPE_INITIATIVE: &str = "INITIATIVE";
/// A task in an initiative.
pub const ITEM_TYPE_ACTIVITY: &str = "ACTIVITY";
/// A partnership goal migrated into Partner Central; a caller cannot create one.
pub const ITEM_TYPE_PARTNERSHIP_GOAL: &str = "PARTNERSHIP_GOAL";
/// A strategic goal migrated into Partner Central; a caller cannot create one.
pub const ITEM_TYPE_STRATEGIC_GOAL: &str = "STRATEGIC_GOAL";

/// The item types a caller cannot create: `BusinessPlanItemSummary$Type` documents
/// both as "a ... goal from a business plan that AWS migrated to AWS Partner Central.
/// You can't create items of this type."
pub const MIGRATED_ITEM_TYPES: &[&str] = &[ITEM_TYPE_PARTNERSHIP_GOAL, ITEM_TYPE_STRATEGIC_GOAL];

/// The item types whose progress is measured against a target, so AWS Partner Central
/// also reports a `CompletionStatus` for them
/// (`BusinessPlanItemSummary$Status`: "Applies only to `GOAL`, `KPI`,
/// `PARTNERSHIP_GOAL`, and `STRATEGIC_GOAL` items").
pub const MEASURED_ITEM_TYPES: &[&str] = &[
    ITEM_TYPE_GOAL,
    ITEM_TYPE_KPI,
    ITEM_TYPE_PARTNERSHIP_GOAL,
    ITEM_TYPE_STRATEGIC_GOAL,
];

/// `BusinessPlanItemStatus` values (`BUSINESS_PLAN_ITEM_STATUS_VALUES`): the status an
/// item whose caller named none is created in, since work on it has not started.
pub const ITEM_NOT_STARTED: &str = "NOT_STARTED";
/// The status of an item that is complete.
pub const ITEM_COMPLETED: &str = "COMPLETED";
/// The status of a measured item that did not meet its target.
pub const ITEM_MISSED: &str = "MISSED";
/// The status of an unmeasured item that was not completed.
pub const ITEM_NOT_COMPLETE: &str = "NOT_COMPLETE";

/// `CompletionStatus` values (`COMPLETION_STATUS_VALUES`).
pub const COMPLETION_COMPLETED: &str = "COMPLETED";
/// The completion status of a measured item that missed its target.
pub const COMPLETION_DID_NOT_MEET: &str = "DID_NOT_MEET";

/// `BusinessPlanSubmissionTaskStatus` / `BusinessPlanAttachmentImportTaskStatus` value
/// for a task that has not finished.
pub const TASK_IN_PROGRESS: &str = "IN_PROGRESS";
/// The status of a task that finished successfully.
pub const TASK_SUCCEEDED: &str = "SUCCEEDED";
/// The status of a task the caller withdrew.
pub const TASK_CANCELED: &str = "CANCELED";

/// `AwsEngagement` values (`AWS_ENGAGEMENT_VALUES`): the setting a catalog carries
/// until `PutBusinessPlanSettings` changes it, since AWS makes no change to a plan
/// until the account allows it.
pub const ENGAGEMENT_DISABLED: &str = "DISABLED";
/// The setting that allows AWS to change this account's plans in the catalog.
pub const ENGAGEMENT_ENABLED: &str = "ENABLED";

/// `BusinessPlanHistoryScope` values (`BUSINESS_PLAN_HISTORY_SCOPE_VALUES`).
pub const HISTORY_SCOPE_PLAN: &str = "PLAN";
/// The scope of an entry that records a change to one of a plan's items.
pub const HISTORY_SCOPE_ITEM: &str = "ITEM";

/// `BusinessPlanHistoryAction` values (`BUSINESS_PLAN_HISTORY_ACTION_VALUES`).
pub const HISTORY_CREATE: &str = "CREATE";
/// The action of an entry that records a modification.
pub const HISTORY_UPDATE: &str = "UPDATE";
/// The action of an entry that records a removal.
pub const HISTORY_DELETE: &str = "DELETE";

/// `BusinessPlanHistoryChangeActor` values
/// (`BUSINESS_PLAN_HISTORY_CHANGE_ACTOR_VALUES`): a change this account's own call
/// made.
pub const HISTORY_ACTOR_PARTNER: &str = "PARTNER";
/// A change AWS made, which is what the review of a submitted plan is.
pub const HISTORY_ACTOR_AWS: &str = "AWS";

/// `ResourceNotFoundException$Reason` for a plan that is not stored
/// (`RESOURCE_NOT_FOUND_EXCEPTION_REASON_VALUES`).
pub const REASON_BUSINESS_PLAN_NOT_FOUND: &str = "BUSINESS_PLAN_NOT_FOUND";
/// `ResourceNotFoundException$Reason` for an item that is not stored.
pub const REASON_BUSINESS_PLAN_ITEM_NOT_FOUND: &str = "BUSINESS_PLAN_ITEM_NOT_FOUND";
/// `ResourceNotFoundException$Reason` for a submission task that is not stored.
pub const REASON_BUSINESS_PLAN_SUBMISSION_TASK_NOT_FOUND: &str =
    "BUSINESS_PLAN_SUBMISSION_TASK_NOT_FOUND";

/// `ConflictException$Reason` for a plan name another plan of the catalog already
/// carries (`CONFLICT_EXCEPTION_REASON_VALUES`).
pub const REASON_DUPLICATE_BUSINESS_PLAN_NAME: &str = "DUPLICATE_BUSINESS_PLAN_NAME";
/// `ConflictException$Reason` for a plan whose status does not allow the change asked
/// for.
pub const REASON_INCOMPATIBLE_BUSINESS_PLAN_STATE: &str = "INCOMPATIBLE_BUSINESS_PLAN_STATE";
/// `ConflictException$Reason` for an item another item still links to.
pub const REASON_INCOMPATIBLE_BUSINESS_PLAN_LINKED_ITEM: &str =
    "INCOMPATIBLE_BUSINESS_PLAN_LINKED_ITEM";
/// `ConflictException$Reason` for a task whose status does not allow the change asked
/// for.
pub const REASON_INCOMPATIBLE_TASK_STATE: &str = "INCOMPATIBLE_TASK_STATE";

/// `ServiceQuotaExceededException$Reason` for a create that would take the plans of a
/// plan year past [`MAX_BUSINESS_PLANS_PER_YEAR`]
/// (`SERVICE_QUOTA_EXCEEDED_EXCEPTION_REASON_VALUES`).
pub const REASON_LIMIT_EXCEEDED_BUSINESS_PLAN_PER_YEAR: &str =
    "LIMIT_EXCEEDED_NUMBER_OF_BUSINESS_PLAN_PER_YEAR";
/// `ServiceQuotaExceededException$Reason` for a create that would take a plan's items
/// past [`MAX_ITEMS_PER_BUSINESS_PLAN`].
pub const REASON_LIMIT_EXCEEDED_ITEM_PER_BUSINESS_PLAN: &str =
    "LIMIT_EXCEEDED_NUMBER_OF_ITEM_PER_BUSINESS_PLAN";

/// `ValidationException$Reason` for a request this service refuses on a business rule
/// rather than on the form of one field (`VALIDATION_EXCEPTION_REASON_VALUES`).
pub const REASON_BUSINESS_VALIDATION_FAILED: &str = "BUSINESS_VALIDATION_FAILED";

/// `FieldValidationError$Code` for a required member the request did not carry
/// (`FIELD_VALIDATION_CODE_VALUES`).
pub const FIELD_CODE_REQUIRED_FIELD_MISSING: &str = "REQUIRED_FIELD_MISSING";
/// `FieldValidationError$Code` for a date outside the range the operation accepts.
pub const FIELD_CODE_INVALID_DATE_RANGE: &str = "INVALID_DATE_RANGE";
/// `FieldValidationError$Code` for a member the caller may not set on this call.
pub const FIELD_CODE_ACTION_NOT_PERMITTED: &str = "ACTION_NOT_PERMITTED";

/// `BusinessValidationCode` for a plan year outside the years a plan may end in
/// (`BUSINESS_VALIDATION_CODE_VALUES`).
pub const CODE_INCOMPATIBLE_BUSINESS_PLAN_DATE: &str = "INCOMPATIBLE_BUSINESS_PLAN_DATE";
/// `BusinessValidationCode` for an item `Detail` that does not follow the plan's item
/// schema.
pub const CODE_INCOMPATIBLE_BUSINESS_PLAN_ITEM: &str = "INCOMPATIBLE_BUSINESS_PLAN_ITEM";
/// `BusinessValidationCode` for a `ParentItemId` that cannot parent the item.
pub const CODE_INCOMPATIBLE_BUSINESS_PLAN_PARENT_ITEM: &str =
    "INCOMPATIBLE_BUSINESS_PLAN_PARENT_ITEM";
/// `BusinessValidationCode` for a `ContributesToItemIds` entry an item cannot
/// contribute to.
pub const CODE_INCOMPATIBLE_BUSINESS_PLAN_LINKED_ITEM: &str =
    "INCOMPATIBLE_BUSINESS_PLAN_LINKED_ITEM";
/// `BusinessValidationCode` for a catalog this service mints no plan ARN for.
pub const CODE_INCOMPATIBLE_CATALOG: &str = "INCOMPATIBLE_CATALOG";
/// `BusinessValidationCode` for an association that cannot be made.
pub const CODE_INCOMPATIBLE_BUSINESS_PLAN_ASSOCIATION: &str =
    "INCOMPATIBLE_BUSINESS_PLAN_ASSOCIATION";

/// The resource a `ResourceNotFoundException` of a plan lookup names, for
/// [`not_found_message`].
pub const RESOURCE_BUSINESS_PLAN: &str = "Business plan";
/// The resource a `ResourceNotFoundException` of an item lookup names.
pub const RESOURCE_BUSINESS_PLAN_ITEM: &str = "Business plan item";
/// The resource a `ResourceNotFoundException` of a submission-task lookup names.
pub const RESOURCE_BUSINESS_PLAN_SUBMISSION_TASK: &str = "Business plan submission task";

/// The prefix of a `BusinessPlanId` (`^bp-[A-Za-z0-9]{13}$`).
pub const PLAN_ID_PREFIX: &str = "bp-";
/// The prefix of a `BusinessPlanItemId` (`^bpitem-[A-Za-z0-9]{13}$`).
pub const PLAN_ITEM_ID_PREFIX: &str = "bpitem-";
/// The prefix of a `BusinessPlanSubmissionTaskId` (`^bptask-[A-Za-z0-9]{13}$`), which
/// `BusinessPlanAttachmentImportTaskId` shares, so one counter mints both.
pub const PLAN_TASK_ID_PREFIX: &str = "bptask-";
/// The prefix of a `BusinessPlanHistoryEntryId` (`^bphistory-[a-z0-9]{13}$`).
pub const HISTORY_ENTRY_ID_PREFIX: &str = "bphistory-";

/// The alphabet a `BusinessPlanHistoryEntryId` body is drawn from: that id's pattern
/// is `[a-z0-9]{13}`, lower case only, unlike every other id this service mints.
const HISTORY_ID_ALPHABET: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";

/// The segment that names a business plan in its ARN
/// (`BusinessPlanArn`: `…:catalog/<catalog>/business-plan/<id>`).
const PLAN_ARN_SEGMENT: &str = "business-plan";

/// The narrative a plan created without an `AnalysisDocument` starts with.
///
/// `CreateBusinessPlan` documents "If you don't provide an `AnalysisDocument`, the plan
/// starts with a narrative template", and `AnalysisDocument` is required in the
/// response, so a plan always has one. The headings are this emulator's template: the
/// model declares no content for it.
pub const ANALYSIS_DOCUMENT_TEMPLATE: &str = "# Business plan\n\n\
     ## Executive summary\n\n\
     ## Goals\n\n\
     ## Initiatives\n\n\
     ## Investments\n";

/// How long after a plan is submitted the review of it falls due.
///
/// CHOSEN, not cited: the model declares no review duration and no response member
/// reports one. A submission task is returned `IN_PROGRESS`, a status it has to leave,
/// so the transition is owed at a span this emulator picks — short enough that a
/// client sees the result in the same session, and never zero, so a caller acting
/// straight after the submit still sees `IN_REVIEW` and the state errors that go with
/// it. Materialised by
/// [`ComAmazonawsPartnercentralaccountPartnercentralaccountState::materialise_business_plan_transitions`],
/// never slept for.
pub const SUBMISSION_REVIEW_SPAN: Duration = Duration::from_secs(3);

/// The most business plans this emulator stores for one plan year of one catalog
/// before `CreateBusinessPlan` answers its modelled
/// `ServiceQuotaExceededException` with
/// [`REASON_LIMIT_EXCEEDED_BUSINESS_PLAN_PER_YEAR`].
///
/// `CreateBusinessPlan` cites a "Rate of business plans per account per year" quota
/// without naming its value, so this ceiling is CHOSEN: set far above any plausible
/// client's plan count for one year, so normal use never meets it, while the store a
/// caller can grow stays bounded.
pub const MAX_BUSINESS_PLANS_PER_YEAR: usize = 100;

/// The most items this emulator stores for one plan before `CreateBusinessPlanItem`
/// answers its modelled `ServiceQuotaExceededException` with
/// [`REASON_LIMIT_EXCEEDED_ITEM_PER_BUSINESS_PLAN`]. CHOSEN for the same reason as
/// [`MAX_BUSINESS_PLANS_PER_YEAR`]; `CreateBusinessPlanItem` cites an "Items per
/// business plan" quota without naming its value.
pub const MAX_ITEMS_PER_BUSINESS_PLAN: usize = 500;

/// The most associations one item carries.
///
/// CITED: `AssociateBusinessPlan` documents "each item can have up to 20
/// associations".
pub const MAX_ASSOCIATIONS_PER_ITEM: usize = 20;

/// The most change-history entries this emulator keeps for one plan.
/// A caller grows the history by changing the plan, and an entry holds the values on
/// both sides of its change, so the oldest entry is dropped past this many rather than
/// letting one plan's history grow without bound. An entry that was dropped is
/// indistinguishable from one the history never had.
pub const MAX_HISTORY_ENTRIES_PER_PLAN: usize = 200;

/// The most submission-task records this emulator keeps for one plan.
///
/// A caller grows this store by submitting the plan, and `CancelBusinessPlanSubmissionTask`
/// returns the plan to `DRAFT`, so a Start/Cancel cycle can be repeated without limit:
/// past this many the plan's oldest FINISHED task is dropped rather than letting one plan's
/// task list grow without bound. A task still `IN_PROGRESS` is never dropped, so the one
/// open task a plan may have is always the one the submission operations read. A task that
/// was dropped is indistinguishable from one the plan never had.
pub const MAX_SUBMISSION_TASKS_PER_PLAN: usize = 50;

/// The most catalogs this emulator holds business plan state for.
///
/// `Catalog` is a caller-chosen string, so every per-catalog ceiling above
/// ([`MAX_BUSINESS_PLANS_PER_YEAR`], [`MAX_ITEMS_PER_BUSINESS_PLAN`],
/// [`MAX_HISTORY_ENTRIES_PER_PLAN`]) bounds one catalog's share and not the whole store:
/// this is the bound on how many catalogs a caller can open at all. CHOSEN, not cited: the
/// model documents two catalogs (`AWS` and `Sandbox`), so this is far above any plausible
/// client's catalog count while the store a caller can grow stays bounded.
pub const MAX_BUSINESS_PLAN_CATALOGS: usize = 20;

/// The page a business-plan list operation serves when the caller sends no `MaxResults`.
///
/// CITED: every business-plan list operation documents its `MaxResults` member as "The
/// maximum number of results to return in one page. The default is 25."
/// (`smithy_query(query="doc",shape="ListBusinessPlansRequest",member="MaxResults")`), which
/// is a different default from the one the connection list operations declare
/// ([`DEFAULT_MAX_RESULTS`]).
pub const DEFAULT_BUSINESS_PLAN_PAGE_SIZE: usize = 25;

/// One stored business plan: every value the service minted or persisted, so
/// `Get`/`List` report exactly what `Create` and `Update` returned.
#[derive(Debug, Clone)]
pub struct BusinessPlanRecord {
    pub catalog: String,
    pub id: String,
    pub arn: String,
    pub name: String,
    pub ended_at: SystemTime,
    pub location: String,
    pub analysis_document: String,
    pub status: String,
    pub created_at: SystemTime,
    pub updated_at: SystemTime,
    /// The tags the create stored with the plan, keyed by tag key.
    ///
    /// `CreateBusinessPlan$Tags` documents "Business plan responses don't include
    /// tags. To get a plan's tags, call `ListTagsForResource`", so they are persisted
    /// with the plan they belong to and no plan response carries them.
    pub tags: BTreeMap<String, String>,
}

impl BusinessPlanRecord {
    /// This record as a `ListBusinessPlans` summary.
    pub fn summary(&self) -> BusinessPlanSummary {
        BusinessPlanSummary {
            id: self.id.clone(),
            arn: self.arn.clone(),
            catalog: self.catalog.clone(),
            name: self.name.clone(),
            status: self.status.clone(),
            location: self.location.clone(),
            ended_at: Some(DateTime::from(self.ended_at)),
            created_at: DateTime::from(self.created_at),
            updated_at: DateTime::from(self.updated_at),
        }
    }

    /// Whether this plan still takes changes to its content: `UpdateBusinessPlan`,
    /// `CreateBusinessPlanItem` and `UpdateBusinessPlanItem` all require "`DRAFT` or
    /// `ACTIVE` status".
    pub fn accepts_content_changes(&self) -> bool {
        self.status == PLAN_DRAFT || self.status == PLAN_ACTIVE
    }
}

/// One stored item of a business plan.
#[derive(Debug, Clone)]
pub struct BusinessPlanItemRecord {
    pub catalog: String,
    pub plan_id: String,
    pub plan_arn: String,
    pub id: String,
    pub item_type: String,
    pub name: String,
    pub owner: Option<String>,
    pub status: String,
    pub stage: Option<String>,
    pub due_at: Option<SystemTime>,
    /// The item's own location, absent when it has the plan's
    /// (`BusinessPlanItemSummary$Location`).
    pub location: Option<String>,
    pub parent_item_id: Option<String>,
    pub contributes_to_item_ids: Vec<String>,
    pub keywords: Vec<String>,
    pub detail: Document,
    pub created_at: SystemTime,
    pub updated_at: SystemTime,
}

impl BusinessPlanItemRecord {
    /// Whether this item's progress is measured against a target.
    pub fn is_measured(&self) -> bool {
        MEASURED_ITEM_TYPES.contains(&self.item_type.as_str())
    }

    /// Whether the item met its target, which AWS Partner Central reports for a
    /// measured item beside the `Status` its owner set.
    ///
    /// DERIVED from that status rather than stored: a measured item that is
    /// `COMPLETED` met its target, one that is `MISSED` did not, and an item that is
    /// neither — or is not measured at all — has no completion status yet.
    pub fn completion_status(&self) -> Option<String> {
        if !self.is_measured() {
            return None;
        }
        match self.status.as_str() {
            ITEM_COMPLETED => Some(COMPLETION_COMPLETED.to_string()),
            ITEM_MISSED => Some(COMPLETION_DID_NOT_MEET.to_string()),
            _ => None,
        }
    }

    /// The name this item's `Detail` gives it.
    pub fn display_name(&self) -> Option<String> {
        super::detail_display_name(&self.item_type, &self.detail)
    }

    /// This record as a `ListBusinessPlanItems` summary.
    pub fn summary(&self) -> BusinessPlanItemSummary {
        BusinessPlanItemSummary {
            plan_item_id: self.id.clone(),
            plan_id: self.plan_id.clone(),
            plan_arn: self.plan_arn.clone(),
            catalog: self.catalog.clone(),
            r#type: self.item_type.clone(),
            name: Some(self.name.clone()),
            display_name: self.display_name(),
            owner: self.owner.clone(),
            status: self.status.clone(),
            stage: self.stage.clone(),
            location: self.location.clone(),
            parent_item_id: self.parent_item_id.clone(),
            updated_at: DateTime::from(self.updated_at),
        }
    }
}

/// One stored link between an item of a plan and an opportunity or a campaign.
#[derive(Debug, Clone)]
pub struct BusinessPlanAssociationRecord {
    pub catalog: String,
    pub plan_id: String,
    pub item_id: String,
    pub resource_arn: String,
    /// The instant of the FIRST association of this pair: `AssociationSummary`
    /// documents "Associating them again doesn't change this value".
    pub associated_at: SystemTime,
}

impl BusinessPlanAssociationRecord {
    /// This record as a `ListBusinessPlanAssociations` summary.
    pub fn summary(&self) -> AssociationSummary {
        AssociationSummary {
            catalog: self.catalog.clone(),
            plan_id: self.plan_id.clone(),
            plan_item_id: self.item_id.clone(),
            association_resource_arn: self.resource_arn.clone(),
            associated_at: DateTime::from(self.associated_at),
        }
    }
}

/// One stored submission task of a business plan.
#[derive(Debug, Clone)]
pub struct BusinessPlanSubmissionTaskRecord {
    pub catalog: String,
    pub plan_id: String,
    pub plan_arn: String,
    pub id: String,
    pub status: String,
    pub started_at: SystemTime,
    pub ended_at: Option<SystemTime>,
    pub error_details: Vec<BusinessPlanErrorDetail>,
    /// The instant the review of this submission falls due
    /// ([`SUBMISSION_REVIEW_SPAN`] after [`Self::started_at`]).
    pub review_due_at: SystemTime,
}

impl BusinessPlanSubmissionTaskRecord {
    /// This record as the modelled `BusinessPlanSubmissionTask`.
    pub fn task(&self) -> BusinessPlanSubmissionTask {
        BusinessPlanSubmissionTask {
            id: self.plan_id.clone(),
            arn: self.plan_arn.clone(),
            catalog: self.catalog.clone(),
            task_id: self.id.clone(),
            status: self.status.clone(),
            started_at: DateTime::from(self.started_at),
            ended_at: self.ended_at.map(DateTime::from),
            // `ErrorDetailList` is reported only for a task that failed, which is the
            // only status this service records a reason for.
            error_detail_list: (!self.error_details.is_empty())
                .then(|| self.error_details.clone()),
        }
    }
}

/// One recorded change to a plan or to one of its items.
#[derive(Debug, Clone)]
pub struct BusinessPlanHistoryRecord {
    pub catalog: String,
    pub id: String,
    pub scope: String,
    pub action: String,
    pub plan_id: String,
    pub plan_arn: String,
    pub plan_item_id: Option<String>,
    pub item_type: Option<String>,
    pub changed_by: String,
    pub changed_at: SystemTime,
    pub changes: Vec<BusinessPlanHistoryAttributeChange>,
}

impl BusinessPlanHistoryRecord {
    /// This record as a `ListBusinessPlanHistory` entry.
    pub fn entry(&self) -> BusinessPlanHistoryEntry {
        BusinessPlanHistoryEntry {
            id: self.id.clone(),
            scope: self.scope.clone(),
            action: self.action.clone(),
            plan_id: self.plan_id.clone(),
            plan_arn: self.plan_arn.clone(),
            plan_item_id: self.plan_item_id.clone(),
            catalog: self.catalog.clone(),
            r#type: self.item_type.clone(),
            changed_by: self.changed_by.clone(),
            changed_at: DateTime::from(self.changed_at),
            changes: self.changes.clone(),
        }
    }
}

/// The business plan settings of one catalog.
#[derive(Debug, Clone)]
pub struct BusinessPlanSettingsRecord {
    pub allow_aws_engagement: String,
    pub updated_at: SystemTime,
}

/// The catalog an `AssociationResourceIdentifier` names.
///
/// The member's pattern is
/// `arn:…:partnercentral:…:…:catalog/(AWS|Sandbox)/(campaign/…|opportunity/…)`, so the
/// catalog is the segment after `catalog/` in the ARN's resource part.
pub fn association_resource_catalog(resource_arn: &str) -> Option<&str> {
    let resource = resource_arn.splitn(6, ':').nth(5)?;
    let mut segments = resource.split('/');
    (segments.next()? == "catalog").then_some(())?;
    segments.next()
}

/// Whether `catalog` can appear in a business plan's ARN.
///
/// `BusinessPlanArn` spells the catalog segment `catalog/[A-Za-z-_]+`, while the
/// `Catalog` member itself is `^[a-zA-Z0-9-]+$`: a catalog carrying a digit therefore
/// names no plan this service could mint an ARN for, so a create in it is refused
/// rather than answered with an ARN that violates its own modelled pattern.
pub fn catalog_is_plan_arn_safe(catalog: &str) -> bool {
    !catalog.is_empty()
        && catalog
            .chars()
            .all(|c| c.is_ascii_alphabetic() || c == '-' || c == '_')
}

/// The ARN of a business plan:
/// `arn:<partition>:partnercentral:<region>:<account>:catalog/<catalog>/business-plan/<id>`.
///
/// Unlike this service's connection ARNs, a `BusinessPlanArn` carries an account
/// segment (`[0-9]{12}`), and the emulator presents exactly one account
/// (`engine::EMULATOR_ACCOUNT_ID`), so that is the account every plan ARN names.
pub fn business_plan_arn(region: &str, catalog: &str, id: &str) -> String {
    format!(
        "arn:{}:{ARN_NAMESPACE}:{region}:{}:catalog/{catalog}/{PLAN_ARN_SEGMENT}/{id}",
        partition_for(region),
        ::engine::EMULATOR_ACCOUNT_ID
    )
}

/// Whether `value` has the form of a `BusinessPlanId`.
pub fn is_business_plan_id(value: &str) -> bool {
    super::has_id_shape(value, PLAN_ID_PREFIX)
}

/// Whether `value` has the form of a `BusinessPlanItemId`.
pub fn is_business_plan_item_id(value: &str) -> bool {
    super::has_id_shape(value, PLAN_ITEM_ID_PREFIX)
}

/// The plan id a `BusinessPlanIdentifier` names, or `None` when the identifier names
/// no plan this service could have minted.
///
/// The member's pattern admits either the id itself or the plan's ARN, whose last
/// segment is that id.
pub fn business_plan_id_from_identifier(identifier: &str) -> Option<String> {
    let candidate = if identifier.starts_with("arn:") {
        identifier.split('/').next_back()?
    } else {
        identifier
    };
    is_business_plan_id(candidate).then(|| candidate.to_string())
}

/// The UTC calendar year of `at`, read from the ISO 8601 rendering every `DateTime`
/// member of this service carries on the wire, so the year a plan's `EndedAt` falls in
/// is the year the response reports.
pub fn utc_year(at: SystemTime) -> Option<i32> {
    let rendered = DateTime::from(at)
        .fmt(::aws_smithy_types::date_time::Format::DateTime)
        .ok()?;
    rendered.get(..4)?.parse().ok()
}

/// Encode a list's resume key as an opaque `NextToken`.
///
/// Hex of the key behind the same version prefix every cursor of this service carries,
/// so a caller has no structure to read into the token and nothing to build one from.
pub fn encode_cursor(key: &str) -> String {
    format!("{PAGE_TOKEN_PREFIX}{}", ::hex::encode(key))
}

/// The resume key a `NextToken` carries, or `None` when the token is not one this
/// service minted.
pub fn decode_cursor(token: &str) -> Option<String> {
    let body = token.strip_prefix(PAGE_TOKEN_PREFIX)?;
    String::from_utf8(::hex::decode(body).ok()?).ok()
}

/// One page of an already-ordered list, and the token the next page resumes at.
///
/// `key_of` names each entry uniquely within the list, which is what a cursor carries.
/// Answers `None` when `token` is not a cursor this service minted or names an entry
/// the list no longer holds — the caller refuses that with a `ValidationException`,
/// since a `NextToken` only ever travels back unchanged.
pub fn page<T>(
    ordered: Vec<T>,
    key_of: impl Fn(&T) -> String,
    token: Option<&str>,
    max_results: Option<i32>,
) -> Option<(Vec<T>, Option<String>)> {
    let size = max_results.map_or(DEFAULT_BUSINESS_PLAN_PAGE_SIZE, |value| {
        (value.max(1) as usize).min(MAX_PAGE_SIZE)
    });
    let start = match token {
        None => 0,
        Some(token) => {
            let key = decode_cursor(token)?;
            ordered.iter().position(|entry| key_of(entry) == key)?
        }
    };
    let mut ordered = ordered;
    let mut tail = ordered.split_off(start);
    let next = (tail.len() > size).then(|| encode_cursor(&key_of(&tail[size])));
    tail.truncate(size);
    Some((tail, next))
}

/// The modelled refusal of one member's value: the counted envelope every field-level
/// refusal of this service carries, then the member, why, and the code.
pub fn invalid_field(
    name: &str,
    field_message: impl Into<String>,
    code: &str,
) -> ValidationException {
    ValidationException {
        message: "1 validation error detected.".to_string(),
        reason: super::REASON_REQUEST_VALIDATION_FAILED.to_string(),
        error_details: Some(vec![ValidationError::FieldValidationError(
            FieldValidationError {
                name: name.to_string(),
                message: field_message.into(),
                code: code.to_string(),
            },
        )]),
    }
}

/// The modelled refusal of a request that is well formed but asks for something this
/// service's rules do not allow.
pub fn failed_business_rule(message: impl Into<String>, code: &str) -> ValidationException {
    let message = message.into();
    ValidationException {
        message: message.clone(),
        reason: REASON_BUSINESS_VALIDATION_FAILED.to_string(),
        error_details: Some(vec![ValidationError::BusinessValidationError(
            BusinessValidationError {
                message,
                code: code.to_string(),
            },
        )]),
    }
}

/// The message a list refuses an unusable `NextToken` with.
pub const INVALID_NEXT_TOKEN: &str = "The NextToken is not a token this operation issued.";

impl ComAmazonawsPartnercentralaccountPartnercentralaccountState {
    /// Mint a `BusinessPlanId` matching `^bp-[A-Za-z0-9]{13}$`.
    ///
    /// The body is the mint counter in base 62, so ids are unique within this emulator
    /// and ascend in creation order.
    pub fn mint_business_plan_id(&mut self) -> String {
        self.next_business_plan_seq = self.next_business_plan_seq.wrapping_add(1);
        format!(
            "{PLAN_ID_PREFIX}{}",
            super::base62_body(self.next_business_plan_seq)
        )
    }

    /// Mint a `BusinessPlanItemId` matching `^bpitem-[A-Za-z0-9]{13}$`.
    pub fn mint_business_plan_item_id(&mut self) -> String {
        self.next_business_plan_item_seq = self.next_business_plan_item_seq.wrapping_add(1);
        format!(
            "{PLAN_ITEM_ID_PREFIX}{}",
            super::base62_body(self.next_business_plan_item_seq)
        )
    }

    /// Mint a task id matching `^bptask-[A-Za-z0-9]{13}$`.
    pub fn mint_business_plan_task_id(&mut self) -> String {
        self.next_business_plan_task_seq = self.next_business_plan_task_seq.wrapping_add(1);
        format!(
            "{PLAN_TASK_ID_PREFIX}{}",
            super::base62_body(self.next_business_plan_task_seq)
        )
    }

    /// Mint a `BusinessPlanHistoryEntryId` matching `^bphistory-[a-z0-9]{13}$`.
    ///
    /// Base 36 over [`HISTORY_ID_ALPHABET`], most significant first, so entry ids
    /// ascend with the mint counter and that id's lower-case-only pattern holds.
    pub fn mint_business_plan_history_entry_id(&mut self) -> String {
        self.next_business_plan_history_seq = self.next_business_plan_history_seq.wrapping_add(1);
        let mut body = [b'0'; ID_BODY_LEN];
        let mut remaining = self.next_business_plan_history_seq;
        let mut index = ID_BODY_LEN;
        while index > 0 {
            index -= 1;
            body[index] = HISTORY_ID_ALPHABET[(remaining % 36) as usize];
            remaining /= 36;
        }
        format!(
            "{HISTORY_ENTRY_ID_PREFIX}{}",
            String::from_utf8(body.to_vec()).expect("the history id alphabet is ASCII")
        )
    }

    /// The stored plan a `(catalog, BusinessPlanIdentifier)` pair names.
    ///
    /// An identifier given as an ARN has to be the plan's own ARN, so an ARN that
    /// names another catalog's plan resolves to nothing rather than to the plan whose
    /// id it happens to end with.
    pub fn business_plan(&self, catalog: &str, identifier: &str) -> Option<&BusinessPlanRecord> {
        let id = business_plan_id_from_identifier(identifier)?;
        let record = self.business_plans.get(&(catalog.to_string(), id))?;
        (!identifier.starts_with("arn:") || identifier == record.arn).then_some(record)
    }

    /// The stored plan a `(catalog, BusinessPlanIdentifier)` pair names, for update.
    pub fn business_plan_mut(
        &mut self,
        catalog: &str,
        identifier: &str,
    ) -> Option<&mut BusinessPlanRecord> {
        let id = business_plan_id_from_identifier(identifier)?;
        let record = self.business_plans.get_mut(&(catalog.to_string(), id))?;
        (!identifier.starts_with("arn:") || identifier == record.arn).then_some(record)
    }

    /// Every stored item of one plan, in minting order.
    pub fn business_plan_items_of<'a>(
        &'a self,
        catalog: &'a str,
        plan_id: &'a str,
    ) -> impl Iterator<Item = &'a BusinessPlanItemRecord> + 'a {
        self.business_plan_items
            .iter()
            .filter(move |((item_catalog, item_plan, _), _)| {
                item_catalog == catalog && item_plan == plan_id
            })
            .map(|(_, record)| record)
    }

    /// How many plans of `catalog` end in the calendar year `year`, which is the count
    /// the per-year quota is measured against.
    pub fn business_plans_in_year(&self, catalog: &str, year: i32) -> usize {
        self.business_plans
            .iter()
            .filter(|((plan_catalog, _), record)| {
                plan_catalog == catalog && utc_year(record.ended_at) == Some(year)
            })
            .count()
    }

    /// Record one change to a plan or to one of its items, within the bound
    /// [`MAX_HISTORY_ENTRIES_PER_PLAN`] sets.
    ///
    /// A change with no attributes is not recorded: `BusinessPlanHistoryEntry$Changes`
    /// is `@length(min: 1)`, and an update that changed nothing changed nothing.
    #[allow(clippy::too_many_arguments)]
    pub fn record_business_plan_change(
        &mut self,
        plan: &BusinessPlanRecord,
        scope: &str,
        action: &str,
        plan_item_id: Option<String>,
        item_type: Option<String>,
        changed_by: &str,
        changed_at: SystemTime,
        changes: Vec<BusinessPlanHistoryAttributeChange>,
    ) {
        if changes.is_empty() {
            return;
        }
        let id = self.mint_business_plan_history_entry_id();
        self.business_plan_history.insert(
            (plan.catalog.clone(), plan.id.clone(), id.clone()),
            BusinessPlanHistoryRecord {
                catalog: plan.catalog.clone(),
                id,
                scope: scope.to_string(),
                action: action.to_string(),
                plan_id: plan.id.clone(),
                plan_arn: plan.arn.clone(),
                plan_item_id,
                item_type,
                changed_by: changed_by.to_string(),
                changed_at,
                changes,
            },
        );
        self.trim_business_plan_history(&plan.catalog, &plan.id);
    }

    /// Drop the oldest entries of one plan's history past
    /// [`MAX_HISTORY_ENTRIES_PER_PLAN`].
    fn trim_business_plan_history(&mut self, catalog: &str, plan_id: &str) {
        let keys: Vec<(String, String, String)> = self
            .business_plan_history
            .keys()
            .filter(|(entry_catalog, entry_plan, _)| {
                entry_catalog == catalog && entry_plan == plan_id
            })
            .cloned()
            .collect();
        let excess = keys.len().saturating_sub(MAX_HISTORY_ENTRIES_PER_PLAN);
        for key in keys.into_iter().take(excess) {
            self.business_plan_history.remove(&key);
        }
    }

    /// Apply every business-plan transition the CLOCK has already made due.
    ///
    /// Two, both owed whether or not anyone called: the review of a submitted plan
    /// falls due [`SUBMISSION_REVIEW_SPAN`] after the submission, which approves the
    /// plan (the task reaches `SUCCEEDED` and the plan `ACTIVE`, a change AWS made);
    /// and a plan whose end date passes while it is `ACTIVE` is `COMPLETED` from that
    /// instant, which is exactly what `BusinessPlanStatus` documents. In both the
    /// record's `UpdatedAt` moves to the instant the change fell due, not to now,
    /// because that is when the plan changed.
    pub fn materialise_business_plan_transitions(&mut self, now: SystemTime) {
        let approvals: Vec<(String, String, String, SystemTime)> = self
            .business_plan_submission_tasks
            .values()
            .filter(|task| task.status == TASK_IN_PROGRESS && now >= task.review_due_at)
            .map(|task| {
                (
                    task.catalog.clone(),
                    task.plan_id.clone(),
                    task.id.clone(),
                    task.review_due_at,
                )
            })
            .collect();
        for (catalog, plan_id, task_id, due_at) in approvals {
            if let Some(task) = self
                .business_plan_submission_tasks
                .get_mut(&(catalog.clone(), plan_id.clone(), task_id))
            {
                task.status = TASK_SUCCEEDED.to_string();
                task.ended_at = Some(due_at);
                task.error_details.clear();
            }
            let Some(plan) = self.business_plans.get_mut(&(catalog, plan_id)) else {
                continue;
            };
            if plan.status != PLAN_IN_REVIEW {
                continue;
            }
            let previous = plan.status.clone();
            plan.status = PLAN_ACTIVE.to_string();
            plan.updated_at = due_at;
            let plan = plan.clone();
            self.record_business_plan_change(
                &plan,
                HISTORY_SCOPE_PLAN,
                HISTORY_UPDATE,
                None,
                None,
                HISTORY_ACTOR_AWS,
                due_at,
                vec![super::text_change(
                    "Status",
                    Some(&previous),
                    Some(PLAN_ACTIVE),
                )],
            );
        }

        let completions: Vec<(String, String)> = self
            .business_plans
            .values()
            .filter(|plan| plan.status == PLAN_ACTIVE && now >= plan.ended_at)
            .map(|plan| (plan.catalog.clone(), plan.id.clone()))
            .collect();
        for key in completions {
            let Some(plan) = self.business_plans.get_mut(&key) else {
                continue;
            };
            let previous = plan.status.clone();
            let ended_at = plan.ended_at;
            plan.status = PLAN_COMPLETED.to_string();
            plan.updated_at = ended_at;
            let plan = plan.clone();
            self.record_business_plan_change(
                &plan,
                HISTORY_SCOPE_PLAN,
                HISTORY_UPDATE,
                None,
                None,
                HISTORY_ACTOR_AWS,
                ended_at,
                vec![super::text_change(
                    "Status",
                    Some(&previous),
                    Some(PLAN_COMPLETED),
                )],
            );
        }
    }

    /// Record one submission task of a plan, within the bound
    /// [`MAX_SUBMISSION_TASKS_PER_PLAN`] sets.
    pub fn record_business_plan_submission_task(
        &mut self,
        record: BusinessPlanSubmissionTaskRecord,
    ) {
        let (catalog, plan_id) = (record.catalog.clone(), record.plan_id.clone());
        self.business_plan_submission_tasks.insert(
            (catalog.clone(), plan_id.clone(), record.id.clone()),
            record,
        );
        self.trim_business_plan_submission_tasks(&catalog, &plan_id);
    }

    /// Drop the oldest FINISHED submission tasks of one plan past
    /// [`MAX_SUBMISSION_TASKS_PER_PLAN`].
    ///
    /// A task still `IN_PROGRESS` is kept whatever its age: it is the open task the
    /// submission operations read, and dropping it would lose the plan's current state
    /// rather than its history.
    fn trim_business_plan_submission_tasks(&mut self, catalog: &str, plan_id: &str) {
        let mut of_plan: Vec<(SystemTime, String, (String, String, String))> = self
            .business_plan_submission_tasks
            .iter()
            .filter(|((task_catalog, task_plan, _), _)| {
                task_catalog == catalog && task_plan == plan_id
            })
            .map(|(key, task)| (task.started_at, task.status.clone(), key.clone()))
            .collect();
        // Oldest first, so what is dropped is the task that has been finished longest.
        of_plan.sort();
        let mut held = of_plan.len();
        for (_, status, key) in of_plan {
            if held <= MAX_SUBMISSION_TASKS_PER_PLAN {
                break;
            }
            if status == TASK_IN_PROGRESS {
                continue;
            }
            self.business_plan_submission_tasks.remove(&key);
            held -= 1;
        }
    }

    /// Whether this emulator can hold business plan state for `catalog`: either it already
    /// does, or it has room for another catalog within [`MAX_BUSINESS_PLAN_CATALOGS`].
    pub fn business_plan_catalog_has_room(&self, catalog: &str) -> bool {
        let held: BTreeSet<&str> = self
            .business_plans
            .keys()
            .map(|(plan_catalog, _)| plan_catalog.as_str())
            .chain(
                self.business_plan_settings
                    .keys()
                    .map(::std::string::String::as_str),
            )
            .collect();
        held.contains(catalog) || held.len() < MAX_BUSINESS_PLAN_CATALOGS
    }

    /// The message a call refuses a catalog this emulator has no room for with.
    pub fn no_room_for_catalog(catalog: &str) -> String {
        format!(
            "This account already holds business plan state in {MAX_BUSINESS_PLAN_CATALOGS} \
             catalogs, the most this service stores, and catalog {catalog} is not one of them."
        )
    }

    /// Why an item of `item_type` cannot carry `parent_item_id` in this plan, or `None`
    /// when it can.
    ///
    /// `BusinessPlanItemSummary$ParentItemId` is "for an activity, the ID of the
    /// initiative that contains it. The response doesn't include this field for other
    /// item types": only an activity has a parent, and only an initiative of the same
    /// plan can be one.
    pub fn parent_item_violation(
        &self,
        catalog: &str,
        plan_id: &str,
        item_type: &str,
        parent_item_id: Option<&str>,
    ) -> Option<String> {
        let parent_item_id = parent_item_id?;
        if item_type != ITEM_TYPE_ACTIVITY {
            return Some(format!(
                "Only an item of type {ITEM_TYPE_ACTIVITY} has a ParentItemId; this item is of \
                 type {item_type}."
            ));
        }
        match self.business_plan_items.get(&(
            catalog.to_string(),
            plan_id.to_string(),
            parent_item_id.to_string(),
        )) {
            None => Some(format!(
                "ParentItemId {parent_item_id} is not an item of business plan {plan_id}."
            )),
            Some(parent) if parent.item_type != ITEM_TYPE_INITIATIVE => Some(format!(
                "ParentItemId {parent_item_id} is of type {}; an activity's parent is an item of \
                 type {ITEM_TYPE_INITIATIVE}.",
                parent.item_type
            )),
            Some(_) => None,
        }
    }

    /// Why an item cannot contribute to `contributes_to`, or `None` when it can.
    ///
    /// `ListBusinessPlanItems` describes `ContributionByItemId` as listing "the goals
    /// and key performance indicators (KPIs) that an item contributes to", so a
    /// contribution target is a measured item of the same plan, and no item contributes
    /// to itself.
    pub fn contribution_violation(
        &self,
        catalog: &str,
        plan_id: &str,
        item_id: Option<&str>,
        contributes_to: &[String],
    ) -> Option<String> {
        for target_id in contributes_to {
            if Some(target_id.as_str()) == item_id {
                return Some(format!(
                    "ContributesToItemIds names item {target_id} itself; an item cannot \
                     contribute to itself."
                ));
            }
            let target = self.business_plan_items.get(&(
                catalog.to_string(),
                plan_id.to_string(),
                target_id.clone(),
            ));
            match target {
                None => {
                    return Some(format!(
                        "ContributesToItemIds names {target_id}, which is not an item of business \
                         plan {plan_id}."
                    ))
                }
                Some(target) if !target.is_measured() => {
                    return Some(format!(
                        "ContributesToItemIds names {target_id}, which is of type {}; an item \
                         contributes to an item whose progress is measured against a target.",
                        target.item_type
                    ))
                }
                Some(_) => {}
            }
        }
        None
    }

    /// The settings of one catalog, or the default every catalog carries until
    /// `PutBusinessPlanSettings` changes it.
    pub fn business_plan_settings(&self, catalog: &str) -> (String, Option<SystemTime>) {
        self.business_plan_settings
            .get(catalog)
            .map_or((ENGAGEMENT_DISABLED.to_string(), None), |record| {
                (record.allow_aws_engagement.clone(), Some(record.updated_at))
            })
    }

    /// The not-found refusal message of a plan lookup that resolved to nothing.
    pub fn business_plan_not_found(catalog: &str, identifier: &str) -> String {
        not_found_message(RESOURCE_BUSINESS_PLAN, catalog, identifier)
    }
}
