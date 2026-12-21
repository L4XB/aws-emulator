// SPDX-License-Identifier: CC0-1.0

//! The CUSTOM test templates of an account: the records `CreateTestTemplate` writes, the
//! versions `CreateTestTemplateVersion` appends to one, and the projections every reader of
//! a template answers from.
//!
//! A custom test template "defines the fault actions to run, the order to run them in, the
//! test boundary, and the evaluation criteria" (the modelled `CreateTestTemplate`
//! documentation), so what varies between its VERSIONS — the actions and the evaluation
//! criteria — is stored per version ([`TestTemplateVersionRecord`]) and what belongs to the
//! template as a whole — its name, description, boundary, tags and organization sharing —
//! is stored once on the template ([`TestTemplateRecord`]). `UpdateTestTemplate` writes the
//! second kind and creates no version; `CreateTestTemplateVersion` writes the first and
//! appends one, which is why a test pinned to an earlier version keeps running that
//! version's actions.
//!
//! Beside the records live the readings every writer of one makes first:
//!
//! * [`action_rejection`] answers the refusal for an action list that no run could carry out
//!   — two actions under one name, an order naming an action the template does not declare,
//!   or an order that loops;
//! * [`name_rejection`] and [`description_rejection`] answer the refusals the documented
//!   rules for those two members state;
//! * [`fis_action_resource_type`] resolves the resource type an action targets from the
//!   AWS Fault Injection Service action it names, which is what makes the `@required`
//!   `TestAction$resourceType` a fact about the action rather than a value the caller sent;
//! * [`TestTemplateVersionRecord::max_duration_in_minutes`] derives "the maximum duration of
//!   a test run ... the duration of the longest chain of actions in the template".
//!
//! The AWS-RECOMMENDED templates are a service-owned catalog instead
//! ([`super::TEST_TEMPLATE_CATALOG`]), so nothing here can create, change or delete one;
//! what the two kinds SHARE — the state a template requires of the service it is configured
//! on, and the projection of one as the modelled `TestTemplate` — lives in
//! [`super::test_templates`].

use std::collections::{BTreeMap, BTreeSet};
use std::time::SystemTime;

use crate::ops::types::{
    ResourceNotFoundException, TestAction, TestTemplate, TestTemplateActionInput,
    TestTemplateSummary, TestTemplateVersionSummary, ValidationException,
};

use super::{
    tag_map_view, to_date_time, ComAmazonawsResiliencehubv2NgrhservicecoreState, TEST_TEMPLATE_RESOURCE,
    TEST_TEMPLATE_RESOURCE_TYPE,
};

/// How many custom test templates one account's store will hold.
///
/// DOCUMENTED: "Each account has a quota of 100 test templates. If you exceed this quota,
/// the operation fails with a `ServiceQuotaExceededException`" (the modelled
/// `CreateTestTemplate` documentation), which is also what bounds this store so a caller
/// repeating the create cannot grow the process's memory without limit.
pub const MAX_TEST_TEMPLATES: usize = 100;

/// How many versions one custom test template will hold.
///
/// CHOSEN, not documented: the model publishes no version quota, so a template is bounded by
/// the same number of versions as the account is of templates — a ceiling a caller repeating
/// `CreateTestTemplateVersion` cannot grow the store past. That operation models no quota
/// error, so a request at the ceiling is refused with the `ValidationException` it does
/// model.
pub const MAX_TEST_TEMPLATE_VERSIONS: usize = 100;

/// The longest test run a template may describe, in minutes.
///
/// DOCUMENTED: "The maximum duration of a test run is the duration of the longest chain of
/// actions in the template, up to 720 minutes" (the modelled `CreateTestTemplate`
/// documentation) — so it is the ceiling on the value a template reports rather than a span
/// this emulator chose.
pub const MAX_TEST_RUN_DURATION_MINUTES: i32 = 720;

/// The first version of a template: "The new template starts at version 1."
pub const FIRST_TEST_TEMPLATE_VERSION: u32 = 1;

/// `TestTemplateSource`'s value for a template AWS publishes — "a recommended test template
/// owned by AWS" — and the one for a custom template of the reading account, "including one
/// that you share with your organization". The third value, `CROSS_ACCOUNT`, is for a
/// template another account shares with this one, which nothing in this store holds.
pub const TEST_TEMPLATE_SOURCE_AWS: &str = "AWS";
/// See [`TEST_TEMPLATE_SOURCE_AWS`].
pub const TEST_TEMPLATE_SOURCE_SELF: &str = "SELF";

/// `TestTemplateTestBoundary`'s modelled values: "AVAILABILITY_ZONE — the actions affect a
/// single Availability Zone", "REGION — the actions affect a single AWS Region",
/// "MULTI_REGION — the actions affect more than one AWS Region".
pub const TEST_BOUNDARY_AVAILABILITY_ZONE: &str = "AVAILABILITY_ZONE";
/// See [`TEST_BOUNDARY_AVAILABILITY_ZONE`].
pub const TEST_BOUNDARY_REGION: &str = "REGION";
/// See [`TEST_BOUNDARY_AVAILABILITY_ZONE`].
pub const TEST_BOUNDARY_MULTI_REGION: &str = "MULTI_REGION";

