// SPDX-License-Identifier: CC0-1.0

//! The Automated Reasoning policy family of [`super`]: the quotas, statuses, spans and
//! refusal sentences of a policy, its versions, its build workflows and its test cases and
//! runs, with the stored record of each.
//!
//! One file per resource family of this service's store, so a rule about a policy's
//! lifecycle is read and changed in one place; the store that holds them, and the lookups
//! that reach them, stay in [`super`].

use super::*;

/// The most Automated Reasoning policies this account may hold at once, across every
/// region it has created one in, past which a create is refused with
/// `ServiceQuotaExceededException`.
///
/// The emulator's own bound rather than a published quota: without a server-side cap a
/// caller could grow this part of the store with nothing but fresh policy names, or with
/// fresh regions, which is why the bound is over the whole store rather than per region.
pub const MAX_AUTOMATED_REASONING_POLICIES_PER_ACCOUNT: usize = 100;

/// The policy-definition FORMAT version this service PUBLISHES every
/// `AutomatedReasoningPolicyDefinition` under. It is
/// the member's own modelled `@default`, which is what an omitted token means on the wire
/// (`AutomatedReasoningPolicyDefinition$version`, a plain
/// `AutomatedReasoningPolicyFormatVersion` string with `default: "1"`:
/// `smithy_query(query="shape",shape="AutomatedReasoningPolicyDefinition")`), so the
/// emulator never invents a token the model does not declare.
///
/// The member describes the document's own FORMAT rather than the policy, and the format is
/// this service's rather than a writing request's: every read of a definition states this
/// token, so a request that spelled another one names no format this service publishes. The
/// token is therefore not part of a definition's CONTENT, which is what keeps a
/// `definitionHash` a function of the definition's content rather than of the format token
/// its writer spelled; the canonical document that digest is taken over states its own
/// token ([`POLICY_DEFINITION_DIGEST_FORMAT_VERSION`]) rather than this one. It is NOT the
/// policy's own resource version (that one is the
/// `:<version>` suffix of a versioned ARN).
pub const POLICY_DEFINITION_FORMAT_VERSION: &str = "1";

/// What a BUILD carrying a policy definition whose `version` is a definition FORMAT version
/// this service does not publish is refused with, WORD FOR WORD.
///
/// RECORDED behaviour, and wholly FIXED text: Amazon Bedrock states that the version is not
/// recognized and carries neither the token the request spelled nor the one it publishes, so a
/// caller learns the class of the refusal and re-reads the member's documented default. A
/// property of the DOCUMENT rather than of the call carrying it
/// ([`POLICY_DEFINITION_FORMAT_VERSION`] is the one token every read of a definition states),
/// so every call that takes a definition answers this one sentence for it.
pub const UNRECOGNIZED_POLICY_DEFINITION_VERSION: &str = "Unrecognized version";

/// The `ValidationException` message a BUILD carrying `definition` as the content it runs on is
/// refused with when that document states a format version this service does not publish, or
/// `None` for one stating the token every read of a definition states
/// ([`POLICY_DEFINITION_FORMAT_VERSION`], the member's own modelled `@default`, which is also
/// what an omitted token means on the wire).
///
/// RECORDED for the build a definition is SUBMITTED to as its source content, which is where a
/// document this service cannot read stops the work before it is scheduled: an import builds the
/// policy out of that document. The policy's own writes are not held to it — the corpus records
/// a draft written under another token — so the question is asked where the document is what a
/// build RUNS ON.
#[must_use]
pub fn unrecognized_definition_version_message(
    definition: Option<&AutomatedReasoningPolicyDefinition>,
) -> Option<String> {
    definition
        .filter(|definition| !reads_definition_format_version(&definition.version))
        .map(|_| UNRECOGNIZED_POLICY_DEFINITION_VERSION.to_string())
}

/// Whether `token` names the definition format version this service reads.
///
/// The format is versioned by its MAJOR number: the token this service publishes is
/// [`POLICY_DEFINITION_FORMAT_VERSION`], and a document stating that major number with a minor
/// component behind it (`1.0`, the spelling the canonical document of a `definitionHash` states,
/// [`POLICY_DEFINITION_DIGEST_FORMAT_VERSION`]) states the same format. A token naming ANOTHER
/// major number, or one that is no number at all, names a format this service cannot read. The
/// EMPTY token is the member's own modelled `@default`, which is what an omitted token means on
/// the wire, so it names the published format too.
fn reads_definition_format_version(token: &str) -> bool {
    if token.is_empty() {
        return true;
    }
    let mut components = token.split('.');
    components.next() == Some(POLICY_DEFINITION_FORMAT_VERSION)
        && components
            .all(|minor| !minor.is_empty() && minor.bytes().all(|digit| digit.is_ascii_digit()))
}

/// The definition-format token the CANONICAL document a `definitionHash` is taken over
/// states ([`super::canonical_policy_definition`]).
///
/// RECORDED behaviour, not a modelled rule, and deliberately NOT
/// [`POLICY_DEFINITION_FORMAT_VERSION`]: the digest is a function of this service's own
/// canonical form of a definition document, and the `definitionHash` Amazon Bedrock
/// publishes for a policy whose definition holds no type, rule or variable is the SHA-512 of
/// that canonical form stating THIS token — a digest pins the bytes it was taken over, so
/// the one definition whose content is known from its digest alone fixes the token too. The
/// token a READ of a definition states is the other constant, which is the member's own
/// modelled `@default`: one is what a definition is published WITH, this one is what its
/// digest is taken OVER, and the two are independent.
pub const POLICY_DEFINITION_DIGEST_FORMAT_VERSION: &str = "1.0";

/// The most build workflows ONE Automated Reasoning policy may HOLD at once, past which a
/// start is refused with `ServiceQuotaExceededException`
/// ([`build_workflow_quota_message`]).
///
/// RECORDED behaviour: Amazon Bedrock accepts a second build workflow on one policy and refuses
/// the THIRD as a service quota. What the cap counts is the workflows the policy still HOLDS
/// rather than the builds still running: a workflow is deleted by
/// `DeleteAutomatedReasoningPolicyBuildWorkflow`, which is what frees the policy for the next
/// build, and a build that has reached a terminal status leaves its workflow — its annotations,
/// its result assets, its scenario set — behind to be read.
///
/// Enforcing it is also what bounds this part of the store: without a server-side cap a caller
/// could grow it with nothing but fresh starts. It is well inside the length the listing that
/// reports these workflows is modelled with (`AutomatedReasoningPolicyBuildWorkflowSummaries`,
/// `@length(min: 0, max: 1000)`:
/// `smithy_query(query="operation",operation="ListAutomatedReasoningPolicyBuildWorkflows")`), so
/// a policy can always report every workflow it holds.
pub const MAX_BUILD_WORKFLOWS_PER_POLICY: usize = 2;

/// How long a build workflow dwells in each status of its progression before the clock
/// owes it the next one: the span from the start to [`BUILD_WORKFLOW_STATUS_PREPROCESSING`],
/// and then the span each processing status dwells for
/// ([`AutomatedReasoningPolicyBuildWorkflowClock::armed_at`]).
///
/// The emulator's own span, chosen like [`MODEL_INVOCATION_JOB_COMPLETE_AFTER`] rather than
/// documented by AWS, and chosen for the same reason it is: a build AWS documents as
/// asynchronous — "this initiates the process of analyzing source documents and generating
/// policy rules, variables, and types"
/// (`smithy_query(query="operation",operation="StartAutomatedReasoningPolicyBuildWorkflow")`)
/// — is driven by a client that polls it, so each status dwells long enough for a poll to
/// read the workflow in it, and no longer. It is a QUARTER of the span the whole build takes
/// ([`BUILD_WORKFLOW_COMPLETE_AFTER`]), so the four transitions the clock owes a build fit
/// inside that span: a caller that starts a build and waits for it waits that span rather
/// than four of them, and one driving several builds in one session — a policy builds one at
/// a time, so they run one after another — waits that span per build.
pub const BUILD_WORKFLOW_STAGE_AFTER: Duration = Duration::from_millis(750);

/// How long after `StartAutomatedReasoningPolicyBuildWorkflow` accepts a build workflow its
/// `status` is owed its move to [`BUILD_WORKFLOW_STATUS_COMPLETED`] — the whole progression,
/// one [`BUILD_WORKFLOW_STAGE_AFTER`] per status it passes through on the way there.
///
/// Three seconds — the span this emulator gives the asynchronous work a call starts — counted
/// from the start rather than per status: what a caller waits for is the build, so the whole
/// progression stands behind the workflow that span after the start and each status it passes
/// through dwells a quarter of it. A client that drives several builds therefore waits that
/// span per build rather than four of them, which is what keeps a session that starts a build,
/// reads what it produced and starts the next one inside one short interaction.
///
/// Derived from that one stage span rather than written out, and derived WITHOUT narrowing it
/// to whole seconds, so the two constants cannot drift and a sub-second stage span stays the
/// quarter of this one. A stage span so large that four of them are no `Duration` is a
/// progression [`AutomatedReasoningPolicyBuildWorkflowClock::armed_at`] could not arm either,
/// so it fails the BUILD rather than standing for a shorter progression here.
pub const BUILD_WORKFLOW_COMPLETE_AFTER: Duration =
    match BUILD_WORKFLOW_STAGE_AFTER.checked_mul(4) {
        Some(whole) => whole,
        None => panic!("the build workflow stage span must admit the four stages of a build"),
    };

/// `AutomatedReasoningPolicyBuildWorkflowStatus$SCHEDULED` — the status a build workflow a
/// start has just accepted carries, before the clock owes it the first of its processing
/// statuses.
pub const BUILD_WORKFLOW_STATUS_SCHEDULED: &str = "SCHEDULED";

/// `AutomatedReasoningPolicyBuildWorkflowStatus$PREPROCESSING` — the first status a
/// WORKING build workflow carries: the source documents the start carried are being read
/// before any rule is generated from them.
pub const BUILD_WORKFLOW_STATUS_PREPROCESSING: &str = "PREPROCESSING";

/// `AutomatedReasoningPolicyBuildWorkflowStatus$BUILDING` — the status a build workflow
/// carries while the policy's rules, variables and types are being generated.
pub const BUILD_WORKFLOW_STATUS_BUILDING: &str = "BUILDING";

/// `AutomatedReasoningPolicyBuildWorkflowStatus$TESTING` — the last status a working build
/// workflow carries: what was built is being checked before the workflow completes.
pub const BUILD_WORKFLOW_STATUS_TESTING: &str = "TESTING";

/// The `AutomatedReasoningPolicyBuildWorkflowStatus` values a WORKING build workflow passes
/// through, in the order the clock owes them
/// ([`AutomatedReasoningPolicyBuildWorkflowClock::armed_at`]).
///
/// The enum carries these three values beside its terminal ones because a build is
/// asynchronous work a caller watches the progress of, so each is a status a read of a
/// started workflow reports while the build is running.
pub const BUILD_WORKFLOW_PROCESSING_STATUSES: &[&str] = &[
    BUILD_WORKFLOW_STATUS_PREPROCESSING,
    BUILD_WORKFLOW_STATUS_BUILDING,
    BUILD_WORKFLOW_STATUS_TESTING,
];

