// SPDX-License-Identifier: CC0-1.0

//! How this service WORDS a resource the account does not hold.
//!
//! One module for the not-found sentences of every resource family this service serves —
//! the lineage, pipeline and experiment-trial template, the hosting template, the AI
//! family's, the HyperPod cluster's and the node's — so the reader, the delete and the
//! create of one resource kind cannot word the same fact differently, and so the one place
//! a caller's parser reads is the one place a change has to be made.

use super::*;

/// How SageMaker's lineage, pipeline and experiment-trial readers state a resource the
/// account does not hold: the entity kind, then the identifier RESOLVED TO ITS ARN in
/// single quotes, then `does not exist.`
///
/// These resources are addressed by name OR by ARN (`ExperimentEntityNameOrArn`,
/// `PipelineNameOrArn`) — or, for a trial, by name alone — and the recorded refusals
/// report the ARN the request resolved to whichever form arrived, so the identifier a
/// consumer extracts from the message is the same one it would read off a successful
/// call. The single quotes are part of that rule: a parser that cuts on them has to find
/// them, and they are what delimits the ARN when the resource name carries no separator
/// of its own.
///
/// Stated once here so the reader and the delete of one resource kind, and the kinds
/// sharing the template, cannot word the same fact differently. The hosting resources
/// (model, endpoint configuration, endpoint) use their OWN recorded template instead —
/// `Could not find <kind> "<identifier as the caller sent it>".` — so they do not come
/// through here.
pub fn does_not_exist(entity: &str, arn: &str) -> String {
    entity_not_found(entity, arn, ArnQuoting::SingleQuoted)
}

/// The entity label [`does_not_exist`] names a lineage action by.
pub const ACTION_ENTITY: &str = "Action";

/// The entity label [`does_not_exist`] names a lineage artifact by.
pub const ARTIFACT_ENTITY: &str = "Artifact";

/// How this service states an `ArtifactName` the Region already has an artifact under:
/// the name the request sent, then the ARN of the artifact holding it.
///
/// `ArtifactName` is documented unique to an account in a Region, so every call that
/// takes a name for an artifact — the create that mints one and the update that renames
/// one — refuses a name already taken, and they word that one fact here rather than
/// twice.
pub fn artifact_name_in_use(name: &str, holder_arn: &str) -> String {
    format!("The artifact name \"{name}\" is already in use by \"{holder_arn}\".")
}

/// The entity label [`does_not_exist`] names a lineage context by.
pub const CONTEXT_ENTITY: &str = "Context";

/// The entity label a lineage not-found sentence names an ARN by when the sentence names no
/// kind: the noun an operation resolving one END OF AN EDGE words its refusal with
/// (`crate::state::association_end_does_not_exist`), and the fallback for an ARN that
/// carries no entity kind at all (`crate::state::lineage_entity_does_not_exist`).
///
/// An `AssociationEntityArn` may name any of five entity kinds (experiment,
/// experiment-trial-component, artifact, action, context). An operation that asks about ONE
/// entity names the kind the submitted ARN itself carries; one that resolves an edge's end
/// reports that the ARN names nothing, for which the generic noun is what it states — and a
/// value that is no SageMaker resource ARN, or carries a kind segment this service holds no
/// lineage entities under, names no kind to report either way.
pub const ASSOCIATION_END_ENTITY: &str = "Resource";

/// The entity label [`does_not_exist`] names a lineage group by — the resource TYPE name,
/// one word, as the service spells it there (the same way
/// [`MODEL_PACKAGE_GROUP_ENTITY`] spells its kind): `LineageGroup '<arn>' does not
/// exist.`
pub const LINEAGE_GROUP_ENTITY: &str = "LineageGroup";

/// The entity label [`does_not_exist`] names a pipeline by.
pub const PIPELINE_ENTITY: &str = "Pipeline";

/// How this service states a pipeline version a request named by ID that the pipeline it
/// names has no version for: the pipeline's ARN, then the id nothing answers to, as the
/// service words that refusal — `Pipeline <arn> does not have Version <id>`, with the
/// version spelled the way the console labels one.
///
/// Stated once here because four operations resolve a version of a pipeline the same way
/// — the describe of a pipeline, the start of an execution, the listing of a pipeline's
/// executions and the update of a version — so none of them can word the one fact
/// differently.
pub fn pipeline_version_id_not_found(pipeline_arn: &str, version: i64) -> String {
    format!("Pipeline {pipeline_arn} does not have Version {version}")
}

