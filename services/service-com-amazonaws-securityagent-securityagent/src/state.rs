// SPDX-License-Identifier: CC0-1.0

//! Engine state for the com-amazonaws-securityagent-securityagent service.
//!
//! The Application records every application operation reads and writes live here, so
//! `CreateApplication`, `GetApplication`, `ListApplications`, `UpdateApplication` and
//! `DeleteApplication` all see one copy of each resource. The private connection records
//! `CreatePrivateConnection`, `DescribePrivateConnection` and `ListPrivateConnections`
//! share live here for the same reason, and so do the target domain records:
//! `CreateTargetDomain` writes one and `BatchGetTargetDomains` reads that same record
//! back — including the outcome of the ownership check `VerifyTargetDomain` starts on
//! it, which is stored on the record and so reads the same through every operation that
//! projects it.
//!
//! The agent space records sit beside them in the same struct, so `CreateAgentSpace`
//! and `BatchGetAgentSpaces` — and every agent space operation implemented after them —
//! read ONE copy of each agent space.
//!
//! The tags of a resource live ON that resource's record (its `tags` map), never in a
//! store of their own, so `TagResource`, `UntagResource` and `ListTagsForResource` read
//! and write the same tags the resource's create persisted and a resource's tags go away
//! with it; `mod tags` below is only how a `resourceArn` names the record that holds
//! them.
//!
//! The artifacts uploaded into an agent space live here too, keyed by their own id and
//! carrying the id of the space that holds them, so `AddArtifact` writes one record and
//! `GetArtifact` — and every artifact operation implemented after it — reads back THAT
//! record rather than a second copy of it.
//!
//! The code review configurations created in an agent space live here too, keyed by
//! their own id and carrying the id of the space that holds them, so `CreateCodeReview`
//! writes one record and `BatchGetCodeReviews` — and every code review operation
//! implemented after it — reads back THAT record rather than a second copy of it.
//!
//! The code review JOBS started from each of those code reviews sit beside them, keyed
//! by their own id and carrying the ids of the review and the space they belong to, so
//! `StartCodeReviewJob` writes one record and `BatchGetCodeReviewJobs` — and every code
//! review job operation implemented after it — reads back THAT record, including the
//! terminal status the clock owes the job, rather than a second copy of it.
//!
//! The pentest configurations created in an agent space live here too, and beside them
//! the pentest JOBS started from each, keyed by their own ids, so `CreatePentest`,
//! `StartPentestJob`, `StopPentestJob`, `ResumePentestJob` and the batch reads — and
//! every pentest operation implemented after them — read and write ONE copy of each
//! pentest and of each job.
//!
//! The threat models created in an agent space live here too, keyed by their own id and
//! carrying the id of the space that holds them, so `CreateThreatModel` writes one record
//! and `BatchGetThreatModels` — and every threat model operation implemented after them —
//! read back THAT record rather than a second copy of it.
//!
//! The threat model JOBS started from each of those threat models sit beside them, keyed by
//! their own id and carrying the ids of the threat model and the space they belong to, so
//! `StartThreatModelJob` writes one record and `BatchGetThreatModelJobs` — and every threat
//! model job operation implemented after them — read back THAT record, including the
//! terminal status the clock owes the job, rather than a second copy of it.
//!
//! The threats created under those jobs sit beside them, keyed by their own id and carrying
//! the ids of the job and the space they belong to, so `CreateThreat` writes one record and
//! `BatchGetThreats` — and every threat operation implemented after them — read back THAT
//! record rather than a second copy of it.
//!
//! The security requirement packs live here for the same reason:
//! `CreateSecurityRequirementPack`, `GetSecurityRequirementPack`,
//! `ListSecurityRequirementPacks` — and every pack operation implemented after them —
//! read and write ONE copy of each pack record.
//!
//! The security requirements a pack holds live beside the packs, keyed by the pair of
//! the owning `packId` and the requirement's own name, so
//! `BatchCreateSecurityRequirements` writes one record and
//! `BatchGetSecurityRequirements` and `ListSecurityRequirements` — and every requirement
//! operation implemented after them — read back THAT record rather than a second copy of
//! it.
//!
//! The helpers below (identity minting, the IdC application ARN, the account's network,
//! the modelled projections and the pagination cursor codec) are shared by those
//! handlers rather than duplicated per operation.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, SystemTime};

use sha2::{Digest, Sha256};

/// The content every AWS managed pack ships with, which the catalog table below points
/// each of its entries at. Re-exported, so a caller that reads the catalog reads the
/// requirements beside it through this one module.
mod aws_managed_requirements;

pub use aws_managed_requirements::*;

/// The AWS resources an agent space is associated with: how a supplied reference is
/// normalised into the stored record, and the one projection every agent space response
/// reports them through. Re-exported, so a handler reaches them through this one module
/// like every other part of an agent space.
mod agent_space_resources;

pub use agent_space_resources::*;

/// The code review configurations an agent space holds, their stored record and the one
/// projection every code review response is answered from. Re-exported, so a handler
/// reaches them through this one module like every other resource of this service.
mod code_reviews;

pub use code_reviews::*;

/// The lifecycle vocabulary every job class of this service shares: the `JobStatus`
/// values and the span a clock-owed change of status takes. Re-exported, so a handler of
/// any job reaches them through this one module.
mod jobs;

pub use jobs::*;

/// The code review jobs started from a stored code review, their record and the one
/// projection every code review job response is answered from. Re-exported, so a handler
/// reaches them through this one module like every other resource of this service.
mod code_review_jobs;

pub use code_review_jobs::*;

/// The pentests an agent space holds, the pentest jobs started from them, their stored
/// records and the projections every pentest and pentest job response is answered from.
/// Re-exported, so a handler reaches them through this one module like every other
/// resource of this service.
mod pentests;

pub use pentests::*;

/// The threat models an agent space holds, their stored record and the one projection
/// every threat model response is answered from. Re-exported, so a handler reaches them
/// through this one module like every other resource of this service.
mod threat_models;

pub use threat_models::*;

/// The threat model jobs started from a stored threat model, their record and the one
/// projection every threat model job response is answered from. Re-exported, so a handler
/// reaches them through this one module like every other resource of this service.
mod threat_model_jobs;

pub use threat_model_jobs::*;

/// The threats created under a stored threat model job, their record and the one
/// projection every threat response is answered from. Re-exported, so a handler reaches
/// them through this one module like every other resource of this service.
mod threats;

pub use threats::*;

/// How a `resourceArn` names the resource whose tags the tagging API reads and writes.
/// Re-exported, so a handler reaches it through this one module like every other
/// resource of this service.
mod tags;

pub use tags::*;

use crate::ops::types::{
    AgentSpace, AgentSpaceSummary, ApplicationSummary, Artifact, ArtifactMetadataItem,
    ArtifactSummary, Assets, BatchCreateSecurityRequirementResult,
    BatchGetSecurityRequirementResult, CodeReviewSettings, DnsVerification, HttpVerification,
    IdCConfiguration, PrivateConnectionSummary, SecurityRequirementPackSummary,
    SecurityRequirementSummary, TargetDomain, TargetDomainSummary, VerificationDetails,
};

/// The region every value this service derives from the request's region carries when
/// the request arrived without a SigV4 credential scope to read one from.
pub const DEFAULT_REGION: &str = "us-east-1";

/// How many summary entries one listing page holds when the caller asks for no page
/// size. Shared by every paginated listing of this service (`ListApplications`,
/// `ListSecurityRequirementPacks`, `ListPrivateConnections`), which all take the one
/// modelled `MaxResults` shape.
///
/// CHOSEN, not cited: `MaxResults` carries neither `@default` nor `@range` in the
/// model, so nothing pins this value. It only bounds the size of one response.
pub const DEFAULT_MAX_RESULTS: i32 = 100;

/// The most summary entries one listing page can hold, whatever the caller asks for.
///
/// RECORDED, not modelled: `MaxResults` carries no `@range` in the model, so nothing is
/// refused at the boundary, but the recorded refusal of a target domain listing asked for
/// one entry past this number states the service's own page-size limit, and it is this
/// number ([`page_size_limit_exceeded`] is that sentence). The listings whose page size
/// this emulator has no recording for CLAMP a larger request to the same ceiling and carry
/// a `nextToken`, so no record becomes unreachable; the target domain listing refuses it
/// (see `crate::ops::list_target_domains`), as the recording shows.
pub const MAX_PAGE_SIZE: i32 = 100;

/// The sentence this service states when a listing is asked for more entries in one page
/// than it serves, naming the limit ([`MAX_PAGE_SIZE`]) the request went past.
///
/// RECORDED, not modelled: the model declares no bound on `MaxResults` and no error on the
/// listings, and the recorded 400 for a page size one past the limit states this sentence —
/// the service's own prose, naming the limit rather than the member, with the limit as its
/// only variable part.
pub fn page_size_limit_exceeded() -> String {
    format!("Limit cannot exceed {MAX_PAGE_SIZE}")
}

/// The sentence this service states when a listing is asked for a page that cannot hold an
/// entry at all, naming the smallest page size it serves.
///
/// CHOSEN, not recorded: the corpus carries no listing asked for a page size below one, so
/// this sentence is this emulator's, worded like the recorded limit sentence above because
/// it refuses the same member for the same reason — the page size asked for is outside the
/// range a page can have.
pub fn page_size_below_minimum() -> String {
    format!("Limit cannot be less than {MIN_PAGE_SIZE}")
}

/// The fewest summary entries one listing page may be asked for: a page that holds nothing
/// yet carried a cursor would be a client loop that never terminates.
pub const MIN_PAGE_SIZE: i32 = 1;

/// The most applications this emulator stores for the account before
/// `CreateApplication` answers the service's `ServiceQuotaExceededException`.
///
/// CHOSEN, not cited: the real service's application quota is not in the model. It is
/// set far above any plausible client's application count, so normal use never meets
/// it, while the store a caller can grow stays bounded.
pub const MAX_APPLICATIONS: usize = 1_000;

/// The `applicationName` this service assigns every application it creates.
///
/// RECORDED, not modelled: `CreateApplication` takes no name member at all
/// (`smithy_query(query="operation",operation="CreateApplication")` — `idcInstanceArn`,
/// `roleArn`, `defaultKmsKeyId`, `tags`), so the name is the SERVICE's to choose and not
/// the caller's, and the recorded reads of two applications created independently, under
/// different ids, both report this one name: the name of the IAM Identity Center
/// application this service registers for an application. So the name is a fixed
/// service-assigned one rather than a value that varies per record — which is what a
/// client that displays or keys on it relies on.
pub const APPLICATION_NAME: &str = "SecurityAgent";

/// The suffix every application `domain` carries, after the label that names the
/// application itself.
///
/// RECORDED, not modelled: `ApplicationDomain` is "Domain where the application is
/// available." and carries no `@pattern`
/// (`smithy_query(query="shape",shape="ApplicationDomain")`), and the recorded domain of
/// an application is its `applicationId` followed by this suffix. The suffix names no
/// Region: an application is reached under ONE global name, so the same record reports
/// the same domain whichever Region a call that reads it was signed for.
pub const APPLICATION_DOMAIN_SUFFIX: &str = "securityagent.global.app.aws";

/// The `domain` of the application `application_id` names: that application's own label,
/// then the service's fixed global suffix ([`APPLICATION_DOMAIN_SUFFIX`]).
///
/// Stated here once, so the create that stores a domain on the record and every read that
/// projects it cannot disagree about the form.
pub fn application_domain(application_id: &str) -> String {
    format!("{application_id}.{APPLICATION_DOMAIN_SUFFIX}")
}

/// The sentence a refusal of an application the account does not hold states, for the
/// `applicationId` the request named.
///
/// RECORDED, not modelled: no error is declared on the application operations in the
/// model, and the recorded 404 for an `applicationId` that resolves to nothing carries
/// this sentence — fixed text naming the resource class, then the caller's own identifier
/// echoed back in the refusal of it, which is the sentence's only variable part. Stated
/// here once, so every operation that fails to resolve an application answers the same
/// sentence.
pub fn application_not_found(application_id: &str) -> String {
    format!("Application not found: {application_id}")
}

/// The sentence `CreateApplication` states when the request carries no `roleArn` to
/// create the application with.
///
/// RECORDED, not modelled: `CreateApplicationRequest$roleArn` is not `@required` in the
/// model (`smithy_query(query="operation",operation="CreateApplication")`), but the
/// recorded 400 for a request that carries none states this sentence — wholly fixed, with
/// no variable part — so the service enforces the member at runtime. Stated here once,
/// beside the other sentences this service words its refusals with.
pub const ROLE_ARN_REQUIRED: &str = "roleArn is required and cannot be empty.";

/// The most target domains this emulator stores for the account before
/// `CreateTargetDomain` answers the service's `ServiceQuotaExceededException`.
///
/// CHOSEN, not cited, for the same reason as [`MAX_APPLICATIONS`]: the real service's
/// target domain quota is not in the model. It is set far above any plausible client's
/// domain count, so normal use never meets it, while the store a caller can grow stays
/// bounded.
pub const MAX_TARGET_DOMAINS: usize = 1_000;

/// The sentence a refusal of a target domain the account does not hold states.
///
/// RECORDED, not modelled: the recorded 404 for an unknown `targetDomainId` carries this
/// sentence, which is wholly FIXED — it names the resource CLASS and carries no value from
/// the request, so a refusal cannot echo a caller's own identifier back — and it is stated
/// here once, so every operation that fails to resolve a target domain answers the same
/// sentence rather than the documentation of the error class.
pub const TARGET_DOMAIN_NOT_FOUND: &str = "The specified target domain does not exist.";

/// The longest a `targetDomainName` may be.
///
/// NOT chosen: `targetDomainName` carries no `@length` in the model, but the operation
/// registers a web domain, and a DNS name is at most 253 characters in presentation
/// form (RFC 1035 §2.3.4 with RFC 1123 §2.1).
pub const MAX_DOMAIN_NAME_LEN: usize = 253;

/// The longest one dot-separated label of a `targetDomainName` may be — 63 characters
/// (RFC 1035 §2.3.4).
pub const MAX_DOMAIN_LABEL_LEN: usize = 63;

/// The `DomainVerificationMethod` that verifies ownership through a DNS TXT record
/// (source: `smithy_query(query="shape",shape="DomainVerificationMethod")`).
pub const VERIFICATION_METHOD_DNS_TXT: &str = "DNS_TXT";

/// The `DomainVerificationMethod` that verifies ownership through an HTTP route.
pub const VERIFICATION_METHOD_HTTP_ROUTE: &str = "HTTP_ROUTE";

/// The `DomainVerificationMethod` that verifies ownership by IP from a private VPC.
pub const VERIFICATION_METHOD_PRIVATE_VPC: &str = "PRIVATE_VPC";

/// Every value the `DomainVerificationMethod` enum admits, in the model's order
/// (source: `smithy_query(query="shape",shape="DomainVerificationMethod")`), so a
/// value outside the enum is refused rather than stored and read back as a method
/// with no challenge.
pub const VERIFICATION_METHOD_VALUES: [&str; 3] = [
    VERIFICATION_METHOD_DNS_TXT,
    VERIFICATION_METHOD_HTTP_ROUTE,
    VERIFICATION_METHOD_PRIVATE_VPC,
];

/// The `TargetDomainStatus` a registered target domain carries while its ownership is
/// not yet proven (source: the `PENDING` value's own doc, "Domain verification is
/// pending").
///
/// A registration does NOT leave this status on a timer: ownership is proven by
/// something the domain's owner publishes, so the status moves only once an ownership
/// CHECK has been made, which is what `VerifyTargetDomain` starts.
pub const TARGET_DOMAIN_STATUS_PENDING: &str = "PENDING";

/// The `TargetDomainStatus` an ownership check leaves a target domain in when the
/// check could not read the proof the domain's owner was asked to publish (source: the
/// `UNREACHABLE` value's own doc, "Domain is unreachable for verification").
///
/// Every challenge this service issues lives ON the domain — a record in its DNS zone,
/// a document its web server serves, an address reached from the private VPC — and
/// nothing of that is reachable from inside this emulator, which makes no outbound
/// request and holds no domain's zone. So a check this emulator makes reads no proof,
/// and the one status that states that is this one: `VERIFIED` would claim a proof
/// nothing read, `FAILED` would report a proof read and rejected, and `PENDING` would
/// hide a check that has already been made.
pub const TARGET_DOMAIN_STATUS_UNREACHABLE: &str = "UNREACHABLE";

/// How long after the `VerifyTargetDomain` call that starts it an ownership check takes
/// to settle, i.e. how long the domain stays `PENDING` before the check's outcome is
/// due.
///
/// CHOSEN, not cited: the model pins no duration for the check. It is non-zero, so a
/// caller that reads the domain straight after the call still sees the `PENDING` the
/// check runs in, and short enough that the outcome is due for any later call. The
/// outcome is materialised by the next call that reads the record (see
/// [`ComAmazonawsSecurityagentSecurityagentState::settle_target_domain_verifications`]),
/// never by a timer of its own.
pub const VERIFICATION_SETTLE_AFTER: Duration = Duration::from_secs(3);

/// The label prefixed onto the domain to name the TXT record a `DNS_TXT` target
/// domain's owner publishes.
///
/// RECORDED, not modelled: the model pins the record TYPE (`DNSRecordType` admits only
/// `TXT`) and says the details carry "the name of the DNS record to create for
/// verification", but not the label. The recorded `dnsRecordName` of a pending
/// `DNS_TXT` domain is this label prefixed onto the requested domain, and the label is
/// the actionable part of the response: a client that publishes the TXT record under
/// any other name publishes it where the real service never looks.
const DNS_CHALLENGE_LABEL: &str = "_aws_securityagent-challenge";

/// The type of that record. NOT chosen: `DNSRecordType` admits exactly one value,
/// `TXT` ("Currently, only TXT is supported").
const DNS_CHALLENGE_RECORD_TYPE: &str = "TXT";

/// The route an `HTTP_ROUTE` target domain's owner serves its verification document at.
///
/// RECORDED, not modelled: the model says the details carry "the HTTP route path where
/// the verification token must be served" without pinning the path. The recorded
/// `routePath` is this one FIXED, token-free relative path — the token travels beside
/// it in `httpRoute.token`, not inside the path — so every domain serves the challenge
/// at the same place, and a client wires its web server for a static `.json` document
/// rather than for a per-domain route.
const HTTP_CHALLENGE_ROUTE_PATH: &str = ".well-known/aws/securityagent-domain-verification.json";

/// The domain-separation prefix hashed into every verification token, so a token can
/// only ever stand for a target domain of this service.
const VERIFICATION_TOKEN_CONTEXT: &str = "securityagent-domain-verification:";

/// The most agent spaces this emulator stores for the account before
/// `CreateAgentSpace` answers the service's `ServiceQuotaExceededException`.
///
/// CHOSEN, not cited, for the same reason as [`MAX_APPLICATIONS`]: the real service's
/// agent space quota is not in the model. It is set far above any plausible client's
/// agent space count, so normal use never meets it, while the store a caller can grow
/// stays bounded.
pub const MAX_AGENT_SPACES: usize = 1_000;

/// The most target domains ONE agent space may be associated with.
///
/// CHOSEN, not cited: `TargetDomainIdList` carries no `@length` in the model, so nothing
/// pins this value. It bounds BOTH the list one create stores and the work every later
/// read of that record does — each associated id is expanded into the full stored target
/// domain record in the response's `targetDomains` — so neither the store nor one
/// response can be grown without end by a single request. It is set far above any
/// plausible client's association count, so normal use never meets it.
pub const MAX_AGENT_SPACE_TARGET_DOMAINS: usize = 100;

/// The sentence the AGENT SPACE API's own operations state when they refuse an agent
/// space the account does not hold.
///
/// RECORDED, not modelled: the recorded 404 an operation OF an agent space answers for
/// an `agentSpaceId` that resolves to nothing carries this sentence, which is wholly
/// FIXED — it names the resource CLASS under the name the service's own records use for
/// an agent space, and carries no value from the request, so such a refusal never echoes
/// a caller's own identifier back. An operation of a space's ARTIFACTS words the same
/// failure differently ([`artifact_agent_space_not_found`]), which is why this sentence
/// does not serve every path.
pub const AGENT_SPACE_NOT_FOUND: &str = "The specified agent instance does not exist.";

/// The sentence an artifact operation's refusal of an agent space the account does not
/// hold states, for the `agentSpaceId` the request named.
///
/// RECORDED, not modelled: this service words a not-found refusal per the PATH that
/// raises it, so the sentence the artifact sub-API answers when the space an artifact
/// would live in resolves to nothing is not the one the agent space API's own operations
/// answer ([`AGENT_SPACE_NOT_FOUND`]). Its fixed text names the resource class as
/// `AgentSpace` and its only variable part is the `agentSpaceId` taken from the request,
/// so a caller reading the refusal of a batch of uploads knows WHICH space was rejected.
/// Stated here once, so every artifact operation that fails to resolve the space it was
/// pointed at answers the same sentence.
pub fn artifact_agent_space_not_found(agent_space_id: &str) -> String {
    format!("AgentSpace under the provided id: {agent_space_id} does not exist")
}