/// `AutomatedReasoningPolicyBuildWorkflowStatus$COMPLETED` — the terminal status the clock
/// owes a build workflow [`BUILD_WORKFLOW_COMPLETE_AFTER`] from its start.
pub const BUILD_WORKFLOW_STATUS_COMPLETED: &str = "COMPLETED";

/// `AutomatedReasoningPolicyBuildWorkflowStatus$CANCEL_REQUESTED` — the status a build
/// workflow carries from the `CancelAutomatedReasoningPolicyBuildWorkflow` that asked for
/// its cancellation until the clock owes it [`BUILD_WORKFLOW_STATUS_CANCELLED`]. The enum
/// carries this status beside the terminal one because stopping a running build is
/// asynchronous: the ask is recorded first and the workflow winds down afterwards.
pub const BUILD_WORKFLOW_STATUS_CANCEL_REQUESTED: &str = "CANCEL_REQUESTED";

/// `AutomatedReasoningPolicyBuildWorkflowStatus$CANCELLED` — the terminal status the clock
/// owes a build workflow whose cancellation was asked for.
pub const BUILD_WORKFLOW_STATUS_CANCELLED: &str = "CANCELLED";

/// `AutomatedReasoningPolicyBuildWorkflowStatus$FAILED` — the other terminal status the
/// enum admits. Nothing in this emulator moves a workflow to it, and it is named here so
/// [`AutomatedReasoningPolicyBuildWorkflowRecord::is_active`] decides on the whole set of
/// terminal statuses rather than on the two this emulator produces.
pub const BUILD_WORKFLOW_STATUS_FAILED: &str = "FAILED";

/// How long after `CancelAutomatedReasoningPolicyBuildWorkflow` accepts a cancellation the
/// workflow's `status` is owed its move from [`BUILD_WORKFLOW_STATUS_CANCEL_REQUESTED`] to
/// [`BUILD_WORKFLOW_STATUS_CANCELLED`].
///
/// The emulator's own span, chosen like [`BUILD_WORKFLOW_STAGE_AFTER`] rather than
/// documented by AWS, and non-zero so a caller reading straight after the cancel still
/// sees the status that cancel recorded.
pub const BUILD_WORKFLOW_CANCELLED_AFTER: Duration = Duration::from_millis(500);

/// The EARLIEST instants a build workflow started at a given moment is owed each of its
/// status transitions at: the whole progression `SCHEDULED -> PREPROCESSING -> BUILDING ->
/// TESTING -> COMPLETED`, each status dwelling its own [`BUILD_WORKFLOW_STAGE_AFTER`] after
/// the one before it.
///
/// The start arms them all and nothing re-counts them afterwards
/// ([`AutomatedReasoningPolicyBuildWorkflowRecord::settle`]), so these are the instants
/// every caller reads the workflow's statuses at, whether it polls once or a hundred times:
/// a status whose instant has elapsed is behind the workflow for everybody. Built like
/// [`ModelInvocationJobClock`], which arms the other asynchronous progression of this
/// service the same way.
#[derive(Debug, Clone, Copy)]
pub struct AutomatedReasoningPolicyBuildWorkflowClock {
    /// When [`BUILD_WORKFLOW_STATUS_PREPROCESSING`] is owed.
    pub preprocessing_at: SystemTime,
    /// When [`BUILD_WORKFLOW_STATUS_BUILDING`] is owed.
    pub building_at: SystemTime,
    /// When [`BUILD_WORKFLOW_STATUS_TESTING`] is owed.
    pub testing_at: SystemTime,
    /// When [`BUILD_WORKFLOW_STATUS_COMPLETED`] is owed.
    pub completed_at: SystemTime,
}

impl AutomatedReasoningPolicyBuildWorkflowClock {
    /// The clock of a workflow started at `start_time`: each transition stands its own span
    /// after the transition before it.
    ///
    /// The instants are strictly increasing, so the progression is walked in order whatever
    /// instant a caller observes it at: a workflow read exactly as one status falls due holds
    /// that status, and one first read long after the start is carried through every status
    /// whose instant has already passed, to the one the elapsed time owes it.
    #[must_use]
    pub fn armed_at(start_time: SystemTime) -> Self {
        let preprocessing_at = start_time + BUILD_WORKFLOW_STAGE_AFTER;
        let building_at = preprocessing_at + BUILD_WORKFLOW_STAGE_AFTER;
        let testing_at = building_at + BUILD_WORKFLOW_STAGE_AFTER;
        let completed_at = testing_at + BUILD_WORKFLOW_STAGE_AFTER;
        Self {
            preprocessing_at,
            building_at,
            testing_at,
            completed_at,
        }
    }
}

/// What an operation ADDRESSED BY a `buildWorkflowId` — the read of a build workflow, its
/// cancel, its delete, the read of its annotations — answers as its
/// `ResourceNotFoundException` message when this store holds no such workflow.
///
/// RECORDED behaviour, and a message with NO variable parts: Amazon Bedrock names neither
/// the policy the request addressed nor the workflow id it carried, so the wording is the
/// whole requirement and is shared by every operation that ADDRESSES the resource.
///
/// The surfaces that put the workflow to WORK — the test surface, and the read of the next
/// test scenario — word the same miss differently
/// ([`REQUEST_BUILD_WORKFLOW_NOT_FOUND`]), as the two guardrail sentences differ
/// ([`GUARDRAIL_NOT_FOUND`] against [`REQUEST_GUARDRAIL_NOT_FOUND`]): a resource a request
/// is addressed by and a resource a request NAMES as the subject of other work are reported
/// by different parts of the service, and each has its own recorded sentence.
#[must_use]
pub fn build_workflow_not_found_message() -> &'static str {
    "Build WorkflowExecution not found"
}

/// What `GetAutomatedReasoningPolicyBuildWorkflowResultAssets` answers as its
/// `ResourceNotFoundException` message when the policy it addressed holds no build workflow
/// under the id it carried.
///
/// RECORDED behaviour, and a surface of its own: the read of a build's RESULT ASSETS names
/// both halves of what it looked under — the fixed text `Workflow execution not found for
/// policy `, the `policyArn` the request addressed, ` and execution ID ` and the
/// `buildWorkflowId` it carried — where an operation addressed BY the workflow itself (the
/// workflow's read, its cancel, its delete) answers the fixed sentence with no variable part
/// at all ([`build_workflow_not_found_message`]) and the TEST surface answers a third
/// ([`REQUEST_BUILD_WORKFLOW_NOT_FOUND`]). Both variable parts come from the REQUEST, so a
/// caller reading the sentence learns which policy and which execution the service looked
/// under.
#[must_use]
pub fn build_workflow_execution_not_found_message(
    policy_arn: &str,
    build_workflow_id: &str,
) -> String {
    format!(
        "Workflow execution not found for policy {policy_arn} and execution ID \
         {build_workflow_id}"
    )
}

/// What the surfaces that put a build workflow to WORK — `StartAutomatedReasoningPolicyTestWorkflow`
/// and `GetAutomatedReasoningPolicyTestResult`, whose requests NAME the build workflow the
/// tests are run against, and `GetAutomatedReasoningPolicyNextScenario`, which reads the next
/// scenario to validate the policy that workflow built — answer as their
/// `ResourceNotFoundException` message when that workflow is not there.
///
/// RECORDED behaviour, and wholly FIXED: Amazon Bedrock names the resource in the words its
/// own API spells it with and carries neither the policy ARN nor the id the request sent. It
/// is a different sentence from the one an operation addressed BY a workflow id as the
/// resource it reads, cancels, deletes or annotates answers
/// ([`build_workflow_not_found_message`]) — the same split the guardrail has — so a caller
/// learns which part of the service could not find the workflow.
pub const REQUEST_BUILD_WORKFLOW_NOT_FOUND: &str = "Build workflow not found";

/// What `StartAutomatedReasoningPolicyBuildWorkflow` answers as its `ValidationException`
/// message when the `sourceContent` a start carried is not content the requested
/// `buildWorkflowType` is built from.
///
/// RECORDED behaviour, and wholly FIXED text: Amazon Bedrock names neither the type the
/// request addressed nor the form of content it carried, so the wording is the whole
/// requirement.
pub const BUILD_WORKFLOW_INVALID_CONTENT: &str = "Invalid content for workflow type.";

/// What `StartAutomatedReasoningPolicyBuildWorkflow` answers as its `ResourceInUseException`
/// message when the policy a start addresses is already running a build workflow.
///
/// RECORDED behaviour: a policy builds one workflow at a time, so a further start while one is
/// still working is refused as the resource in use it is. The fixed text is
/// `Existing build workflow in progress for policy arn: ` and the one variable part is the
/// `policyArn` the request carried, so a caller learns which policy it has to wait on.
#[must_use]
pub fn build_workflow_in_progress_message(policy_arn: &str) -> String {
    format!("Existing build workflow in progress for policy arn: {policy_arn}")
}

/// What `StartAutomatedReasoningPolicyBuildWorkflow` answers as its
/// `ServiceQuotaExceededException` message when the policy a start addresses already holds as
/// many build workflows as it may ([`MAX_BUILD_WORKFLOWS_PER_POLICY`]).
///
/// RECORDED behaviour: Amazon Bedrock refuses the build workflow past the per-policy maximum
/// as a service quota rather than as a resource in use, and states the quota that was reached
/// and nothing of the policy. The fixed text is `Exceeded maximum number of build workflows
/// allowed: ` and the one variable part is the bound itself — `held`, the number of build
/// workflows the policy the request addressed already holds, which is the maximum it may hold
/// ([`MAX_BUILD_WORKFLOWS_PER_POLICY`]) whenever this refusal is the answer — so a caller
/// parsing the sentence learns how many workflows a policy may carry.
#[must_use]
pub fn build_workflow_quota_message(held: usize) -> String {
    format!("Exceeded maximum number of build workflows allowed: {held}")
}

/// What `StartAutomatedReasoningPolicyBuildWorkflow` answers as its `ValidationException`
/// message when an annotation a REFINE_POLICY build carries is not one policy repair performs
/// — `member` is the `AutomatedReasoningPolicyAnnotation` union member the request stated it
/// under.
///
/// RECORDED behaviour: the refusal names the offending annotation and the work it is not an
/// annotation of, so a caller sending several annotations learns WHICH one the service
/// rejected. The fixed text is ` is not a supported annotation type for policy repair` after
/// the member name, which is the one variable part and comes from the request.
#[must_use]
pub fn unsupported_repair_annotation_message(member: &str) -> String {
    format!("{member} is not a supported annotation type for policy repair")
}