/// How this service states a pipeline version a request named by ALIAS that no version of
/// that pipeline holds — the refusal each of those members documents ("if no version of the
/// pipeline has this alias, the request fails with a `ResourceNotFound` error").
///
/// The ALIAS leads, in single quotes, and the pipeline it was looked up in trails as the ARN
/// the request's `PipelineName` resolves to: a client telling "no such alias" from "no such
/// pipeline" matches the opening clause, so the thing that was missing is what the sentence
/// opens with. Worded differently from its id counterpart above, which names the pipeline
/// first, because the service words the two lookups as it records them.
///
/// Stated once here so the describe of a pipeline, the start of an execution and the listing
/// of a pipeline's executions cannot word the one fact differently.
pub fn pipeline_version_alias_not_found(pipeline_arn: &str, alias: &str) -> String {
    format!("Alias '{alias}' not found for pipeline {pipeline_arn}")
}

/// The ARN resource kind a pipeline carries, i.e. the `<kind>` in [`resource_arn`], as
/// the modelled `PipelineArn` pattern spells it
/// (`^arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:([0-9]{12}|aws):pipeline/`). Named once here
/// so the create mints, the readers resolve and the refusals match the one kind.
pub const PIPELINE_ARN_KIND: &str = "pipeline";

/// The entity label [`does_not_exist`] names one execution of a pipeline by.
pub const PIPELINE_EXECUTION_ENTITY: &str = "Pipeline execution";

/// The entity label [`does_not_exist`] names an experiment trial by.
pub const TRIAL_ENTITY: &str = "Trial";

/// The entity label [`does_not_exist`] names an experiment by.
pub const EXPERIMENT_ENTITY: &str = "Experiment";

/// The entity label [`does_not_exist`] names an experiment trial component by — two
/// words, as the sentence spells the kind the ARN segment hyphenates
/// ([`TRIAL_COMPONENT_KIND`]).
pub const TRIAL_COMPONENT_ENTITY: &str = "Trial component";

/// How every operation that cannot resolve the experiment a request names states it: the
/// [`does_not_exist`] sentence over the experiment's ARN, resolved from the requested
/// `ExperimentName` against the Region the request signed for.
///
/// The same template as [`trial_does_not_exist`], because an experiment is addressed the
/// same way its trials are — by NAME only (`ExperimentEntityName`) — so the ARN in the
/// message is one [`resource_arn`] resolves rather than the name echoed, and a consumer
/// cuts the same identifier out of the refusal that a successful call would have answered.
pub fn experiment_does_not_exist(region: &str, experiment_name: &str) -> String {
    does_not_exist(
        EXPERIMENT_ENTITY,
        &resource_arn(region, EXPERIMENT_KIND, experiment_name),
    )
}

/// The ARN resource kind an experiment trial carries, i.e. the `<kind>` in
/// [`resource_arn`]. Fixed by `TrialArn`'s modelled pattern
/// (`^arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:[0-9]{12}:experiment-trial/`), and named once
/// here so the create mints and every reader matches the same ARN.
pub const TRIAL_KIND: &str = "experiment-trial";

/// How every operation that cannot resolve the trial a request names states it: the
/// [`does_not_exist`] sentence over the trial's ARN, resolved from the requested
/// `TrialName` against the Region the request signed for.
///
/// A trial is addressed by NAME only (`ExperimentEntityName`), so the ARN in the message
/// is always one [`resource_arn`] resolves — and it is resolved, rather than the name
/// echoed, so the identifier a consumer cuts out of the refusal is the same one a
/// successful call would have answered. Stated once here so the readers, the delete and
/// the two membership operations cannot word the same fact differently.
pub fn trial_does_not_exist(region: &str, trial_name: &str) -> String {
    does_not_exist(TRIAL_ENTITY, &resource_arn(region, TRIAL_KIND, trial_name))
}