/// `TestTemplateEvaluationCriteria`'s modelled values: "RTO — the service must recover
/// within its recovery time objective (RTO)", "SUSTAINED_HEALTH — the service must stay
/// healthy for the whole test run".
pub const EVALUATION_CRITERIA_RTO: &str = "RTO";
/// See [`EVALUATION_CRITERIA_RTO`].
pub const EVALUATION_CRITERIA_SUSTAINED_HEALTH: &str = "SUSTAINED_HEALTH";

/// The prefix a test template's name may not start with: "Doesn't start with `aws`, in any
/// combination of uppercase and lowercase letters" (the modelled `CreateTestTemplate$name`
/// documentation) — the prefix the templates AWS itself publishes carry.
const RESERVED_NAME_PREFIX: &str = "aws";

/// `ValidationExceptionReason`'s value for a member whose value is not one the service
/// accepts — one of the modelled `VALIDATION_EXCEPTION_REASON_VALUES`.
const INVALID_FIELD_VALUE: &str = "INVALID_FIELD_VALUE";

/// The key an FIS action carries its span under.
///
/// SOURCE: the AWS Fault Injection Service action reference — every built-in action that
/// runs for a span takes that span as its `duration` parameter, in the ISO 8601 duration
/// form (`PT5M`), and the wait action takes nothing else. It is what the maximum duration of
/// a test run is derived from (see
/// [`TestTemplateVersionRecord::max_duration_in_minutes`]).
const ACTION_DURATION_PARAMETER: &str = "duration";

/// One fault action of a custom test template, exactly as the request declared it.
///
/// `actionName`, `parameters` and `startAfter` are the caller's — they are what the template
/// configures about the action — while the resource type the action TARGETS is a fact about
/// the FIS action the `actionId` names ([`fis_action_resource_type`]), so it is resolved
/// rather than stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestTemplateActionRecord {
    /// `TestTemplateActionInput$actionName` — "A name for the action that is unique within
    /// the test template", which other actions refer to it by in `startAfter`.
    pub action_name: String,
    /// `TestTemplateActionInput$actionId` — "The identifier of the AWS Fault Injection
    /// Service (FIS) action to run".
    pub action_id: String,
    /// `TestTemplateActionInput$parameters` — "The parameters of the FIS action, as
    /// key-value pairs". Held ordered so a read answers the same way every time.
    pub parameters: BTreeMap<String, String>,
    /// `TestTemplateActionInput$startAfter` — "The names of the actions in the same test
    /// template that must finish before this action starts". Held in the order the request
    /// stated them, which is the order it reads back in.
    pub start_after: Vec<String>,
}

impl TestTemplateActionRecord {
    /// The action a request declared, as this store holds it.
    pub fn from_input(input: &TestTemplateActionInput) -> Self {
        Self {
            action_name: input.action_name.clone(),
            action_id: input.action_id.clone(),
            parameters: input
                .parameters
                .clone()
                .unwrap_or_default()
                .into_iter()
                .collect(),
            start_after: input.start_after.clone().unwrap_or_default(),
        }
    }

    /// This action as the modelled `TestAction` a template and the tests created from it
    /// both report.
    ///
    /// `description` is left ABSENT: a custom template's action is declared by its caller,
    /// which states no description for it, so there is none to report. `resourceType` is
    /// `@required` and is the resource type the named FIS action targets, resolved from the
    /// action catalog ([`fis_action_resource_type`]) — a create whose action names no
    /// catalogued FIS action is refused ([`action_rejection`]), so a stored action always
    /// resolves one.
    pub fn to_action(&self) -> TestAction {
        TestAction {
            action_id: self.action_id.clone(),
            description: None,
            resource_type: fis_action_resource_type(&self.action_id)
                .unwrap_or_default()
                .to_string(),
            action_name: Some(self.action_name.clone()),
            parameters: Some(
                self.parameters
                    .iter()
                    .map(|(key, value)| (key.clone(), value.clone()))
                    .collect(),
            ),
            start_after: Some(self.start_after.clone()),
        }
    }

    /// How long this action runs for, in whole minutes.
    ///
    /// Read from the action's own `duration` parameter ([`ACTION_DURATION_PARAMETER`]) as the
    /// ISO 8601 duration FIS takes it in, through the one reading of that grammar this
    /// project shares. An action that states no duration, or one whose value names no span,
    /// adds nothing to the chain it sits in rather than a span nobody asked for. A span of
    /// part of a minute counts as a whole one: the reported duration is the time a run may
    /// take, which is never less than the actions it runs.
    fn duration_in_minutes(&self) -> i32 {
        let Some(span) = self
            .parameters
            .get(ACTION_DURATION_PARAMETER)
            .and_then(|value| ::service_common::iso8601_span::iso8601_span(value))
        else {
            return 0;
        };
        let minutes = span.as_secs().div_ceil(60);
        i32::try_from(minutes).unwrap_or(i32::MAX)
    }
}

/// One version of a custom test template: what `CreateTestTemplateVersion` can change.
#[derive(Debug, Clone)]
pub struct TestTemplateVersionRecord {
    /// `TestTemplate$version` — the version number, counted from
    /// [`FIRST_TEST_TEMPLATE_VERSION`].
    pub version: u32,
    /// `TestTemplate$evaluationCriteria` — "How AWS Resilience Hub evaluates the runs of
    /// tests that you create from this test template."
    pub evaluation_criteria: String,
    /// `TestTemplate$actions` — "The fault actions the test template runs", in the order the
    /// request declared them.
    pub actions: Vec<TestTemplateActionRecord>,
    /// `TestTemplate$versionDescription` — "The description of the changes in this version",
    /// absent when the version was created without one.
    pub version_description: Option<String>,
    /// When this version was created. Reported as `versionCreatedAt` for every version after
    /// the first, which reports the template's own `createdAt` instead.
    pub created_at: SystemTime,
}