/// The sentence a refusal of an artifact the named agent space does not hold states,
/// for the `artifactId` the request named.
///
/// The service does not take the fixed form its other not-found sentences take
/// ([`AGENT_SPACE_NOT_FOUND`], [`TARGET_DOMAIN_NOT_FOUND`]): the recorded 404 for an
/// `artifactId` that resolves to no artifact names the id that was asked for, which is
/// the sentence's ONLY variable part — it is the caller's own input, echoed in the
/// refusal of it. Stated here once, so every operation that fails to resolve an artifact
/// answers the same sentence.
pub fn artifact_not_found(artifact_id: &str) -> String {
    format!("No artifact was found for id: {artifact_id}")
}

/// The most artifacts ONE agent space holds before `AddArtifact` answers the service's
/// `ServiceQuotaExceededException`.
///
/// CHOSEN, not cited, for the same reason as [`MAX_AGENT_SPACES`]: the real service's
/// artifact quota is not in the model. Every artifact is a stored record holding the
/// bytes that were uploaded, so this bounds what one agent space can accumulate; it is
/// set far above any plausible client's artifact count, so normal use never meets it.
pub const MAX_ARTIFACTS_PER_AGENT_SPACE: usize = 100;

/// The most bytes one uploaded artifact may carry.
///
/// CHOSEN, not cited: `AddArtifact$artifactContent` targets the prelude `Blob`, which
/// carries no `@length`, so nothing pins this value. The bytes are kept on the stored
/// record and reported on every later read of the artifact, so without a ceiling a
/// single request could grow both the store and a response without end.
pub const MAX_ARTIFACT_CONTENT_BYTES: usize = 1 << 20;

/// The most security requirement packs this emulator stores for the account before
/// `CreateSecurityRequirementPack` answers the service's
/// `ServiceQuotaExceededException`.
///
/// CHOSEN, not cited: the real service's pack quota is not in the model. It is set far
/// above any plausible client's pack count, so normal use never meets it, while the
/// store a caller can grow stays bounded.
pub const MAX_SECURITY_REQUIREMENT_PACKS: usize = 1_000;

/// The most security requirements this emulator stores in ONE pack before
/// `BatchCreateSecurityRequirements` answers the service's
/// `ServiceQuotaExceededException`.
///
/// CHOSEN, not cited: the real service's per-pack requirement quota is not in the
/// model. It is set far above any plausible pack's requirement count, so normal use
/// never meets it, while the store one caller can grow stays bounded.
pub const MAX_SECURITY_REQUIREMENTS_PER_PACK: usize = 1_000;

/// The `code` one entry of a batch security requirement response carries when the pack
/// already holds a security requirement of that name.
///
/// RECORDED, not modelled: `BatchSecurityRequirementError$code` is "The error code", an
/// unconstrained string, and the recorded
/// `securityagent.batch-create-security-requirements-duplicate-partial-failure` run
/// reports this code — the SHAPE NAME of the request-level error the operation models
/// for the same condition — for the entry whose name the pack already held. So a client
/// matches one vocabulary whether a condition failed the whole call or one entry of it.
pub const BATCH_REQUIREMENT_ERROR_CONFLICT: &str = "ConflictException";

/// The `code` one entry of a batch security requirement response carries when the pack
/// holds no security requirement of that name.
///
/// RECORDED, not modelled: `BatchSecurityRequirementError$code` is "The error code", an
/// unconstrained string, and the recorded
/// `securityagent.batch-delete-security-requirements-partial-not-found` run reports this
/// token for the name the pack did not hold. It is deliberately NOT the name of the
/// request-level `ResourceNotFoundException` shape: that name belongs to the call-level
/// 404, while this is the token a client branches on to tell "this one name is absent"
/// from a refusal of the whole call.
pub const BATCH_REQUIREMENT_ERROR_NOT_FOUND: &str = "ResourceNotFound";

/// The `code` one entry carries when the service never processed it, because ANOTHER
/// entry of the same request failed.
///
/// RECORDED, not modelled: the recorded
/// `securityagent.batch-create-security-requirements-duplicate-partial-failure` run
/// reports this code for the entry BESIDE the one that conflicted, and the recorded
/// `securityagent.batch-delete-security-requirements-partial-not-found` run reports it
/// for the name beside the one the pack did not hold. It is not the name of any modelled
/// error, because nothing about that entry failed — the request simply did not act on
/// it.
pub const BATCH_REQUIREMENT_ERROR_NOT_PROCESSED: &str = "NotProcessed";

/// The sentence one batch entry carries when the pack already holds a security
/// requirement of that name.
///
/// Stated here once so every batch security requirement operation that meets the
/// condition answers the same sentence. The only variable part is the requirement name,
/// which the entry itself names.
///
/// RECORDED, not modelled: `BatchSecurityRequirementError$message` is "The error
/// message", an unconstrained string. The sentence first states the rule the entry
/// broke — a requirement name is unique WITHIN one pack, so the same name stays legal
/// in another pack — and then names the name the pack already holds. The fixed text is
/// the service's; the only variable part is that name, taken verbatim from the request.
pub fn security_requirement_exists_message(name: &str) -> String {
    format!(
        "Security requirement name must be unique within a pack. \
         Security requirement with name: {name} already exists"
    )
}

/// The sentence one batch entry carries when the pack holds no security requirement of
/// that name, stated here once for the same reason as
/// [`security_requirement_exists_message`] so every batch security requirement operation
/// that meets the condition answers the same sentence.
///
/// RECORDED, not modelled: `BatchSecurityRequirementError$message` is "The error
/// message", an unconstrained string. The fixed text is the service's; the only variable
/// part is the requirement name, taken verbatim from the request.
pub fn security_requirement_not_found_message(name: &str) -> String {
    format!("Security requirement with name: {name} was not found")
}

/// The sentence one batch entry carries when the service never processed it. Wholly
/// FIXED: it carries no value from the request, because nothing about this entry is what
/// failed. It names ANOTHER entry of the same request rather than an earlier one,
/// because a request can fail on an entry that sits behind the ones it did not act on.
pub const SECURITY_REQUIREMENT_NOT_PROCESSED: &str =
    "Security requirement was not processed because another entry in the request failed.";

/// The sentence a refusal to write security requirements into a pack AWS manages
/// states.
///
/// `BatchCreateSecurityRequirements` documents itself as creating requirements "in a
/// customer managed pack", and `UpdateSecurityRequirementPack` documents that "for AWS
/// managed packs, only status can be updated", so the contents of a shipped pack are
/// the service's and not a caller's to write.
pub fn aws_managed_pack_conflict_message(pack_id: &str) -> String {
    format!("Security requirements cannot be modified for AWS managed pack: {pack_id}")
}

/// The sentence a refusal to DELETE security requirements from a pack AWS manages
/// states, for the pack the request named.
///
/// RECORDED, not modelled: `BatchDeleteSecurityRequirements` documents itself as deleting
/// requirements from a customer managed pack but says nothing about how a request
/// addressed to a managed one is refused. The recorded refusal states this sentence —
/// fixed text naming what the operation supports, plus the `packId` taken from the
/// request, which is the sentence's only variable part.
pub fn aws_managed_pack_delete_refusal_message(pack_id: &str) -> String {
    format!(
        "Only customer managed packs support deleting security requirements. \
         Pack ID: {pack_id}"
    )
}

/// The `managementType` every pack this API creates carries.
///
/// Source: `CreateSecurityRequirementPack`'s own documentation — "Creates a *customer
/// managed* security requirement pack" — and the `ManagementType` enum
/// (`AWS_MANAGED | CUSTOMER_MANAGED`), whose other member describes packs AWS ships
/// rather than ones a caller creates.
pub const MANAGEMENT_TYPE_CUSTOMER_MANAGED: &str = "CUSTOMER_MANAGED";

/// The `managementType` of a pack AWS itself ships: the other member of the
/// `ManagementType` enum (`smithy_query(query="shape",shape="ManagementType")`).
pub const MANAGEMENT_TYPE_AWS_MANAGED: &str = "AWS_MANAGED";

/// The `vendorName` every AWS managed pack carries — "The vendor name for AWS managed
/// packs".
///
/// RECORDED, not modelled: the model declares the member but not its contents, and a
/// fresh account's catalog reports this vendor for each of its built-in packs.
pub const AWS_MANAGED_VENDOR_NAME: &str = "Amazon Web Services";

/// One entry of the catalog of security requirement packs AWS ships with every
/// account: the id a client references the pack by, its display name, the description
/// it is shipped with, and the status it is shipped in.
///
/// Only the status is a caller's to change — `UpdateSecurityRequirementPack` documents
/// "For AWS managed packs, only status can be updated" — so the rest of the record is
/// the service's and is seeded, never written.
#[derive(Debug, Clone, Copy)]
pub struct AwsManagedPack {
    pub pack_id: &'static str,
    pub name: &'static str,
    /// The description this pack is shipped with, which every read of it reports.
    /// Static catalog content like the name beside it, so it is part of this table
    /// rather than something a caller supplies.
    pub description: &'static str,
    pub status: &'static str,
    /// The security requirements this pack SHIPS WITH: a pack AWS manages is one AWS
    /// itself ships, content included, so its requirements are part of the catalog
    /// entry rather than something a caller creates. They are seeded into the one
    /// requirement store every requirement operation uses (see
    /// [`ComAmazonawsSecurityagentSecurityagentState::default`]).
    pub requirements: &'static [AwsManagedRequirement],
    /// When this pack's requirement CONTENT was published, as seconds since the Unix
    /// epoch: both stamps of every requirement the pack ships. A pack's content carries
    /// its own revision instant, which is not necessarily the catalog's
    /// ([`AWS_MANAGED_PACK_PUBLISHED_AT_EPOCH_SECONDS`]) — a framework pack's content
    /// moves when the framework revision it tracks does.
    pub content_published_at_epoch_seconds: u64,
}

impl AwsManagedPack {
    /// [`Self::content_published_at_epoch_seconds`] as the `SystemTime` the seeded
    /// requirement records carry, so every stamp of a pack's shipped content comes from
    /// one place.
    pub fn content_published_at(&self) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(self.content_published_at_epoch_seconds)
    }
}

/// When the AWS managed security requirement pack catalog was published, as seconds
/// since the Unix epoch: 2025-12-01T00:00:00Z.
///
/// RECORDED, not modelled: the model says nothing about which packs AWS ships or when,
/// and the `securityagent-catalog-list-security-requirement-packs` fixture reports ONE
/// instant as both `createdAt` and `updatedAt` for EVERY managed pack. That instant is a
/// property of the shipped catalog, not of this process: a pack the account was created
/// with was not published when the emulator started, and a client that caches the
/// catalog or asks "has it changed since X" must see the same instant across restarts.
/// So it is written here instead of read from the clock, and it moves only when the
/// catalog revision below it does.
pub const AWS_MANAGED_PACK_PUBLISHED_AT_EPOCH_SECONDS: u64 = 1_764_547_200;

/// [`AWS_MANAGED_PACK_PUBLISHED_AT_EPOCH_SECONDS`] as the `SystemTime` the seeded
/// records carry, so every managed pack's stamps come from one place.
pub fn aws_managed_pack_published_at() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(AWS_MANAGED_PACK_PUBLISHED_AT_EPOCH_SECONDS)
}

/// The AWS managed pack catalog a fresh account holds.
///
/// RECORDED, not modelled: the model declares the pack shapes and the `AWS_MANAGED`
/// management type but says nothing about which packs AWS ships, so this table is the
/// catalog a fresh account's `ListSecurityRequirementPacks` reports — recorded by the
/// `securityagent-catalog-list-security-requirement-packs` fixture at step `task#1`: the
/// base pack enabled by default and the three framework packs shipped disabled. Every
/// entry is read back through the same projection as a created pack, so nothing here is a
/// response the handlers synthesise.
///
/// Each entry also names the security requirements that pack SHIPS WITH
/// ([`AwsManagedRequirement`]) and when that content was published: a pack AWS manages is
/// one AWS itself ships, so its requirement contents are catalog content too, and they
/// are seeded into the one requirement store every requirement operation reads.
pub const AWS_MANAGED_PACKS: [AwsManagedPack; 4] = [
    AwsManagedPack {
        pack_id: "srp-am-base",
        name: "ASA Base Pack",
        description: "Default security requirements shipped with AWS Security Agent",
        status: PACK_STATUS_ENABLED,
        requirements: &BASE_PACK_REQUIREMENTS,
        content_published_at_epoch_seconds: BASE_CONTENT_PUBLISHED_AT_EPOCH_SECONDS,
    },
    AwsManagedPack {
        pack_id: "srp-am-nist-csf",
        name: "NIST CSF Pack",
        description: "Security requirements derived from the NIST Cybersecurity Framework",
        status: PACK_STATUS_DISABLED,
        requirements: &NIST_CSF_PACK_REQUIREMENTS,
        content_published_at_epoch_seconds: NIST_CSF_CONTENT_PUBLISHED_AT_EPOCH_SECONDS,
    },
    AwsManagedPack {
        pack_id: "srp-am-pci-dss",
        name: "PCI DSS Pack",
        description: "Security requirements derived from the PCI DSS v4.0.1 standard",
        status: PACK_STATUS_DISABLED,
        requirements: &PCI_DSS_PACK_REQUIREMENTS,
        content_published_at_epoch_seconds: PCI_DSS_CONTENT_PUBLISHED_AT_EPOCH_SECONDS,
    },
    AwsManagedPack {
        pack_id: "srp-am-well-architected",
        name: "AWS Well-Architected Pack",
        description:
            "Security requirements derived from the AWS Well-Architected Framework Security Pillar",
        status: PACK_STATUS_DISABLED,
        requirements: &WELL_ARCHITECTED_PACK_REQUIREMENTS,
        content_published_at_epoch_seconds: WELL_ARCHITECTED_CONTENT_PUBLISHED_AT_EPOCH_SECONDS,
    },
];

/// The `status` a pack created without one carries.
///
/// Source: the `status` member's documentation on `CreateSecurityRequirementPackInput`
/// — "The status of the pack. Defaults to ENABLED if not provided."
pub const PACK_STATUS_ENABLED: &str = "ENABLED";

/// The other member of the `SecurityRequirementPackStatus` enum.
pub const PACK_STATUS_DISABLED: &str = "DISABLED";

/// Every value the `SecurityRequirementPackStatus` enum admits.
///
/// Source: `smithy_query(query="shape", shape="SecurityRequirementPackStatus")` —
/// `["ENABLED", "DISABLED"]`.
pub const PACK_STATUS_VALUES: [&str; 2] = [PACK_STATUS_ENABLED, PACK_STATUS_DISABLED];

/// The prefix every `ListApplications` pagination cursor carries, so a token this
/// service did not mint is refused instead of being read as a resume point.
const PAGE_TOKEN_PREFIX: &str = "app-v1:";

/// The prefix every `ListSecurityRequirementPacks` pagination cursor carries. Distinct
/// from [`PAGE_TOKEN_PREFIX`], so a cursor one list minted is not read as a resume
/// point by the other.
const PACK_PAGE_TOKEN_PREFIX: &str = "pack-v1:";

/// The same, for `ListPrivateConnections`: a cursor minted for one listing names a
/// resume point in another listing's key space, so each listing carries its own prefix
/// and a cursor taken from the wrong one is refused.
const PRIVATE_CONNECTION_PAGE_TOKEN_PREFIX: &str = "privconn-v1:";

/// The same, for `ListArtifacts`. Distinct from every prefix above, so a cursor another
/// listing minted is not read as a resume point in the artifact key space.
const ARTIFACT_PAGE_TOKEN_PREFIX: &str = "artifact-v1:";

/// The same, for `ListAgentSpaces`: its cursor names the `agentSpaceId` the next page
/// resumes at, a key space of its own, so it carries its own prefix and a cursor another
/// listing minted is refused rather than resumed in it.
const AGENT_SPACE_PAGE_TOKEN_PREFIX: &str = "agentspace-v1:";

/// The same, for `ListSecurityRequirements`: its cursor names the security requirement
/// NAME the next page resumes at, within the pack the request names, so it is its own
/// key space and carries its own prefix.
const REQUIREMENT_PAGE_TOKEN_PREFIX: &str = "srq-v1:";

/// The same, for `ListThreatModels`: its cursor names the `threatModelId` the next page
/// resumes at, within the agent space the request names, so it is its own key space and
/// carries its own prefix.
const THREAT_MODEL_PAGE_TOKEN_PREFIX: &str = "tm-v1:";

/// The same, for `ListThreatModelJobs`: its cursor names the `threatModelJobId` the next
/// page resumes at, within the threat model of the agent space the request names, so it is
/// its own key space and carries its own prefix.
const THREAT_MODEL_JOB_PAGE_TOKEN_PREFIX: &str = "tj-v1:";

/// The same, for `ListTargetDomains`: its cursor names the `targetDomainId` the next page
/// resumes at, a key space of its own, so it carries its own prefix and a cursor another
/// listing minted is refused rather than resumed in it.
const TARGET_DOMAIN_PAGE_TOKEN_PREFIX: &str = "targetdomain-v1:";

/// The same, for `ListThreats`: its cursor names the `threatId` the next page resumes at,
/// within the threat model job of the agent space the request names, so it is its own key
/// space and carries its own prefix.
const THREAT_PAGE_TOKEN_PREFIX: &str = "thr-v1:";

/// What separates the parent a scoped cursor was minted for from the record it resumes at
/// (see [`encode_scoped_cursor`]): the ASCII unit separator, which no identifier of this
/// service carries.
const CURSOR_SCOPE_SEPARATOR: char = '\u{1f}';

/// The IAM Identity Center instance id an `idcInstanceArn` that names none falls back
/// to, so the minted `idcApplicationArn` is always well formed.
const FALLBACK_IDC_INSTANCE_ID: &str = "ssoins-emulator";

/// The IAM Identity Center configuration stored for an application.
///
/// Mirrors the modelled [`IdCConfiguration`] shape: `idcInstanceArn` is what the
/// caller supplied, `idcApplicationArn` is the ARN this emulator minted for the
/// Identity Center application it stands up alongside the application record.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IdcConfig {
    pub idc_application_arn: Option<String>,
    pub idc_instance_arn: Option<String>,
}

impl IdcConfig {
    /// This configuration projected onto the modelled shape the API returns.
    pub fn modelled(&self) -> IdCConfiguration {
        IdCConfiguration {
            idc_application_arn: self.idc_application_arn.clone(),
            idc_instance_arn: self.idc_instance_arn.clone(),
        }
    }
}

/// One stored application: the top-level organizational unit every agent space, code
/// review, pentest, threat model and finding hangs off.
#[derive(Debug, Clone)]
pub struct Application {
    pub application_id: String,
    pub application_name: String,
    pub domain: String,
    pub role_arn: Option<String>,
    pub default_kms_key_id: Option<String>,
    pub idc_configuration: Option<IdcConfig>,
    /// The tags supplied at create time. The tagging API resolves a resource by the ARN
    /// this service minted for it and this record carries none, so nothing has reached
    /// these since the create (see
    /// [`ComAmazonawsSecurityagentSecurityagentState::resource_tags`]).
    pub tags: BTreeMap<String, String>,
    pub created_at: SystemTime,
}

impl Application {
    /// This application projected onto the `ApplicationSummary` shape
    /// `ListApplications` returns: the stored record's own fields, never request input.
    pub fn summary(&self) -> ApplicationSummary {
        ApplicationSummary {
            application_id: self.application_id.clone(),
            application_name: self.application_name.clone(),
            domain: self.domain.clone(),
            default_kms_key_id: self.default_kms_key_id.clone(),
        }
    }
}

/// One stored agent space: "a dedicated workspace for securing a specific
/// application" (source: the `AgentSpace` shape doc), carrying the members the caller
/// supplied plus the identity and the timestamps the service mints.
///
/// The modelled shapes are stored as they arrived rather than flattened into local
/// mirrors, so a read projects the stored record and never reconstructs one from
/// request text.
#[derive(Debug, Clone)]
pub struct AgentSpaceRecord {
    pub agent_space_id: String,
    /// The agent space's ARN, minted at create time from the region the create was
    /// signed for — stored rather than recomputed per read, so every read of the record
    /// reports the one ARN the create answered, whatever region a later read arrives in.
    pub arn: String,
    pub name: String,
    pub description: Option<String>,
    /// The AWS resources this agent space is associated with, NORMALISED: one reference
    /// per resource, in the form the owning service names it by, whichever form the
    /// request wrote it in ([`AgentSpaceResources`]). Not an `Option`: a space that names
    /// no resource holds the empty one, which is the state its response reports.
    pub aws_resources: AgentSpaceResources,
    pub target_domain_ids: Option<Vec<String>>,
    pub code_review_settings: Option<CodeReviewSettings>,
    pub kms_key_id: Option<String>,
    /// The tags of this agent space: the ones supplied at create time, as
    /// `TagResource` and `UntagResource` have left them since. `tags` is not a member of
    /// any agent space response shape, so it is never projected below — the one operation
    /// that reports it is `ListTagsForResource`, which reaches this map through
    /// [`ComAmazonawsSecurityagentSecurityagentState::resource_tags`].
    pub tags: BTreeMap<String, String>,
    pub created_at: SystemTime,
    pub updated_at: SystemTime,
}