/// What `StartAutomatedReasoningPolicyBuildWorkflow` answers as its `ConflictException`
/// message when the `clientRequestToken` a start carried is one already bound to a
/// DIFFERENT request.
///
/// RECORDED behaviour, and wholly FIXED text: Amazon Bedrock states that another request was
/// submitted under the same token and carries nothing of either request — not the token, not
/// the workflow the token already started — so a client whose retry rebuilt its payload
/// matches this one sentence to learn that its token is bound to other content.
pub const BUILD_WORKFLOW_TOKEN_CONFLICT: &str =
    "A different request was previously submitted with the same ClientRequestToken";

/// What a request whose `policyArn` must name the policy's DRAFT answers as its
/// `ValidationException` message when the ARN carries the `:<version>` suffix
/// `AutomatedReasoningPolicyArn` also admits.
///
/// RECORDED behaviour: `simparity-wire-aws-v1` records Amazon Bedrock refusing a
/// version-qualified policy ARN submitted to a build-workflow start with 400
/// `ValidationException` and exactly this sentence — the fixed text `PolicyArn: +` and
/// ` should not contain version.` around the ARN the request carried, which is the only
/// variable part. ONE sentence for every call whose `policyArn` is documented as the
/// policy's draft, so the refusal does not depend on which of them was asked: the version a
/// suffix names is a frozen snapshot, and the shared shape admitting the suffix is not the
/// operation accepting it.
#[must_use]
pub fn policy_arn_carries_version_message(policy_arn: &str) -> String {
    format!("PolicyArn: +{policy_arn} should not contain version.")
}

/// Whether `policy_arn` carries the `:<version>` suffix `AutomatedReasoningPolicyArn`
/// admits — the question every call that acts on the policy ITSELF has to answer before it
/// resolves anything.
///
/// Read off the SPELLING rather than off a parsed version number
/// ([`super::automated_reasoning_policy_arn_parts`], which resolves the suffix a revision is
/// addressed by): the resource field of a policy ARN is
/// `automated-reasoning-policy/<id>[:<version>]`, so a `:` followed by digits behind the
/// id is the suffix, however many digits the shape's `([1-9][0-9]{0,11})` put there. A call
/// that does not take the suffix refuses every value carrying one, including one too large
/// for any version a policy could have cut.
#[must_use]
pub fn policy_arn_carries_version(policy_arn: &str) -> bool {
    policy_arn
        .rsplit_once('/')
        .and_then(|(_, resource)| resource.split_once(':'))
        .is_some_and(|(_, version)| {
            !version.is_empty() && version.bytes().all(|byte| byte.is_ascii_digit())
        })
}

/// What an unforced `DeleteAutomatedReasoningPolicy` of a policy that still holds an
/// artifact answers as its `ValidationException` message, for the artifact `kind` that is in
/// the way.
///
/// RECORDED behaviour, and ONE SENTENCE PER KIND rather than one sentence with the kind
/// slotted into it: Amazon Bedrock words this validation for each kind of artifact `force`
/// itself lists ("policy version, test case, test result",
/// `smithy_query(query="doc",shape="DeleteAutomatedReasoningPolicyRequest",member="force")`)
/// in that kind's own words. A policy still holding VERSIONS is refused with a sentence of
/// its own ([`AUTOMATED_REASONING_POLICY_HAS_VERSIONS`]); every other kind is stated as
/// "There are " and " that have not been deleted." around the noun recorded for THAT kind,
/// which is the plural for the test cases and the singular for the build workflows. Neither
/// the policy ARN nor a count appears in any of them, so one kind is what a refusal names
/// however many artifacts of that kind the policy holds.
#[must_use]
pub fn automated_reasoning_policy_artifact_not_deleted_message(kind: &str) -> String {
    if kind == AUTOMATED_REASONING_POLICY_VERSION_ARTIFACT {
        return AUTOMATED_REASONING_POLICY_HAS_VERSIONS.to_string();
    }
    format!("There are {kind} that have not been deleted.")
}

/// The artifact kind a policy's own numbered VERSIONS are named by, which
/// [`automated_reasoning_policy_artifact_not_deleted_message`] answers its own sentence for.
pub const AUTOMATED_REASONING_POLICY_VERSION_ARTIFACT: &str = "policy version";

/// What an unforced `DeleteAutomatedReasoningPolicy` of a policy that has cut a VERSION
/// answers as its `ValidationException` message, WORD FOR WORD.
///
/// RECORDED behaviour, and wholly FIXED text: Amazon Bedrock states that the policy cannot be
/// deleted while versions of it exist and carries neither the policy ARN nor how many
/// versions it holds. A sentence of its own rather than the "There are … that have not been
/// deleted." one the other artifact kinds are refused with, so a client that keys on the
/// refusal learns which artifact is in the way.
pub const AUTOMATED_REASONING_POLICY_HAS_VERSIONS: &str =
    "Cannot delete policy with existing versions.";

/// What a write to a build workflow whose `lastUpdatedAt` concurrency token is not the one
/// the stored workflow holds answers as its `ConflictException` message.
///
/// RECORDED behaviour, and a wholly FIXED sentence: Amazon Bedrock states the conflict it is
/// about — updating the workflow's status — and then that the `lastUpdateTime` the request
/// PROVIDED is not the one it holds, which is what tells an optimistic-concurrency client to
/// re-read the workflow and retry with the fresh instant. No part of the request appears in
/// it: neither the workflow id, nor the policy ARN, nor either instant.
///
/// The two refusals of this resource are worded independently, each from its own recording,
/// so the noun in one is no evidence about the other
/// ([`build_workflow_not_found_message`]).
pub const AUTOMATED_REASONING_POLICY_BUILD_WORKFLOW_CONFLICT: &str =
    "Conflict with updating workflow status: The lastUpdateTime provided is different from \
     what is currently stored in the table";

/// One stored Automated Reasoning policy build workflow: the identity
/// `StartAutomatedReasoningPolicyBuildWorkflow` minted, the document that request named,
/// and the status `GetAutomatedReasoningPolicyBuildWorkflow` reports.
///
/// The source DOCUMENTS themselves are kept, bytes and all: a completed build PUBLISHES each
/// of them as one of its result assets — `AutomatedReasoningPolicyBuildResultAssetType`'s
/// `SOURCE_DOCUMENT` is "a source document that was used as input during the build workflow",
/// which "allows you to retrieve the original documents that were processed to generate the
/// policy" (`smithy_query(query="shape",shape="AutomatedReasoningPolicyBuildResultAssets")`) —
/// so the blob a start carried is a blob a later read answers with rather than bytes nothing
/// reads. What that costs is bounded on both sides, as [`Self::documents`] states.
///
/// `status` is a `&'static str` for the reason [`ModelImportJobRecord::status`] is: it is a
/// value this emulator derives rather than one a request names.
#[derive(Debug, Clone)]
pub struct AutomatedReasoningPolicyBuildWorkflowRecord {
    /// The `AutomatedReasoningPolicyArn` of the policy this workflow builds — the first
    /// half of the key this family's store is keyed by.
    pub policy_arn: String,
    /// `buildWorkflowId` — minted by
    /// [`ComAmazonawsBedrockAmazonbedrockcontrolplaneserviceState::mint_build_workflow_id`],
    /// and the second half of that key.
    pub id: String,
    /// `buildWorkflowType`, as the start request named it
    /// (`AutomatedReasoningPolicyBuildWorkflowType`).
    pub workflow_type: String,
    /// `AutomatedReasoningPolicyBuildWorkflowStatus`.
    pub status: &'static str,
    /// When [`Self::status`] is owed its move to
    /// [`BUILD_WORKFLOW_STATUS_PREPROCESSING`], or `None` once that move has been made,
    /// the workflow is terminal or a cancellation has been asked for.
    ///
    /// The due INSTANT, not a timer, for the same reason
    /// [`ModelImportJobRecord::completed_due_at`] is one. The whole progression is armed by
    /// the START ([`AutomatedReasoningPolicyBuildWorkflowClock::armed_at`]) and walked in
    /// order, so each processing status dwells its own span whoever reads the workflow and
    /// however often.
    pub preprocessing_due_at: Option<SystemTime>,
    /// When [`Self::status`] is owed its move to [`BUILD_WORKFLOW_STATUS_BUILDING`], on the
    /// same terms as [`Self::preprocessing_due_at`].
    pub building_due_at: Option<SystemTime>,
    /// When [`Self::status`] is owed its move to [`BUILD_WORKFLOW_STATUS_TESTING`], on the
    /// same terms as [`Self::preprocessing_due_at`].
    pub testing_due_at: Option<SystemTime>,
    /// When [`Self::status`] is owed its move to [`BUILD_WORKFLOW_STATUS_COMPLETED`], or
    /// `None` once it is terminal or a cancellation has been asked for.
    pub completed_due_at: Option<SystemTime>,
    /// When [`Self::status`] is owed its move to [`BUILD_WORKFLOW_STATUS_CANCELLED`], or
    /// `None` while no cancellation is in flight.
    pub cancelled_due_at: Option<SystemTime>,
    /// The source documents the start carried, in the order its `sourceContent` stated them,
    /// and the EMPTY list when it carried none at all. A read of the WORKFLOW reports the
    /// first of them ([`Self::source_document`]); a read of its result assets reports
    /// whichever one an `assetId` names ([`AutomatedReasoningPolicyBuildDocumentRecord`]).
    ///
    /// What one start may add here is bounded by the members that carry the documents: a
    /// document's bytes are `@length(1, 5000000)`
    /// (`AutomatedReasoningPolicyBuildDocumentBlob`) and a start carries at most one of them,
    /// or five for an iterative refinement
    /// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyWorkflowTypeContent")`),
    /// each refused before this record is written; how many starts a caller may make is
    /// bounded by [`MAX_BUILD_WORKFLOWS_PER_POLICY`] and
    /// [`MAX_AUTOMATED_REASONING_POLICIES_PER_ACCOUNT`].
    pub documents: Vec<AutomatedReasoningPolicyBuildDocumentRecord>,
    /// The policy DEFINITION this build PRODUCES, which a completed build publishes as its
    /// `POLICY_DEFINITION` result asset ([`Self::built_definition`]).
    ///
    /// Fixed by the START, like every other thing a build is run on: the definition the build
    /// runs on is the one the start's own `sourceContent` carried where it carried one — "an
    /// existing policy definition that serves as the starting point for the build workflow"
    /// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyBuildWorkflowSource")`) —
    /// and the policy's draft definition at that instant otherwise, with the corrections that
    /// start's repair annotations state applied to it ([`built_policy_definition`]). A later
    /// write to the policy's draft therefore leaves what a build has already produced as it was.
    /// It is the definition [`Self::scenarios`] is derived from, so the scenarios a build
    /// published and the definition it published are two readings of one thing.
    pub definition: Option<AutomatedReasoningPolicyDefinition>,
    /// The workflow's ANNOTATION SET: the corrections to the policy's rules, variables and
    /// types this build carries, which `GetAutomatedReasoningPolicyAnnotations` reports
    /// with the hash of the set ([`annotation_set_hash`]) and
    /// `UpdateAutomatedReasoningPolicyAnnotations` replaces whole.
    ///
    /// The annotations the last write to this set left, and the EMPTY set until one has
    /// been made — `AutomatedReasoningPolicyAnnotationList` is `@length(min: 0, max: 10)`
    /// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyAnnotationList")`), so a
    /// workflow nothing has annotated holds a set the shape admits rather than no set. The
    /// `sourceContent` a start carries is what that build is RUN ON rather than a write to
    /// this set, so a freshly started workflow carries no corrections however that content
    /// was spelled (RECORDED: a repair started from an annotated source reports the empty
    /// set).
    ///
    /// The hash is NOT held beside the set: it is a function of the set's content alone, so
    /// deriving it on each read is what keeps the two from ever disagreeing.
    pub annotations: Vec<AutomatedReasoningPolicyAnnotation>,
    /// When [`Self::annotations`] was last written — the instant the start recorded the
    /// empty set, until a write to the set replaces them.
    ///
    /// Beside the set rather than taken from [`Self::updated_at`], because the workflow's
    /// own clock moves that instant on every status transition while the annotations stay
    /// as they were written.
    pub annotations_updated_at: SystemTime,
    /// The workflow's TEST SCENARIO set: the scenarios this build generates out of the policy
    /// definition it runs on ([`generated_policy_scenarios`]), which
    /// `GetAutomatedReasoningPolicyNextScenario` walks one at a time.
    ///
    /// Fixed by the START, like every other thing a build is run on, rather than read out of
    /// the policy's draft per request: the set a build produced is the set it produced, so a
    /// later write to the policy's definition leaves the scenarios of a build that has already
    /// run as they were. A build of a kind that generates no scenarios
    /// ([`BUILD_WORKFLOW_TYPE_GENERATE_POLICY_SCENARIOS`]) holds the EMPTY set, and so does one
    /// whose definition states no rules; which of the set a read reports is
    /// [`Self::generated_scenarios`]. The set is bounded by the definition it is derived from
    /// (`AutomatedReasoningPolicyDefinition$rules` is `@length(min: 0, max: 1500)`), as the
    /// number of workflows one policy may hold is bounded by
    /// [`MAX_BUILD_WORKFLOWS_PER_POLICY`].
    pub scenarios: Vec<AutomatedReasoningPolicyScenario>,
    /// The workflow's BUILD LOG: one entry per correction this build processed, stating the
    /// mutations of the definition it performed ([`super::policy_build_log`]), which a completed
    /// build publishes as its `BUILD_LOG` result asset ([`Self::published_build_log`]).
    ///
    /// Fixed by the START, like everything else a build is run on and produces: the log is made
    /// by the same composition that made [`Self::definition`]
    /// ([`built_policy_definition_and_log`]), so what the log reports as done to the definition is
    /// what the definition shows. A build that processed no correction holds the EMPTY log, as a
    /// build of a kind that generates no scenarios holds the empty scenario set.
    pub build_log: Vec<AutomatedReasoningPolicyBuildLogEntry>,
    pub created_at: SystemTime,
    /// When the workflow last changed: the start instant until the clock moves its status.
    pub updated_at: SystemTime,
}