impl TestTemplateVersionRecord {
    /// The maximum duration of a test run of this version, in minutes.
    ///
    /// DOCUMENTED: "You don't specify a test duration. The maximum duration of a test run is
    /// the duration of the longest chain of actions in the template, up to 720 minutes" — so
    /// it is the longest path through the order the actions declare (each action starts once
    /// the actions it names in `startAfter` have finished), summing each action's own span,
    /// and never more than [`MAX_TEST_RUN_DURATION_MINUTES`].
    ///
    /// The order cannot loop — [`action_rejection`] refuses one that does before a version
    /// is stored — so the walk below terminates; a name that resolves to no action
    /// contributes nothing, for the same reason.
    pub fn max_duration_in_minutes(&self) -> i32 {
        let mut longest: BTreeMap<&str, i32> = BTreeMap::new();
        // Resolved by walking the actions until every chain has a length, rather than
        // assuming the declared order is a topological one: an action may name a successor
        // declared before it.
        for _ in 0..self.actions.len() {
            for action in &self.actions {
                let before = action
                    .start_after
                    .iter()
                    .filter_map(|name| longest.get(name.as_str()).copied())
                    .max()
                    .unwrap_or(0);
                let chain = before.saturating_add(action.duration_in_minutes());
                let entry = longest.entry(action.action_name.as_str()).or_insert(chain);
                *entry = (*entry).max(chain);
            }
        }
        longest
            .values()
            .copied()
            .max()
            .unwrap_or(0)
            .min(MAX_TEST_RUN_DURATION_MINUTES)
    }
}

/// One custom test template of an account, and the sole source of every `TestTemplate` body
/// this crate returns for one.
#[derive(Debug, Clone)]
pub struct TestTemplateRecord {
    /// The minted ARN; also this record's key in
    /// [`ComAmazonawsResiliencehubv2NgrhservicecoreState::test_templates`].
    pub test_template_arn: String,
    /// `TestTemplate$name`. "You can't change the name after you create the template", so
    /// nothing moves this.
    pub name: String,
    /// `TestTemplate$description` — `@required` on the create ("You must provide a
    /// description, and it can't be blank"), and what `UpdateTestTemplate` changes.
    pub description: String,
    /// `TestTemplate$testBoundary`. "You can't change the test boundary after you create the
    /// template", so nothing moves this either — which is why it is held on the template
    /// rather than on a version.
    pub test_boundary: String,
    /// Whether the owner shares the template with their organization — `UpdateTestTemplate`
    /// is what changes it. Not optional: sharing is either on or off, and a template created
    /// without the member has it off ("The default is false").
    pub sharing_enabled: bool,
    /// Stored ordered so a tag map reads back the same way every time.
    pub tags: BTreeMap<String, String>,
    pub created_at: SystemTime,
    /// "The date and time that the description or organization sharing of the test template
    /// was last updated" — moved by `UpdateTestTemplate` alone, so creating a version does
    /// not touch it.
    pub updated_at: SystemTime,
    /// Creation order, from the store's monotonic counter — the order a listing scans in,
    /// and the position a page token names.
    pub sequence: u64,
    /// Every version of this template, keyed by its version number. Non-empty: a template is
    /// created at [`FIRST_TEST_TEMPLATE_VERSION`] and no operation removes a version without
    /// removing the template. BOUNDED at [`MAX_TEST_TEMPLATE_VERSIONS`].
    pub versions: BTreeMap<u32, TestTemplateVersionRecord>,
    /// `clientToken` -> the version that token created, so a replayed
    /// `CreateTestTemplateVersion` `@idempotencyToken` answers the version the first call
    /// created instead of appending a second one. Held inside the template so deleting it
    /// takes the tokens that named its versions with it, and bounded by the same ceiling as
    /// the versions themselves.
    pub version_idempotency: BTreeMap<String, u32>,
}

impl TestTemplateRecord {
    /// The latest version of this template — the one every reader answers from when the
    /// request names no version, and the one a new version is derived from.
    pub fn latest(&self) -> Option<&TestTemplateVersionRecord> {
        self.versions.values().next_back()
    }

    /// The number of the latest version.
    pub fn latest_version(&self) -> u32 {
        self.latest()
            .map_or(FIRST_TEST_TEMPLATE_VERSION, |version| version.version)
    }

    /// This template at `version`, or at its latest version when `version` is `None`
    /// ("If you don't specify a version, the operation returns the latest version").
    /// `None` when the template has no such version.
    pub fn at_version(&self, version: Option<u32>) -> Option<&TestTemplateVersionRecord> {
        match version {
            None => self.latest(),
            Some(version) => self.versions.get(&version),
        }
    }