/// How SageMaker refuses the delete of a trial that trial components are still part of:
/// the entity label, the trial's own ARN in SINGLE QUOTES, and the condition that blocks
/// the delete, as ONE fixed sentence.
///
/// The resolved ARN is the only variable part. The sentence states the CONDITION and not
/// how much of it there is: the number of components that make the trial up is state this
/// refusal does not publish, so the message reads the same whether one component or fifty
/// block the delete, and a consumer matching it never has to parse a count out of it. The
/// caller clears the condition with `DeleteTrialComponent` / `DisassociateTrialComponent`,
/// over the components `ListTrialComponents` reports for the trial.
pub fn trial_has_components(arn: &str) -> String {
    format!("{TRIAL_ENTITY} '{arn}' has trial components and cannot be deleted.")
}

/// How every operation that cannot resolve the trial component a request names states it:
/// the [`does_not_exist`] sentence over the component's ARN, resolved from the requested
/// `TrialComponentName` against the Region the request signed for.
///
/// The same template as [`trial_does_not_exist`], for the same reason: a component is
/// addressed by name (or, for the reader, by the ARN that name resolves to), so the
/// identifier the sentence names is the one a successful call would have answered. Stated
/// once here so the reader, the delete and the two membership operations cannot word the
/// same fact differently.
pub fn trial_component_does_not_exist(region: &str, trial_component_name: &str) -> String {
    does_not_exist(
        TRIAL_COMPONENT_ENTITY,
        &resource_arn(region, TRIAL_COMPONENT_KIND, trial_component_name),
    )
}

/// How the `does not exist.` sentence renders the ARN it names — the ONE thing the two
/// recorded templates that use it differ in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ArnQuoting {
    /// As the lineage and pipeline family records it: `'<arn>'`.
    SingleQuoted,
    /// As the algorithm and model-package-group family records it: `<arn>`.
    Bare,
}

/// The one `<Entity> <identifier> does not exist.` sentence, with `quoting` deciding how
/// the resolved ARN is rendered.
///
/// Private, and reached through [`does_not_exist`] / [`entity_does_not_exist`], so a call
/// site names the recorded family it belongs to rather than passing a bare flag — and so
/// the sentence itself is written once and the two shapes cannot drift apart.
pub(super) fn entity_not_found(entity: &str, arn: &str, quoting: ArnQuoting) -> String {
    let identifier = match quoting {
        ArnQuoting::SingleQuoted => format!("'{arn}'"),
        ArnQuoting::Bare => arn.to_string(),
    };
    format!("{entity} {identifier} does not exist.")
}

/// How SageMaker's algorithm and model-package-group operations state a resource the
/// account does not hold: the entity label as the service words it, then the identifier
/// RESOLVED TO ITS ARN — UNQUOTED — then `does not exist.`
///
/// Same sentence as [`does_not_exist`] and the same reason for reporting the resolved ARN
/// (both kinds are addressed by name or by ARN, so the identifier a consumer extracts is
/// the one a successful call would report); the single quotes that family's recorded
/// refusals carry are what differs, which is why the quoting is [`ArnQuoting`]'s to decide
/// and not each caller's.
///
/// Stated once here so the readers, the deletes and the creates that reference one of
/// these resources cannot word the same fact differently.
pub fn entity_does_not_exist(entity: &str, arn: &str) -> String {
    entity_not_found(entity, arn, ArnQuoting::Bare)
}

/// The entity label [`entity_does_not_exist`] names an algorithm by.
pub const ALGORITHM_ENTITY: &str = "Algorithm";

/// The entity label [`entity_does_not_exist`] names a model package group by — one word,
/// as the service spells it there, where the group's own conflict refusal spells it out.
pub const MODEL_PACKAGE_GROUP_ENTITY: &str = "ModelPackageGroup";

/// The ARN resource kind a model package group carries, i.e. the `<kind>` in
/// [`resource_arn`], as the modelled `ModelPackageGroupArn` pattern spells it
/// (`^arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]{9,16}:[0-9]{12}:model-package-group/[\S]{1,2048}$`).
/// Named once here so the create mints, the readers resolve and the refusals match the
/// one kind.
pub const MODEL_PACKAGE_GROUP_ARN_KIND: &str = "model-package-group";