impl AutomatedReasoningPolicyBuildWorkflowRecord {
    /// Whether this workflow is still working, so the policy it builds is in use by it.
    ///
    /// A workflow whose cancellation has been asked for is still winding down, so it is
    /// still working: only a terminal status frees the policy it builds.
    #[must_use]
    pub fn is_active(&self) -> bool {
        !matches!(
            self.status,
            BUILD_WORKFLOW_STATUS_COMPLETED
                | BUILD_WORKFLOW_STATUS_CANCELLED
                | BUILD_WORKFLOW_STATUS_FAILED
        )
    }

    /// Whether a cancellation has already taken this workflow over: it is winding down, or
    /// it has wound down.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.status == BUILD_WORKFLOW_STATUS_CANCEL_REQUESTED
            || self.status == BUILD_WORKFLOW_STATUS_CANCELLED
    }

    /// Whether this build has RUN: a completed build is the one that has result assets to
    /// report, since what this operation family reads is "the resulting assets from a
    /// completed Automated Reasoning policy build workflow"
    /// (`smithy_query(query="operation",operation="GetAutomatedReasoningPolicyBuildWorkflowResultAssets")`).
    /// Settle the record first ([`Self::settle`]), so the question is answered as of the
    /// instant the caller asked.
    #[must_use]
    pub fn has_result_assets(&self) -> bool {
        self.status == BUILD_WORKFLOW_STATUS_COMPLETED
    }

    /// The source document a read of the WORKFLOW reports: the first of the documents the
    /// start carried, since that read reports ONE document's name, content type and
    /// description
    /// (`smithy_query(query="operation",operation="GetAutomatedReasoningPolicyBuildWorkflow")`).
    #[must_use]
    pub fn source_document(&self) -> Option<&AutomatedReasoningPolicyBuildDocumentRecord> {
        self.documents.first()
    }

    /// The policy definition this build HAS published: [`Self::definition`] once the build has
    /// run to completion, and nothing at all before that — on the same terms, and for the same
    /// reason, as [`Self::generated_scenarios`].
    #[must_use]
    pub fn built_definition(&self) -> Option<&AutomatedReasoningPolicyDefinition> {
        self.definition.as_ref().filter(|_| self.has_result_assets())
    }

    /// The test scenarios this build HAS generated: [`Self::scenarios`] once the build has
    /// run to completion, and nothing at all before that.
    ///
    /// The scenarios are the OUTPUT of the build, published beside its other results
    /// (`AutomatedReasoningPolicyBuildResultAssetType$POLICY_SCENARIOS`), so a workflow the
    /// clock has not yet carried to [`BUILD_WORKFLOW_STATUS_COMPLETED`] — one still working,
    /// or one a cancel stopped before it finished — has produced none of them. Settle the
    /// record first ([`Self::settle`]), so what has been generated is read as of the instant
    /// the caller asked.
    #[must_use]
    pub fn generated_scenarios(&self) -> &[AutomatedReasoningPolicyScenario] {
        if self.has_result_assets() {
            &self.scenarios
        } else {
            &[]
        }
    }

    /// The build log this build HAS published: the record of what it did to the definition it ran
    /// on ([`Self::build_log`]) once the build has run to completion, and nothing at all before
    /// that — on the same terms, and for the same reason, as [`Self::generated_scenarios`].
    ///
    /// A build that MUTATES the policy published one: the log is the log of those mutations, so a
    /// build whose work changes nothing about the policy published none
    /// ([`Self::generates_policy_scenarios`]). A build that mutates the policy and happened to
    /// apply no correction published a log with no entries rather than no log at all: it is
    /// "detailed logging information about the policy build process"
    /// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyBuildLog")`), which that build
    /// performed.
    #[must_use]
    pub fn published_build_log(&self) -> Option<AutomatedReasoningPolicyBuildLog> {
        (self.has_result_assets() && !self.generates_policy_scenarios()).then(|| {
            AutomatedReasoningPolicyBuildLog {
                entries: self.build_log.clone(),
            }
        })
    }

    /// The definition whose own QUALITY this build analysed, which is what its quality report
    /// reports on ([`super::definition_quality_report`]): the definition a build that BUILT the
    /// policy produced, and nothing at all for a build whose work is to generate scenarios over a
    /// definition it leaves as it found it ([`Self::generates_policy_scenarios`]).
    ///
    /// The report is "a comprehensive analysis of the quality and completeness of an Automated
    /// Reasoning policy definition"
    /// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyDefinitionQualityReport")`), so
    /// the build that publishes one is the build that produced the definition it analyses.
    #[must_use]
    pub fn analysed_definition(&self) -> Option<&AutomatedReasoningPolicyDefinition> {
        self.built_definition()
            .filter(|_| !self.generates_policy_scenarios())
    }

    /// Whether this build's work is to GENERATE this policy's test SCENARIOS rather than to build
    /// the policy itself, which is what its `buildWorkflowType` names
    /// ([`BUILD_WORKFLOW_TYPE_GENERATE_POLICY_SCENARIOS`]).
    ///
    /// Such a build runs ON a definition and generates scenarios out of it: it applies no
    /// correction to the policy and analyses none of it, so the artifacts it publishes are the
    /// definition it ran on and the scenarios it generated rather than the artifacts a build of
    /// the policy publishes.
    #[must_use]
    pub fn generates_policy_scenarios(&self) -> bool {
        self.workflow_type == BUILD_WORKFLOW_TYPE_GENERATE_POLICY_SCENARIOS
    }

    /// Materialise every status transition the clock has already made due at `now`: the
    /// processing statuses and then the completion a start owes a workflow, or the
    /// cancellation a cancel owes one.
    ///
    /// The progression runs on the START's own timeline: the start fixed the instant of each
    /// status ([`AutomatedReasoningPolicyBuildWorkflowClock::armed_at`]) and nothing
    /// re-counts them, so what a workflow's status is at `now` is decided by the time
    /// elapsed since it was started and by nothing else — not by how many times, or how
    /// often, anybody read it. A workflow polled while it runs observes each processing
    /// status in turn, because each dwells its own span; one first read long after the start
    /// is carried straight to the status that elapsed time owes it.
    ///
    /// The statuses are SEQUENTIAL and their instants strictly increasing, so the walk stops
    /// at the first one still ahead of `now` and never materialises a later status before an
    /// earlier one.
    ///
    /// The only write a reporting operation on this resource makes: each move was owed at
    /// its due instant even if nobody had called, which is why that instant — not `now` — is
    /// the one the workflow reports as its last update, and why settling twice over reports
    /// the same instant. The completion and the cancellation are mutually exclusive: a
    /// cancel drops every transition the start had owed ([`Self::cancel`]).
    pub fn settle(&mut self, now: SystemTime) {
        if let Some(due) = self.preprocessing_due_at {
            if now < due {
                return;
            }
            self.status = BUILD_WORKFLOW_STATUS_PREPROCESSING;
            self.preprocessing_due_at = None;
            self.updated_at = due;
        }
        if let Some(due) = self.building_due_at {
            if now < due {
                return;
            }
            self.status = BUILD_WORKFLOW_STATUS_BUILDING;
            self.building_due_at = None;
            self.updated_at = due;
        }
        if let Some(due) = self.testing_due_at {
            if now < due {
                return;
            }
            self.status = BUILD_WORKFLOW_STATUS_TESTING;
            self.testing_due_at = None;
            self.updated_at = due;
        }
        if let Some(due) = self.completed_due_at {
            if now < due {
                return;
            }
            self.status = BUILD_WORKFLOW_STATUS_COMPLETED;
            self.completed_due_at = None;
            self.updated_at = due;
            return;
        }
        if let Some(due) = self.cancelled_due_at.filter(|due| now >= *due) {
            self.status = BUILD_WORKFLOW_STATUS_CANCELLED;
            self.cancelled_due_at = None;
            self.updated_at = due;
        }
    }

    /// Forget every transition the clock still owes this workflow, so its `status` is the
    /// one it holds now and no span moves it again.
    ///
    /// What a workflow that has stopped progressing on its own is left owing: the write
    /// [`Self::cancel`] makes before it arms the cancellation, and what a workflow stored
    /// directly in a status of the enum this emulator's clock never leaves one in holds.
    pub fn forget_owed_transitions(&mut self) {
        self.preprocessing_due_at = None;
        self.building_due_at = None;
        self.testing_due_at = None;
        self.completed_due_at = None;
        self.cancelled_due_at = None;
    }

    /// Move this workflow to [`BUILD_WORKFLOW_STATUS_CANCEL_REQUESTED`] and record when it
    /// is owed its move to [`BUILD_WORKFLOW_STATUS_CANCELLED`].
    ///
    /// The caller's own write, asked for by
    /// `CancelAutomatedReasoningPolicyBuildWorkflow` — not a clock transition. The build it
    /// was running is being stopped, so the workflow is owed neither the rest of its
    /// progression nor its completion any more.
    pub fn cancel(&mut self, now: SystemTime) {
        self.forget_owed_transitions();
        self.status = BUILD_WORKFLOW_STATUS_CANCEL_REQUESTED;
        self.cancelled_due_at = Some(now + BUILD_WORKFLOW_CANCELLED_AFTER);
        self.updated_at = now;
    }
}