    /// This template at `version` as the modelled `TestTemplate` every reader of one
    /// reports.
    ///
    /// `parameters` is ABSENT: "the parameters the test template accepts" are declared by
    /// the AWS-recommended templates, while a custom template's actions carry the values
    /// they run with, so a custom template accepts none and a test created from one is
    /// configured with none.
    ///
    /// `organizationId` is absent for the reason every other resource in this store leaves
    /// it absent: nothing here resolves an organization, so there is none to name.
    pub fn to_test_template(&self, version: &TestTemplateVersionRecord) -> TestTemplate {
        TestTemplate {
            test_template_arn: self.test_template_arn.clone(),
            name: self.name.clone(),
            test_boundary: Some(self.test_boundary.clone()),
            evaluation_criteria: Some(version.evaluation_criteria.clone()),
            description: Some(self.description.clone()),
            version_description: version.version_description.clone(),
            parameters: None,
            actions: Some(version.actions.iter().map(|a| a.to_action()).collect()),
            max_duration_in_minutes: Some(version.max_duration_in_minutes()),
            version: Some(version.version.to_string()),
            created_at: Some(to_date_time(self.created_at)),
            updated_at: Some(to_date_time(self.updated_at)),
            // "Absent for version 1. For version 1, see `createdAt`."
            version_created_at: (version.version != FIRST_TEST_TEMPLATE_VERSION)
                .then(|| to_date_time(version.created_at)),
            tags: tag_map_view(&self.tags),
            sharing_enabled: Some(self.sharing_enabled),
            organization_id: None,
        }
    }

    /// This template as the modelled `TestTemplateSummary` `ListTestTemplates` enumerates.
    ///
    /// `source` is `SELF`: the template is a custom one in the reading account, which is what
    /// that value names.
    pub fn to_summary(&self) -> TestTemplateSummary {
        TestTemplateSummary {
            test_template_arn: self.test_template_arn.clone(),
            name: self.name.clone(),
            description: self.description.clone(),
            test_boundary: Some(self.test_boundary.clone()),
            latest_version: Some(self.latest_version().to_string()),
            source: Some(TEST_TEMPLATE_SOURCE_SELF.to_string()),
            created_at: Some(to_date_time(self.created_at)),
            sharing_enabled: Some(self.sharing_enabled),
            organization_id: None,
        }
    }

    /// One version of this template as the modelled `TestTemplateVersionSummary`
    /// `ListTestTemplateVersions` enumerates — the same stored values the full projection
    /// reads, narrowed to the summary's members.
    pub fn to_version_summary(
        &self,
        version: &TestTemplateVersionRecord,
    ) -> TestTemplateVersionSummary {
        TestTemplateVersionSummary {
            test_template_arn: self.test_template_arn.clone(),
            name: self.name.clone(),
            description: Some(self.description.clone()),
            version_description: version.version_description.clone(),
            version_created_at: (version.version != FIRST_TEST_TEMPLATE_VERSION)
                .then(|| to_date_time(version.created_at)),
            version: Some(version.version.to_string()),
        }
    }
}

/// The creation parameters one `CreateTestTemplate` call carried, as a `clientToken`
/// remembers them.
///
/// Everything the request says about the template to create, and nothing the service derives
/// (the ARN, the timestamps, the version number): two requests are the SAME create when
/// these compare equal, which is what decides whether a repeated token replays the first
/// call or is refused — the reading the policy and system sides of this store take of their
/// own token indexes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestTemplateCreateRequest {
    pub name: String,
    pub description: String,
    pub test_boundary: String,
    pub evaluation_criteria: String,
    pub actions: Vec<TestTemplateActionRecord>,
    pub tags: BTreeMap<String, String>,
    /// Compared as the request SET it, not as it was stored: a request that omits the flag
    /// asks for the service's default, which is not the same request as one that states a
    /// value.
    pub sharing_enabled: Option<bool>,
}

/// What a consumed `CreateTestTemplate` `clientToken` remembers: which template it created,
/// and the request it created it for.
#[derive(Debug, Clone)]
pub struct TestTemplateIdempotencyRecord {
    pub test_template_arn: String,
    pub request: TestTemplateCreateRequest,
}

/// One AWS Fault Injection Service action a test template may run, and the resource type it
/// targets.
///
/// SOURCE: the FIS actions reference — each row is a published FIS action id beside the
/// resource type that action's target holds, named the way this service names resource types
/// everywhere else (`ListResources`' own `resourceTypes` filter is "the CloudFormation
/// resource types"), which is the same rendering the AWS-recommended templates' own actions
/// carry (see [`super::TestActionSpec`]).
///
/// It is the catalog a custom template's actions are resolved against: `TestAction$resourceType`
/// is `@required` and names what the action acts on, so the service knows it from the action
/// rather than from the caller, and an `actionId` this catalog does not publish names no
/// action a run could carry out.
#[derive(Debug, Clone, Copy)]
pub struct FisActionSpec {
    /// The fully qualified FIS action id (`aws:<service>:<operation>`).
    pub id: &'static str,
    /// The resource type the action's target holds. The wait action targets no resource at
    /// all, which the FIS actions reference reports as [`NO_TARGET_RESOURCE_TYPE`].
    pub resource_type: &'static str,
}

/// What an action that targets no resource reports as its resource type, the word the FIS
/// actions reference prints for one: `TestAction$resourceType` is `@required`, so an action
/// with no target says so rather than naming a resource it does not touch.
pub const NO_TARGET_RESOURCE_TYPE: &str = "None";