/// How SageMaker states that something a request named could not be found at all:
/// `Cannot find`, then WHAT was looked for, then the ARN it resolves to — BARE, with no
/// quoting around it and NO closing period.
///
/// A second not-found sentence beside [`does_not_exist`], and the one the recorded
/// refusals of this service's code-repository and model-package-group-policy surfaces
/// carry. Written once here so every subject stated through it — a resource kind, or a
/// resource POLICY of a resource — words the one sentence identically, and so the
/// identifier a consumer cuts out of the message is in the same place whichever subject
/// it names.
pub fn cannot_find(subject: &str, arn: &str) -> String {
    format!("Cannot find {subject}: {arn}")
}

/// What [`cannot_find`] names a code repository as — one word, as the service spells that
/// resource kind there.
pub const CODE_REPOSITORY_SUBJECT: &str = "CodeRepository";

/// The ARN resource kind a code repository carries, i.e. the `<kind>` in
/// [`resource_arn`], as the modelled `CodeRepositoryArn` pattern spells it
/// (`^arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]{9,16}:[0-9]{12}:code-repository/`). Named once
/// here so the create mints, the readers resolve and the refusals match the one kind.
pub const CODE_REPOSITORY_ARN_KIND: &str = "code-repository";

/// What [`cannot_find`] names a model package group as — spelled in WORDS there, where the
/// group's own `does not exist.` sentence spells it as one
/// ([`MODEL_PACKAGE_GROUP_ENTITY`]).
///
/// The subject a PUT of a group policy names: the group it would attach a document to is
/// not one this account holds, which is a different fact from the policy's absence a read
/// reports ([`resource_policy_not_found`]) — so the two states a caller tells apart by
/// text stay distinguishable.
pub const MODEL_PACKAGE_GROUP_SUBJECT: &str = "Model Package Group";

/// What [`cannot_find`] names a resource POLICY of a model package group as. The `for`
/// belongs to the subject: the ARN the sentence ends with names the group, not the policy.
pub(super) const RESOURCE_POLICY_SUBJECT: &str = "resource policy for";

/// How SageMaker states that there is no resource policy to report or release for a model
/// group: the [`cannot_find`] sentence naming the policy.
///
/// A name no group is stored under and a group carrying no policy are the SAME answer —
/// there is no policy — so the sentence names the ARN the request's `ModelPackageGroupName`
/// resolves to in the Region it signed for rather than distinguishing the two. Stated once
/// here so the read and the delete of a group policy word the same fact the same way.
pub fn resource_policy_not_found(group_arn: &str) -> String {
    cannot_find(RESOURCE_POLICY_SUBJECT, group_arn)
}

/// How SageMaker's hosting operations state a resource the account does not hold: the
/// resource kind as the service words it, then the identifier AS THE CALLER SENT IT, in
/// double quotes.
///
/// A model, an endpoint configuration and an endpoint are addressed by NAME, and the
/// recorded refusals quote that name — never an ARN the service synthesised from it,
/// which is an identifier the caller never supplied and which a consumer extracting the
/// offending resource from the message cannot match against what it sent.
///
/// Stated once here so every operation that resolves one of these references — the
/// readers, the deletes, and the creates that reference another resource — words the
/// same fact the same way.
pub fn could_not_find(kind: &str, identifier: &str) -> String {
    format!("Could not find {kind} \"{identifier}\".")
}

/// The kind label [`could_not_find`] names a model by.
pub const MODEL_KIND_LABEL: &str = "model";

/// How an operation that reaches its model reference through a DESCRIBE-MODEL preflight
/// states that the describe failed: the preflight's own sentence, then the failure the
/// describe answered ([`could_not_find`] over [`MODEL_KIND_LABEL`]).
///
/// The wrapper is what distinguishes a refusal raised while resolving the model from one
/// the operation's own input validation raised, so a caller — or an operator reading a
/// log — can tell which stage rejected the request. Operations that resolve a model
/// reference directly answer the inner sentence alone.
pub fn failed_to_describe_model(inner: &str) -> String {
    format!("Failed to describe model due to validation failure with following error: {inner}")
}