impl AgentSpaceRecord {
    /// This agent space projected onto the [`AgentSpace`] shape every agent space
    /// response carries: the stored record's own fields, never request input.
    ///
    /// `target_domains` is the store's target domain map, so each id the agent space is
    /// associated with is echoed RESOLVED — the stored record of that domain, carrying
    /// the challenge it is waiting on. An id no target domain record answers
    /// contributes no entry: the association is reported for the domains that exist,
    /// never as a fabricated record. Each DISTINCT id contributes at most one entry, and
    /// the stored list is capped at create time, so this projection's size is bounded by
    /// [`MAX_AGENT_SPACE_TARGET_DOMAINS`] however long a list the caller sent.
    ///
    /// `awsResources` is the stored resources projected through
    /// [`AgentSpaceResources::modelled`]: every resource category present, each resource
    /// reported by name AND by ARN — and the member ABSENT altogether for an agent space
    /// associated with no resource at all, the same reading the association members take.
    ///
    /// `id`, `ownerId` and `arn` are recorded-but-unmodelled members (see
    /// `crate::ops::types::wire_shape`): the id again under the name the service's own
    /// record uses, the account every resource of this emulator belongs to, and the
    /// ARN minted at create time.
    pub fn modelled(&self, target_domains: &BTreeMap<String, TargetDomainRecord>) -> AgentSpace {
        // A list of no ids is the same state as no list at all: the agent space is
        // associated with nothing. An echo of the record reports that state by the
        // ABSENCE of both association members rather than by an empty array, so a
        // caller that distinguishes "not returned" from "returned empty" is never told
        // that an unset association is an authoritative empty one. (The READ path is the
        // documented exception: see [`Self::read_view`].)
        let associated = self
            .target_domain_ids
            .as_deref()
            .filter(|ids| !ids.is_empty());
        AgentSpace {
            agent_space_id: self.agent_space_id.clone(),
            name: self.name.clone(),
            description: self.description.clone(),
            aws_resources: (!self.aws_resources.is_empty())
                .then(|| self.aws_resources.modelled()),
            target_domain_ids: associated.map(<[String]>::to_vec),
            code_review_settings: self.code_review_settings.clone(),
            kms_key_id: self.kms_key_id.clone(),
            created_at: Some(timestamp(self.created_at)),
            updated_at: Some(timestamp(self.updated_at)),
            id: self.agent_space_id.clone(),
            owner_id: ::engine::emulator_account_id().to_string(),
            arn: self.arn.clone(),
            target_domains: associated.map(|ids| {
                // Each DISTINCT id contributes at most one record, in the order it was
                // first named, so a list that repeats an id does not multiply the
                // answer. With the stored list capped at create time
                // ([`MAX_AGENT_SPACE_TARGET_DOMAINS`]) this expansion is bounded by that
                // cap whatever the request asked for.
                let mut answered = BTreeSet::new();
                ids.iter()
                    .filter(|id| answered.insert(id.as_str()))
                    .filter_map(|id| target_domains.get(id))
                    .map(TargetDomainRecord::modelled)
                    .collect()
            }),
        }
    }

    /// This agent space projected onto the [`AgentSpaceSummary`] shape a LISTING of the
    /// account's agent spaces answers: the four members the shape declares
    /// (`smithy_query(query="shape",shape="AgentSpaceSummary")` — `agentSpaceId` and
    /// `name`, both `@required`, plus `createdAt` and `updatedAt`), read off this stored
    /// record, and the recorded `id` beside them.
    ///
    /// A summary carries neither the association nor the settings an agent space holds:
    /// those are reported by a read of the agent space itself ([`Self::read_view`]), so a
    /// listing stays one page of identities and timestamps however large a record is. The
    /// values are the SAME stored ones that read reports, so the two cannot disagree about
    /// an id's name or when it was last written.
    ///
    /// `id` is a recorded-but-unmodelled member (see `crate::ops::types::wire_shape`):
    /// this record's id again, under the name the service's own store uses for it —
    /// projected from the one stored field, exactly as [`Self::modelled`] does for the
    /// full record, so the summary's two id members cannot disagree.
    pub fn summary(&self) -> AgentSpaceSummary {
        AgentSpaceSummary {
            agent_space_id: self.agent_space_id.clone(),
            name: self.name.clone(),
            created_at: Some(timestamp(self.created_at)),
            updated_at: Some(timestamp(self.updated_at)),
            id: self.agent_space_id.clone(),
        }
    }

    /// This agent space as a READ of the store reports it: [`Self::modelled`]'s
    /// projection with its ASSOCIATION members PRESENT rather than absent — a
    /// record that holds no association carries them as EMPTY lists.
    ///
    /// RECORDED, not modelled: a read of the store reports the record's association, so
    /// `targetDomainIds` and the resolved `targetDomains` beside it are arrays on every
    /// agent space a read answers and a caller iterating either one loops zero times
    /// instead of dereferencing a missing member. The create and update echo paths are
    /// NOT this: there an association the record does not hold — no list, or a list of no
    /// ids — stays ABSENT, which is why the normalisation lives here and not in
    /// [`Self::modelled`].
    ///
    /// `awsResources` is NOT normalised here: a space associated with no AWS resource at all
    /// reports no such member on any answer, a read included, because the member is the
    /// resources themselves rather than a list of ids the record is keyed by.
    pub fn read_view(&self, target_domains: &BTreeMap<String, TargetDomainRecord>) -> AgentSpace {
        let mut view = self.modelled(target_domains);
        view.target_domain_ids = Some(view.target_domain_ids.unwrap_or_default());
        view.target_domains = Some(view.target_domains.unwrap_or_default());
        view
    }
}

/// The ARN of one agent space: `arn:aws:securityagent:<region>:<account>:agent-instance/<id>`.
///
/// The namespace is the service's own `arnNamespace`, `securityagent`
/// (`smithy_query(query="service_info")`); the account segment is the emulator's
/// canonical account, through [`::engine::emulator_arn`]. RECORDED, not modelled: the
/// resource type is `agent-instance` — the name the service's own records use for an
/// agent space, the same one the batch read reports its list of them under.
pub fn agent_space_arn(region: &str, agent_space_id: &str) -> String {
    ::engine::emulator_arn(
        AGENT_SPACE_ARN_SERVICE,
        region,
        &format!("{AGENT_SPACE_ARN_KIND}/{agent_space_id}"),
    )
}

/// The ARN namespace (and SigV4 signing name) of this service
/// (`smithy_query(query="service_info")`: `arnNamespace` `securityagent`).
pub const AGENT_SPACE_ARN_SERVICE: &str = "securityagent";

/// The ARN resource type an agent space carries; see [`agent_space_arn`].
pub const AGENT_SPACE_ARN_KIND: &str = "agent-instance";

/// The ARN of one target domain:
/// `arn:aws:securityagent:<region>:<account>:target-domain/<targetDomainId>`.
///
/// Built the same way an agent space's is ([`agent_space_arn`]) — the service's own
/// `arnNamespace` and the emulator's canonical account, through [`::engine::emulator_arn`]
/// — over the resource type a target domain is addressed by,
/// [`TARGET_DOMAIN_ARN_KIND`].
pub fn target_domain_arn(region: &str, target_domain_id: &str) -> String {
    ::engine::emulator_arn(
        AGENT_SPACE_ARN_SERVICE,
        region,
        &format!("{TARGET_DOMAIN_ARN_KIND}/{target_domain_id}"),
    )
}

/// The ARN resource type a target domain carries; see [`target_domain_arn`].
///
/// RECORDED, not modelled: the resource type the recorded tagging calls address a target
/// domain by, and the one a target domain's ARN is reported under.
pub const TARGET_DOMAIN_ARN_KIND: &str = "target-domain";

/// A stored instant on the wire, as the modelled timestamp members of an agent space
/// carry it (`smithy_query(query="shape",shape="AgentSpace")`).
pub fn timestamp(at: SystemTime) -> ::aws_smithy_types::DateTime {
    ::aws_smithy_types::DateTime::from(at)
}

/// The member path and the violation an [`Assets`] whose lists hold more than
/// `max_entries` each fails, or `None` when every list it names is one the service can
/// store.
///
/// The ONE walk of the shape every resource that stores an `Assets` refuses an oversized
/// list by — a code review ([`code_review_assets_violation`]) and a pentest
/// ([`pentest_assets_violation`]) — so the two cannot disagree about which member of the
/// shape was at fault, only about the ceiling each applies.
///
/// `clientCertificates` is not walked: it is `@length(max: 10)` in the model, so the
/// boundary validator already refuses an oversized one before a handler runs.
pub fn assets_entry_violation(assets: &Assets, max_entries: usize) -> Option<(String, String)> {
    // The member names are the wire names of `Assets`
    // (`smithy_query(query="shape",shape="Assets")`), so a refusal names the member the
    // caller sent rather than a Rust field.
    let lists: [(&str, usize); 6] = [
        ("endpoints", assets.endpoints.as_ref().map_or(0, Vec::len)),
        ("actors", assets.actors.as_ref().map_or(0, Vec::len)),
        ("documents", assets.documents.as_ref().map_or(0, Vec::len)),
        ("sourceCode", assets.source_code.as_ref().map_or(0, Vec::len)),
        (
            "integratedRepositories",
            assets.integrated_repositories.as_ref().map_or(0, Vec::len),
        ),
        (
            "trustedCaCertificates",
            assets.trusted_ca_certificates.as_ref().map_or(0, Vec::len),
        ),
    ];
    lists
        .iter()
        .find(|(_, entries)| *entries > max_entries)
        .map(|(member, _)| {
            (
                format!("assets.{member}"),
                format!("member must have at most {max_entries} items"),
            )
        })
}

/// One stored artifact: the file `AddArtifact` uploaded into an agent space, plus the
/// identity and the timestamps the service minted for it.
///
/// An artifact belongs to exactly ONE agent space — every operation that names an
/// artifact names the space beside it — so the owning id is part of the record and a
/// read resolves the PAIR rather than the artifact id alone.
#[derive(Debug, Clone)]
pub struct ArtifactRecord {
    pub artifact_id: String,
    /// The agent space the artifact was uploaded to.
    pub agent_space_id: String,
    pub file_name: String,
    /// The `ArtifactType` the upload declared. One of the enum's members: the boundary
    /// validator refuses every other value before the handler runs.
    pub artifact_type: String,
    /// The bytes the upload carried, stored exactly as they arrived, so a read reports
    /// the content that was uploaded rather than a value rebuilt from anything else.
    pub content: Vec<u8>,
    /// Which upload of this account's artifacts this record is: the never-reused draw of
    /// the mint behind its id ([`IdentifierMint`]).
    ///
    /// The id itself is opaque and carries no order, so this is what gives the artifacts
    /// of one agent space the ONE stable order a listing walks them in and a page cursor
    /// resumes in — the order they were uploaded in.
    pub sequence: u64,
    /// When the artifact was last written — the instant it was uploaded, until something
    /// updates it. The only timestamp any artifact shape of this service carries
    /// (`smithy_query(query="shape",shape="ArtifactMetadataItem,ArtifactSummary")` and
    /// `GetArtifact`'s output: `updatedAt` and nothing beside it).
    pub updated_at: SystemTime,
}

/// The identity of a newly uploaded artifact, as
/// [`ComAmazonawsSecurityagentSecurityagentState::mint_artifact_identity`] hands it out:
/// the id the artifact is addressed by, and the upload order its stored record carries.
#[derive(Debug, Clone)]
pub struct ArtifactIdentity {
    /// The `artifactId` every response and every store key carries for this artifact.
    pub artifact_id: String,
    /// See [`ArtifactRecord::sequence`].
    pub sequence: u64,
}

impl ArtifactRecord {
    /// This artifact projected onto the [`Artifact`] shape a read of it answers: the
    /// stored content and the stored type, never request text.
    pub fn modelled(&self) -> Artifact {
        Artifact {
            contents: self.contents(),
            r#type: self.artifact_type.clone(),
        }
    }

    /// This artifact projected onto the [`ArtifactMetadataItem`] shape a metadata read
    /// answers: the pair of ids the record resolved to, the file name it was stored
    /// under and the instant it was last written — the artifact's metadata, which is
    /// every member of that shape and carries none of its content.
    ///
    /// Stated here beside [`Self::modelled`] so a metadata read and a full read of one
    /// artifact report the SAME stored record rather than two projections of it.
    pub fn metadata(&self) -> ArtifactMetadataItem {
        ArtifactMetadataItem {
            agent_space_id: self.agent_space_id.clone(),
            artifact_id: self.artifact_id.clone(),
            file_name: self.file_name.clone(),
            updated_at: timestamp(self.updated_at),
        }
    }

    /// This artifact projected onto the [`ArtifactSummary`] shape a listing of the agent
    /// space's artifacts answers: the three members the shape declares
    /// (`smithy_query(query="shape",shape="ArtifactSummary")` — `artifactId`, `fileName`
    /// and `artifactType`, each `@required`), read off this stored record. A summary
    /// carries no content: the bytes are reported by a read of the artifact itself.
    pub fn summary(&self) -> ArtifactSummary {
        ArtifactSummary {
            artifact_id: self.artifact_id.clone(),
            file_name: self.file_name.clone(),
            artifact_type: self.artifact_type.clone(),
        }
    }

    /// The stored bytes as the `contents` string a read reports: their base64 form, the
    /// same encoding the blob itself travels in on the wire.
    ///
    /// `Artifact$contents` is a string while the upload member (`AddArtifact`'s
    /// `artifactContent`) is a blob, and the artifact types the service accepts include
    /// binary documents (PNG, JPEG, PDF, DOC, DOCX) whose bytes encode no text at all,
    /// so the content a read reports is the base64 of the stored bytes — the one
    /// rendering that carries ANY uploaded file through a string member unchanged, and
    /// the one a caller reverses to get the bytes it uploaded back.
    pub fn contents(&self) -> String {
        ::aws_smithy_types::base64::encode(self.content.as_slice())
    }
}

/// One stored security requirement pack: the named collection of security
/// requirements `CreateSecurityRequirementPack` mints and every other pack operation
/// reads.
///
/// `management_type`, `vendor_name` and `import_status` are the service's to choose,
/// not the caller's: a pack this API creates is customer managed, so it carries no
/// vendor, and it holds no import until `ImportSecurityRequirements` starts one.
#[derive(Debug, Clone)]
pub struct SecurityRequirementPack {
    pub pack_id: String,
    pub name: String,
    pub description: Option<String>,
    /// `None` for a customer managed pack: the member documents it as "The vendor name
    /// for AWS managed packs".
    pub vendor_name: Option<String>,
    /// One of the `ManagementType` enum values; always
    /// [`MANAGEMENT_TYPE_CUSTOMER_MANAGED`] for a pack created through this API.
    pub management_type: String,
    /// One of [`PACK_STATUS_VALUES`].
    pub status: String,
    /// The `SecurityRequirementPackImportStatus` of the pack's last import, or `None`
    /// while no import has been started for it.
    pub import_status: Option<String>,
    pub kms_key_id: Option<String>,
    /// The tags supplied at create time. The tagging API resolves a resource by the ARN
    /// this service minted for it and this record carries none, so nothing has reached
    /// these since the create (see
    /// [`ComAmazonawsSecurityagentSecurityagentState::resource_tags`]).
    pub tags: BTreeMap<String, String>,
    pub created_at: SystemTime,
    pub updated_at: SystemTime,
}

impl SecurityRequirementPack {
    /// One entry of the seeded AWS managed catalog as a stored record: the catalog's own
    /// id, name, description and shipped status, the AWS vendor, and the catalog's
    /// publication instant as both stamps — nothing has updated a pack the account was
    /// created with, and when it was published is not when this process started.
    pub fn aws_managed(entry: &AwsManagedPack) -> Self {
        let published_at = aws_managed_pack_published_at();
        Self {
            pack_id: entry.pack_id.to_string(),
            name: entry.name.to_string(),
            description: Some(entry.description.to_string()),
            vendor_name: Some(AWS_MANAGED_VENDOR_NAME.to_string()),
            management_type: MANAGEMENT_TYPE_AWS_MANAGED.to_string(),
            status: entry.status.to_string(),
            // No import has been started for a shipped pack.
            import_status: None,
            kms_key_id: None,
            tags: BTreeMap::new(),
            created_at: published_at,
            updated_at: published_at,
        }
    }

    /// This pack projected onto the `SecurityRequirementPackSummary` shape
    /// `ListSecurityRequirementPacks` returns: the stored record's own fields, never
    /// request input.
    pub fn summary(&self) -> SecurityRequirementPackSummary {
        SecurityRequirementPackSummary {
            pack_id: self.pack_id.clone(),
            name: self.name.clone(),
            description: self.description.clone(),
            vendor_name: self.vendor_name.clone(),
            management_type: self.management_type.clone(),
            status: self.status.clone(),
            created_at: ::aws_smithy_types::DateTime::from(self.created_at),
            updated_at: ::aws_smithy_types::DateTime::from(self.updated_at),
        }
    }
}

/// The sentence every operation that fails to resolve a `packId` answers, for the pack
/// the request named.
///
/// RECORDED, not modelled: the pack reads answer this wording for an id the account
/// holds no pack for, and it is built here once so every operation that resolves a
/// `packId` — the pack reads and the requirement listing inside a pack — states the
/// same sentence rather than the documentation of the error class.
pub fn pack_not_found_message(pack_id: &str) -> String {
    format!("No security requirement pack found for ID: {pack_id}")
}

/// One stored security requirement: one rule inside a security requirement pack, as
/// `BatchCreateSecurityRequirements` writes it and every other security requirement
/// operation reads it.
///
/// A requirement belongs to exactly ONE pack — every operation that names a requirement
/// names the pack beside it, and the batch operations address requirements by
/// `securityRequirementNames` alone — so the owning `packId` is part of the record and
/// the NAME is the requirement's identity WITHIN that pack, never across packs.
#[derive(Debug, Clone)]
pub struct SecurityRequirement {
    pub pack_id: String,
    pub name: String,
    pub description: String,
    pub domain: String,
    pub evaluation: String,
    /// Optional on the create entry ("remediation" carries no `@required`), so a
    /// requirement created without one carries none on every later read.
    pub remediation: Option<String>,
    pub created_at: SystemTime,
    /// Moves only when a later write changes the record; equal to `created_at` until
    /// then.
    pub updated_at: SystemTime,
}

impl SecurityRequirement {
    /// The record one `CreateSecurityRequirementEntry` becomes: the entry's own fields,
    /// the pack it was created in, and `now` as both stamps — nothing has updated a
    /// requirement at the instant it is created.
    pub fn created(
        pack_id: &str,
        name: String,
        description: String,
        domain: String,
        evaluation: String,
        remediation: Option<String>,
        now: SystemTime,
    ) -> Self {
        Self {
            pack_id: pack_id.to_string(),
            name,
            description,
            domain,
            evaluation,
            remediation,
            created_at: now,
            updated_at: now,
        }
    }

    /// One entry of a shipped pack's content as a stored record: the catalog entry's own
    /// name, description, domain, evaluation and remediation, the pack that ships it, and
    /// that pack's content publication instant as both stamps — nothing has updated a
    /// requirement the account was created with, and when AWS published the content is
    /// not when this process started.
    pub fn aws_managed(pack: &AwsManagedPack, entry: &AwsManagedRequirement) -> Self {
        let published_at = pack.content_published_at();
        Self {
            pack_id: pack.pack_id.to_string(),
            name: entry.name.to_string(),
            description: entry.description.to_string(),
            domain: entry.domain.to_string(),
            evaluation: entry.evaluation.to_string(),
            remediation: entry.remediation.map(str::to_string),
            created_at: published_at,
            updated_at: published_at,
        }
    }

    /// Apply one update entry's SUPPLIED members to this stored record, so every later
    /// read of this pack and name answers what was written.
    ///
    /// The members of an update entry are optional, so a member the request carries
    /// replaces the stored value and a member it does not carry leaves that field as it
    /// was — an update of one member is not a clear of the others. The name is the
    /// requirement's identity ("an immutable identifier ... cannot be changed once the
    /// requirement is created") and so is not writable here. `updated_at` is when the
    /// record last changed, so it moves for an entry that wrote something and stays put
    /// for one that carried no writable member at all.
    pub fn apply_update(
        &mut self,
        description: Option<String>,
        domain: Option<String>,
        evaluation: Option<String>,
        remediation: Option<String>,
        now: SystemTime,
    ) {
        let mut mutated = false;
        if let Some(description) = description {
            self.description = description;
            mutated = true;
        }
        if let Some(domain) = domain {
            self.domain = domain;
            mutated = true;
        }
        if let Some(evaluation) = evaluation {
            self.evaluation = evaluation;
            mutated = true;
        }
        if let Some(remediation) = remediation {
            self.remediation = Some(remediation);
            mutated = true;
        }
        if mutated {
            self.updated_at = now;
        }
    }