/// The FIS actions a test template may run — see [`FisActionSpec`]. Kept sorted by id.
pub const FIS_ACTION_CATALOG: &[FisActionSpec] = &[
    FisActionSpec {
        id: "aws:arc:start-zonal-autoshift",
        // The action starts a zonal autoshift, which Application Recovery Controller runs on
        // the resources REGISTERED WITH IT for zonal shift: the target is that registration —
        // the ARC zonal-shift managed resource — rather than whichever resource kind happens
        // to stand behind one.
        resource_type: "AWS::ARC::ZonalShiftManagedResource",
    },
    FisActionSpec {
        id: "aws:az:power-interruption",
        resource_type: "AWS::EC2::Subnet",
    },
    FisActionSpec {
        id: "aws:cloudwatch:assert-alarm-state",
        resource_type: "AWS::CloudWatch::Alarm",
    },
    FisActionSpec {
        id: "aws:dynamodb:global-table-pause-replication",
        resource_type: "AWS::DynamoDB::GlobalTable",
    },
    FisActionSpec {
        id: "aws:ebs:pause-volume-io",
        resource_type: "AWS::EC2::Volume",
    },
    FisActionSpec {
        id: "aws:ebs:volume-io-latency",
        resource_type: "AWS::EC2::Volume",
    },
    FisActionSpec {
        id: "aws:ec2:api-insufficient-instance-capacity-error",
        // The API fault is injected into the calls a ROLE makes, so the action targets the
        // IAM roles whose EC2 API calls are answered with the error.
        resource_type: "AWS::IAM::Role",
    },
    FisActionSpec {
        id: "aws:ec2:asg-insufficient-instance-capacity-error",
        resource_type: "AWS::AutoScaling::AutoScalingGroup",
    },
    FisActionSpec {
        id: "aws:ec2:reboot-instances",
        resource_type: "AWS::EC2::Instance",
    },
    FisActionSpec {
        id: "aws:ec2:send-spot-instance-interruptions",
        resource_type: "AWS::EC2::Instance",
    },
    FisActionSpec {
        id: "aws:ec2:stop-instances",
        resource_type: "AWS::EC2::Instance",
    },
    FisActionSpec {
        id: "aws:ec2:terminate-instances",
        resource_type: "AWS::EC2::Instance",
    },
    FisActionSpec {
        id: "aws:ecs:drain-container-instances",
        resource_type: "AWS::ECS::Cluster",
    },
    FisActionSpec {
        id: "aws:ecs:stop-task",
        resource_type: "AWS::ECS::Task",
    },
    FisActionSpec {
        id: "aws:ecs:task-cpu-stress",
        resource_type: "AWS::ECS::Task",
    },
    FisActionSpec {
        id: "aws:ecs:task-network-blackhole-port",
        resource_type: "AWS::ECS::Task",
    },
    FisActionSpec {
        id: "aws:ecs:task-network-latency",
        resource_type: "AWS::ECS::Task",
    },
    FisActionSpec {
        id: "aws:ecs:task-network-packet-loss",
        resource_type: "AWS::ECS::Task",
    },
    FisActionSpec {
        id: "aws:eks:pod-cpu-stress",
        resource_type: "AWS::EKS::Pod",
    },
    FisActionSpec {
        id: "aws:eks:pod-delete",
        resource_type: "AWS::EKS::Pod",
    },
    FisActionSpec {
        id: "aws:eks:pod-network-blackhole-port",
        resource_type: "AWS::EKS::Pod",
    },
    FisActionSpec {
        id: "aws:eks:pod-network-latency",
        resource_type: "AWS::EKS::Pod",
    },
    FisActionSpec {
        id: "aws:eks:pod-network-packet-loss",
        resource_type: "AWS::EKS::Pod",
    },
    FisActionSpec {
        id: "aws:eks:terminate-nodegroup-instances",
        resource_type: "AWS::EKS::Nodegroup",
    },
    FisActionSpec {
        id: "aws:elasticache:replicationgroup-interrupt-az-power",
        resource_type: "AWS::ElastiCache::ReplicationGroup",
    },
    FisActionSpec {
        id: "aws:fis:wait",
        resource_type: NO_TARGET_RESOURCE_TYPE,
    },
    FisActionSpec {
        id: "aws:lambda:invocation-add-delay",
        resource_type: "AWS::Lambda::Function",
    },
    FisActionSpec {
        id: "aws:lambda:invocation-error",
        resource_type: "AWS::Lambda::Function",
    },
    FisActionSpec {
        id: "aws:memorydb:multi-region-cluster-pause-replication",
        resource_type: "AWS::MemoryDB::MultiRegionCluster",
    },
    FisActionSpec {
        id: "aws:network:disrupt-connectivity",
        resource_type: "AWS::EC2::Subnet",
    },
    FisActionSpec {
        id: "aws:network:disrupt-vpc-endpoint",
        resource_type: "AWS::EC2::VPCEndpoint",
    },
    FisActionSpec {
        id: "aws:network:route-table-disrupt-cross-region-connectivity",
        resource_type: "AWS::EC2::Subnet",
    },
    FisActionSpec {
        id: "aws:network:transit-gateway-disrupt-cross-region-connectivity",
        resource_type: "AWS::EC2::TransitGateway",
    },
    FisActionSpec {
        id: "aws:rds:failover-db-cluster",
        resource_type: "AWS::RDS::DBCluster",
    },
    FisActionSpec {
        id: "aws:rds:reboot-db-instances",
        resource_type: "AWS::RDS::DBInstance",
    },
    FisActionSpec {
        id: "aws:s3:bucket-pause-replication",
        resource_type: "AWS::S3::Bucket",
    },
    FisActionSpec {
        id: "aws:ssm:send-command",
        resource_type: "AWS::EC2::Instance",
    },
];

/// The resource type the FIS action `action_id` targets, or `None` when this service
/// publishes no such action.
pub fn fis_action_resource_type(action_id: &str) -> Option<&'static str> {
    FIS_ACTION_CATALOG
        .iter()
        .find(|action| action.id == action_id)
        .map(|action| action.resource_type)
}