/// A stored Automated Reasoning policy: the identity `CreateAutomatedReasoningPolicy`
/// minted, the draft definition every later read of that policy reports, and every
/// numbered version snapshotted from that draft.
///
/// The `definitionHash` is held beside the definition rather than recomputed per read, so
/// the hash the create answered is the hash the read reports; it is a function of the
/// DEFINITION alone ([`policy_definition_hash`]), which is what makes it usable as the
/// concurrency token its member documents.
#[derive(Debug, Clone)]
pub struct AutomatedReasoningPolicyRecord {
    /// The `AutomatedReasoningPolicyArn` this policy is addressed by, minted by
    /// [`automated_reasoning_policy_arn`] — also the key this family's store is keyed by.
    pub arn: String,
    /// `policyId` — the resource half of [`Self::arn`] (`^[a-z0-9]{12}$`), which
    /// `GetAutomatedReasoningPolicy` reports beside it.
    pub id: String,
    /// `name`, as the create request spelled it.
    pub name: String,
    /// The region the create addressed, which [`Self::arn`] also carries. Kept beside it
    /// so the name index is per region without re-parsing an ARN, exactly as
    /// [`CustomModelRecord::region`] is.
    pub region: String,
    /// `description`, as the create request carried it (absent when it carried none).
    pub description: Option<String>,
    /// `policyDefinition`, as the create request carried it (absent when it carried none,
    /// which is how a policy whose rules a build workflow is to extract starts out).
    pub definition: Option<AutomatedReasoningPolicyDefinition>,
    /// `definitionHash` — [`policy_definition_hash`] of [`Self::definition`].
    pub definition_hash: String,
    /// `kmsKeyArn` — the customer managed key the create named, completed to a `KmsKeyArn`
    /// by [`kms_key_arn`], or `None` when the create named none (Amazon Bedrock then uses
    /// an AWS managed key, which is no key of this account to report).
    ///
    /// No authorization of this service's is held on it: a policy's key is used with the
    /// CALLER's own permissions, which the create decides before it mints anything
    /// ([`crate::state::kms_key_permission`]), rather than under a grant this service takes for
    /// itself the way a guardrail's key carries one ([`Guardrail::kms_grants`]).
    pub kms_key_arn: Option<String>,
    /// `tags` — the tags the create request attached to the policy.
    ///
    /// The ONE copy of this DRAFT's tags: the list the create filled is the list
    /// `ops/tag_resource.rs` and `ops/untag_resource.rs` rewrite and
    /// `ops/list_tags_for_resource.rs` reports, reached through
    /// [`ComAmazonawsBedrockAmazonbedrockcontrolplaneserviceState::tagged_resource`] under
    /// the policy's unversioned ARN. The policy's own reads report no tag member, so a
    /// tagging call is where they are read back.
    pub tags: Vec<Tag>,
    pub created_at: SystemTime,
    /// When the policy was last written. The creation instant until an update rewrites
    /// the draft.
    pub updated_at: SystemTime,
    /// Every numbered version cut from this policy's draft, keyed by its version number —
    /// the `:<version>` suffix an `AutomatedReasoningPolicyArn` carries.
    ///
    /// Held INSIDE the policy record, like a guardrail's [`Guardrail::versions`], so a
    /// version can neither outlive the policy it was cut from nor be reached under another
    /// one. A version is a SNAPSHOT: nothing rewrites an entry once it is inserted, which
    /// is what makes a later write to the draft invisible to it.
    pub versions: BTreeMap<u32, AutomatedReasoningPolicyVersionRecord>,
    /// `CreateAutomatedReasoningPolicyVersion` idempotency: `clientRequestToken` -> the
    /// version number that token cut.
    ///
    /// Inside the record for the reason [`Guardrail::version_tokens`] is: it holds at most
    /// one entry per version of this policy, and dies with the policy by construction.
    pub version_tokens: HashMap<String, u32>,
    /// The number `CreateAutomatedReasoningPolicyVersion` will mint next, from `1` upwards
    /// — the smallest number `AutomatedReasoningPolicyVersion` (`^([1-9][0-9]{0,11})$`)
    /// admits.
    pub next_version: u32,
}

impl AutomatedReasoningPolicyRecord {
    /// The version `number` names, or `None` when this policy has cut no such version.
    #[must_use]
    pub fn version(&self, number: u32) -> Option<&AutomatedReasoningPolicyVersionRecord> {
        self.versions.get(&number)
    }

    /// Remove version `number` and release the idempotency tokens that named it, through
    /// the one rule [`drop_version`] states for both versioned resources of this service.
    pub fn remove_version(
        &mut self,
        number: u32,
    ) -> Option<AutomatedReasoningPolicyVersionRecord> {
        drop_version(&mut self.versions, &mut self.version_tokens, number)
    }
}

/// The most numbered versions one Automated Reasoning policy may hold at once, past which
/// cutting another is refused with `ServiceQuotaExceededException`.
///
/// The emulator's own bound rather than a published quota: version numbers are never
/// reused, so even with `DeleteAutomatedReasoningPolicy` removing one version at a time a
/// caller could grow one policy's snapshots without end were there no server-side cap.
pub const MAX_AUTOMATED_REASONING_POLICY_VERSIONS_PER_POLICY: usize = 100;

/// One numbered version of an Automated Reasoning policy: the snapshot
/// `CreateAutomatedReasoningPolicyVersion` cut from the policy's draft, which every later
/// read of that version reports.
///
/// The definition and its hash are COPIED out of the draft at the instant the version was
/// cut rather than borrowed from it, which is what makes the version immutable: a later
/// write to the draft changes the draft's hash and leaves every version's alone.
#[derive(Debug, Clone)]
pub struct AutomatedReasoningPolicyVersionRecord {
    /// The versioned `AutomatedReasoningPolicyArn` this version is addressed by, minted by
    /// [`automated_reasoning_policy_version_arn`].
    pub arn: String,
    /// `version` — the number this snapshot was cut as, from `1` upwards.
    pub version: u32,
    /// `name`, as the policy carried it when the version was cut.
    pub name: String,
    /// `description`, as the policy carried it when the version was cut (absent when it
    /// carried none).
    pub description: Option<String>,
    /// The policy definition this version froze, absent when the draft carried none.
    pub definition: Option<AutomatedReasoningPolicyDefinition>,
    /// `definitionHash` — [`policy_definition_hash`] of [`Self::definition`], so the hash
    /// the version answers is the hash of what it froze.
    pub definition_hash: String,
    /// `tags` — the tags the create-version request attached to this version.
    ///
    /// The ONE copy of this VERSION's tags, reached by a tagging call under the versioned
    /// ARN exactly as the draft's are reached under the unversioned one
    /// ([`AutomatedReasoningPolicyRecord::tags`]) — a version is its own taggable revision,
    /// so what is tagged on it is not on the draft.
    pub tags: Vec<Tag>,
    /// `createdAt` — when this version was cut. Also the instant a read reports as its
    /// last update, since nothing rewrites a version.
    pub created_at: SystemTime,
}

/// The most tests one Automated Reasoning policy may hold at once, past which a create is
/// refused with `ServiceQuotaExceededException`.
///
/// `AutomatedReasoningPolicyTestCaseList` is `@length(0, 1000)`
/// (`smithy_query(query="operation",operation="ListAutomatedReasoningPolicyTestCases")`), so
/// a policy holding more tests than this could not be listed; the bound is also what keeps
/// this part of the store from growing without end, since a test carries no name a second
/// create of it could collide with.
pub const MAX_AUTOMATED_REASONING_POLICY_TEST_CASES_PER_POLICY: usize = 1000;

/// What a request addressing a test this store does not hold answers as its
/// `ResourceNotFoundException` message, wherever that request came from: a read of the test
/// itself, or a read of a run of it.
///
/// RECORDED behaviour: Amazon Bedrock names the test and then the policy the request
/// addressed, so the wording is fixed and both ids are variable parts taken from the
/// request. Stated once here because the message belongs to the RESOURCE rather than to one
/// operation, so every operation that addresses a test refuses it the same way.
#[must_use]
pub fn automated_reasoning_policy_test_case_not_found_message(
    test_case_id: &str,
    policy_arn: &str,
) -> String {
    format!(
        "The TestCase with testCaseId: {test_case_id} and policyArn: {policy_arn} does not exist"
    )
}

/// What a DELETE of a test this store does not hold answers as its
/// `ResourceNotFoundException` message.
///
/// RECORDED behaviour, and a message BUILT FROM THE REQUEST: Amazon Bedrock names the test
/// and then the policy the request addressed, exactly as the read of a test does, but states
/// the absence in its own words — so the fixed text is this sentence and the two ids are the
/// ones the request carried. It is its own sentence rather than the one a READ of the test
/// answers ([`automated_reasoning_policy_test_case_not_found_message`]): the two surfaces are
/// worded independently, each from its own recording, so the wording of one is no evidence
/// about the other.
#[must_use]
pub fn automated_reasoning_policy_test_case_delete_not_found_message(
    test_case_id: &str,
    policy_arn: &str,
) -> String {
    format!("TestCase with testCaseId: {test_case_id} and policyArn: {policy_arn} not found")
}