    /// This requirement projected onto the `SecurityRequirementSummary` shape
    /// `ListSecurityRequirements` returns: the STORED record's own fields, never request
    /// input. The summary carries the pack, the name, the description and the stamps;
    /// the domain, the evaluation and the remediation are the batch reads' to report.
    pub fn summary(&self) -> SecurityRequirementSummary {
        SecurityRequirementSummary {
            pack_id: self.pack_id.clone(),
            name: self.name.clone(),
            description: self.description.clone(),
            created_at: ::aws_smithy_types::DateTime::from(self.created_at),
            updated_at: ::aws_smithy_types::DateTime::from(self.updated_at),
        }
    }

    /// This requirement projected onto the `BatchCreateSecurityRequirementResult`
    /// shape: the STORED record's own fields, so the create answers what a later read
    /// answers rather than echoing the request.
    pub fn create_result(&self) -> BatchCreateSecurityRequirementResult {
        BatchCreateSecurityRequirementResult {
            pack_id: self.pack_id.clone(),
            name: self.name.clone(),
            description: self.description.clone(),
            domain: self.domain.clone(),
            evaluation: self.evaluation.clone(),
            remediation: self.remediation.clone(),
            created_at: ::aws_smithy_types::DateTime::from(self.created_at),
            updated_at: ::aws_smithy_types::DateTime::from(self.updated_at),
        }
    }

    /// The same record projected onto `BatchGetSecurityRequirementResult`, which
    /// carries the same members: one projection per shape, both off the one stored
    /// record.
    pub fn get_result(&self) -> BatchGetSecurityRequirementResult {
        BatchGetSecurityRequirementResult {
            pack_id: self.pack_id.clone(),
            name: self.name.clone(),
            description: self.description.clone(),
            domain: self.domain.clone(),
            evaluation: self.evaluation.clone(),
            remediation: self.remediation.clone(),
            created_at: ::aws_smithy_types::DateTime::from(self.created_at),
            updated_at: ::aws_smithy_types::DateTime::from(self.updated_at),
        }
    }
}

/// The identity minted for a new application: the three values that are the service's
/// to choose rather than the caller's to supply.
#[derive(Debug, Clone)]
pub struct ApplicationIdentity {
    pub application_id: String,
    pub application_name: String,
    pub domain: String,
    /// The monotonic sequence number behind this identity, used to mint the IAM
    /// Identity Center application ARN that goes with it.
    pub sequence: u64,
}

// ---------------------------------------------------------------------------
// Private connections
// ---------------------------------------------------------------------------

/// The two `PrivateConnectionType` values
/// (`smithy_query(query="shape",shape="PrivateConnectionType")`).
pub const TYPE_SERVICE_MANAGED: &str = "SERVICE_MANAGED";
/// See [`TYPE_SERVICE_MANAGED`].
pub const TYPE_SELF_MANAGED: &str = "SELF_MANAGED";

/// The `PrivateConnectionStatus` a connection carries while the clock still owes it its
/// `ACTIVE` status, and the one it carries from then on
/// (`smithy_query(query="shape",shape="PrivateConnectionStatus")`).
pub const STATUS_CREATE_IN_PROGRESS: &str = "CREATE_IN_PROGRESS";
/// See [`STATUS_CREATE_IN_PROGRESS`].
pub const STATUS_ACTIVE: &str = "ACTIVE";

/// How long after its create call a private connection still reports
/// `CREATE_IN_PROGRESS`.
///
/// A created private connection is answered in the non-terminal
/// `CREATE_IN_PROGRESS` status and reaches `ACTIVE` on its own, so the transition is
/// one the CLOCK owes. AWS documents no duration for it, so this is the emulator's
/// CHOSEN span, inside the 250–750 ms window this project fixes for such a
/// transition. It is never zero, so a caller that reads straight back still observes
/// the transient status; nothing sleeps for it — the due instant is stored and
/// compared on read.
pub const CREATE_TRANSITION: Duration = Duration::from_millis(500);

/// The `dnsResolution` a service-managed create that names none takes.
///
/// Cited: `ServiceManagedInput$dnsResolution` — "The DNS resolution mode for the
/// resource gateway. Defaults to PUBLIC when not set."
pub const DEFAULT_DNS_RESOLUTION: &str = "PUBLIC";

/// The most private connections this emulator stores for the account before
/// `CreatePrivateConnection` answers the service's `ServiceQuotaExceededException`.
///
/// CHOSEN, not cited: the real service's private connection quota is not in the model.
/// It is set far above any plausible client's connection count, so normal use never
/// meets it, while the store a caller can grow stays bounded.
pub const MAX_PRIVATE_CONNECTIONS: usize = 100;

/// The sentence a refusal of a private connection the account does not hold states.
///
/// RECORDED, not modelled: `ResourceNotFoundException` declares only a `message`, and the
/// shape's documentation ("The specified resource was not found. …") is the doc of the
/// error CLASS, not the sentence the service answers. The recorded 404 for a private
/// connection carries this sentence instead, whole: the trailing `null` is how the service
/// renders the INTERNAL record identifier it names the resource by, which a lookup that
/// resolved no record has none of. Nothing from the request reaches it — a refusal echoes
/// back no name a caller sent — so every operation that fails to resolve a private
/// connection answers the one sentence.
pub const PRIVATE_CONNECTION_NOT_FOUND: &str = "Private Connection not found: null";

/// The ARN namespace (and SigV4 signing name) of VPC Lattice, the service that owns the
/// resource gateways and resource configurations a private connection is built on.
pub const VPC_LATTICE_ARN_SERVICE: &str = "vpc-lattice";

/// The ARN resource type of a VPC Lattice resource gateway, as
/// `com.amazonaws.vpclattice#ResourceGatewayArn`'s pattern spells it
/// (`…:resourcegateway/rgw-…`).
pub const KIND_RESOURCE_GATEWAY: &str = "resourcegateway";
/// The ARN resource type of a VPC Lattice resource configuration, as
/// `com.amazonaws.vpclattice#ResourceConfigurationArn`'s pattern spells it
/// (`…:resourceconfiguration/rcfg-…`).
pub const KIND_RESOURCE_CONFIGURATION: &str = "resourceconfiguration";

/// The id prefix of a VPC Lattice resource gateway
/// (`com.amazonaws.vpclattice#ResourceGatewayId`: `^rgw-[0-9a-z]{17}$`).
pub const RESOURCE_GATEWAY_ID_PREFIX: &str = "rgw-";
/// The id prefix of a VPC Lattice resource configuration
/// (`com.amazonaws.vpclattice#ResourceConfigurationId`: `^rcfg-[0-9a-z]{17}$`).
pub const RESOURCE_CONFIGURATION_ID_PREFIX: &str = "rcfg-";
/// How many `[0-9a-z]` characters follow the prefix of either id, from those same two
/// patterns.
pub const LATTICE_ID_SUFFIX_LEN: usize = 17;

/// The lowercase base-36 alphabet those id patterns admit (`[0-9a-z]`).
const BASE36_LOWER: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";

/// How many of a VPC Lattice identifier's [`LATTICE_ID_SUFFIX_LEN`] base-36 digits
/// carry the never-reused number the account's mint drew for that resource, the rest
/// carrying a digest of the mint's namespace. Ten digits is 36^10 resources before the
/// low part could repeat — far past the connections the quota admits — and leaves the
/// remaining digits to tell one mint from another. See
/// [`IdentifierMint::next_lattice_suffix`], which is the one place the split is applied.
const LATTICE_ID_SEQUENCE_DIGITS: u32 = 10;

/// The digits above them, which carry the namespace digest.
const LATTICE_ID_NAMESPACE_DIGITS: u32 = LATTICE_ID_SUFFIX_LEN as u32 - LATTICE_ID_SEQUENCE_DIGITS;

/// One stored private connection: the record every private connection operation reads.
#[derive(Debug, Clone)]
pub struct PrivateConnection {
    /// The caller-chosen name, unique within the account — this record's key.
    pub name: String,
    /// `PrivateConnectionType`: [`TYPE_SERVICE_MANAGED`] or [`TYPE_SELF_MANAGED`].
    pub connection_type: String,
    /// The VPC Lattice resource gateway this connection reaches the provider through.
    /// Present for a service-managed connection, whose gateway the service creates;
    /// absent for a self-managed one, where the gateway is the caller's own and only
    /// the resource configuration is named to the service.
    pub resource_gateway_id: Option<String>,
    /// The VPC Lattice resource configuration: the one the service created beside the
    /// gateway for a service-managed connection, or the one the caller named for a
    /// self-managed one, as the account holds it (the bare id, not the request's form).
    pub resource_configuration_id: Option<String>,
    /// `hostAddress` as the service-managed create supplied it.
    pub host_address: Option<String>,
    /// The VPC the service-managed resource gateway was created in.
    pub vpc_id: Option<String>,
    /// The subnets that gateway spans, persisted so a later read reports the placement
    /// this connection was created with.
    pub subnet_ids: Vec<String>,
    /// The security groups attached to that gateway.
    pub security_group_ids: Vec<String>,
    /// `ipAddressType` as supplied, `None` when the create named none.
    pub ip_address_type: Option<String>,
    /// `ipv4AddressesPerEni` as supplied.
    pub ipv4_addresses_per_eni: Option<i32>,
    /// The TCP port ranges a consumer may reach the resource on, as supplied.
    pub port_ranges: Vec<String>,
    /// `ResourceConfigDnsResolution`, defaulted per [`DEFAULT_DNS_RESOLUTION`] for a
    /// service-managed connection; `None` for a self-managed one, whose resource
    /// configuration the caller owns and whose DNS mode this service does not choose.
    pub dns_resolution: Option<String>,
    /// The tags supplied at create time.
    pub tags: BTreeMap<String, String>,
    pub created_at: SystemTime,
    /// The instant the clock owes this connection its `ACTIVE` status.
    pub active_at: SystemTime,
}

impl PrivateConnection {
    /// `PrivateConnectionStatus` at `now`: the transient create status until the stored
    /// due instant passes, [`STATUS_ACTIVE`] from then on. A pure function of stored
    /// state and the clock, so reading it changes nothing a later caller sees.
    pub fn status(&self, now: SystemTime) -> &'static str {
        if now >= self.active_at {
            STATUS_ACTIVE
        } else {
            STATUS_CREATE_IN_PROGRESS
        }
    }

    /// This connection projected onto the `PrivateConnectionSummary` shape, which
    /// carries every member `CreatePrivateConnection`, `DescribePrivateConnection` and
    /// `ListPrivateConnections` report — so the three answer ONE projection of the
    /// stored record rather than three hand-written ones.
    pub fn summary(&self, now: SystemTime) -> PrivateConnectionSummary {
        PrivateConnectionSummary {
            name: self.name.clone(),
            r#type: self.connection_type.clone(),
            status: self.status(now).to_string(),
            resource_gateway_id: self.resource_gateway_id.clone(),
            host_address: self.host_address.clone(),
            vpc_id: self.vpc_id.clone(),
            resource_configuration_id: self.resource_configuration_id.clone(),
            // The certificate a create supplies is the CALLER's own PEM chain, and the
            // expiry AWS reports here is that certificate's `notAfter`. This emulator
            // reads the chain's PEM envelope but does not decode the X.509 inside it,
            // so it reports no expiry rather than a value it would have had to invent;
            // a value that is not a PEM certificate chain is still refused at create
            // time.
            certificate_expiry_time: None,
            dns_resolution: self.dns_resolution.clone(),
            // No stored connection has failed: this emulator moves a connection from
            // `CREATE_IN_PROGRESS` to `ACTIVE` and never to a failed status, so there
            // is no failure to describe. The member stays absent rather than carrying
            // a message for a failure that did not happen.
            failure_message: None,
            // AWS reports no tag map for an untagged resource, so an empty map is
            // absent rather than present and empty.
            tags: (!self.tags.is_empty())
                .then(|| self.tags.clone().into_iter().collect()),
        }
    }
}

/// One registered target domain: a web domain that must be verified before a pentest
/// may target it.
#[derive(Debug, Clone)]
pub struct TargetDomainRecord {
    pub target_domain_id: String,
    /// The target domain's ARN, minted at create time from the region the create was
    /// signed for — stored rather than recomputed per read, exactly as an agent space's
    /// is ([`AgentSpaceRecord::arn`]), so the ARN the tagging surface resolves is the one
    /// this registration was minted with whatever region a later call arrives in.
    pub arn: String,
    /// The domain name the caller registered, as supplied.
    pub domain_name: String,
    /// The `DomainVerificationMethod` ownership is to be proven with.
    pub verification_method: String,
    /// The record's `TargetDomainStatus`.
    pub verification_status: String,
    pub verification_status_reason: Option<String>,
    /// The token this service issued for the owner to publish — the challenge of the
    /// DOMAIN this record registers, taken from the account's challenge registry
    /// ([`ComAmazonawsSecurityagentSecurityagentState::domain_verification_token`]).
    /// Stored, not recomputed per read, so every projection of the record carries the
    /// same token.
    pub verification_token: String,
    /// The tags of this target domain: the ones supplied at create time, as
    /// `TagResource` and `UntagResource` have left them since — the tagging API resolves
    /// this record by [`Self::arn`] and reads and writes this very map (see
    /// [`ComAmazonawsSecurityagentSecurityagentState::resource_tags`]).
    pub tags: BTreeMap<String, String>,
    pub created_at: SystemTime,
    /// When this record last changed. At registration it is the creation instant; a
    /// verification call moves it, because the verification attempt it makes is part of
    /// the record. `VerifyTargetDomain` is the one operation whose output carries it
    /// (`updatedAt`); the `TargetDomain` shape the reads project has no such member
    /// (`smithy_query(query="shape",shape="TargetDomain")`).
    pub updated_at: SystemTime,
    /// When ownership was proven; `None` while the record is not `VERIFIED`.
    pub verified_at: Option<SystemTime>,
    /// When the ownership check a `VerifyTargetDomain` call started is due to settle,
    /// or `None` when no check is in flight. Stored rather than slept on: the next call
    /// that reads this record materialises the outcome the clock has made due.
    pub verification_due_at: Option<SystemTime>,
}

impl TargetDomainRecord {
    /// A newly registered target domain: `PENDING`, carrying the challenge its chosen
    /// verification method requires and no verification time yet.
    pub fn pending(
        identity: TargetDomainIdentity,
        arn: String,
        domain_name: String,
        verification_method: String,
        tags: BTreeMap<String, String>,
    ) -> Self {
        let created_at = SystemTime::now();
        let mut record = Self {
            target_domain_id: identity.target_domain_id,
            arn,
            domain_name,
            verification_method,
            verification_status: TARGET_DOMAIN_STATUS_PENDING.to_string(),
            verification_status_reason: None,
            verification_token: identity.verification_token,
            tags,
            created_at,
            // Nothing has changed the record since it was registered.
            updated_at: created_at,
            verified_at: None,
            // A registration starts no ownership check: `VerifyTargetDomain` does.
            verification_due_at: None,
        };
        // The reason names the challenge, which is built from the minted token, so it
        // is computed once the rest of the record exists.
        record.verification_status_reason = Some(record.pending_status_reason());
        record
    }

    /// The name of the TXT record a `DNS_TXT` target domain's owner publishes.
    pub fn dns_record_name(&self) -> String {
        format!("{DNS_CHALLENGE_LABEL}.{}", self.domain_name)
    }

    /// The path an `HTTP_ROUTE` target domain's owner serves the token at — the one
    /// fixed route, the same for every domain (see [`HTTP_CHALLENGE_ROUTE_PATH`]).
    pub fn http_route_path(&self) -> String {
        HTTP_CHALLENGE_ROUTE_PATH.to_string()
    }

    /// Why this record is still `PENDING`: what the domain's owner has to do before a
    /// verification call can find the proof.
    ///
    /// RECORDED, not modelled: one CONSTANT sentence per verification method — the
    /// reason names the method's challenge, not this request's domain or token, so it
    /// carries nothing the caller sent. The `DNS_TXT` and `HTTP_ROUTE` sentences are the
    /// recorded ones.
    fn pending_status_reason(&self) -> String {
        match self.verification_method.as_str() {
            VERIFICATION_METHOD_DNS_TXT => "Target domain is pending ownership verification. \
                 Add the DNS TXT record to the DNS resolver associated with your domain \
                 before attempting verification"
                .to_string(),
            VERIFICATION_METHOD_HTTP_ROUTE => "Target domain is pending ownership \
                 verification. Add the HTTP route path and token directly under your \
                 configured domain before attempting verification"
                .to_string(),
            // The remaining enum member, `PRIVATE_VPC`, proves ownership by IP from
            // inside the VPC that reaches the domain, so there is nothing to publish
            // on the domain itself. No other value reaches a stored record:
            // `verification_method_violation` refuses anything outside the enum before
            // the record is created. CHOSEN, not recorded: the corpus carries no
            // `PRIVATE_VPC` registration, so this sentence is this emulator's, worded
            // like the two above.
            _ => "Target domain is pending ownership verification. Reach the domain by IP \
                  from the private VPC associated with it before attempting verification"
                .to_string(),
        }
    }

    /// The challenge this record's verification method requires, as the modelled
    /// [`VerificationDetails`] shape.
    ///
    /// Exactly one of the per-method members is present, and only for a method that
    /// has a challenge to publish: `PRIVATE_VPC` is verified by IP from the VPC, so it
    /// carries the method alone.
    pub fn verification_details(&self) -> VerificationDetails {
        let mut details = VerificationDetails {
            method: Some(self.verification_method.clone()),
            dns_txt: None,
            http_route: None,
        };
        match self.verification_method.as_str() {
            VERIFICATION_METHOD_DNS_TXT => {
                details.dns_txt = Some(DnsVerification {
                    token: Some(self.verification_token.clone()),
                    dns_record_name: Some(self.dns_record_name()),
                    dns_record_type: Some(DNS_CHALLENGE_RECORD_TYPE.to_string()),
                })
            }
            VERIFICATION_METHOD_HTTP_ROUTE => {
                details.http_route = Some(HttpVerification {
                    token: Some(self.verification_token.clone()),
                    route_path: Some(self.http_route_path()),
                })
            }
            // `PRIVATE_VPC` (the only other enum member a stored record can carry)
            // publishes no challenge, so it keeps the method alone.
            _ => {}
        }
        details
    }

    /// Why this record is `UNREACHABLE`: the part of the challenge the ownership check
    /// could not read, and what to do about it.
    ///
    /// CHOSEN, not recorded: one constant sentence per verification method, worded like
    /// the pending ones above — it names the method's challenge, so it carries nothing
    /// the caller sent.
    fn unreachable_status_reason(&self) -> String {
        match self.verification_method.as_str() {
            VERIFICATION_METHOD_DNS_TXT => "Target domain ownership verification could \
                 not read the DNS TXT record for the domain. Add the DNS TXT record to \
                 the DNS resolver associated with your domain, then verify the target \
                 domain again"
                .to_string(),
            VERIFICATION_METHOD_HTTP_ROUTE => "Target domain ownership verification \
                 could not read the token from the HTTP route path under the domain. Add \
                 the HTTP route path and token directly under your configured domain, \
                 then verify the target domain again"
                .to_string(),
            // `PRIVATE_VPC`, the remaining enum member a stored record can carry, is
            // proven by reaching the domain by IP from inside the VPC.
            _ => "Target domain ownership verification could not reach the domain by IP \
                  from the private VPC associated with it. Make the domain reachable \
                  from the private VPC, then verify the target domain again"
                .to_string(),
        }
    }

    /// Start this record's ownership check at `at`, or report the outcome of the check
    /// already made on it, and answer with the `TargetDomainStatus` the record then
    /// holds.
    ///
    /// A check is started only for a domain that is `PENDING` with none already in
    /// flight: the outcome of a check that has settled stands, so a repeat call reports
    /// it rather than returning the record to `PENDING` and hiding a check that has
    /// already been made, and a call made while one is in flight does not push its due
    /// instant back.
    ///
    /// The started check does not settle within this call — see
    /// [`VERIFICATION_SETTLE_AFTER`] — so the caller sees the `PENDING` it runs in,
    /// exactly as it would while the real service reads the domain.
    pub fn attempt_verification(&mut self, at: SystemTime) -> &str {
        // An outcome the clock already owes is reported by this very call rather than
        // by the next one.
        self.settle_verification(at);
        if self.verification_status == TARGET_DOMAIN_STATUS_PENDING
            && self.verification_due_at.is_none()
        {
            self.verification_due_at = Some(at + VERIFICATION_SETTLE_AFTER);
            self.updated_at = at;
        }
        &self.verification_status
    }