/// The kind label [`could_not_find`] names an endpoint configuration by.
pub const ENDPOINT_CONFIG_KIND_LABEL: &str = "endpoint configuration";

/// The kind label [`could_not_find`] names an endpoint by.
pub const ENDPOINT_KIND_LABEL: &str = "endpoint";

/// The entity label [`entity_does_not_exist`] names a model package by — one word, the
/// way the service spells it for this resource.
pub const MODEL_PACKAGE_ENTITY: &str = "ModelPackage";

/// The ARN resource kind a model package carries, i.e. the `<kind>` in [`resource_arn`],
/// as the modelled `ModelPackageArn` pattern spells it
/// (`^arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]{9,16}:[0-9]{12}:model-package/`).
pub const MODEL_PACKAGE_KIND: &str = "model-package";

/// How every operation that cannot resolve the model package a request names states it:
/// the [`entity_does_not_exist`] sentence over the package's ARN.
///
/// The identifier is the ARN [`arn_from_name_or_arn`] decides rather than the name echoed,
/// so a bare name, a `<group>/<version>` pair and an ARN all report the one identifier a
/// successful call would have answered with. Stated once here so the readers and the
/// deletes of this resource cannot word the same fact differently.
pub fn model_package_not_found(region: &str, identifier: &str) -> String {
    entity_does_not_exist(
        MODEL_PACKAGE_ENTITY,
        &arn_from_name_or_arn(region, MODEL_PACKAGE_KIND, identifier),
    )
}

/// The `<Entity> '<identifier>' not found` clause SageMaker's AI benchmarking family
/// states an unresolvable reference with, written once so the two sentences built on it
/// cannot drift apart.
pub(super) fn not_found_clause(entity: &str, identifier: &str) -> String {
    format!("{entity} '{identifier}' not found")
}

/// How SageMaker's AI benchmarking family states a resource the account does not hold: the
/// entity label as the service words it, then the identifier AS THE CALLER SENT IT in
/// single quotes, then `not found.`
///
/// An AI workload configuration, a benchmark job and a recommendation job are addressed by
/// NAME (a job reference is an `AIEntityName`; a configuration reference also admits its
/// ARN), and the recorded refusals quote the identifier the REQUEST carried — never an ARN
/// the service synthesised from it, which is a value the caller never supplied and which a
/// consumer extracting the offending resource from the message cannot match against what
/// it sent.
///
/// Stated once here so the readers, the stops and the deletes of this family word the same
/// fact the same way; a CREATE that cannot resolve a reference of this family states the
/// scope it searched instead ([`ai_entity_not_found_for_account`]).
pub fn ai_entity_not_found(entity: &str, identifier: &str) -> String {
    format!("{}.", not_found_clause(entity, identifier))
}

/// How a CREATE of this family states a referenced resource the account does not hold: the
/// [`ai_entity_not_found`] clause, then the scope the service searched — the account the
/// request was signed for.
///
/// The extra clause is the recorded difference between resolving a reference on the way to
/// creating something and reading the resource itself: a create's caller named a
/// configuration it expected the account to hold, so the refusal says where it was looked
/// for.
pub fn ai_entity_not_found_for_account(entity: &str, identifier: &str) -> String {
    format!("{} for this account.", not_found_clause(entity, identifier))
}

/// The internal service the AI family's DELETE operations front, as the rendering they
/// relay names it.
pub(super) const AI_INNER_SERVICE: &str = "SageMakerLumen";

/// The status that internal service raised the refusal with, as its rendering states it —
/// the client-error status, the same one this endpoint answers the call with.
pub(super) const AI_INNER_SERVICE_STATUS: u16 = 400;

/// How many attempts the relayed call took: one. A client error is not retried, so the
/// attempt that raised it is the only one the rendering can count.
pub(super) const AI_INNER_SERVICE_ATTEMPTS: u8 = 1;