/// What a request that SELECTS tests to run names a test this store does not hold with, as
/// its `ResourceNotFoundException` message.
///
/// RECORDED behaviour, and a message BUILT FROM THE REQUEST: the test workflow's selection is
/// a list of ids, so Amazon Bedrock states the id it could not find and nothing of the policy
/// the same request names — the fixed text is this sentence, and the id is the one the request
/// carried. Its own sentence for the same reason the two above are each their own: every
/// surface that addresses a test is worded from its own recording.
#[must_use]
pub fn automated_reasoning_policy_selected_test_case_not_found_message(
    test_case_id: &str,
) -> String {
    format!("Provided test case id {test_case_id} does not exist")
}

/// What a read of a test RESULT whose test this store does not hold answers as its
/// `ResourceNotFoundException` message.
///
/// RECORDED behaviour, and a message BUILT FROM THE REQUEST: a result is addressed by the test
/// it is the result of, so Amazon Bedrock states that the test case was not found and names
/// the id the request's URI carried — the only variable part — and nothing of the policy or
/// the build workflow the same URI spells. It is its own sentence rather than the one a read
/// of the TEST ITSELF answers
/// ([`automated_reasoning_policy_test_case_not_found_message`]): the two surfaces are worded
/// independently, each from its own recording, so the wording of one is no evidence about the
/// other.
#[must_use]
pub fn automated_reasoning_policy_test_result_not_found_message(test_case_id: &str) -> String {
    format!("Test case not found for test case id: {test_case_id}")
}

/// What a write to a test whose `lastUpdatedAt` concurrency token is not the one the stored
/// test holds answers as its `ConflictException` message, for the write named by `action`
/// ("deleting", "updating").
///
/// RECORDED behaviour: Amazon Bedrock states the conflict, the write it conflicts with, and
/// then the same two ids
/// [`automated_reasoning_policy_test_case_not_found_message`] carries — so the wording is
/// fixed, its variable parts are the ids the REQUEST carried, and no instant appears in it:
/// neither the one the test holds nor the one the request submitted. Stated once here
/// because every write of a test is held against that token the same way.
#[must_use]
pub fn automated_reasoning_policy_test_case_conflict_message(
    action: &str,
    test_case_id: &str,
    policy_arn: &str,
) -> String {
    format!("Conflict with {action} TestCase with testCaseId: {test_case_id} and policyArn: {policy_arn}")
}

/// The `ConflictException` message a request whose `lastUpdatedDefinitionHash` is not the
/// DRAFT policy's current definition hash is refused with.
///
/// RECORDED behaviour: Amazon Bedrock states that the hash the request PROVIDED is not the
/// draft's — a wholly fixed sentence, carrying neither the policy ARN nor either hash — so
/// an optimistic-concurrency client matches it to decide "re-read the policy and retry".
pub const AUTOMATED_REASONING_POLICY_DEFINITION_HASH_CONFLICT: &str =
    "Provided definition hash does not match the DRAFT policy definition hash.";

/// The `ConflictException` message a write to a build workflow's ANNOTATION SET whose
/// `lastUpdatedAnnotationSetHash` is not the hash of the set that workflow currently holds
/// is refused with.
///
/// RECORDED behaviour, and worded as this service words its other hash-token conflict
/// ([`AUTOMATED_REASONING_POLICY_BUILD_WORKFLOW_CONFLICT`], the same error class one resource
/// over): Amazon Bedrock states the write that conflicts and then that the hash the request
/// EXPECTED is not the one the resource holds — a wholly fixed sentence carrying neither the
/// policy ARN, nor the workflow id, nor either hash, so an optimistic-concurrency client
/// matches it to decide "re-read the annotations and retry".
pub const AUTOMATED_REASONING_POLICY_ANNOTATION_SET_HASH_CONFLICT: &str =
    "Conflict with updating annotations: The expected annotation set hash is different from \
     existing one.";

/// The `ResourceInUseException` message a request to start a test workflow for a build
/// workflow whose tests are still running is refused with.
///
/// RECORDED behaviour: a wholly fixed sentence — no build workflow id and no status name, so
/// the refusal couples a caller to nothing but the fact that testing is under way, which is
/// what it backs off and retries on.
pub const AUTOMATED_REASONING_POLICY_TEST_WORKFLOW_IN_PROGRESS: &str =
    "Testing workflow is currently in progress";

/// What a request whose `AutomatedReasoningPolicyArn` carries a `:<version>` suffix the
/// addressed policy has not cut answers as its `ResourceNotFoundException` message.
///
/// RECORDED behaviour: Amazon Bedrock reports the missing VERSION — a wholly fixed sentence,
/// carrying neither the ARN nor the number — rather than reporting the policy as absent, so
/// a caller learns the policy is there and the revision it addressed is not.
pub const AUTOMATED_REASONING_POLICY_VERSION_NOT_FOUND: &str = "Policy version does not exist";

/// The TYPES an Automated Reasoning policy's variable may be declared with beside the custom
/// types the policy's own definition states.
///
/// `AutomatedReasoningPolicyDefinitionVariable$type` documents the set it is read against: "The
/// data type of the variable. Valid types include bool, int, real, enum, and custom types that
/// you can provide"
/// (`smithy_query(query="doc",shape="AutomatedReasoningPolicyDefinitionVariable",member="type")`).
/// That "include" is non-exhaustive, and the member's own `@pattern` admits any identifier, so
/// what the SET is is RECORDED rather than modelled.
///
/// What the recordings fix, in the behavioral corpus `simparity-behavioral-aws-v1`: the policies
/// of the checks
/// `bedrock__cloudformation.deploy-bedrock-automated-reasoning-policy-and-version-round-trip-and-delete`
/// and
/// `bedrock__cloudformation.deploy-bedrock-automated-reasoning-policy-invalid-variable-type-rejected-and-rolled-back`
/// are DEPLOYED with their variables typed over the primitive names below — the documented short
/// names and the longer spellings of the same primitives, written in whatever case their author
/// chose — while the one policy of that second check typed `STRING` is REFUSED with
/// [`undefined_variable_type_message`]'s sentence. So the names are these, a name is read
/// WITHOUT regard to case (`AutomatedReasoningPolicyDefinitionTypeName` admits either case for
/// one name, so `BOOL` and `bool` name the one built-in), and a name outside them names a CUSTOM
/// type — the policy author's own, read as spelled, since what makes it resolve is the
/// definition declaring it. A recording of a policy this service refuses a further name for is
/// what would narrow the list.
pub const AUTOMATED_REASONING_POLICY_BUILT_IN_VARIABLE_TYPES: &[&str] = &[
    "bool",
    "boolean",
    "decimal",
    "double",
    "enum",
    "float",
    "int",
    "integer",
    "long",
    "number",
    "real",
];

/// The `ValidationException` message a policy definition declaring a variable of a type the
/// definition does not define is refused with, or `None` where every variable's type is one
/// the policy defines.
///
/// A variable's type has to RESOLVE for the definition to be formal logic at all: a rule over a
/// variable of an unknown type constrains nothing, so a policy carrying one would validate
/// every response it was asked about. The resolvable types are the built-in ones
/// ([`AUTOMATED_REASONING_POLICY_BUILT_IN_VARIABLE_TYPES`]) and the enum-based custom types the
/// definition's own `types` declare, which is why the check is over the definition as a whole
/// rather than over one variable.
///
/// RECORDED wording: Amazon Bedrock names the VARIABLE, in double quotes, and says its type is
/// not defined — it names neither the type the declaration spelled nor the types that would
/// have resolved, so the variable's name is the message's one variable part.
#[must_use]
pub fn undefined_variable_type_message(
    definition: Option<&AutomatedReasoningPolicyDefinition>,
) -> Option<String> {
    let definition = definition?;
    let declared: Vec<&str> = definition
        .types
        .iter()
        .flatten()
        .map(|declared| declared.name.as_str())
        .collect();
    definition
        .variables
        .iter()
        .flatten()
        .find(|variable| {
            let named = variable.r#type.as_str();
            let lowered = named.to_lowercase();
            let resolves = AUTOMATED_REASONING_POLICY_BUILT_IN_VARIABLE_TYPES
                .contains(&lowered.as_str())
                || declared.contains(&named);
            !resolves
        })
        .map(|variable| format!("Variable \"{}\" uses a type that is not defined.", variable.name))
}

/// The `ValidationException` message a policy definition that is structurally well formed but
/// is NOT a valid policy is refused with, WORD FOR WORD.
///
/// RECORDED behaviour: Amazon Bedrock states that the policy is not valid and nothing else —
/// neither the rule that broke, nor the concept that did not resolve, nor the member that
/// carried the definition — so the sentence is entirely fixed text and a diagnosis of the
/// defect in its place is a different error on the wire.
pub const AUTOMATED_REASONING_POLICY_NOT_VALID: &str = "Policy is not valid.";

/// The words a rule expression may carry BESIDE the concepts its own definition declares: the
/// logic language's own operators, quantifiers and literals.
///
/// `AutomatedReasoningPolicyDefinitionRule$expression` is "the formal logic expression of the
/// rule" and the rule itself is documented as an if-then statement over the policy's concepts
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyDefinitionRule")`), so every
/// NAME an expression carries is either one the definition declares or one of the language's
/// own words — the connectives and quantifiers of first-order logic, the boolean literals, and
/// the arithmetic words an expression over `int` and `real` variables needs. The model declares
/// no member listing them, so they are stated here, read without regard to case.
const AUTOMATED_REASONING_POLICY_EXPRESSION_WORDS: &[&str] = &[
    "abs", "and", "ceil", "div", "else", "exists", "false", "floor", "forall", "if", "iff",
    "implies", "in", "is", "let", "max", "min", "mod", "not", "null", "or", "then", "true",
    "xor",
];