    /// Materialise the outcome of this record's ownership check once the clock has made
    /// it due by `now`; a record with no check in flight, or one whose check is not due
    /// yet, is left exactly as it was.
    ///
    /// The check reads the token this record carries where the record's verification
    /// method says the domain's OWNER publishes it, so a check made from inside this
    /// emulator reads no proof and the domain becomes
    /// [`TARGET_DOMAIN_STATUS_UNREACHABLE`] with no verification time. The record
    /// changed at the instant the outcome was DUE, not at the instant some later call
    /// happened to materialise it, so that is what `updated_at` carries.
    pub fn settle_verification(&mut self, now: SystemTime) {
        let Some(due) = self.verification_due_at else {
            return;
        };
        if now < due {
            return;
        }
        let reason = self.unreachable_status_reason();
        self.verification_due_at = None;
        self.verification_status = TARGET_DOMAIN_STATUS_UNREACHABLE.to_string();
        self.verification_status_reason = Some(reason);
        self.updated_at = due;
    }

    /// This target domain projected onto the [`TargetDomainSummary`] shape a listing
    /// reports: the three members the shape declares
    /// (`smithy_query(query="shape",shape="TargetDomainSummary")` — `targetDomainId` and
    /// `domainName`, both `@required`, plus `verificationStatus`), read off this stored
    /// record, so a summary and the full read of the same record cannot disagree.
    pub fn summary(&self) -> TargetDomainSummary {
        TargetDomainSummary {
            target_domain_id: self.target_domain_id.clone(),
            domain_name: self.domain_name.clone(),
            verification_status: Some(self.verification_status.clone()),
        }
    }

    /// This target domain projected onto the [`TargetDomain`] shape the reads return:
    /// the stored record's own fields, never request input.
    ///
    /// `status` carries the same `TargetDomainStatus` as the modelled
    /// `verificationStatus`: the recorded wire reports the domain's status under both
    /// names, and one stored field feeds both, so they cannot disagree.
    pub fn modelled(&self) -> TargetDomain {
        TargetDomain {
            target_domain_id: self.target_domain_id.clone(),
            domain_name: self.domain_name.clone(),
            verification_status: Some(self.verification_status.clone()),
            verification_status_reason: self.verification_status_reason.clone(),
            verification_details: Some(self.verification_details()),
            created_at: Some(timestamp(self.created_at)),
            verified_at: self.verified_at.map(timestamp),
            status: Some(self.verification_status.clone()),
        }
    }
}

/// The identity minted for a new private connection: the VPC Lattice resources the
/// service creates for it, which are the service's to choose rather than the caller's
/// to supply.
#[derive(Debug, Clone)]
pub struct PrivateConnectionIdentity {
    /// The resource gateway id, in VPC Lattice's own `rgw-<17 of [0-9a-z]>` form.
    pub resource_gateway_id: String,
    /// The resource configuration id, in VPC Lattice's own `rcfg-<17 of [0-9a-z]>` form.
    pub resource_configuration_id: String,
}

/// The identity minted for a new target domain: the two values that are the service's
/// to choose rather than the caller's to supply.
#[derive(Debug, Clone)]
pub struct TargetDomainIdentity {
    pub target_domain_id: String,
    pub verification_token: String,
}

// ---------------------------------------------------------------------------
// The form each resource class's identifier carries
// ---------------------------------------------------------------------------

/// The prefix every `agentSpaceId` this service hands out carries.
///
/// RECORDED, not modelled: `AgentSpaceId` carries neither a `@pattern` nor a `@length`,
/// but every agent space id the recording holds — the one a create answered with, and
/// the deliberately unknown id a fixture probes a refusal with — begins with these
/// characters, followed by a body of that one space's own.
pub const AGENT_SPACE_ID_PREFIX: &str = "as-";

/// The prefix every `packId` of this service carries, whoever manages the pack.
///
/// RECORDED, not modelled: `SecurityRequirementPackId` carries no `@pattern` or
/// `@length`, and every pack id the recording holds begins with these characters — the
/// managed catalog's four ([`AWS_MANAGED_PACKS`]) are the ones it holds literally. So one
/// class prefix serves every pack id rather than the catalog having one namespace and a
/// created pack another.
pub const PACK_ID_CLASS_PREFIX: &str = "srp-";

/// The marker a pack id carries between its class prefix and its body: which
/// `ManagementType` the pack is of.
///
/// RECORDED, not modelled: the catalog's ids are `srp-am-<name>` — the class prefix, the
/// AWS-managed marker, then that pack's own body — so the marker is part of the form, and
/// a pack this API creates is `CUSTOMER_MANAGED` ([`MANAGEMENT_TYPE_CUSTOMER_MANAGED`])
/// and carries the customer-managed marker instead.
pub const PACK_ID_AWS_MANAGED_MARKER: &str = "am-";

/// See [`PACK_ID_AWS_MANAGED_MARKER`].
pub const PACK_ID_CUSTOMER_MANAGED_MARKER: &str = "cm-";

/// The prefix every `packId` this API hands out for a pack a caller created carries: the
/// class prefix and the customer-managed marker, ahead of that one pack's own body.
pub const SECURITY_REQUIREMENT_PACK_ID_PREFIX: &str = "srp-cm-";

/// The prefix every `targetDomainId` this service hands out carries.
///
/// RECORDED, not modelled: `TargetDomainId` carries no `@pattern`, and what the recording
/// shows is the FORM the service's resource classes take — a short lowercase class
/// abbreviation, a hyphen, then a body freshly generated for that one resource
/// ([`AGENT_SPACE_ID_PREFIX`], [`SECURITY_REQUIREMENT_PACK_ID_PREFIX`]) — which is what a
/// client telling one of this service's ids from another relies on.
pub const TARGET_DOMAIN_ID_PREFIX: &str = "td-";

/// The prefix every `artifactId` this service hands out carries.
///
/// RECORDED, not modelled: `ArtifactId` carries neither a `@pattern` nor a `@length`,
/// and the artifact ids the recording holds take the FORM every resource class of this
/// service takes — a short lowercase class abbreviation, a hyphen, then a body freshly
/// generated for that one resource ([`AGENT_SPACE_ID_PREFIX`],
/// [`TARGET_DOMAIN_ID_PREFIX`]) — which is what lets a client tell an artifact id from
/// the id of the space that holds it.
pub const ARTIFACT_ID_PREFIX: &str = "a-";

/// The prefix every `applicationId` this service hands out carries.
///
/// RECORDED, not modelled: `ApplicationId` is "Application identifier." and carries
/// neither a `@pattern` nor a `@length`
/// (`smithy_query(query="shape",shape="ApplicationId")`), but the SERVICE publishes the
/// grammar itself in the refusal of a malformed one ([`APPLICATION_ID_PATTERN`]) — this
/// prefix, then a hyphenated lowercase uuid — and the recorded id a create answered with
/// is of exactly that form.
pub const APPLICATION_ID_PREFIX: &str = "app-";

/// The second `applicationId` prefix the service's own grammar admits, beside
/// [`APPLICATION_ID_PREFIX`] ([`APPLICATION_ID_PATTERN`]).
///
/// This API mints ids under the first prefix, so nothing here hands one out; it is
/// admitted on LOOKUP, so an id of the other half of the published grammar is resolved
/// (and answered as a resource the account does not hold) rather than refused as a value
/// that could never be an identifier.
pub const PROVISIONED_APPLICATION_ID_PREFIX: &str = "papp-";

/// The `applicationId` grammar as the SERVICE's own refusal publishes it, quoted verbatim
/// in the message that reports it ([`application_id_violation`]).
///
/// RECORDED, not modelled: the recorded 400 for an `applicationId` outside the grammar
/// states the two alternatives in these words, so a client told which pattern to use
/// reads the one the service publishes rather than a re-wording of it.
pub const APPLICATION_ID_PATTERN: &str = "'app-<UUID>' or 'papp-<UUID>'";

/// Whether `value` is of the form the `applicationId` grammar admits: one of the two
/// class prefixes the service publishes, then the uuid body of that one application.
pub fn is_application_id(value: &str) -> bool {
    [APPLICATION_ID_PREFIX, PROVISIONED_APPLICATION_ID_PREFIX]
        .iter()
        .filter_map(|prefix| value.strip_prefix(prefix))
        .any(uuid_body)
}

/// Why `value` is not an `applicationId` at all, as the refusal of it states it, or `None`
/// when it is one.
///
/// This is a SYNTACTIC check, decided from the value alone: it says nothing about whether
/// the account holds the application, which is the store's question. A value outside the
/// grammar names no application under any state of the store, so the operations that take
/// an `applicationId` run this BEFORE the lookup — a bad request is a bad request whatever
/// the store holds, and the refusal is the one that tells the caller which pattern to use.
pub fn application_id_violation(value: &str) -> Option<String> {
    (!is_application_id(value)).then(|| {
        format!("Application ID must follow pattern {APPLICATION_ID_PATTERN}, got: {value}")
    })
}

/// What the body after one of those prefixes is drawn over, so the uuid body of an
/// identifier cannot collide with the digest of a verification token drawn from the same
/// mint.
const IDENTIFIER_BODY_CONTEXT: &str = "securityagent-resource-identifier:";

/// Where the hyphens of a hyphenated uuid fall — the `8-4-4-4-12` groups — as offsets into
/// its text.
const UUID_HYPHENS: [usize; 4] = [8, 13, 18, 23];

/// How many characters a hyphenated uuid carries: the four hyphens and the 32 hexadecimal
/// digits of the 16 bytes behind it.
const UUID_TEXT_LEN: usize = UUID_HYPHENS.len() + 2 * UUID_BYTES;

/// Whether `value` is the hyphenated lowercase uuid that is the BODY of one of this
/// service's prefixed identifiers — the layout
/// [`::service_common::uuid_from_random_bytes`] writes, which is where every body this
/// service mints comes from.
///
/// Written out rather than run through a regex engine, as the other form checks of this
/// module are ([`lattice_id`]): the layout is a fixed length, four fixed hyphen positions
/// and lowercase hex everywhere else, so there is nothing to parse and no dependency this
/// one check has to pull into the workspace.
fn uuid_body(value: &str) -> bool {
    value.len() == UUID_TEXT_LEN
        && value.bytes().enumerate().all(|(index, byte)| {
            if UUID_HYPHENS.contains(&index) {
                byte == b'-'
            } else {
                byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase()
            }
        })
}

/// How many bytes a uuid carries, which is how much of the digest behind an identifier's
/// body is laid out as one.
const UUID_BYTES: usize = 16;

/// The ONE generator every identifier and every verification token this service mints
/// is drawn from.
///
/// Two values go into each minted value, and each answers one half of what the API
/// promises its callers:
///
/// * a counter this mint NEVER reuses, shared by every resource type, so two resources
///   of this account are never handed one identifier — not two agent spaces, and not an
///   agent space and a pack;
/// * a namespace drawn once per mint from entropy the system seeded
///   ([`system_entropy`]), so what one mint hands out is not what another hands out,
///   and a value is not the ordinal of the call that created it.
///
/// So every minted value is opaque, is unique within the account across resource types,
/// and carries nothing from the request that asked for it. What a value looks like is
/// the RESOURCE CLASS's, not this mint's: a class whose identifier form the service
/// hands out is known renders the mint's draw in that form (a prefix the class is read
/// by, then the draw as this resource's own body), which is why the renderings below sit
/// beside each other here rather than in the handlers.
#[derive(Debug)]
pub struct IdentifierMint {
    /// The namespace every value this mint hands out carries, drawn once per mint.
    namespace: u64,
    /// How many values this mint has handed out, which is what makes the next one
    /// unique rather than merely unlikely to repeat.
    minted: u64,
}

impl Default for IdentifierMint {
    /// A mint with a fresh namespace and nothing handed out yet.
    fn default() -> Self {
        Self {
            namespace: system_entropy(),
            minted: 0,
        }
    }
}

impl IdentifierMint {
    /// The next number this mint has not handed out.
    fn next_sequence(&mut self) -> u64 {
        self.minted = self.minted.wrapping_add(1);
        self.minted
    }

    /// A fresh draw of this mint as the hyphenated lowercase uuid that is the BODY of a
    /// prefixed identifier: the per-resource half of `<class prefix><body>`.
    ///
    /// The 16 bytes the uuid lays out are the SHA-256 of this draw's own never-reused
    /// number, the mint's seeded namespace and a context of its own, so the body is
    /// unique per draw (the number), is not the ordinal of the call that asked for it
    /// (the namespace), carries nothing the request supplied, and cannot coincide with a
    /// verification token drawn from the same mint (the context). The uuid LAYOUT — its
    /// version and variant bits and its `8-4-4-4-12` groups — comes from the shared
    /// renderer, so it is not spelled out again here.
    pub fn next_uuid(&mut self) -> String {
        self.next_uuid_draw().id
    }

    /// [`Self::next_uuid`] with this draw's own never-reused number beside it, for a
    /// resource whose record also carries the ORDER it was created in.
    pub fn next_uuid_draw(&mut self) -> MintedIdentifier {
        let sequence = self.next_sequence();
        let mut digest = Sha256::new();
        digest.update(IDENTIFIER_BODY_CONTEXT.as_bytes());
        digest.update(self.namespace.to_be_bytes());
        digest.update(sequence.to_be_bytes());
        let digest = digest.finalize();
        let mut body = [0u8; UUID_BYTES];
        body.copy_from_slice(&digest[..UUID_BYTES]);
        MintedIdentifier {
            id: ::service_common::uuid_from_random_bytes(body),
            sequence,
        }
    }

    /// A fresh secret of this mint for the challenge `context`: 64 lowercase hex
    /// characters, the hex-encoded SHA-256 of the context, the mint's namespace, a
    /// number this mint never reuses and the instant it was drawn.
    ///
    /// Unique per call because of the number, opaque because of the namespace's seeded
    /// bits, and carrying nothing the caller sent — which is what a proof-of-control
    /// challenge is: a value this service handed to the owner of ONE resource, so no
    /// two resources are ever told to publish one value. EMULATOR-GRADE: a digest, not
    /// an unforgeable secret.
    pub fn next_secret(&mut self, context: &str) -> String {
        let sequence = self.next_sequence();
        let drawn_at = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |since_epoch| since_epoch.as_nanos());
        let mut digest = Sha256::new();
        digest.update(context.as_bytes());
        digest.update(self.namespace.to_be_bytes());
        digest.update(sequence.to_be_bytes());
        digest.update(drawn_at.to_be_bytes());
        hex::encode(digest.finalize())
    }

    /// A fresh identifier of this mint in the base-36 suffix form VPC Lattice's own id
    /// patterns declare ([`base36_id`]), for the resources this service creates THERE
    /// rather than in its own namespace.
    ///
    /// That form holds fewer bits than a namespace and a sequence number together, so
    /// the two are not shifted into it — that would keep only the namespace's low bits.
    /// The low [`LATTICE_ID_SEQUENCE_DIGITS`] digits carry the mint's own never-reused
    /// number, so two resources of one mint cannot be handed one id, and the digits
    /// above them carry a digest of the WHOLE namespace, so two mints do not agree on
    /// them.
    pub fn next_lattice_suffix(&mut self) -> String {
        let sequence = self.next_sequence();
        let span = 36u128.pow(LATTICE_ID_SEQUENCE_DIGITS);
        let digest = Sha256::digest(self.namespace.to_be_bytes());
        let namespace = digest
            .iter()
            .take(8)
            .fold(0u128, |value, byte| (value << 8) | u128::from(*byte))
            % 36u128.pow(LATTICE_ID_NAMESPACE_DIGITS);
        base36_id(namespace * span + (u128::from(sequence) % span))
    }
}

/// One identifier [`IdentifierMint::next_uuid_draw`] handed out.
#[derive(Debug, Clone)]
pub struct MintedIdentifier {
    /// The identifier itself, as every response and every store key carries it.
    pub id: String,
    /// The mint's own number behind it, for a resource whose identity carries a second
    /// value derived from the same draw.
    pub sequence: u64,
}

/// Per-service state for com-amazonaws-securityagent-securityagent. A handler reaches it through [`service_state`].
///
/// `Default` is hand-written rather than derived because the account does not start
/// empty: the pack store is SEEDED with the AWS managed catalog ([`AWS_MANAGED_PACKS`])
/// and the requirement store with the requirements each of those packs ships
/// ([`AwsManagedRequirement`]), which a fresh account already holds. The engine builds
/// this state with `Default` the first time a handler asks for it, so that is the one
/// place the seed can live.
#[derive(Debug)]
pub struct ComAmazonawsSecurityagentSecurityagentState {
    /// Every stored application, keyed by its `applicationId`. A `BTreeMap` so
    /// `ListApplications` walks the applications in one stable order and a cursor
    /// taken on one page resumes at the right place on the next — including after a
    /// neighbouring record was deleted.
    pub applications: BTreeMap<String, Application>,
    /// Every stored private connection, keyed by its name — which the API itself makes
    /// the identifier ("A unique name for the private connection within your
    /// account"). A `BTreeMap` for the same reason as `applications`.
    pub private_connections: BTreeMap<String, PrivateConnection>,
    /// Every registered target domain, keyed by its `targetDomainId`. A `BTreeMap` for
    /// the same reason as [`Self::applications`]: one stable order for the reads that
    /// walk the whole set.
    pub target_domains: BTreeMap<String, TargetDomainRecord>,
    /// Every stored agent space, keyed by its `agentSpaceId`. A `BTreeMap` for the
    /// same reason as [`Self::applications`]: one stable order for a list read to walk
    /// and to resume a cursor in.
    pub agent_spaces: BTreeMap<String, AgentSpaceRecord>,
    /// Every stored security requirement pack, keyed by its `packId`. A `BTreeMap` for
    /// the same reason as [`Self::applications`]: one stable order for
    /// `ListSecurityRequirementPacks` to walk and to resume a cursor in.
    pub security_requirement_packs: BTreeMap<String, SecurityRequirementPack>,
    /// Every stored security requirement, keyed by the PAIR `(packId, name)` that
    /// identifies it: a requirement lives in exactly one pack and its name is unique
    /// only within that pack, so two packs can each hold a requirement of one name and
    /// neither read sees the other's. A `BTreeMap` so the pairs of one pack are a
    /// contiguous, name-ordered range — one stable order for a read that walks a pack's
    /// requirements and for a cursor to resume in.
    pub security_requirements: BTreeMap<(String, String), SecurityRequirement>,
    /// Every stored artifact, keyed by its `artifactId`. A `BTreeMap` for the same
    /// reason as [`Self::applications`]: one stable key order for a read that resolves an
    /// artifact by id. The ORDER a listing of an agent space's artifacts walks them in is
    /// the upload order the records themselves carry ([`ArtifactRecord::sequence`]), since
    /// a minted id is opaque and carries no order.
    pub artifacts: BTreeMap<String, ArtifactRecord>,
    /// Every stored code review, keyed by its `codeReviewId`. A `BTreeMap` for the same
    /// reason as [`Self::applications`]: one stable order for a read that walks the code
    /// reviews of an agent space and for a cursor to resume in.
    pub code_reviews: BTreeMap<String, CodeReviewRecord>,
    /// Every stored code review job, keyed by its `codeReviewJobId`. A `BTreeMap` for the
    /// same reason as [`Self::code_reviews`]: one stable order for a read that walks the
    /// jobs of one code review.
    pub code_review_jobs: BTreeMap<String, CodeReviewJobRecord>,
    /// Every stored pentest, keyed by its `pentestId`. A `BTreeMap` for the same reason
    /// as [`Self::applications`]: one stable order for a read that walks the pentests of
    /// an agent space and for a cursor to resume in.
    pub pentests: BTreeMap<String, PentestRecord>,
    /// Every stored pentest job, keyed by its `pentestJobId`. A `BTreeMap` for the same
    /// reason as [`Self::pentests`]: one stable order for a read that walks the jobs of
    /// one pentest.
    pub pentest_jobs: BTreeMap<String, PentestJobRecord>,
    /// Every stored threat model, keyed by its `threatModelId`. A `BTreeMap` for the same
    /// reason as [`Self::applications`]: one stable order for a read that walks the threat
    /// models of an agent space and for a cursor to resume in.
    pub threat_models: BTreeMap<String, ThreatModelRecord>,
    /// Every stored threat model job, keyed by its `threatModelJobId`. A `BTreeMap` for
    /// the same reason as [`Self::threat_models`]: one stable order for a read that walks
    /// the jobs of one threat model.
    pub threat_model_jobs: BTreeMap<String, ThreatModelJobRecord>,
    /// Every stored threat, keyed by its `threatId`. A `BTreeMap` for the same reason as
    /// [`Self::threat_model_jobs`]: one stable order for a read that walks the threats of
    /// one threat model job and for a cursor to resume in.
    pub threats: BTreeMap<String, ThreatRecord>,
    /// The ownership-verification challenge this account holds for each domain name it
    /// has registered, keyed by that name in its normalised form
    /// ([`normalized_domain_name`]).
    ///
    /// Keyed by the DOMAIN rather than by a registration, because that is what the
    /// challenge belongs to: a registration of a domain name the account has already
    /// registered is answered with the token that domain already has, whichever
    /// `DomainVerificationMethod` it is registered with, so a challenge its owner has
    /// published goes on matching. A record's own
    /// [`TargetDomainRecord::verification_token`] is the entry taken from here when the
    /// record was created.
    pub domain_verification_tokens: BTreeMap<String, String>,
    /// The one generator every identifier and verification token this account's
    /// resources are minted from — whatever their type — so no two of them are ever
    /// handed the same value. See [`IdentifierMint`].
    pub identifiers: IdentifierMint,
}