/// The refusal MESSAGE for a template name that starts with the prefix AWS reserves.
///
/// Fixed text for this error class: the rule the name broke, which is what a caller fixes.
pub const RESERVED_NAME_MESSAGE: &str =
    "The test template name can't start with 'aws'. Choose a name that starts with another \
     letter or a number and try again.";

/// The refusal MESSAGE for a description that is blank: "You must provide a description, and
/// it can't be blank."
pub const BLANK_DESCRIPTION_MESSAGE: &str =
    "The description can't be blank. Provide a description and try again.";

/// The refusal a template NAME the service reserves is answered with, or `None` when the
/// name is one a caller may create a template under.
///
/// The name's length and character set are modelled, so the only rule left to the service is
/// the reserved prefix — read case-insensitively, because the rule is stated "in any
/// combination of uppercase and lowercase letters".
pub fn name_rejection(name: &str) -> Option<ValidationException> {
    let starts_reserved = name
        .get(..RESERVED_NAME_PREFIX.len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(RESERVED_NAME_PREFIX));
    starts_reserved.then(|| invalid_member("name", RESERVED_NAME_MESSAGE.to_string()))
}

/// The refusal a BLANK description is answered with, or `None` when the description states
/// something.
///
/// `EntityDescription` bounds the length and no more, so a description of spaces alone
/// passes the model and is refused here: the documented rule is that it can't be blank.
pub fn description_rejection(description: &str) -> Option<ValidationException> {
    description
        .trim()
        .is_empty()
        .then(|| invalid_member("description", BLANK_DESCRIPTION_MESSAGE.to_string()))
}

/// The refusal MESSAGE for two actions declared under one name. The name is its one variable
/// part.
pub fn duplicate_action_name_message(action_name: &str) -> String {
    format!(
        "The action name '{action_name}' is used more than once. Give each action in the test \
         template a unique name and try again."
    )
}

/// The refusal MESSAGE for a `startAfter` entry naming no action of the template.
pub fn unknown_start_after_message(action_name: &str) -> String {
    format!(
        "The action '{action_name}' named in startAfter isn't an action of this test template. \
         Name an action of the same test template and try again."
    )
}

/// The refusal MESSAGE for an action that names the same predecessor twice: "You can
/// specify up to 9 unique action names".
pub fn duplicate_start_after_message(action_name: &str) -> String {
    format!(
        "The action '{action_name}' is named more than once in startAfter. Name each action at \
         most once and try again."
    )
}

/// The refusal MESSAGE for an order that loops: "the actions can't form a loop".
pub const ACTION_LOOP_MESSAGE: &str =
    "The actions in the test template form a loop. Order the actions so that none of them \
     waits for itself and try again.";

/// The refusal MESSAGE for an `actionId` naming no FIS action this service runs.
pub fn unknown_action_id_message(action_id: &str) -> String {
    format!(
        "The action ID '{action_id}' isn't an AWS Fault Injection Service action. Specify a \
         valid FIS action ID and try again."
    )
}

/// The refusal an action list no test run could carry out is answered with, or `None` when
/// every action in it names an FIS action and the order they declare is one a run can follow.
///
/// Read in the order a caller can act on them: the identity of each action (the FIS action it
/// runs, and the name it is unique under), then the order they declare (each `startAfter`
/// entry naming an action of the same template, stated at most once), then whether that order
/// loops. The list's own length and each member's form are modelled, so none of that is
/// restated here.
pub fn action_rejection(actions: &[TestTemplateActionRecord]) -> Option<ValidationException> {
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for action in actions {
        if fis_action_resource_type(&action.action_id).is_none() {
            return Some(invalid_member(
                "actions",
                unknown_action_id_message(&action.action_id),
            ));
        }
        if !seen.insert(action.action_name.as_str()) {
            return Some(invalid_member(
                "actions",
                duplicate_action_name_message(&action.action_name),
            ));
        }
    }
    for action in actions {
        let mut named: BTreeSet<&str> = BTreeSet::new();
        for start_after in &action.start_after {
            if !seen.contains(start_after.as_str()) {
                return Some(invalid_member(
                    "actions",
                    unknown_start_after_message(start_after),
                ));
            }
            if !named.insert(start_after.as_str()) {
                return Some(invalid_member(
                    "actions",
                    duplicate_start_after_message(start_after),
                ));
            }
        }
    }
    loops(actions).then(|| invalid_member("actions", ACTION_LOOP_MESSAGE.to_string()))
}

/// Whether the order `actions` declare contains a cycle — an action that, directly or
/// through others, has to finish before itself.
///
/// Settled by removing actions whose predecessors have all been removed until none can be:
/// what is left is exactly the actions that take part in a cycle, so an order with no cycle
/// empties the set.
fn loops(actions: &[TestTemplateActionRecord]) -> bool {
    let mut pending: Vec<&TestTemplateActionRecord> = actions.iter().collect();
    let mut settled: BTreeSet<&str> = BTreeSet::new();
    loop {
        let ready: Vec<&TestTemplateActionRecord> = pending
            .iter()
            .copied()
            .filter(|action| {
                action
                    .start_after
                    .iter()
                    .all(|name| settled.contains(name.as_str()))
            })
            .collect();
        if ready.is_empty() {
            return !pending.is_empty();
        }
        for action in ready {
            settled.insert(action.action_name.as_str());
        }
        pending.retain(|action| !settled.contains(action.action_name.as_str()));
    }
}