/// The `ValidationException` message a policy definition that is not a VALID policy is refused
/// with, or `None` for a definition whose every rule is formal logic over the concepts the
/// definition declares.
///
/// A policy definition is "the formal logic rules, variables, and custom variable types that
/// define an Automated Reasoning policy"
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyDefinition")`), so a definition
/// is a policy only where that logic can be read:
///
/// * each name the definition DECLARES has to denote one thing — two variables, two custom
///   types, two values of one type or two rules under one id leave the definition saying two
///   things under one name, which is no single policy;
/// * each rule's `expression` has to be ONE expression: its parentheses close, and no group of
///   it is empty ([`unreadable_expression`]);
/// * each WORD a rule's `expression` names has to be one of the words of a name the definition
///   declares — a variable's, a custom type's, or a value one of those types enumerates — or one
///   of the language's own words ([`names_an_undeclared_concept`]), since a rule over a concept
///   the policy does not have constrains nothing a response could be checked against.
///
/// A definition breaking any of them is no policy Amazon Bedrock could reason with, so the
/// write carrying it is refused before it lands — which is also what keeps a policy's stored
/// definition one a later build, test or read runs against.
///
/// WHICH sentence states the refusal follows from whether the defect can be placed at one
/// declaration: a rule naming a concept the definition does not declare is reported AS THAT
/// RULE ([`undeclared_rule_name_message`]), as a variable of an undefined type is reported as
/// that variable ([`undefined_variable_type_message`]), while a definition that says two
/// things under one name or carries an expression that cannot be read at all is refused with
/// the fixed sentence that states nothing but the verdict
/// ([`AUTOMATED_REASONING_POLICY_NOT_VALID`]).
///
/// The rules are read over `expression` alone. `alternateExpression` is "the human-readable
/// form of the rule expression, often in natural language", so the names in it are prose
/// rather than references and it is held to none of this.
#[must_use]
pub fn invalid_policy_definition_message(
    definition: Option<&AutomatedReasoningPolicyDefinition>,
) -> Option<String> {
    let definition = definition?;
    // Every WORD of every name the definition declares. A declared name may be several words
    // (`AutomatedReasoningPolicyDefinitionVariableName` admits `^\p{L}[\p{L}\p{M}0-9_]*(
    // [\p{L}\p{M}0-9_]+)*$`), while the names an expression carries are read word by word, so
    // the declaration is held in the same form the reading produces.
    let mut declared: BTreeSet<&str> = BTreeSet::new();
    for variable in definition.variables.iter().flatten() {
        declared.extend(variable.name.split(' '));
    }
    for declared_type in definition.types.iter().flatten() {
        declared.extend(declared_type.name.split(' '));
        for value in &declared_type.values {
            declared.extend(value.value.split(' '));
        }
    }
    if declares_one_name_twice(definition) {
        return Some(AUTOMATED_REASONING_POLICY_NOT_VALID.to_string());
    }
    // The RULE that broke, named: a rule whose expression carries a name the definition does
    // not declare is reported as that rule ([`undeclared_rule_name_message`]), which is the
    // diagnosis Amazon Bedrock answers for it. The rules are read in the order the definition
    // states them, so the rule a refusal names is the first one that is not formal logic over
    // the policy's own concepts.
    if let Some(rule) = definition
        .rules
        .iter()
        .flatten()
        .find(|rule| names_an_undeclared_concept(&rule.expression, &declared))
    {
        return Some(undeclared_rule_name_message(&rule.id));
    }
    definition
        .rules
        .iter()
        .flatten()
        .any(|rule| unreadable_expression(&rule.expression))
        .then(|| AUTOMATED_REASONING_POLICY_NOT_VALID.to_string())
}

/// What a write carrying a policy definition whose rule `rule_id` names a concept the
/// definition does not declare is refused with.
///
/// RECORDED wording: Amazon Bedrock names the RULE, in double quotes, and states that it uses
/// a name that is not defined or does not evaluate to a boolean value — one sentence for both
/// ways a rule's expression fails to be a constraint over the policy's concepts. The rule's id
/// is the message's one variable part, taken from the definition the request carried; neither
/// the name that did not resolve nor the names that would have resolved appears in it. Worded
/// like the sentence a variable of an undefined type is refused with
/// ([`undefined_variable_type_message`]): a defect this service can place is reported at the
/// declaration it is in, where [`AUTOMATED_REASONING_POLICY_NOT_VALID`] is what is left for a
/// definition whose defect is not one declaration's.
#[must_use]
pub fn undeclared_rule_name_message(rule_id: &str) -> String {
    format!(
        "Rule \"{rule_id}\" uses a name that is not defined or does not evaluate to a boolean \
         value."
    )
}

/// Whether `definition` declares one name twice: two variables, two custom types, two values
/// of one type, or two rules under one id.
///
/// Each of those names IDENTIFIES what it is written on — a rule names a variable by its name
/// and an annotation addresses a rule by its id — so a definition declaring one of them twice
/// says two things under one name, and which of them a rule is about cannot be read.
fn declares_one_name_twice(definition: &AutomatedReasoningPolicyDefinition) -> bool {
    repeats(
        definition
            .variables
            .iter()
            .flatten()
            .map(|variable| variable.name.as_str()),
    ) || repeats(
        definition
            .types
            .iter()
            .flatten()
            .map(|declared| declared.name.as_str()),
    ) || repeats(definition.rules.iter().flatten().map(|rule| rule.id.as_str()))
        || definition.types.iter().flatten().any(|declared| {
            repeats(declared.values.iter().map(|value| value.value.as_str()))
        })
}

/// Whether `names` carries one name twice.
fn repeats<'a>(names: impl Iterator<Item = &'a str>) -> bool {
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    names.into_iter().any(|name| !seen.insert(name))
}

/// A quoted literal of a rule expression: the text between a pair of quotes, which carries
/// characters rather than logic — the parentheses in it are not groups and the words in it name
/// no concept. Read with the maintained regular-expression engine rather than with a scan
/// written here, so one request buys one bounded, linear pass over the text.
static QUOTED_LITERAL: ::std::sync::LazyLock<::regex::Regex> = ::std::sync::LazyLock::new(|| {
    ::regex::Regex::new("\"[^\"]*\"|'[^']*'").expect("the quoted-literal expression compiles")
});

/// A group of a rule expression that holds nothing: an operand that is nothing at all.
static EMPTY_GROUP: ::std::sync::LazyLock<::regex::Regex> = ::std::sync::LazyLock::new(|| {
    ::regex::Regex::new(r"\(\s*\)").expect("the empty-group expression compiles")
});

/// One WORD of a name, in the form the MODEL declares a name in: every name of a policy
/// definition — a variable's, a custom type's, a type value's — targets a shape whose
/// `@pattern` is `^\p{L}[\p{L}\p{M}0-9_]*( [\p{L}\p{M}0-9_]+)*$`
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyDefinitionVariable")`), so a word
/// of a name opens with a letter and carries letters, marks, digits and underscores. What is
/// read as naming something is therefore what the model admits as a name, not a form taken from
/// one expression.
///
/// A numeric literal matches none of this — it opens with no letter — so it names nothing, and
/// the digits and letters inside one are part of the literal rather than a word of their own.
static NAME_WORD: ::std::sync::LazyLock<::regex::Regex> = ::std::sync::LazyLock::new(|| {
    ::regex::Regex::new(r"[0-9]*\.?[0-9]+(?:[eE][-+]?[0-9]+)?|\p{L}[\p{L}\p{M}0-9_]*")
        .expect("the name-word expression compiles")
});

/// Whether `expression` is not ONE readable expression: a group of it does not close, a group
/// closes that was never opened, or a group holds nothing.
///
/// The parentheses of a formal logic expression are what say which operator an operand belongs
/// to, so a text whose groups do not close states no constraint at all, whatever its names are.
/// Read outside quoted literals ([`QUOTED_LITERAL`]), and by counting rather than by descending,
/// so a deeply nested text costs one pass and no stack.
fn unreadable_expression(expression: &str) -> bool {
    let logic = QUOTED_LITERAL.replace_all(expression, " ");
    if EMPTY_GROUP.is_match(&logic) {
        return true;
    }
    let mut depth: i64 = 0;
    for character in logic.chars() {
        match character {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth < 0 {
                    return true;
                }
            }
            _ => {}
        }
    }
    depth != 0
}

/// Whether `expression` names a concept that is not among `declared` — the words of the names
/// the definition declares — and not one of the language's own words
/// ([`AUTOMATED_REASONING_POLICY_EXPRESSION_WORDS`]).
///
/// The names are read with [`NAME_WORD`], so what counts as naming something is what the model
/// admits as a name; the quoted literals are taken out first, their text being characters rather
/// than references.
fn names_an_undeclared_concept(expression: &str, declared: &BTreeSet<&str>) -> bool {
    let logic = QUOTED_LITERAL.replace_all(expression, " ");
    NAME_WORD.find_iter(&logic).any(|named| {
        let named = named.as_str();
        named.starts_with(|first: char| first.is_alphabetic())
            && !declared.contains(named)
            && !AUTOMATED_REASONING_POLICY_EXPRESSION_WORDS
                .contains(&named.to_lowercase().as_str())
    })
}

/// Every name a rule `expression` REFERENCES: the words it names outside its quoted literals,
/// each whole quoted literal's text, and the words inside those literals.
///
/// The words are read with [`NAME_WORD`], so what counts as naming something is what the model
/// admits as a name, exactly as [`names_an_undeclared_concept`] reads them. The quoted literals
/// are referenced TOO rather than taken out, because a type's VALUE is written as one where a
/// rule compares against it, so the text between the quotes is how that value is named; a value
/// whose name is several words is therefore matched whole as well as word by word.
///
/// What a read of this set answers is "is this declared name written anywhere in this rule",
/// which is how the quality of a definition is reported over its own text
/// ([`super::definition_quality_report`]) — a syntactic reading, and the only one a definition's
/// text supports without reasoning about what its logic MEANS.
#[must_use]
pub fn expression_references(expression: &str) -> BTreeSet<String> {
    let mut references: BTreeSet<String> = NAME_WORD
        .find_iter(expression)
        .map(|named| named.as_str())
        .filter(|named| named.starts_with(|first: char| first.is_alphabetic()))
        .map(ToString::to_string)
        .collect();
    for literal in QUOTED_LITERAL.find_iter(expression) {
        let text = literal.as_str();
        let text = &text[1..text.len().saturating_sub(1)];
        if !text.is_empty() {
            references.insert(text.to_string());
        }
    }
    references
}

/// Whether `name` — a variable's, a custom type's or a type value's, which the model admits as
/// one or more words — is referenced by `references` ([`expression_references`]): written whole,
/// or with every word of it written.
#[must_use]
pub fn is_referenced(name: &str, references: &BTreeSet<String>) -> bool {
    references.contains(name) || name.split(' ').all(|word| references.contains(word))
}

/// What a request addressing an Automated Reasoning policy this account holds no record of
/// answers as its `ResourceNotFoundException` message: a read of the policy, or a call that
/// reads or writes one of its children.
///
/// RECORDED behaviour, and a message with NO variable parts: Amazon Bedrock reports that the
/// policy is not there and names neither the ARN the request carried nor the account it
/// looked in, so the wording is the whole requirement. Worded as its sibling
/// [`AUTOMATED_REASONING_POLICY_VERSION_NOT_FOUND`] is, which reports the missing VERSION of
/// a policy that IS there. The writes of the POLICY ITSELF and the calls that START a
/// workflow on it word this same error class their own way
/// ([`AUTOMATED_REASONING_POLICY_NOT_FOUND_ON_WRITE`]), and so do the LISTINGS of the policies
/// and of one policy's children
/// ([`AUTOMATED_REASONING_POLICY_NOT_FOUND_ON_LISTING`]).
pub const AUTOMATED_REASONING_POLICY_NOT_FOUND: &str = "Policy does not exist";