impl Default for ComAmazonawsSecurityagentSecurityagentState {
    /// The state of a fresh account: every store empty EXCEPT the pack store and the
    /// requirement store, which already hold the AWS managed catalog and the requirements
    /// each of its packs ships with.
    ///
    /// The seeded packs and requirements are stored records like any other, so
    /// `ListSecurityRequirementPacks` and `GetSecurityRequirementPack` project the packs
    /// through exactly the same path as a created pack,
    /// `UpdateSecurityRequirementPack` writes their status in place, and
    /// `ListSecurityRequirements` and `BatchGetSecurityRequirements` project their
    /// requirements through exactly the same path as a created requirement.
    fn default() -> Self {
        Self {
            applications: BTreeMap::new(),
            private_connections: BTreeMap::new(),
            target_domains: BTreeMap::new(),
            agent_spaces: BTreeMap::new(),
            security_requirement_packs: AWS_MANAGED_PACKS
                .iter()
                .map(|entry| {
                    (
                        entry.pack_id.to_string(),
                        SecurityRequirementPack::aws_managed(entry),
                    )
                })
                .collect(),
            security_requirements: AWS_MANAGED_PACKS
                .iter()
                .flat_map(|pack| {
                    pack.requirements.iter().map(move |entry| {
                        let record = SecurityRequirement::aws_managed(pack, entry);
                        ((record.pack_id.clone(), record.name.clone()), record)
                    })
                })
                .collect(),
            artifacts: BTreeMap::new(),
            code_reviews: BTreeMap::new(),
            code_review_jobs: BTreeMap::new(),
            pentests: BTreeMap::new(),
            pentest_jobs: BTreeMap::new(),
            threat_models: BTreeMap::new(),
            threat_model_jobs: BTreeMap::new(),
            threats: BTreeMap::new(),
            domain_verification_tokens: BTreeMap::new(),
            identifiers: IdentifierMint::default(),
        }
    }
}

impl ComAmazonawsSecurityagentSecurityagentState {
    /// How many of the stored packs a caller created, i.e. how many count against the
    /// account's pack quota. The seeded AWS managed catalog is the service's own and is
    /// not part of what a caller may create, so it is not counted.
    pub fn customer_managed_pack_count(&self) -> usize {
        self.security_requirement_packs
            .values()
            .filter(|pack| pack.management_type == MANAGEMENT_TYPE_CUSTOMER_MANAGED)
            .count()
    }

    /// Mint the identity of a new application.
    ///
    /// The id is a fresh draw of the account's one mint ([`IdentifierMint`]) rendered in
    /// the application class's own id form ([`APPLICATION_ID_PREFIX`], then that one
    /// application's uuid body), so it is unique across every resource this account holds
    /// and `ListApplications`' ordering is a stable one. The name is the fixed one the
    /// SERVICE assigns every application ([`APPLICATION_NAME`]) and the domain is derived
    /// from the minted id ([`application_domain`]), so a later read returns a real stored
    /// value rather than a placeholder, and neither depends on the Region the create was
    /// signed for or on how many applications came before.
    pub fn mint_application_identity(&mut self) -> ApplicationIdentity {
        let minted = self.identifiers.next_uuid_draw();
        let application_id = format!("{APPLICATION_ID_PREFIX}{}", minted.id);
        ApplicationIdentity {
            application_name: APPLICATION_NAME.to_string(),
            domain: application_domain(&application_id),
            application_id,
            sequence: minted.sequence,
        }
    }

    /// Mint the VPC Lattice resources a service-managed private connection is created
    /// with: the resource gateway the service stands up in the caller's VPC, and the
    /// resource configuration it creates beside it.
    ///
    /// Both ids are drawn from the account's one mint — once each, so the gateway and
    /// the configuration are two distinct resources — and rendered in the base-36 form
    /// VPC Lattice's own id patterns declare.
    pub fn mint_private_connection_identity(&mut self) -> PrivateConnectionIdentity {
        PrivateConnectionIdentity {
            resource_gateway_id: format!(
                "{RESOURCE_GATEWAY_ID_PREFIX}{}",
                self.identifiers.next_lattice_suffix()
            ),
            resource_configuration_id: format!(
                "{RESOURCE_CONFIGURATION_ID_PREFIX}{}",
                self.identifiers.next_lattice_suffix()
            ),
        }
    }

    /// The VPC Lattice resource configuration `identifier` names in `region`, as the
    /// account holds it (its bare id), or `None` when the account holds none under that
    /// identifier — which a create answers with `ResourceNotFoundException`.
    ///
    /// `SelfManagedInput$resourceConfigurationId` is "The identifier or ARN of the
    /// resource configuration", so both forms resolve: the bare id, and the ARN
    /// `arn:aws:vpc-lattice:<region>:<account>:resourceconfiguration/<id>`
    /// (`com.amazonaws.vpclattice#ResourceConfigurationArn`). Rather than taking an ARN
    /// apart, each id the account holds is rendered as the ARN it has through
    /// [`lattice_arn`] — the one ARN BUILDER this emulator mints resources with — and
    /// the identifier has to equal one of the two forms. So an ARN naming another
    /// partition, vendor, Region, account or resource type simply is not an ARN of any
    /// resource configuration this request can reach, with no second ARN grammar
    /// written down to disagree with the builder's.
    ///
    /// The resource configurations the emulated account holds are the ones it CREATED:
    /// one per service-managed private connection, whose gateway and configuration are
    /// the service's to create and are persisted on the record. VPC Lattice's own
    /// `CreateResourceConfiguration` still answers 501 and keeps no store, so it
    /// contributes none yet; when it is implemented, THIS is the one place that has to
    /// start consulting that store beside these records.
    pub fn resolve_resource_configuration(
        &self,
        region: &str,
        identifier: &str,
    ) -> Option<String> {
        self.private_connections
            .values()
            .filter_map(|connection| connection.resource_configuration_id.as_deref())
            .find(|id| {
                identifier == *id
                    || identifier
                        == lattice_arn(region, KIND_RESOURCE_CONFIGURATION, id)
            })
            .map(str::to_string)
    }

    /// Settle every target domain ownership check the clock has made due by `now`.
    ///
    /// Called by each handler that projects a stored target domain — the batch read,
    /// the agent space reads that expand the domains a space is associated with, and
    /// `VerifyTargetDomain` itself — so a check's outcome surfaces on the first call
    /// after it fell due, whichever call that is, and every one of them reports the
    /// same record. This materialises a change the CLOCK already owed: it is the only
    /// write a reporting operation makes, and the record it leaves is the one a read
    /// made at the due instant would have found.
    pub fn settle_target_domain_verifications(&mut self, now: SystemTime) {
        for record in self.target_domains.values_mut() {
            record.settle_verification(now);
        }
    }

    /// Mint the identity of a new target domain of `domain_name`: its id and the
    /// ownership-verification token its owner is told to publish.
    ///
    /// The two are identities of DIFFERENT things, so they are resolved differently.
    /// The id names this one REGISTRATION, so it is a fresh draw of the account's one
    /// mint ([`IdentifierMint`]) — unique across every resource this account holds —
    /// rendered in the target domain class's own form ([`TARGET_DOMAIN_ID_PREFIX`] and a
    /// body of this domain's own), so a client that routes on, validates or stores it
    /// can tell it from an agent space's or a pack's id. The token is the proof of
    /// control of the DOMAIN, so it comes from the account's challenge registry
    /// ([`Self::domain_verification_token`]): one value per domain name, drawn once and
    /// reported again for every later registration of that name. It is not an
    /// identifier and carries no class prefix: it is the challenge value its owner
    /// publishes.
    pub fn mint_target_domain_identity(&mut self, domain_name: &str) -> TargetDomainIdentity {
        TargetDomainIdentity {
            target_domain_id: format!(
                "{TARGET_DOMAIN_ID_PREFIX}{}",
                self.identifiers.next_uuid()
            ),
            verification_token: self.domain_verification_token(domain_name),
        }
    }

    /// The ownership-verification token this account's challenge for `domain_name`
    /// carries: the one already bound to that domain name, or a fresh draw of the
    /// account's one mint bound to it now.
    ///
    /// The challenge is a proof of control of the domain, which its owner publishes ON
    /// the domain — in its zone or under its web root — so it is keyed to the domain
    /// name and not to a registration of it: registering a name the account has already
    /// registered reports the token that name already has, whatever verification method
    /// either registration chose, so a challenge the owner has already published stays
    /// the one this service asks for. Two DIFFERENT domain names are never told to
    /// publish one value, because an unbound name draws from the mint, whose draws are
    /// unique. The name is keyed in its normalised form ([`normalized_domain_name`]), so
    /// the spellings that name one domain share its challenge.
    ///
    /// The registry outlives the registrations that read it — a published challenge
    /// stays valid across a deregistration — so it is bounded where that costs nothing:
    /// at [`MAX_TARGET_DOMAINS`] entries the challenges of domains the account no longer
    /// holds a registration of are dropped. A caller reaching this point has passed the
    /// registration quota, so the account holds fewer than that many domains and
    /// dropping the rest always makes room.
    pub fn domain_verification_token(&mut self, domain_name: &str) -> String {
        let domain = normalized_domain_name(domain_name);
        if let Some(token) = self.domain_verification_tokens.get(&domain) {
            return token.clone();
        }
        if self.domain_verification_tokens.len() >= MAX_TARGET_DOMAINS {
            let registered: BTreeSet<String> = self
                .target_domains
                .values()
                .map(|record| normalized_domain_name(&record.domain_name))
                .collect();
            self.domain_verification_tokens
                .retain(|domain, _| registered.contains(domain));
        }
        let token = self.identifiers.next_secret(VERIFICATION_TOKEN_CONTEXT);
        self.domain_verification_tokens
            .insert(domain, token.clone());
        token
    }

    /// Mint the `agentSpaceId` of a new agent space.
    ///
    /// The agent space class's own form ([`AGENT_SPACE_ID_PREFIX`]) over a fresh draw of
    /// the account's one mint, so the id is unique across every resource this account
    /// holds while a client reading it can tell which class of this service's resources
    /// it names. The body is opaque to the caller — `AgentSpaceId` carries neither a
    /// `@pattern` nor a `@length` in the model and nothing of the request reaches it.
    /// The ARN this id goes into is built from it ([`agent_space_arn`]), so the two
    /// agree and are distinct per space.
    pub fn mint_agent_space_id(&mut self) -> String {
        format!("{AGENT_SPACE_ID_PREFIX}{}", self.identifiers.next_uuid())
    }

    /// Drop the agent space `agent_space_id` names, together with every record reachable
    /// only THROUGH it, and answer the record that was removed — or `None` when the
    /// account holds no agent space under that id.
    ///
    /// `DeleteAgentSpace` "Deletes an agent space and all of its associated resources,
    /// including pentests, findings, and artifacts" (source: the operation's doc), and
    /// "including" names examples rather than the whole set: the artifacts uploaded into a
    /// space, the code reviews, the pentests and the threat models configured in it, the
    /// jobs started from those and the threats those jobs raised are each addressed through
    /// the space that holds them and through nothing else ([`Self::threat_model_in`] and
    /// its counterparts resolve the PAIR), so none of them outlives it.
    ///
    /// Removing them HERE is what lets every later read of one of their ids answer from
    /// live state: a batch read resolving an id whose agent space is gone finds no record
    /// and reports that id as unresolved — exactly as it reports an id nothing created —
    /// instead of serving a record the service no longer holds. The target domains the
    /// space was associated with are registrations of their own, made independently of any
    /// agent space, so they are not reachable only through it and stay.
    pub fn remove_agent_space(&mut self, agent_space_id: &str) -> Option<AgentSpaceRecord> {
        let removed = self.agent_spaces.remove(agent_space_id)?;
        let held_by = removed.agent_space_id.as_str();
        self.artifacts
            .retain(|_, record| record.agent_space_id != held_by);
        self.code_reviews
            .retain(|_, record| record.agent_space_id != held_by);
        self.code_review_jobs
            .retain(|_, record| record.agent_space_id != held_by);
        self.pentests
            .retain(|_, record| record.agent_space_id != held_by);
        self.pentest_jobs
            .retain(|_, record| record.agent_space_id != held_by);
        self.threat_models
            .retain(|_, record| record.agent_space_id != held_by);
        self.threat_model_jobs
            .retain(|_, record| record.agent_space_id != held_by);
        self.threats
            .retain(|_, record| record.agent_space_id != held_by);
        Some(removed)
    }

    /// Mint the `packId` of a new security requirement pack.
    ///
    /// The pack class's own form for a pack this API creates
    /// ([`SECURITY_REQUIREMENT_PACK_ID_PREFIX`]: the class prefix and the
    /// customer-managed marker) over a fresh draw of the account's one mint, taken while
    /// the store is locked, so two calls — including two concurrent calls carrying the
    /// same `name` — get two distinct ids and neither overwrites the other, and a pack id
    /// can never be an agent space's or a target domain's id. A created pack is therefore
    /// read by an id of the same CLASS as the managed catalog's
    /// ([`AWS_MANAGED_PACKS`]), marked for the management type it has, rather than out of
    /// a second namespace — which is what lets a client handle every pack id uniformly.
    pub fn mint_security_requirement_pack_id(&mut self) -> String {
        format!(
            "{SECURITY_REQUIREMENT_PACK_ID_PREFIX}{}",
            self.identifiers.next_uuid()
        )
    }

    /// The security requirement `name` names IN the pack `pack_id`, or `None` when that
    /// pack holds no requirement of that name.
    ///
    /// A requirement is reachable only through the pack that holds it, so a name that
    /// names a requirement of ANOTHER pack resolves to nothing here — a read of it is
    /// answered exactly as a read of a name nothing created is.
    pub fn security_requirement(&self, pack_id: &str, name: &str) -> Option<&SecurityRequirement> {
        self.security_requirements
            .get(&(pack_id.to_string(), name.to_string()))
    }

    /// The same record, mutably: the one record a write addressed to that pack and name
    /// changes, so an update and a read can never disagree about which record a name
    /// names.
    pub fn security_requirement_mut(
        &mut self,
        pack_id: &str,
        name: &str,
    ) -> Option<&mut SecurityRequirement> {
        self.security_requirements
            .get_mut(&(pack_id.to_string(), name.to_string()))
    }