/// A `ValidationException` naming the member whose value the service does not accept.
///
/// `reason` is the modelled classification of exactly that — a field whose VALUE is invalid
/// — and `fieldList` names the member the value arrived on, so a client can route the
/// refusal to the input it came from rather than parsing the sentence.
fn invalid_member(member: &str, message: String) -> ValidationException {
    ValidationException {
        message: message.clone(),
        reason: Some(INVALID_FIELD_VALUE.to_string()),
        field_list: Some(vec![crate::ops::types::ValidationExceptionField {
            name: member.to_string(),
            message,
        }]),
    }
}

/// The refusal MESSAGE for a `parameters` map offered to a CUSTOM template.
///
/// Fixed text for this error class: a custom template's actions carry the values they run
/// with, so the template accepts no parameters of its own and a configuration that states
/// any is configuring parameters no action of it would read.
pub const NO_PARAMETERS_ACCEPTED_MESSAGE: &str =
    "This test template accepts no parameters. Remove the parameters and try again.";

/// The refusal the parameter map a test configured from a CUSTOM template is answered with,
/// or `None` when the request states no parameter values at all.
pub fn custom_parameter_rejection(
    parameters: Option<&std::collections::HashMap<String, Vec<String>>>,
) -> Option<ValidationException> {
    let supplied = parameters?;
    (!supplied.is_empty())
        .then(|| invalid_member("parameters", NO_PARAMETERS_ACCEPTED_MESSAGE.to_string()))
}

/// The refusal MESSAGE for an attempt to re-pin a test created from a RECOMMENDED template:
/// "You can't change the version of a test that you created from a recommended test
/// template."
pub const RECOMMENDED_TEST_VERSION_MESSAGE: &str =
    "You can't change the version of a test that you created from a recommended test template.";

/// The refusal an attempt to re-pin a test created from a recommended template is answered
/// with — see [`RECOMMENDED_TEST_VERSION_MESSAGE`].
pub fn recommended_version_pin_rejection() -> ValidationException {
    invalid_member(
        "testTemplateVersion",
        RECOMMENDED_TEST_VERSION_MESSAGE.to_string(),
    )
}

/// The refusal a version that cannot be used for a test is answered with: "the operation
/// fails with the message `Version N can't be used for this test`, followed by the reason"
/// (the modelled `UpdateTest$testTemplateVersion` documentation).
///
/// `reason` is WHY the service is not in the state that version requires of it — the sentence
/// the same check words on its own ([`super::precondition_failure`]) — so one reading answers
/// a create and a re-pin alike.
pub fn version_unusable(version: &str, reason: &str) -> ValidationException {
    invalid_member(
        "testTemplateVersion",
        format!("Version {version} can't be used for this test. {reason}"),
    )
}

/// The refusal MESSAGE for an operation addressed to a RECOMMENDED template that only a
/// custom one takes: "You can't create versions of recommended test templates", "You can't
/// delete recommended test templates", and the same of an update.
///
/// One sentence for the class, naming the operation's verb, because what a caller fixes is
/// the template it addressed rather than anything else about the request.
pub fn recommended_template_message(verb: &str) -> String {
    format!(
        "You can't {verb} a recommended test template. Address a custom test template and try \
         again."
    )
}

/// The refusal an operation that only a CUSTOM template takes answers a request addressed to
/// a recommended one with — see [`recommended_template_message`].
pub fn recommended_template_rejection(verb: &str) -> ValidationException {
    invalid_member("testTemplateArn", recommended_template_message(verb))
}

/// The refusal MESSAGE for a version request that would change nothing: "You must specify at
/// least one of `evaluationCriteria`, `actions`, or `versionDescription`."
pub const NOTHING_TO_VERSION_MESSAGE: &str =
    "Specify at least one of evaluationCriteria, actions, or versionDescription, and try again.";

/// The refusal a `CreateTestTemplateVersion` request that states none of the three members a
/// version is made of is answered with.
///
/// No single member is wrong — each of the three is optional on its own — so the refusal
/// names none of them in `fieldList` and states the rule in its message alone.
pub fn nothing_to_version() -> ValidationException {
    ValidationException {
        message: NOTHING_TO_VERSION_MESSAGE.to_string(),
        reason: None,
        field_list: None,
    }
}

/// The refusal a request that would take a template past [`MAX_TEST_TEMPLATE_VERSIONS`]
/// versions is answered with. The ceiling is the sentence's one variable part.
pub fn too_many_versions() -> ValidationException {
    ValidationException {
        message: format!(
            "The maximum number of versions for this test template has been reached: \
             {MAX_TEST_TEMPLATE_VERSIONS}. Create another test template instead."
        ),
        reason: None,
        field_list: None,
    }
}

/// The refusal MESSAGE for a template version that does not exist.
pub fn version_not_found_message(version: &str) -> String {
    format!("Version {version} of the test template doesn't exist.")
}

/// The refusal a request naming a version the template does not have is answered with.
///
/// The `resourceId` is the version the caller asked for, qualified by the template it asked
/// of it, because that pair is the resource that was not found.
pub fn test_template_version_not_found(arn: &str, version: &str) -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: version_not_found_message(version),
        resource_id: Some(format!(
            "{}:{version}",
            super::service_tests::template_id_of(arn)
        )),
        resource_type: Some(TEST_TEMPLATE_RESOURCE_TYPE.to_string()),
    }
}