/// What a write of the POLICY ITSELF — `UpdateAutomatedReasoningPolicy` rewriting its draft,
/// `DeleteAutomatedReasoningPolicy` removing it — and a call that STARTS a workflow on it —
/// `StartAutomatedReasoningPolicyBuildWorkflow` starting a build of the policy,
/// `StartAutomatedReasoningPolicyTestWorkflow` starting the run of its tests — answer as
/// their `ResourceNotFoundException` message for an `AutomatedReasoningPolicyArn` this
/// account holds no policy under.
///
/// RECORDED behaviour, and a message with NO variable parts like its sibling
/// [`AUTOMATED_REASONING_POLICY_NOT_FOUND`]: Amazon Bedrock words this error class PER
/// OPERATION, so the sentences are held apart here rather than one standing for the others,
/// and which operation answers which is read off the corpus and not off the kind of call it
/// is. The calls that READ the policy, and the ones that read or write a CHILD of it — its
/// tests, its build workflows, its versions — report the absent policy in the other
/// sentence.
pub const AUTOMATED_REASONING_POLICY_NOT_FOUND_ON_WRITE: &str = "Policy was not found";

/// What an operation that LISTS resources — the policies themselves, filtered by `policyArn`,
/// or the children of one policy named by it — answers as its `ResourceNotFoundException`
/// message when that ARN names a policy this account holds no record of.
///
/// RECORDED behaviour, and a message with NO variable parts like its two siblings
/// [`AUTOMATED_REASONING_POLICY_NOT_FOUND`] and
/// [`AUTOMATED_REASONING_POLICY_NOT_FOUND_ON_WRITE`]: Amazon Bedrock words this error class
/// per operation, and a LISTING words it as a terminated sentence — the same words a read of
/// the policy answers, carrying the full stop that read's wording does not. Recorded from the
/// listing of the policies and from the listing of one policy's build workflows, so what
/// carries the full stop is the KIND of call rather than one operation: every listing of this
/// resource and its children answers it, while a read of one policy, of one child, or a write
/// keeps its own sentence. The three sentences are held apart here, one per wording, rather
/// than one standing for the others, so changing what an operation answers never silently
/// changes what another one answers.
pub const AUTOMATED_REASONING_POLICY_NOT_FOUND_ON_LISTING: &str = "Policy does not exist.";

/// One stored Automated Reasoning policy test: the identity
/// `CreateAutomatedReasoningPolicyTestCase` minted, and the sample input and expected
/// outcome every later read of that test reports.
///
/// Every member is held exactly as the request carried it, because the test is what a
/// policy is validated against: `guardContent` and `queryContent` are opaque text whose
/// characters are the test, so they are stored byte for byte rather than normalised.
#[derive(Debug, Clone)]
pub struct AutomatedReasoningPolicyTestCaseRecord {
    /// `testCaseId` — the `^[0-9A-Z]{12}$` identity minted by
    /// [`ComAmazonawsBedrockAmazonbedrockcontrolplaneserviceState::mint_automated_reasoning_policy_test_case_id`].
    pub id: String,
    /// `guardContent` — the output content the policy validates, as the request spelled it.
    pub guard_content: String,
    /// `queryContent` — the query that produced that content, absent when the request
    /// carried none.
    pub query_content: Option<String>,
    /// `expectedAggregatedFindingsResult` — the `AutomatedReasoningCheckResult` the test
    /// expects. Required on the create, so a stored test always carries one.
    pub expected_aggregated_findings_result: String,
    /// `confidenceThreshold` — the minimum translation confidence this test validates at,
    /// absent when the request carried none.
    pub confidence_threshold: Option<f64>,
    pub created_at: SystemTime,
    /// When the test was last written. The creation instant until an update rewrites it.
    pub updated_at: SystemTime,
    /// The `clientRequestToken` the write this test currently holds was made under, when
    /// that write was an UPDATE that carried one, and `None` while the test still holds
    /// what the create wrote.
    ///
    /// `UpdateAutomatedReasoningPolicyTestCase$clientRequestToken` is an
    /// `@idempotencyToken` whose purpose is that "the operation completes no more than one
    /// time", so the token that produced the current write is kept WITH that write: a
    /// retried update carries it beside the `lastUpdatedAt` the retried request was built
    /// from, which the landed write has already moved past. Holding it here — rather than
    /// in a map beside the store — is what lets the retry be recognised and ignored, and
    /// makes the token go with the test when the test is deleted.
    pub update_client_request_token: Option<String>,
}

/// `AutomatedReasoningPolicyTestRunStatus$NOT_STARTED` — the status a stored test carries in a
/// listing of a build workflow's results when no test workflow has run it against that build
/// workflow yet, so there is no run to report
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyTestRunStatus")`).
pub const TEST_RUN_STATUS_NOT_STARTED: &str = "NOT_STARTED";

/// `AutomatedReasoningPolicyTestRunStatus$SCHEDULED` — the status a test run that a test
/// workflow has just accepted carries, before the clock owes it its completion
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyTestRunStatus")`).
pub const TEST_RUN_STATUS_SCHEDULED: &str = "SCHEDULED";

/// `AutomatedReasoningPolicyTestRunStatus$COMPLETED` — the terminal status the clock owes a
/// scheduled test run [`TEST_RUN_COMPLETE_AFTER`] from the workflow that scheduled it.
pub const TEST_RUN_STATUS_COMPLETED: &str = "COMPLETED";

/// `AutomatedReasoningPolicyTestRunStatus$FAILED` — the other terminal status the enum
/// admits. Nothing in this emulator moves a run to it, and it is named here so
/// [`AutomatedReasoningPolicyTestRunRecord::is_active`] decides on the whole set of
/// terminal statuses rather than on the one this emulator produces.
pub const TEST_RUN_STATUS_FAILED: &str = "FAILED";

/// How long after `StartAutomatedReasoningPolicyTestWorkflow` accepts a test run its
/// `testRunStatus` is owed its move to [`TEST_RUN_STATUS_COMPLETED`].
///
/// The emulator's own span, chosen like [`BUILD_WORKFLOW_COMPLETE_AFTER`] rather than
/// documented by AWS: a run the workflow answers in a non-terminal status is owed a
/// transition, and the span is non-zero so a caller reading straight after the start still
/// sees the status that start recorded.
pub const TEST_RUN_COMPLETE_AFTER: Duration = Duration::from_millis(500);

/// One run of one stored test against one build workflow of its policy: what
/// `StartAutomatedReasoningPolicyTestWorkflow` schedules and
/// `GetAutomatedReasoningPolicyTestResult` reports.
///
/// A run is keyed by the TRIPLE `(policyArn, buildWorkflowId, testCaseId)` its read is
/// addressed by (`smithy_query(query="operation",operation="GetAutomatedReasoningPolicyTestResult")`),
/// so running the same test against two build workflows of a policy is two runs and
/// re-running it against one build workflow replaces that build workflow's run of it.
///
/// The test's own content is not copied here: a result reports the stored test
/// ([`AutomatedReasoningPolicyTestCaseRecord`]) beside the run, so there is only ever one
/// copy of a test whichever operation reads it.
///
/// `status` is a `&'static str` for the reason
/// [`AutomatedReasoningPolicyBuildWorkflowRecord::status`] is: it is a value this emulator
/// derives rather than one a request names.
#[derive(Debug, Clone)]
pub struct AutomatedReasoningPolicyTestRunRecord {
    /// The `AutomatedReasoningPolicyArn` of the policy whose test this run ran — the first
    /// third of the key this family's store is keyed by.
    pub policy_arn: String,
    /// The `buildWorkflowId` of the build workflow this run tested — the second third of
    /// that key.
    pub build_workflow_id: String,
    /// The `testCaseId` of the test this run ran — the last third of that key.
    pub test_case_id: String,
    /// `testRunStatus` (`AutomatedReasoningPolicyTestRunStatus`).
    pub status: &'static str,
    /// When [`Self::status`] is owed its move to [`TEST_RUN_STATUS_COMPLETED`], or `None`
    /// once it is terminal.
    ///
    /// The due INSTANT, not a timer, for the same reason
    /// [`AutomatedReasoningPolicyBuildWorkflowRecord::completed_due_at`] is one.
    pub completed_due_at: Option<SystemTime>,
    /// `updatedAt` — when this run last changed: the instant the workflow scheduled it
    /// until the clock moves its status.
    pub updated_at: SystemTime,
}

/// The test workflow a build workflow last accepted: the `clientRequestToken` that request
/// carried and the `testCaseIds` it selected (`None` when it named none, which selects
/// every test of the policy).
///
/// What `StartAutomatedReasoningPolicyTestWorkflow` recognises a request it has already
/// accepted by, which is why the selection is held beside the token: a request naming other
/// tests asks for other work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AcceptedAutomatedReasoningPolicyTestWorkflow {
    /// `clientRequestToken`, as the accepted request carried it.
    pub client_request_token: String,
    /// `testCaseIds`, as that request carried it.
    pub test_case_ids: Option<Vec<String>>,
}

impl AutomatedReasoningPolicyTestRunRecord {
    /// One run of `test_case_id` against `build_workflow_id`, as the test workflow that
    /// accepted it at `now` leaves it: the ONE place a run's initial state is written, so a
    /// fresh run and a re-run start alike (both go on through [`Self::schedule`]).
    #[must_use]
    pub fn scheduled(
        policy_arn: &str,
        build_workflow_id: &str,
        test_case_id: &str,
        now: SystemTime,
    ) -> Self {
        let mut record = Self {
            policy_arn: policy_arn.to_string(),
            build_workflow_id: build_workflow_id.to_string(),
            test_case_id: test_case_id.to_string(),
            status: TEST_RUN_STATUS_SCHEDULED,
            completed_due_at: None,
            updated_at: now,
        };
        record.schedule(now);
        record
    }

    /// Whether this run is still running, so the build workflow it is testing is in use by
    /// it: only a terminal status frees that build workflow for another test workflow.
    #[must_use]
    pub fn is_active(&self) -> bool {
        !matches!(
            self.status,
            TEST_RUN_STATUS_COMPLETED | TEST_RUN_STATUS_FAILED
        )
    }

    /// Materialise the status transition the clock has already made due at `now`: the
    /// completion the workflow that scheduled this run owes it.
    ///
    /// The only write a reporting operation on this resource makes: it was owed at the due
    /// instant even if nobody had called, which is why that instant — not `now` — is the
    /// one the run reports as its last update.
    pub fn settle(&mut self, now: SystemTime) {
        if let Some(due) = self.completed_due_at.filter(|due| now >= *due) {
            self.status = TEST_RUN_STATUS_COMPLETED;
            self.completed_due_at = None;
            self.updated_at = due;
        }
    }

    /// Schedule this run as of `now`: the write
    /// `StartAutomatedReasoningPolicyTestWorkflow` makes, for a run it has just accepted
    /// and for one it is re-running.
    pub fn schedule(&mut self, now: SystemTime) {
        self.status = TEST_RUN_STATUS_SCHEDULED;
        self.completed_due_at = Some(now + TEST_RUN_COMPLETE_AFTER);
        self.updated_at = now;
    }
}