/// How the AI family's DELETE operations state a resource the account does not hold: the
/// family's [`ai_entity_not_found`] sentence, then the tail that names where the failure
/// came from.
///
/// These deletes front an internal service, and what they report is THAT service's own
/// rendering of the failure — the sentence, the service it was raised by, the status it was
/// raised with, the request id of that inner call and how many attempts it took. The
/// family's reads and creates answer the bare sentence, so the tail belongs to the deletes
/// alone.
///
/// The request id is the only per-run field: it is minted per call from the emulator's one
/// request-id mint (`service_common::query_error_envelope::new_request_id`, a fresh v4
/// UUID), because nothing in the request carries one to echo and the inner call is this
/// call's own — so it is indistinguishable from the id the framework's own renderers
/// report, and no value of one recorded run is baked in.
pub fn ai_entity_not_found_relayed(entity: &str, identifier: &str) -> String {
    format!(
        "{} (Service: {AI_INNER_SERVICE}, Status Code: {AI_INNER_SERVICE_STATUS}, \
         Request ID: {}) (SDK Attempt Count: {AI_INNER_SERVICE_ATTEMPTS})",
        ai_entity_not_found(entity, identifier),
        ::service_common::query_error_envelope::new_request_id(),
    )
}

/// The entity label the AI family's not-found sentences name an AI workload configuration
/// by — one word, as the service spells the resource in these messages.
pub const AI_WORKLOAD_CONFIG_ENTITY: &str = "AIWorkloadConfig";

/// The entity label the AI family's not-found sentences name an AI benchmark job by.
pub const AI_BENCHMARK_JOB_ENTITY: &str = "AIBenchmarkJob";

/// How SageMaker's training-job readers state a job this account does not hold.
///
/// A FIXED sentence naming no identifier at all — the recorded wording for this resource,
/// where the hosting operations quote the name the caller sent ([`could_not_find`]) and
/// the lineage family reports a resolved ARN ([`does_not_exist`]). A reader that answers
/// it has stored nothing under the name the request carried.
pub const REQUESTED_RESOURCE_NOT_FOUND: &str = "Requested resource not found.";

/// How every notebook-instance operation that ACTS on the instance — the stop, the delete,
/// the presigned-URL mint and the tag calls that address its ARN — states a notebook
/// instance this account does not hold: the resource kind as the service spells it, the ARN
/// the request's `NotebookInstanceName` resolves to, and `does not exist` with no closing
/// period.
///
/// A separate template from the fixed [`NOTEBOOK_INSTANCE_RECORD_NOT_FOUND`] token the
/// READER of this resource answers, because the service words the two differently — the
/// same split the processing-job family has between its read and its update templates. The
/// reader's token is a sentinel carrying nothing of the request; these calls name the
/// resource they could not act on, so the ARN the requested name resolves to in the Region
/// the request signed for is interpolated.
#[must_use]
pub fn notebook_instance_does_not_exist(arn: &str) -> String {
    format!("Notebook Instance {arn} does not exist")
}

/// How SageMaker states a hyperparameter tuning job the account does not hold: the name
/// AS THE CALLER SENT IT, in the sentence that tells it to send another one.
///
/// The recorded wording for this resource — neither the hosting family's quoted
/// identifier ([`could_not_find`]) nor the lineage family's resolved ARN
/// ([`does_not_exist`]) — stated once so every operation that resolves a tuning-job
/// reference words the same fact the same way.
pub fn tuning_job_not_found(name: &str) -> String {
    format!("Amazon SageMaker can't find a tuning job called {name}. Type another name.")
}

/// How SageMaker states that a hyperparameter tuning job has no run left to stop: the name
/// AS THE CALLER SENT IT, in the ONE sentence that covers both ways a stop arrives too
/// late.
///
/// A job the service is already stopping and a job that has reached a terminal status are
/// the same answer — there is no running job for this call to act on — so the sentence
/// names neither the status the job is in nor which of the two conditions held: a caller
/// stopping jobs idempotently matches one sentence rather than one per status. The job's
/// name is the only value it carries, taken from the request.
pub fn tuning_job_not_stoppable(name: &str) -> String {
    format!(
        "You can't stop the {name} tuning job because it is being stopped or is already in \
         a terminal state."
    )
}