/// The version number a `TestTemplateVersionId` names, or `None` when the value names none.
///
/// The member's modelled pattern (`^[1-9][0-9]{0,9}$`) admits only a positive decimal with no
/// leading zero, so a value that reaches a handler parses — one that somehow does not names
/// no version rather than panicking.
pub fn version_id(value: &str) -> Option<u32> {
    value.parse().ok()
}

/// Mint a fresh custom test-template ARN:
/// `arn:aws:resiliencehub:<region>:<account>:test-template/<name>:<id>`.
///
/// The account segment is the emulator's canonical one — a custom template belongs to the
/// account that created it, which is the other account segment `ServiceOwnedArn`'s pattern
/// admits beside the `aws` one the service-owned catalog carries
/// ([`super::test_template_arn`]). The resource segment NAMES the template, the way a
/// service's ARN names the service, with a minted suffix so a template created under a name
/// a deleted one used still gets an identifier of its own.
pub fn mint_test_template_arn(region: &str, name: &str) -> String {
    ::engine::emulator_arn(
        super::ARN_SERVICE_NAMESPACE,
        region,
        &format!(
            "{TEST_TEMPLATE_RESOURCE}/{}",
            super::mint_named_resource_id(name, region)
        ),
    )
}

/// The key a template's name is unique under: "Is unique among the test templates in your
/// account and Region", so the Region the template was created in is part of it. A name
/// carries no `:` (`EntityName`'s pattern admits letters, digits, hyphens and underscores),
/// so no two pairs render the same key.
pub fn test_template_name_key(region: &str, name: &str) -> String {
    format!("{region}:{name}")
}

impl ComAmazonawsResiliencehubv2NgrhservicecoreState {
    /// What the template `arn` names, at `version`, configures a test with — or why it
    /// configures none.
    ///
    /// The ARN is resolved against this account's custom templates first and the
    /// service-owned catalog second, which is the order every reader of one takes. A custom
    /// template is taken at the version the request named, or at its latest when it named
    /// none ("If you don't specify a version, the test uses the latest version"); a published
    /// template has only version 1, so a request naming any other version of one names a
    /// version that does not exist.
    pub fn configured_template(&self, arn: &str, version: Option<u32>) -> TemplateResolution {
        if let Some(record) = self.test_templates.get(arn) {
            let Some(pinned) = record.at_version(version) else {
                return TemplateResolution::NoSuchVersion;
            };
            return TemplateResolution::Configured(ConfiguredTemplate {
                name: record.name.clone(),
                test_boundary: record.test_boundary.clone(),
                evaluation_criteria: pinned.evaluation_criteria.clone(),
                version: pinned.version,
                catalog: None,
            });
        }
        let Some(entry) = super::catalog_template(arn) else {
            return TemplateResolution::NoSuchTemplate;
        };
        if version.is_some_and(|version| version != FIRST_TEST_TEMPLATE_VERSION) {
            return TemplateResolution::NoSuchVersion;
        }
        TemplateResolution::Configured(ConfiguredTemplate {
            name: entry.name.to_string(),
            test_boundary: entry.test_boundary.to_string(),
            evaluation_criteria: entry.evaluation_criteria.to_string(),
            version: FIRST_TEST_TEMPLATE_VERSION,
            catalog: Some(entry),
        })
    }

    /// The custom template stored under `name` in `region`, if any — what a create consults
    /// before storing a second template under a name already taken.
    pub fn test_template_named(&self, region: &str, name: &str) -> Option<&TestTemplateRecord> {
        let arn = self.test_template_names.get(&test_template_name_key(region, name))?;
        self.test_templates.get(arn)
    }

    /// Every custom test template in creation order — what a listing enumerates after the
    /// service-owned catalog, and the order its `nextToken` names a position in.
    pub fn test_templates_in_creation_order(&self) -> Vec<&TestTemplateRecord> {
        let mut records: Vec<&TestTemplateRecord> = self.test_templates.values().collect();
        records.sort_by_key(|record| record.sequence);
        records
    }
}

/// What a request configuring a test from a template resolved to — see
/// [`ComAmazonawsResiliencehubv2NgrhservicecoreState::configured_template`].
#[derive(Debug, Clone)]
pub enum TemplateResolution {
    /// The template, at the version the test will be pinned to.
    Configured(ConfiguredTemplate),
    /// The template exists and has no such version.
    NoSuchVersion,
    /// Neither this account nor the service publishes a template under the ARN.
    NoSuchTemplate,
}

/// The template a test is configured from, at the version it is pinned to: what the
/// operations that write a test have to know about it.
#[derive(Debug, Clone)]
pub struct ConfiguredTemplate {
    /// The template's name, which is what its default execution role is derived from (see
    /// [`super::resolved_test_role_name`]).
    pub name: String,
    /// `TestTemplate$testBoundary` and `TestTemplate$evaluationCriteria` at that version —
    /// together, what the template requires OF THE SERVICE it is configured on (see
    /// [`super::TemplatePrecondition`]).
    pub test_boundary: String,
    /// See [`Self::test_boundary`].
    pub evaluation_criteria: String,
    /// The version the test is pinned to.
    pub version: u32,
    /// The catalog row, when the ARN names a template AWS publishes rather than a custom
    /// one: that row declares the parameters a test configured from it accepts, which a
    /// custom template has none of.
    pub catalog: Option<&'static super::TestTemplateCatalogEntry>,
}