    /// Every security requirement the pack `pack_id` holds, in name order.
    ///
    /// The keys of one pack are a contiguous range of the store, so this walks that
    /// range rather than the whole store.
    pub fn security_requirements_in<'a>(
        &'a self,
        pack_id: &'a str,
    ) -> impl Iterator<Item = &'a SecurityRequirement> {
        self.security_requirements_from(pack_id, None)
    }

    /// The same walk, starting at the requirement `resume_from` names rather than at the
    /// pack's first one: what one page of `ListSecurityRequirements` resumes at.
    ///
    /// One range serves both, so a paged read and a whole-pack read cannot disagree
    /// about a pack's contents or their order.
    pub fn security_requirements_from<'a>(
        &'a self,
        pack_id: &'a str,
        resume_from: Option<&str>,
    ) -> impl Iterator<Item = &'a SecurityRequirement> {
        let start = (
            pack_id.to_string(),
            resume_from.unwrap_or_default().to_string(),
        );
        self.security_requirements
            .range(start..)
            .take_while(move |((pack, _), _)| pack == pack_id)
            .map(|(_, requirement)| requirement)
    }

    /// How many security requirements the pack `pack_id` holds, i.e. how many count
    /// against that pack's requirement quota ([`MAX_SECURITY_REQUIREMENTS_PER_PACK`]).
    pub fn security_requirement_count(&self, pack_id: &str) -> usize {
        self.security_requirements_in(pack_id).count()
    }

    /// Store `requirement` under the pair that identifies it, so every later read of
    /// that pack and name resolves THIS record.
    pub fn insert_security_requirement(&mut self, requirement: SecurityRequirement) {
        self.security_requirements.insert(
            (requirement.pack_id.clone(), requirement.name.clone()),
            requirement,
        );
    }

    /// Drop the security requirement `name` names IN the pack `pack_id`, handing back
    /// the record that was removed, or `None` when that pack held no requirement of that
    /// name.
    ///
    /// The counterpart of [`Self::insert_security_requirement`], keyed by the same pair,
    /// so a removal and a read can never disagree about which record a name names: after
    /// this returns `Some`, every later read of that pack and name resolves nothing.
    pub fn remove_security_requirement(
        &mut self,
        pack_id: &str,
        name: &str,
    ) -> Option<SecurityRequirement> {
        self.security_requirements
            .remove(&(pack_id.to_string(), name.to_string()))
    }

    /// Mint the identity of a newly uploaded artifact: the `artifactId` it is addressed
    /// by and the upload order the stored record carries.
    ///
    /// The artifact class's own form ([`ARTIFACT_ID_PREFIX`]) over a fresh draw of the
    /// account's one mint, taken while the store is locked, so two uploads — including
    /// two carrying the same file name and bytes — are two distinct artifacts and neither
    /// overwrites the other, and no artifact id can coincide with the id of an agent
    /// space, a pack or a target domain. The draw's own number is the order: the id is
    /// opaque, so nothing of the order can be read off it.
    pub fn mint_artifact_identity(&mut self) -> ArtifactIdentity {
        let drawn = self.identifiers.next_uuid_draw();
        ArtifactIdentity {
            artifact_id: format!("{ARTIFACT_ID_PREFIX}{}", drawn.id),
            sequence: drawn.sequence,
        }
    }

    /// How many artifacts the agent space `agent_space_id` holds, i.e. how many count
    /// against that space's artifact quota ([`MAX_ARTIFACTS_PER_AGENT_SPACE`]).
    pub fn artifact_count(&self, agent_space_id: &str) -> usize {
        self.artifacts
            .values()
            .filter(|artifact| artifact.agent_space_id == agent_space_id)
            .count()
    }

    /// The artifact `artifact_id` names IN the agent space `agent_space_id`, or `None`
    /// when that space holds no such artifact.
    ///
    /// An artifact is reachable only through the space that holds it, so an id that
    /// names an artifact of ANOTHER agent space resolves to nothing here — a read of it
    /// is refused exactly as a read of an id nothing minted is.
    pub fn artifact_in(
        &self,
        agent_space_id: &str,
        artifact_id: &str,
    ) -> Option<&ArtifactRecord> {
        self.artifacts
            .get(artifact_id)
            .filter(|artifact| artifact.agent_space_id == agent_space_id)
    }

    /// Drop the artifact `artifact_id` of the agent space `agent_space_id` from the
    /// store, answering the record that was removed, or `None` when that space holds no
    /// such artifact — in which case NOTHING is removed.
    ///
    /// The pair resolves exactly as [`Self::artifact_in`] resolves it, so a delete that
    /// names an artifact of ANOTHER agent space removes nothing, the same way a read of
    /// it reports nothing.
    pub fn remove_artifact_in(
        &mut self,
        agent_space_id: &str,
        artifact_id: &str,
    ) -> Option<ArtifactRecord> {
        self.artifact_in(agent_space_id, artifact_id)?;
        self.artifacts.remove(artifact_id)
    }

    /// Mint the `codeReviewId` of a new code review.
    ///
    /// The code review class's own form ([`CODE_REVIEW_ID_PREFIX`]) over a fresh draw of
    /// the account's one mint, taken while the store is locked, so two calls — including
    /// two carrying the same `title` in the same agent space — get two distinct ids and
    /// neither overwrites the other, and a code review id can never be an agent space's
    /// or an artifact's id.
    pub fn mint_code_review_id(&mut self) -> String {
        format!("{CODE_REVIEW_ID_PREFIX}{}", self.identifiers.next_uuid())
    }

    /// How many code reviews the agent space `agent_space_id` holds, i.e. how many count
    /// against that space's code review quota ([`MAX_CODE_REVIEWS_PER_AGENT_SPACE`]).
    pub fn code_review_count(&self, agent_space_id: &str) -> usize {
        self.code_reviews
            .values()
            .filter(|review| review.agent_space_id == agent_space_id)
            .count()
    }

    /// The code review `code_review_id` names IN the agent space `agent_space_id`, or
    /// `None` when that space holds no such code review.
    ///
    /// A code review is reachable only through the space that holds it — every operation
    /// of one names the space beside the review — so an id that names a code review of
    /// ANOTHER agent space resolves to nothing here, exactly as an id nothing minted
    /// does.
    pub fn code_review_in(
        &self,
        agent_space_id: &str,
        code_review_id: &str,
    ) -> Option<&CodeReviewRecord> {
        self.code_reviews
            .get(code_review_id)
            .filter(|review| review.agent_space_id == agent_space_id)
    }

    /// Mint the `codeReviewJobId` of a new code review job; see
    /// [`Self::mint_code_review_id`] for why the draw and the form are these, and
    /// [`CODE_REVIEW_JOB_ID_PREFIX`] for the class prefix that tells a job's id from its
    /// code review's.
    pub fn mint_code_review_job_id(&mut self) -> String {
        format!(
            "{CODE_REVIEW_JOB_ID_PREFIX}{}",
            self.identifiers.next_uuid()
        )
    }

    /// How many code review jobs the code review `code_review_id` holds, i.e. how many
    /// count against that review's job quota
    /// ([`MAX_CODE_REVIEW_JOBS_PER_CODE_REVIEW`]).
    pub fn code_review_job_count(&self, code_review_id: &str) -> usize {
        self.code_review_jobs
            .values()
            .filter(|job| job.code_review_id == code_review_id)
            .count()
    }

    /// The code review job `code_review_job_id` names IN the agent space
    /// `agent_space_id`, or `None` when that space holds no such job — resolved exactly as
    /// [`Self::code_review_in`] resolves a code review.
    pub fn code_review_job_in(
        &self,
        agent_space_id: &str,
        code_review_job_id: &str,
    ) -> Option<&CodeReviewJobRecord> {
        self.code_review_jobs
            .get(code_review_job_id)
            .filter(|job| job.agent_space_id == agent_space_id)
    }

    /// Settle every code review job transition the clock has made due by `now`.
    ///
    /// Called by each handler that projects a stored code review job, so the terminal
    /// status a started job is owed surfaces on the first call after it fell due,
    /// whichever call that is, and every one of them reports the same record. This
    /// materialises a change the CLOCK already owed: it is the only write a reporting
    /// operation makes, and the record it leaves is the one a read made at the due instant
    /// would have found.
    pub fn settle_code_review_jobs(&mut self, now: SystemTime) {
        for job in self.code_review_jobs.values_mut() {
            job.settle(now);
        }
    }

    /// Mint the `pentestId` of a new pentest.
    ///
    /// The pentest class's own form ([`PENTEST_ID_PREFIX`]) over a fresh draw of the
    /// account's one mint, taken while the store is locked, so two calls — including two
    /// carrying the same `title` in the same agent space — get two distinct ids and
    /// neither overwrites the other, and a pentest id can never be an agent space's or a
    /// code review's id.
    pub fn mint_pentest_id(&mut self) -> String {
        format!("{PENTEST_ID_PREFIX}{}", self.identifiers.next_uuid())
    }

    /// Mint the `pentestJobId` of a new pentest job; see [`Self::mint_pentest_id`] for
    /// why the draw and the form are these, and [`PENTEST_JOB_ID_PREFIX`] for the class
    /// prefix that tells a job's id from its pentest's.
    pub fn mint_pentest_job_id(&mut self) -> String {
        format!("{PENTEST_JOB_ID_PREFIX}{}", self.identifiers.next_uuid())
    }

    /// How many pentests the agent space `agent_space_id` holds, i.e. how many count
    /// against that space's pentest quota ([`MAX_PENTESTS_PER_AGENT_SPACE`]).
    pub fn pentest_count(&self, agent_space_id: &str) -> usize {
        self.pentests
            .values()
            .filter(|pentest| pentest.agent_space_id == agent_space_id)
            .count()
    }

    /// The pentest `pentest_id` names IN the agent space `agent_space_id`, or `None` when
    /// that space holds no such pentest.
    ///
    /// A pentest is reachable only through the space that holds it — every operation of
    /// one names the space beside the pentest — so an id that names a pentest of ANOTHER
    /// agent space resolves to nothing here, exactly as an id nothing minted does.
    pub fn pentest_in(&self, agent_space_id: &str, pentest_id: &str) -> Option<&PentestRecord> {
        self.pentests
            .get(pentest_id)
            .filter(|pentest| pentest.agent_space_id == agent_space_id)
    }

    /// How many pentest jobs the pentest `pentest_id` holds, i.e. how many count against
    /// that pentest's job quota ([`MAX_PENTEST_JOBS_PER_PENTEST`]).
    pub fn pentest_job_count(&self, pentest_id: &str) -> usize {
        self.pentest_jobs
            .values()
            .filter(|job| job.pentest_id == pentest_id)
            .count()
    }

    /// The pentest job `pentest_job_id` names IN the agent space `agent_space_id`, or
    /// `None` when that space holds no such job — resolved exactly as
    /// [`Self::pentest_in`] resolves a pentest.
    pub fn pentest_job_in(
        &self,
        agent_space_id: &str,
        pentest_job_id: &str,
    ) -> Option<&PentestJobRecord> {
        self.pentest_jobs
            .get(pentest_job_id)
            .filter(|job| job.agent_space_id == agent_space_id)
    }

    /// The same record, mutably: the one record a write addressed to that space and job
    /// id changes, so a stop, a resume and a read can never disagree about which job an
    /// id names.
    pub fn pentest_job_in_mut(
        &mut self,
        agent_space_id: &str,
        pentest_job_id: &str,
    ) -> Option<&mut PentestJobRecord> {
        self.pentest_jobs
            .get_mut(pentest_job_id)
            .filter(|job| job.agent_space_id == agent_space_id)
    }

    /// Mint the `threatModelId` of a new threat model.
    ///
    /// The threat model class's own form ([`THREAT_MODEL_ID_PREFIX`]) over a fresh draw of
    /// the account's one mint, taken while the store is locked, so two calls — including
    /// two carrying the same `title` in the same agent space — get two distinct ids and
    /// neither overwrites the other, and a threat model id can never be an agent space's,
    /// a code review's or a pentest's id.
    pub fn mint_threat_model_id(&mut self) -> String {
        format!("{THREAT_MODEL_ID_PREFIX}{}", self.identifiers.next_uuid())
    }

    /// How many threat models the agent space `agent_space_id` holds, i.e. how many count
    /// against that space's threat model quota
    /// ([`MAX_THREAT_MODELS_PER_AGENT_SPACE`]).
    pub fn threat_model_count(&self, agent_space_id: &str) -> usize {
        self.threat_models
            .values()
            .filter(|model| model.agent_space_id == agent_space_id)
            .count()
    }

    /// The threat model `threat_model_id` names IN the agent space `agent_space_id`, or
    /// `None` when that space holds no such threat model.
    ///
    /// A threat model is reachable only through the space that holds it — every operation
    /// of one names the space beside the threat model — so an id that names a threat model
    /// of ANOTHER agent space resolves to nothing here, exactly as an id nothing minted
    /// does.
    pub fn threat_model_in(
        &self,
        agent_space_id: &str,
        threat_model_id: &str,
    ) -> Option<&ThreatModelRecord> {
        self.threat_models
            .get(threat_model_id)
            .filter(|model| model.agent_space_id == agent_space_id)
    }

    /// The same record, mutably: the one record a write addressed to that space and threat
    /// model id changes, so an update and a read can never disagree about which threat model
    /// an id names, and an id that names a threat model of ANOTHER agent space changes
    /// nothing here.
    pub fn threat_model_in_mut(
        &mut self,
        agent_space_id: &str,
        threat_model_id: &str,
    ) -> Option<&mut ThreatModelRecord> {
        self.threat_models
            .get_mut(threat_model_id)
            .filter(|model| model.agent_space_id == agent_space_id)
    }

    /// Every threat model the agent space `agent_space_id` holds, in `threatModelId`
    /// order, starting at the one `resume_from` names rather than at the space's first
    /// when a page resumes.
    ///
    /// A threat model is reachable only through the space that holds it, so another
    /// space's record is not in this walk even though both live in the one store. The
    /// order is the store's own key order, one stable order, which is what lets a cursor
    /// resume where the previous page ended; a resume point past every record of the space
    /// yields nothing.
    pub fn threat_models_from<'a>(
        &'a self,
        agent_space_id: &'a str,
        resume_from: Option<&'a str>,
    ) -> impl Iterator<Item = &'a ThreatModelRecord> {
        let start = match resume_from {
            Some(threat_model_id) => ::std::ops::Bound::Included(threat_model_id),
            None => ::std::ops::Bound::Unbounded,
        };
        self.threat_models
            .range::<str, _>((start, ::std::ops::Bound::Unbounded))
            .map(|(_, model)| model)
            .filter(move |model| model.agent_space_id == agent_space_id)
    }

    /// Drop the threat model `threat_model_id` names IN the agent space `agent_space_id`,
    /// handing back the record that was removed, or `None` when that space holds no such
    /// threat model.
    ///
    /// The counterpart of [`Self::threat_model_in`], resolving the same PAIR, so a removal
    /// and a read can never disagree about which record an id names: an id that names a
    /// threat model of ANOTHER agent space removes nothing here, and after this returns
    /// `Some` every later read of that id resolves nothing.
    pub fn remove_threat_model_in(
        &mut self,
        agent_space_id: &str,
        threat_model_id: &str,
    ) -> Option<ThreatModelRecord> {
        self.threat_model_in(agent_space_id, threat_model_id)?;
        self.threat_models.remove(threat_model_id)
    }

    /// Mint the `threatModelJobId` of a new threat model job; see
    /// [`Self::mint_threat_model_id`] for why the draw and the form are these, and
    /// [`THREAT_MODEL_JOB_ID_PREFIX`] for the class prefix that tells a job's id from its
    /// threat model's.
    pub fn mint_threat_model_job_id(&mut self) -> String {
        format!(
            "{THREAT_MODEL_JOB_ID_PREFIX}{}",
            self.identifiers.next_uuid()
        )
    }

    /// How many threat model jobs the threat model `threat_model_id` holds, i.e. how many
    /// count against that threat model's job quota
    /// ([`MAX_THREAT_MODEL_JOBS_PER_THREAT_MODEL`]).
    pub fn threat_model_job_count(&self, threat_model_id: &str) -> usize {
        self.threat_model_jobs
            .values()
            .filter(|job| job.threat_model_id == threat_model_id)
            .count()
    }

    /// The threat model job `threat_model_job_id` names IN the agent space
    /// `agent_space_id`, or `None` when that space holds no such job — resolved exactly as
    /// [`Self::threat_model_in`] resolves a threat model.
    pub fn threat_model_job_in(
        &self,
        agent_space_id: &str,
        threat_model_job_id: &str,
    ) -> Option<&ThreatModelJobRecord> {
        self.threat_model_jobs
            .get(threat_model_job_id)
            .filter(|job| job.agent_space_id == agent_space_id)
    }

    /// The same record, mutably: the one record a write addressed to that space and job id
    /// changes, so a stop and a read can never disagree about which job an id names.
    pub fn threat_model_job_in_mut(
        &mut self,
        agent_space_id: &str,
        threat_model_job_id: &str,
    ) -> Option<&mut ThreatModelJobRecord> {
        self.threat_model_jobs
            .get_mut(threat_model_job_id)
            .filter(|job| job.agent_space_id == agent_space_id)
    }

    /// Every threat model job the threat model `threat_model_id` of the agent space
    /// `agent_space_id` holds, in `threatModelJobId` order, starting at the one
    /// `resume_from` names rather than at the threat model's first when a page resumes.
    ///
    /// A job is reachable only through the threat model it is an execution of, inside the
    /// space that holds that model, so a job of another threat model — or of another space
    /// — is not in this walk even though every job lives in the one store. The order is the
    /// store's own key order, one stable order, which is what lets a cursor resume where the
    /// previous page ended, exactly as [`Self::threat_models_from`] walks a space's threat
    /// models; a resume point past every job of the threat model yields nothing.
    pub fn threat_model_jobs_from<'a>(
        &'a self,
        agent_space_id: &'a str,
        threat_model_id: &'a str,
        resume_from: Option<&'a str>,
    ) -> impl Iterator<Item = &'a ThreatModelJobRecord> {
        let start = match resume_from {
            Some(threat_model_job_id) => ::std::ops::Bound::Included(threat_model_job_id),
            None => ::std::ops::Bound::Unbounded,
        };
        self.threat_model_jobs
            .range::<str, _>((start, ::std::ops::Bound::Unbounded))
            .map(|(_, job)| job)
            .filter(move |job| {
                job.agent_space_id == agent_space_id && job.threat_model_id == threat_model_id
            })
    }

    /// Mint the identity of a new threat: the `threatId` it is addressed by and the numeric
    /// handle its stored record carries beside it.
    ///
    /// See [`Self::mint_threat_model_id`] for why the draw and the id form are these, and
    /// [`THREAT_ID_PREFIX`] for the class prefix that tells a threat's id from the id of the
    /// job that holds it. The handle is the draw's own never-reused number, rendered in
    /// decimal, exactly as an artifact's record carries that number as its upload order
    /// ([`Self::mint_artifact_identity`]): the id is opaque, so the handle is drawn beside it
    /// rather than read off it, and no two threats of this account are handed one handle.
    pub fn mint_threat_identity(&mut self) -> ThreatIdentity {
        let drawn = self.identifiers.next_uuid_draw();
        ThreatIdentity {
            threat_id: format!("{THREAT_ID_PREFIX}{}", drawn.id),
            numeric_id: drawn.sequence.to_string(),
        }
    }

    /// How many threats the threat model job `threat_job_id` holds, i.e. how many count
    /// against that job's threat quota ([`MAX_THREATS_PER_THREAT_MODEL_JOB`]).
    pub fn threat_count(&self, threat_job_id: &str) -> usize {
        self.threats
            .values()
            .filter(|threat| threat.threat_job_id == threat_job_id)
            .count()
    }

    /// The threat `threat_id` names IN the agent space `agent_space_id`, or `None` when
    /// that space holds no such threat — resolved exactly as [`Self::threat_model_in`]
    /// resolves a threat model.
    pub fn threat_in(&self, agent_space_id: &str, threat_id: &str) -> Option<&ThreatRecord> {
        self.threats
            .get(threat_id)
            .filter(|threat| threat.agent_space_id == agent_space_id)
    }

    /// The same record, mutably: the one record a write addressed to that space and threat
    /// id changes, so an update and a read can never disagree about which threat an id
    /// names, and an id that names a threat of ANOTHER agent space changes nothing here.
    pub fn threat_in_mut(
        &mut self,
        agent_space_id: &str,
        threat_id: &str,
    ) -> Option<&mut ThreatRecord> {
        self.threats
            .get_mut(threat_id)
            .filter(|threat| threat.agent_space_id == agent_space_id)
    }

    /// Every threat the threat model job `threat_job_id` of the agent space
    /// `agent_space_id` holds, from the resume point `resume_from` onwards.
    ///
    /// A threat belongs to exactly one job of exactly one space, so a threat of another job
    /// — or of another space — is not in this walk even though every threat lives in the one
    /// store. The order is the store's own key order, one stable order, which is what lets a
    /// cursor resume where the previous page ended, exactly as [`Self::threat_model_jobs_from`]
    /// walks a threat model's jobs; a resume point past every threat of the job yields
    /// nothing.
    pub fn threats_from<'a>(
        &'a self,
        agent_space_id: &'a str,
        threat_job_id: &'a str,
        resume_from: Option<&'a str>,
    ) -> impl Iterator<Item = &'a ThreatRecord> {
        let start = match resume_from {
            Some(threat_id) => ::std::ops::Bound::Included(threat_id),
            None => ::std::ops::Bound::Unbounded,
        };
        self.threats
            .range::<str, _>((start, ::std::ops::Bound::Unbounded))
            .map(|(_, threat)| threat)
            .filter(move |threat| {
                threat.agent_space_id == agent_space_id && threat.threat_job_id == threat_job_id
            })
    }

    /// Settle every threat model job transition the clock has made due by `now`.
    ///
    /// Called by each handler that projects a stored threat model job, so the terminal
    /// status a started job is owed surfaces on the first call after it fell due, whichever
    /// call that is, and every one of them reports the same record. This materialises a
    /// change the CLOCK already owed: it is the only write a reporting operation makes, and
    /// the record it leaves is the one a read made at the due instant would have found.
    pub fn settle_threat_model_jobs(&mut self, now: SystemTime) {
        for job in self.threat_model_jobs.values_mut() {
            job.settle(now);
        }
    }

    /// Settle every pentest job transition the clock has made due by `now`.
    ///
    /// Called by each handler that projects a stored pentest job, so the outcome of a
    /// stop or a pause surfaces on the first call after it fell due, whichever call that
    /// is, and every one of them reports the same record. This materialises a change the
    /// CLOCK already owed: it is the only write a reporting operation makes, and the
    /// record it leaves is the one a read made at the due instant would have found.
    pub fn settle_pentest_jobs(&mut self, now: SystemTime) {
        for job in self.pentest_jobs.values_mut() {
            job.settle(now);
        }
    }
}

/// 64 bits of entropy this process did not choose, telling one [`IdentifierMint`] apart
/// from another.
///
/// `std::collections::hash_map::RandomState::new` "is initialized with random keys"
/// (its own documentation) — the system seeds them — and a fresh one per call carries
/// fresh keys, so what it yields cannot be derived from a request or from an earlier
/// draw. EMULATOR-GRADE, by design: it names a mint and opens a challenge token's
/// digest, it is never a key, a secret or a signature, and the UNIQUENESS of a minted
/// value comes from the mint's own never-reused counter rather than from here. The same
/// derivation stands behind the domain verification tokens in
/// `services/common/src/ses_identities.rs`, so no second entropy idiom is introduced.
fn system_entropy() -> u64 {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    RandomState::new().build_hasher().finish()
}

/// `sequence` as the `<17 of [0-9a-z]>` suffix VPC Lattice's resource-gateway and
/// resource-configuration id patterns declare: base 36, lowercase, zero-padded to the
/// pattern's exact length.
fn base36_id(mut value: u128) -> String {
    let mut digits = [b'0'; LATTICE_ID_SUFFIX_LEN];
    for slot in digits.iter_mut().rev() {
        *slot = BASE36_LOWER[(value % 36) as usize];
        value /= 36;
    }
    String::from_utf8_lossy(&digits).into_owned()
}

/// The ARN a VPC Lattice resource of `kind` and id `id` has in `region`, built with the
/// ONE ARN builder this emulator mints resources with (`engine::emulator_arn`, which
/// carries the emulator's own partition and account). The form matches
/// `com.amazonaws.vpclattice#ResourceConfigurationArn` /
/// `#ResourceGatewayArn`: `arn:aws:vpc-lattice:<region>:<account>:<kind>/<id>`.
pub fn lattice_arn(region: &str, kind: &str, id: &str) -> String {
    ::engine::emulator_arn(VPC_LATTICE_ARN_SERVICE, region, &format!("{kind}/{id}"))
}

// ---------------------------------------------------------------------------
// The account's network
// ---------------------------------------------------------------------------

/// How many hex characters an EC2 subnet identifier carries in its long form
/// (`subnet-0bb1c79de3example`), which is the form [`region_subnets`] mints.
const SUBNET_ID_HEX_LEN: usize = 17;

/// How many digest BYTES go into an EC2 VPC identifier's short form (`vpc-1a2b3c4d`):
/// two hex characters each, so four make the 8 the form carries.
const VPC_ID_DIGEST_BYTES: usize = 4;

/// The Availability Zone suffixes a Region's default subnets sit in. A Region has at
/// least three Availability Zones, and a default VPC has one default subnet in each.
const AVAILABILITY_ZONE_SUFFIXES: [&str; 3] = ["a", "b", "c"];

/// A subnet of the account's network in one Region: the identifier a request names, the
/// VPC it belongs to and the Availability Zone it sits in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubnetRecord {
    pub subnet_id: String,
    pub vpc_id: String,
    pub availability_zone: String,
}

/// The id of the account's default VPC in `region`.
///
/// AWS gives an account a default VPC in every Region and this emulator models no
/// other, so the id is DERIVED from the Region name — stable, so every read reports the
/// same VPC — in EC2's short `vpc-<8 hex>` form.
pub fn default_vpc_id(region: &str) -> String {
    format!(
        "vpc-{}",
        hex::encode(&Sha256::digest(region.as_bytes())[..VPC_ID_DIGEST_BYTES])
    )
}

/// The subnets that exist in `region`: the default VPC's default subnet in each
/// Availability Zone of that Region.
///
/// THE SAME derivation, constant for constant, as the one
/// `services/service-com-amazonaws-fsx-awssimbaapiservice-v20180301/src/state.rs` and
/// `services/service-com-amazonaws-dax-amazondaxv3/src/state.rs` apply, all three
/// written against the contract `services/common/src/network.rs` states, so no two
/// services answer "does this subnet exist" differently and a client that places an FSx
/// file system and a private connection's resource gateway in "the same" subnet is
/// talking to one account. The derivation itself moves into that shared module once one
/// change may carry every such service crate's manifest; keep them in step until then,
/// and when EC2's subnet operations stop answering 501, [`resolve_subnet`] is the one
/// place here that has to start consulting the stored subnets beside these derived ones.
pub fn region_subnets(region: &str) -> Vec<SubnetRecord> {
    let vpc_id = default_vpc_id(region);
    AVAILABILITY_ZONE_SUFFIXES
        .iter()
        .map(|suffix| {
            let availability_zone = format!("{region}{suffix}");
            let digest = hex::encode(Sha256::digest(availability_zone.as_bytes()));
            SubnetRecord {
                subnet_id: format!("subnet-{}", &digest[..SUBNET_ID_HEX_LEN]),
                vpc_id: vpc_id.clone(),
                availability_zone,
            }
        })
        .collect()
}