/// How SageMaker words a HyperPod cluster this account does not hold, as the CONDITION
/// alone: the sentence every refusal of this fact is built from.
///
/// A FIXED sentence carrying NOTHING from the request, so no refusal leaks an ARN the caller
/// never supplied or a name it can only match against its own input. Stated once here so
/// every refusal of this fact words it the same way.
///
/// It is the WHOLE message where a refusal states this condition about a cluster that is
/// merely a request PARAMETER — an operation whose subject hangs off the cluster and that
/// models no not-found of its own, so an unresolvable cluster fails its documented
/// precondition and is refused 400 `ValidationException`. Where the cluster is the
/// ARN-addressed SUBJECT instead, the lookup that answers states its own class in front of
/// this sentence ([`arn_cluster_not_found`]).
pub const CLUSTER_NOT_FOUND: &str = "Specified cluster not found";

/// The class the ARN-addressed HyperPod cluster lookup states in front of
/// [`CLUSTER_NOT_FOUND`], as that lookup words its own refusal (`<class>: <condition>`).
///
/// The one place in this service's cluster wording where a class is part of the MESSAGE:
/// everywhere else an error's class travels in the response's error-code field alone, which
/// is why neither the by-name arm nor the node lookup's sentence carries one.
pub(super) const CLUSTER_NOT_EXISTS_CLASS: &str = "ClusterNotExistsException";

/// How the ARN-addressed cluster lookup words a cluster this account does not hold: its own
/// class, a colon and a space, then [`CLUSTER_NOT_FOUND`].
///
/// Fixed text end to end — the ARN is echoed nowhere, since a cluster's ARN carries the
/// minted cluster id rather than a name anyone chose, so there is nothing in it to report
/// back that the caller did not already send.
pub fn arn_cluster_not_found() -> String {
    format!("{CLUSTER_NOT_EXISTS_CLASS}: {CLUSTER_NOT_FOUND}")
}

/// How SageMaker words a HyperPod cluster this account does not hold, for the operations
/// that address the cluster ITSELF.
///
/// `ClusterName` is a `ClusterNameOrArn`, and WHICH of the two forms arrived decides which
/// lookup answered, so it decides the sentence too:
///
/// * a NAME is resolved in the control plane's own cluster directory, which states the
///   identifier the request carried, unquoted, with no trailing period — echoed rather
///   than resolved, because a cluster's ARN carries the minted cluster id rather than its
///   name, so resolving the name of a cluster that does not exist would report an
///   identifier nobody supplied, and carrying no class, which travels in the error code;
///
/// * an ARN is resolved by the cluster lookup that answers for a cluster addressed by the id
///   it was minted with, and that lookup words its refusal with its own class in front of the
///   condition ([`arn_cluster_not_found`]) — the same sentence whichever operation was
///   handed the ARN, since every one of them resolves it through this one lookup.
///
/// Stated once here so the cluster readers, the delete, the node-inventory, the node-batch
/// and the node-volume operations cannot word the same fact differently; reached through
/// [`ComAmazonawsSagemakerSagemakerState::cluster_not_found`].
pub fn cluster_not_found(identifier: &str) -> String {
    if identifier.starts_with(ARN_PREFIX) {
        return arn_cluster_not_found();
    }
    format!("Cluster with name {identifier} not found")
}

/// How the NODE-INVENTORY listing words a HyperPod cluster this account does not hold.
///
/// The listing's subject is the node inventory, not the cluster resource: it resolves the
/// identifier only to reach the nodes it reports, and the recorded refusal of that listing
/// states the CONDITION alone ([`CLUSTER_NOT_FOUND`]) for the ARN form, with no class in
/// front of it — the error's class travels in the response's error-code field, which is
/// where every other sentence of this service leaves it. The operations that address the
/// cluster resource itself resolve it through the control plane's own directory and keep
/// that lookup's wording ([`cluster_not_found`]).
///
/// The NAME form is the directory's sentence either way: a name reaches no ARN lookup at
/// all, so there is no second wording for it to differ from.
pub fn listed_nodes_cluster_not_found(identifier: &str) -> String {
    if identifier.starts_with(ARN_PREFIX) {
        return CLUSTER_NOT_FOUND.to_string();
    }
    cluster_not_found(identifier)
}

/// How the HyperPod node lookup words a node reference that names no node of the cluster.
///
/// Fixed text, and DIFFERENT from [`CLUSTER_NOT_FOUND`]: the two unknown-identifier cases
/// of one request — the cluster the request addresses, and the node it names inside it —
/// are what a caller tells apart by the refusal's SENTENCE, since both are a resource the
/// operation could not find and both carry the modelled not-found CODE.
pub const CLUSTER_NODE_NOT_FOUND: &str = "Specified cluster node not found";

/// The one `<Entity> with arn <arn> could not be found` sentence — how the HyperPod
/// task-governance resources (the cluster policy and the compute quota) state one this
/// account does not hold.
///
/// Private, and reached through [`cluster_scheduler_config_not_found`] /
/// [`compute_quota_not_found`], so a call site names the resource it refuses rather than
/// spelling the sentence again. Both resources are addressed by the id SageMaker minted,
/// and both refusals name the ARN that id resolves to — unquoted, with no trailing period.
pub(super) fn arn_could_not_be_found(entity: &str, arn: &str) -> String {
    format!("{entity} with arn {arn} could not be found")
}

/// The ARN resource kind a cluster policy carries, i.e. the `<kind>` in [`resource_arn`],
/// as the modelled `ClusterSchedulerConfigArn` pattern spells it
/// (`^arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]{9,16}:[0-9]{12}:cluster-scheduler-config/`).
pub const CLUSTER_SCHEDULER_CONFIG_KIND: &str = "cluster-scheduler-config";

/// The entity label [`arn_could_not_be_found`] names a cluster policy by, as the service
/// words it — not the modelled shape name, and not this crate's `cluster policy` prose.
pub(super) const CLUSTER_SCHEDULER_CONFIG_ENTITY: &str = "Cluster scheduler config";

/// How every operation that cannot resolve the cluster policy a request names states it:
/// the [`arn_could_not_be_found`] sentence over the policy's ARN, resolved from the
/// requested `ClusterSchedulerConfigId` against the Region the request signed for.
pub fn cluster_scheduler_config_not_found(region: &str, config_id: &str) -> String {
    arn_could_not_be_found(
        CLUSTER_SCHEDULER_CONFIG_ENTITY,
        &resource_arn(region, CLUSTER_SCHEDULER_CONFIG_KIND, config_id),
    )
}

/// The ARN resource kind a compute quota carries, i.e. the `<kind>` in [`resource_arn`],
/// as the modelled `ComputeQuotaArn` pattern spells it
/// (`^arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:[0-9]{12}:compute-quota/`).
pub const COMPUTE_QUOTA_KIND: &str = "compute-quota";

/// The entity label [`arn_could_not_be_found`] names a compute quota by, as the service
/// words it.
pub(super) const COMPUTE_QUOTA_ENTITY: &str = "Compute Quota";

/// How every operation that cannot resolve the compute quota a request names states it:
/// the [`arn_could_not_be_found`] sentence over the quota's ARN, resolved from the
/// requested `ComputeQuotaId` against the Region the request signed for.
pub fn compute_quota_not_found(region: &str, quota_id: &str) -> String {
    arn_could_not_be_found(
        COMPUTE_QUOTA_ENTITY,
        &resource_arn(region, COMPUTE_QUOTA_KIND, quota_id),
    )
}

/// The ARN resource kind a JumpStart hub carries, i.e. the `<kind>` in [`resource_arn`],
/// as the modelled `HubNameOrArn` pattern spells it
/// (`^(arn:[a-z0-9-\.]{1,63}:sagemaker:\w+(?:-\w+)+:(\d{12}|aws):hub\/)?`).
pub const HUB_KIND: &str = "hub";

/// How every operation that cannot resolve the hub a request names states it: the entity,
/// the hub's NAME, and `does not exist.`
///
/// A hub is addressed by `HubNameOrArn` and its ARN carries the hub's name, so both forms
/// resolve to the one name this sentence reports — never an ARN, which is not what the
/// service names here. Stated once so the readers, the delete and the content operations
/// that resolve a hub cannot word the same fact differently.
pub fn hub_not_found(hub_name: &str) -> String {
    format!("Hub with name {hub_name} does not exist.")
}