/// The subnet `subnet_id` names in `region`, or `None` when no subnet of that Region
/// carries that identifier — which is what lets a request naming it be refused instead
/// of stored.
pub fn resolve_subnet(region: &str, subnet_id: &str) -> Option<SubnetRecord> {
    region_subnets(region)
        .into_iter()
        .find(|subnet| subnet.subnet_id == subnet_id)
}

/// `name` in the form that identifies the DOMAIN it names, for keying what belongs to a
/// domain rather than to one spelling of it.
///
/// Two names identify one domain when they differ only in case (DNS labels are compared
/// case-insensitively, RFC 4343) or in the single trailing dot of the rooted form
/// (`example.com.` names the same domain as `example.com`, which is also why
/// [`target_domain_name_violation`] measures the name without it). The caller's own
/// spelling is what a projection reports — a registration's `domainName` is the text it
/// was registered with — so this form is for lookups, never for a response.
pub fn normalized_domain_name(name: &str) -> String {
    name.strip_suffix('.')
        .unwrap_or(name)
        .to_ascii_lowercase()
}

/// Why `name` is not a domain name this service can register as a target domain, or
/// `None` when it is one.
///
/// `targetDomainName` is a bare `String` in the model — no `@length`, no `@pattern` —
/// so this rule is a CHOSEN refusal of input the model admits: what the operation
/// registers is "a web domain", i.e. a DNS name, and a value that cannot name a domain
/// could never be verified, so it is refused at the door instead of being stored.
///
/// A name is one when, ignoring the optional single trailing dot of the rooted form,
/// it is at most [`MAX_DOMAIN_NAME_LEN`] bytes and made of non-empty dot-separated
/// labels of at most [`MAX_DOMAIN_LABEL_LEN`] bytes drawn from letters, digits and
/// hyphens, none of them starting or ending with a hyphen (RFC 1035 §2.3.1/§2.3.4 with
/// RFC 1123 §2.1, which is also why an underscore label — legal in a DNS zone but not
/// in a hostname — is not a web domain). Both bounds are measured in bytes, which is
/// the unit the RFCs state them in and, for a name this rule accepts, the same as
/// characters. The returned text is the constraint the value missed, for the refusal's
/// `fieldList` entry.
pub fn target_domain_name_violation(name: &str) -> Option<String> {
    if name.is_empty() {
        return Some("must not be empty".to_string());
    }
    // The rooted form `example.com.` names the same domain as `example.com`, so the
    // one trailing dot is not part of the name being checked.
    let name = name.strip_suffix('.').unwrap_or(name);
    if name.len() > MAX_DOMAIN_NAME_LEN {
        return Some(format!(
            "must have length less than or equal to {MAX_DOMAIN_NAME_LEN}"
        ));
    }
    for label in name.split('.') {
        if label.is_empty() {
            return Some("must not carry an empty label".to_string());
        }
        if !label.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
            return Some(
                "must be a domain name built from letters, digits, hyphens and dots".to_string(),
            );
        }
        if label.len() > MAX_DOMAIN_LABEL_LEN {
            return Some(format!(
                "must carry labels of at most {MAX_DOMAIN_LABEL_LEN} characters"
            ));
        }
        if label.starts_with('-') || label.ends_with('-') {
            return Some("must not carry a label that starts or ends with a hyphen".to_string());
        }
    }
    None
}

/// Why `method` is not a `DomainVerificationMethod` this service can act on, or `None`
/// when it is one of [`VERIFICATION_METHOD_VALUES`].
///
/// The model declares the member as an enum, so a conforming client never sends
/// anything else; checking it here means an unmodelled value is refused rather than
/// stored and projected back as a method with no challenge to publish.
pub fn verification_method_violation(method: &str) -> Option<String> {
    (!VERIFICATION_METHOD_VALUES.contains(&method)).then(|| {
        format!(
            "must satisfy enum value set: [{}]",
            VERIFICATION_METHOD_VALUES.join(", ")
        )
    })
}

/// The grammar a `resourceConfigurationId` has to satisfy: a bare VPC Lattice resource
/// configuration id, or the ARN of one. This is the text a refusal REPORTS;
/// [`resource_configuration_id_violation`] is what enforces it, alternative for
/// alternative and character class for character class.
///
/// RECORDED, not modelled: `ResourceConfigurationId` carries no `@pattern` in this
/// service's model, so nothing refuses a malformed value at the boundary — and the real
/// service refuses one at validation, reporting exactly this pattern. It is the union of
/// VPC Lattice's own two patterns (`com.amazonaws.vpclattice#ResourceConfigurationId`
/// `^rcfg-[0-9a-z]{17}$` and `com.amazonaws.vpclattice#ResourceConfigurationArn`), which
/// is why [`RESOURCE_CONFIGURATION_ID_PREFIX`] and [`LATTICE_ID_SUFFIX_LEN`] — the parts
/// this emulator MINTS ids from — are the same two bounds spelled out here.
///
/// The account segment is `\d{12}`, twelve ASCII digits, which is what an AWS account id
/// is. It is spelled with the `\d` shorthand because a quoted pattern is the service's
/// own pattern SOURCE text: a client repairs its request from the expression it reads
/// out of the refusal, so an equivalent respelling of a character class (`[0-9]{12}`
/// here) would advertise an expression the service does not publish.
pub const RESOURCE_CONFIGURATION_ID_PATTERN: &str = concat!(
    r"((rcfg-[0-9a-z]{17})|",
    r"(arn:[a-z0-9\-]+:vpc-lattice:[a-zA-Z0-9\-]+:\d{12}:",
    r"resourceconfiguration/rcfg-[0-9a-z]{17}))",
);

/// Whether `value` is `prefix` followed by exactly [`LATTICE_ID_SUFFIX_LEN`] characters
/// of `[0-9a-z]` — the bare id form of a VPC Lattice resource, which is also the form
/// [`base36_id`] mints.
fn lattice_id(value: &str, prefix: &str) -> bool {
    value.strip_prefix(prefix).is_some_and(|suffix| {
        suffix.len() == LATTICE_ID_SUFFIX_LEN
            && suffix
                .bytes()
                .all(|b| b.is_ascii_digit() || b.is_ascii_lowercase())
    })
}

/// Whether `value` is the ARN of a VPC Lattice resource configuration:
/// `arn:<partition>:vpc-lattice:<region>:<account>:resourceconfiguration/<id>`, with the
/// partition drawn from `[a-z0-9-]`, the region from `[a-zA-Z0-9-]`, the account twelve
/// ASCII digits, and the resource id in the bare form [`lattice_id`] accepts. Each
/// segment is the corresponding alternative of [`RESOURCE_CONFIGURATION_ID_PATTERN`].
///
/// Written out rather than run through a regex engine: the grammar is two fixed
/// alternatives of six fixed segments, not a language, so there is nothing to parse and
/// no dependency this one check has to pull into the workspace.
fn resource_configuration_arn(value: &str) -> bool {
    let fields: Vec<&str> = value.split(':').collect();
    let [arn, partition, service, region, account, resource] = fields.as_slice() else {
        return false;
    };
    let Some((kind, id)) = resource.split_once('/') else {
        return false;
    };
    *arn == "arn"
        && !partition.is_empty()
        && partition
            .bytes()
            .all(|b| b.is_ascii_digit() || b.is_ascii_lowercase() || b == b'-')
        && *service == VPC_LATTICE_ARN_SERVICE
        && !region.is_empty()
        && region
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        && account.len() == 12
        && account.bytes().all(|b| b.is_ascii_digit())
        && kind == KIND_RESOURCE_CONFIGURATION
        && lattice_id(id, RESOURCE_CONFIGURATION_ID_PREFIX)
}

/// Why `identifier` is not a VPC Lattice resource configuration identifier at all, or
/// `None` when it is one.
///
/// This is a SYNTACTIC check, decided from the value alone: it says nothing about
/// whether the account holds the resource, which is
/// [`ComAmazonawsSecurityagentSecurityagentState::resolve_resource_configuration`]'s
/// question. The returned text is the constraint the value missed, for the refusal's
/// `fieldList` entry.
///
/// The WHOLE value has to be an identifier — a well-formed id inside other text names no
/// resource — which is why neither alternative below accepts a prefix or a suffix around
/// itself, and why the reported pattern is read as anchored.
pub fn resource_configuration_id_violation(identifier: &str) -> Option<String> {
    let matches = lattice_id(identifier, RESOURCE_CONFIGURATION_ID_PREFIX)
        || resource_configuration_arn(identifier);
    (!matches).then(|| {
        format!("must satisfy regular expression pattern: {RESOURCE_CONFIGURATION_ID_PATTERN}")
    })
}

/// The ARN of the IAM Identity Center application this emulator stands up for an
/// application whose `idcInstanceArn` was supplied.
///
/// The instance segment is taken from the supplied instance ARN's own resource id
/// (`arn:aws:sso:::instance/<instance-id>`) so the two ARNs agree; an instance ARN
/// that names no usable id falls back to [`FALLBACK_IDC_INSTANCE_ID`]. The account
/// segment is the emulator's canonical account via `engine::emulator_arn`, and
/// `sso` ARNs carry no region, so the region passed is empty.
pub fn idc_application_arn(idc_instance_arn: &str, sequence: u64) -> String {
    let instance_id = idc_instance_arn
        .rsplit_once('/')
        .map(|(_, segment)| {
            segment
                .chars()
                .filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == '-')
                .take(64)
                .collect::<String>()
        })
        .filter(|segment| !segment.is_empty())
        .unwrap_or_else(|| FALLBACK_IDC_INSTANCE_ID.to_string());
    ::engine::emulator_arn(
        "sso",
        "",
        &format!("application/{instance_id}/apl-{sequence:016x}"),
    )
}

/// Encode the record id a page resumes at as an opaque `nextToken` under `prefix`.
///
/// The cursor names the record to resume AT, not an offset, so deleting a record
/// between two pages cannot make the next page skip or repeat one.
fn encode_cursor(prefix: &str, record_id: &str) -> String {
    format!("{prefix}{}", hex::encode(record_id))
}

/// The record id a `nextToken` minted under `prefix` resumes at, or `None` when the
/// token is not one this service minted for that list.
fn decode_cursor(prefix: &str, token: &str) -> Option<String> {
    let body = token.strip_prefix(prefix)?;
    let bytes = hex::decode(body).ok()?;
    let record_id = String::from_utf8(bytes).ok()?;
    (!record_id.is_empty()).then_some(record_id)
}

/// Encode the `applicationId` a `ListApplications` page resumes at as an opaque
/// `nextToken`.
pub fn encode_page_token(application_id: &str) -> String {
    encode_cursor(PAGE_TOKEN_PREFIX, application_id)
}

/// The `applicationId` a `nextToken` resumes at, or `None` when the token is not one
/// this service minted (the caller answers that with a `ValidationException`).
pub fn decode_page_token(token: &str) -> Option<String> {
    decode_cursor(PAGE_TOKEN_PREFIX, token)
}

/// Encode the `packId` a `ListSecurityRequirementPacks` page resumes at as an opaque
/// `nextToken`.
pub fn encode_pack_page_token(pack_id: &str) -> String {
    encode_cursor(PACK_PAGE_TOKEN_PREFIX, pack_id)
}

/// The `packId` a `ListSecurityRequirementPacks` `nextToken` resumes at, or `None`
/// when the token is not one this service minted for that list (the caller answers
/// that with a `ValidationException`).
pub fn decode_pack_page_token(token: &str) -> Option<String> {
    decode_cursor(PACK_PAGE_TOKEN_PREFIX, token)
}

/// Encode the private connection name a `ListPrivateConnections` page resumes at as an
/// opaque `nextToken`, on [`encode_page_token`]'s resume-AT rule.
pub fn encode_connection_page_token(name: &str) -> String {
    encode_cursor(PRIVATE_CONNECTION_PAGE_TOKEN_PREFIX, name)
}

/// The private connection name a `ListPrivateConnections` `nextToken` resumes at, or
/// `None` when the token is not one this listing minted.
pub fn decode_connection_page_token(token: &str) -> Option<String> {
    decode_cursor(PRIVATE_CONNECTION_PAGE_TOKEN_PREFIX, token)
}

/// Encode the `agentSpaceId` a `ListAgentSpaces` page resumes at as an opaque
/// `nextToken`, on [`encode_page_token`]'s resume-AT rule.
pub fn encode_agent_space_page_token(agent_space_id: &str) -> String {
    encode_cursor(AGENT_SPACE_PAGE_TOKEN_PREFIX, agent_space_id)
}

/// The `agentSpaceId` a `ListAgentSpaces` `nextToken` resumes at, or `None` when the
/// token is not one this listing minted (the caller answers that with a
/// `ValidationException`).
pub fn decode_agent_space_page_token(token: &str) -> Option<String> {
    decode_cursor(AGENT_SPACE_PAGE_TOKEN_PREFIX, token)
}

/// Encode the `targetDomainId` a `ListTargetDomains` page resumes at as an opaque
/// `nextToken`, on [`encode_page_token`]'s resume-AT rule.
pub fn encode_target_domain_page_token(target_domain_id: &str) -> String {
    encode_cursor(TARGET_DOMAIN_PAGE_TOKEN_PREFIX, target_domain_id)
}

/// The `targetDomainId` a `ListTargetDomains` `nextToken` resumes at, or `None` when the
/// token is not one this listing minted (the caller answers that with a
/// `ValidationException`).
pub fn decode_target_domain_page_token(token: &str) -> Option<String> {
    decode_cursor(TARGET_DOMAIN_PAGE_TOKEN_PREFIX, token)
}

/// Encode the point a `ListArtifacts` page resumes at as an opaque `nextToken`, on
/// [`encode_page_token`]'s resume-AT rule.
///
/// A listing of an agent space's artifacts walks them in upload order
/// ([`ArtifactRecord::sequence`]), so the cursor names the upload to resume AT rather
/// than an id: an artifact removed between two pages cannot make the next page skip or
/// repeat one, and a record the walk has not reached keeps its place however the ids
/// compare.
pub fn encode_artifact_page_token(sequence: u64) -> String {
    encode_cursor(ARTIFACT_PAGE_TOKEN_PREFIX, &format!("{sequence:016x}"))
}

/// The upload a `ListArtifacts` `nextToken` resumes at, or `None` when the token is not
/// one this listing minted.
pub fn decode_artifact_page_token(token: &str) -> Option<u64> {
    let body = decode_cursor(ARTIFACT_PAGE_TOKEN_PREFIX, token)?;
    u64::from_str_radix(&body, 16).ok()
}

/// Encode the record a page of a listing OF ONE PARENT resumes at as an opaque
/// `nextToken` under `prefix`, on [`encode_page_token`]'s resume-AT rule.
///
/// A record id is a resume point only inside the parent whose listing minted it — the
/// pack a security requirement belongs to, the agent space a threat model belongs to — so
/// the cursor carries that parent and [`decode_scoped_cursor`] refuses it against any
/// other, rather than resuming one parent's walk at another parent's record.
fn encode_scoped_cursor(prefix: &str, scope: &str, record_id: &str) -> String {
    encode_cursor(prefix, &format!("{scope}{CURSOR_SCOPE_SEPARATOR}{record_id}"))
}

/// The record a cursor minted under `prefix` resumes at inside `scope`, or `None` when
/// the token is not one that listing minted FOR THAT PARENT.
fn decode_scoped_cursor(prefix: &str, token: &str, scope: &str) -> Option<String> {
    let body = decode_cursor(prefix, token)?;
    let (minted_for, record_id) = body.split_once(CURSOR_SCOPE_SEPARATOR)?;
    (minted_for == scope && !record_id.is_empty()).then(|| record_id.to_string())
}

/// Encode the pack and the security requirement name a `ListSecurityRequirements` page
/// resumes at as an opaque `nextToken`.
pub fn encode_requirement_page_token(pack_id: &str, name: &str) -> String {
    encode_scoped_cursor(REQUIREMENT_PAGE_TOKEN_PREFIX, pack_id, name)
}

/// The security requirement name a `ListSecurityRequirements` `nextToken` resumes at
/// inside `pack_id`, or `None` when the token is not one this listing minted FOR THAT
/// PACK.
pub fn decode_requirement_page_token(token: &str, pack_id: &str) -> Option<String> {
    decode_scoped_cursor(REQUIREMENT_PAGE_TOKEN_PREFIX, token, pack_id)
}

/// Encode the agent space and the `threatModelId` a `ListThreatModels` page resumes at as
/// an opaque `nextToken`.
pub fn encode_threat_model_page_token(agent_space_id: &str, threat_model_id: &str) -> String {
    encode_scoped_cursor(
        THREAT_MODEL_PAGE_TOKEN_PREFIX,
        agent_space_id,
        threat_model_id,
    )
}

/// The `threatModelId` a `ListThreatModels` `nextToken` resumes at inside
/// `agent_space_id`, or `None` when the token is not one this listing minted FOR THAT
/// AGENT SPACE.
pub fn decode_threat_model_page_token(token: &str, agent_space_id: &str) -> Option<String> {
    decode_scoped_cursor(THREAT_MODEL_PAGE_TOKEN_PREFIX, token, agent_space_id)
}

/// Encode the `threatModelJobId` a `ListThreatModelJobs` page resumes at as an opaque
/// `nextToken`, scoped to BOTH the agent space and the threat model whose jobs that walk
/// holds.
///
/// A listing of jobs is a listing of one threat model OF one agent space, so the pair is
/// what the cursor is a resume point inside: the space is the scope
/// [`encode_scoped_cursor`] carries, and the threat model is carried in front of the job id
/// under the same separator, which splits only at its first occurrence.
pub fn encode_threat_model_job_page_token(
    agent_space_id: &str,
    threat_model_id: &str,
    threat_model_job_id: &str,
) -> String {
    encode_scoped_cursor(
        THREAT_MODEL_JOB_PAGE_TOKEN_PREFIX,
        agent_space_id,
        &format!("{threat_model_id}{CURSOR_SCOPE_SEPARATOR}{threat_model_job_id}"),
    )
}

/// The `threatModelJobId` a `ListThreatModelJobs` `nextToken` resumes at inside the threat
/// model `threat_model_id` of `agent_space_id`, or `None` when the token is not one this
/// listing minted FOR THAT PAIR.
pub fn decode_threat_model_job_page_token(
    token: &str,
    agent_space_id: &str,
    threat_model_id: &str,
) -> Option<String> {
    let body = decode_scoped_cursor(THREAT_MODEL_JOB_PAGE_TOKEN_PREFIX, token, agent_space_id)?;
    let (minted_for, threat_model_job_id) = body.split_once(CURSOR_SCOPE_SEPARATOR)?;
    (minted_for == threat_model_id && !threat_model_job_id.is_empty())
        .then(|| threat_model_job_id.to_string())
}

/// Encode the `threatId` a `ListThreats` page resumes at as an opaque `nextToken`, scoped
/// to BOTH the agent space and the threat model job whose threats that walk holds.
///
/// A listing of threats is a listing of one job OF one agent space, so the pair is what the
/// cursor is a resume point inside, carried exactly as
/// [`encode_threat_model_job_page_token`] carries its own pair.
pub fn encode_threat_page_token(
    agent_space_id: &str,
    threat_job_id: &str,
    threat_id: &str,
) -> String {
    encode_scoped_cursor(
        THREAT_PAGE_TOKEN_PREFIX,
        agent_space_id,
        &format!("{threat_job_id}{CURSOR_SCOPE_SEPARATOR}{threat_id}"),
    )
}

/// The `threatId` a `ListThreats` `nextToken` resumes at inside the threat model job
/// `threat_job_id` of `agent_space_id`, or `None` when the token is not one this listing
/// minted FOR THAT PAIR.
pub fn decode_threat_page_token(
    token: &str,
    agent_space_id: &str,
    threat_job_id: &str,
) -> Option<String> {
    let body = decode_scoped_cursor(THREAT_PAGE_TOKEN_PREFIX, token, agent_space_id)?;
    let (minted_for, threat_id) = body.split_once(CURSOR_SCOPE_SEPARATOR)?;
    (minted_for == threat_job_id && !threat_id.is_empty()).then(|| threat_id.to_string())
}

/// The region this request was signed for, from its SigV4 credential scope;
/// [`DEFAULT_REGION`] when it carries none.
///
/// The scope is caller-controlled text and the value lands inside a derived domain
/// name and inside an ARN, so anything that is not a plausible region label is refused
/// here and the default used instead: a generated domain or ARN can never carry
/// arbitrary request text.
pub fn request_region(parts: &::http::request::Parts) -> String {
    ::emulator_server::sigv4_credential_scope(&parts.headers)
        .map(|scope| scope.region)
        .filter(|region| {
            !region.is_empty()
                && region.len() <= 64
                && region
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
        .unwrap_or_else(|| DEFAULT_REGION.to_string())
}

/// This service's store in the shared engine: call it with a handler's `&*self.engine`.
///
/// Answer `None` with a modelled server error, never with a fresh engine.
pub fn service_state<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<ComAmazonawsSecurityagentSecurityagentState>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<ComAmazonawsSecurityagentSecurityagentState>)
}
