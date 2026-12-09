Issue-Source: trace-sweep-divergence
Issue-Trace: analysis-template-list-read-update
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: analysis-template-list-read-update cleanrooms-analysis-template-description-update-and-collaboration-listing cleanrooms-analysis-template-member-view-update-delete cleanrooms-analysis-template-membership-and-collaboration-views cleanrooms-batch-get-collaboration-analysis-template-found-and-missing cleanrooms-protected-job-cancel-settles-cancelled cleanrooms-membership-update-and-leave member-ability-change-request-auto-commits cleanrooms-collaboration-privacy-budget-template-member-view cleanrooms-privacy-budget-template-lifecycle cleanrooms-schema-reads-over-table-association cleanrooms-association-list-rule-policy-update
Issue-Shape-Id: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Key: cleanrooms|CreateAnalysisTemplate|2xx->2xx|$.analysisTemplate.validations
Issue-Key: cleanrooms|CreateAnalysisTemplate|2xx->2xx|$.analysisTemplate.description
Issue-Key: cleanrooms|CreateAnalysisTemplate|2xx->2xx|$.analysisTemplate.source.artifacts.additionalArtifacts
Issue-Key: cleanrooms|CreateAnalysisTemplate|2xx->2xx|$.analysisTemplate.sourceMetadata
Issue-Key: cleanrooms|ListMembers|2xx->2xx|$.memberSummaries[*].paymentConfiguration.jobCompute
Issue-Key: cleanrooms|ListMembers|2xx->2xx|$.memberSummaries[*].paymentConfiguration.machineLearning
Issue-Key: cleanrooms|CreatePrivacyBudgetTemplate|2xx->2xx|$.privacyBudgetTemplate.arn
Issue-Key: cleanrooms|GetPrivacyBudgetTemplate|2xx->2xx|$.privacyBudgetTemplate.arn
Issue-Key: cleanrooms|ListPrivacyBudgetTemplates|2xx->2xx|$.privacyBudgetTemplateSummaries[*]
Issue-Key: cleanrooms|GetSchema|2xx->2xx|$.schema.columns[*].type
Issue-Key: cleanrooms|GetSchema|2xx->2xx|$.schema.schemaStatusDetails[*].status
Issue-Key: cleanrooms|GetConfiguredTableAssociationAnalysisRule|2xx->2xx|$.analysisRule.policy.v1.list.allowedAdditionalAnalyses[*]
Issue-Key: cleanrooms|GetConfiguredTableAssociationAnalysisRule|2xx->2xx|$.analysisRule.policy.v1.list.allowedResultReceivers[*]
Issue-Related: 20261209T181751Z-cleanrooms-update-paths-discard-the-new-value-and.md
Issue-Commit: 1d4f9ba57ecbfc5d286555d4e9b8f1a1bad89943

# cleanrooms success responses omit modeled members and mis-populate derived fields (9 causes)

> _Note: this issue was identified against the code base at commit `1d4f9ba57ecbfc5d286555d4e9b8f1a1bad89943`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAnalysisTemplate

## Description
Nine Clean Rooms 200 responses are structurally incomplete or carry values the emulator derives differently from AWS. This issue bundles NINE causes; all nine must be closed.

Cause 1 of 9: CreateAnalysisTemplate omits `analysisTemplate.validations`.
  AWS: Smithy: AnalysisTemplate.validations targets AnalysisTemplateValidationStatusDetailList. Recorded response: the member is present on creation and reports the differential-privacy validation the service runs, as one entry with type "DIFFERENTIAL_PRIVACY", status "UNABLE_TO_VALIDATE" and reasons[0].message "A configured table name is required." (that sentence is fixed text for this condition — a template whose source names no configured table).
  Emulator: the member is absent entirely.
  Why: a client that inspects validations to decide whether a template may be used against differential-privacy tables sees nothing and cannot distinguish "validated" from "not reported".
  Fix: the analysis-template validation computation in CreateAnalysisTemplate plus its serializer.
  Traces: analysis-template-list-read-update#task#4 (cluster of 5 steps, also cleanrooms-analysis-template-description-update-and-collaboration-listing#task#3, cleanrooms-analysis-template-member-view-update-delete#setup#3, cleanrooms-analysis-template-membership-and-collaboration-views#task#3, cleanrooms-batch-get-collaboration-analysis-template-found-and-missing#setup#3).

Cause 2 of 9: GetAnalysisTemplate omits `analysisTemplate.validations` — the stored validations are not served on read either.
  AWS: as cause 1; the recorded read carries the same single UNABLE_TO_VALIDATE / DIFFERENTIAL_PRIVACY entry.
  Emulator: member absent.
  Why: as cause 1, on the read path.
  Fix: the GetAnalysisTemplate serializer / the stored template's validations field.
  Traces: analysis-template-list-read-update#task#6 (cluster also covers cleanrooms-analysis-template-member-view-update-delete#task#4, cleanrooms-analysis-template-membership-and-collaboration-views#task#4, cleanrooms-batch-get-collaboration-analysis-template-found-and-missing#task#4).

Cause 3 of 9: CreateAnalysisTemplate for an artifact-source template omits `description`, `source.artifacts.additionalArtifacts`, `sourceMetadata` and `validations`.
  AWS: Smithy: AnalysisTemplate has optional `description` (ResourceDescription), `sourceMetadata` (AnalysisSourceMetadata) and `validations`; the artifacts source carries an additional-artifacts list. Recorded response: `description` present as the empty string when none was supplied, `source.artifacts.additionalArtifacts` present as an empty list, `sourceMetadata` present with artifacts.additionalArtifactHashes [] and artifacts.entryPointHash.sha256 set to the SHA-256 of the entry-point artifact (a value derived from the artifact, not a constant), and `validations` present with the artifact-source differential-privacy reason "The analysis template can't be validated because this analysis template does not provide query text. Tables with differential privacy are only supported in analysis templates using text-based source." (fixed text, status UNABLE_TO_VALIDATE, type DIFFERENTIAL_PRIVACY).
  Emulator: all four members absent.
  Why: a client cannot read back the artifact hash AWS computed (its only integrity handle on the uploaded artifact), and sees neither the empty-collection shape nor the validation verdict; absent vs empty is a different value in every SDK.
  Fix: the CreateAnalysisTemplate handler's artifact-source path — compute sourceMetadata (entry-point digest), default description/additionalArtifacts to empty, and run the validation.
  Traces: cleanrooms-protected-job-cancel-settles-cancelled#setup#11.

Cause 4 of 9: ListMembers omits the defaulted `paymentConfiguration.jobCompute` and `.machineLearning` sub-structures.
  AWS: Smithy: MemberSummary.paymentConfiguration is required and targets PaymentConfiguration, whose members are queryCompute (required), machineLearning (MLPaymentConfig) and jobCompute (JobComputePaymentConfig). Recorded response: for a member with no explicit configuration both are present and fully defaulted — jobCompute {isResponsible: false} and machineLearning {modelInference: {isResponsible: false}, modelTraining: {isResponsible: false}, syntheticDataGeneration: {isResponsible: false}}.
  Emulator: both members absent.
  Why: a client reading payment responsibilities gets null where AWS states an explicit false, and must guess the default for job compute and each ML ability.
  Fix: the member payment-configuration defaults in state plus the ListMembers summary serializer.
  Traces: cleanrooms-membership-update-and-leave#task#5 (cluster also covers member-ability-change-request-auto-commits#task#5).

Cause 5 of 9: CreatePrivacyBudgetTemplate mints an ARN that is not membership-scoped.
  AWS: recorded behavior (the Smithy pattern on PrivacyBudgetTemplateArn is looser than what the service emits): the ARN is the membership ARN extended with the template, i.e. arn:aws:cleanrooms:<region>:<accountId>:membership/<membershipId>/privacybudgettemplate/<templateId>. The region, account id, membership id and template id are per-run values; the requirement is the resource-path shape membership/<membershipId>/privacybudgettemplate/<templateId>.
  Emulator: arn:aws:cleanrooms:<region>:<accountId>:privacybudgettemplate/<templateId> — the membership segment is missing.
  Why: a client that stores the ARN and later parses the membership out of it, or passes it to another API expecting the membership-scoped form, cannot resolve the owning membership.
  Fix: the privacy-budget-template ARN builder used by the CreatePrivacyBudgetTemplate handler.
  Traces: cleanrooms-collaboration-privacy-budget-template-member-view#task#3 (cluster also covers cleanrooms-privacy-budget-template-lifecycle#task#3).

Cause 6 of 9: GetPrivacyBudgetTemplate serves the same non-membership-scoped ARN.
  AWS: as cause 5 — the read returns the membership-scoped ARN.
  Emulator: the flat privacybudgettemplate/<id> form.
  Why: as cause 5, on the read path.
  Fix: the same ARN builder as read by GetPrivacyBudgetTemplate (or the stored ARN).
  Traces: cleanrooms-privacy-budget-template-lifecycle#task#4.

Cause 7 of 9: ListPrivacyBudgetTemplates summaries carry the same non-membership-scoped ARN.
  AWS: as cause 5 — each summary's `arn` is membership-scoped; the rest of the summary (collaborationArn/collaborationId/membershipArn/membershipId/privacyBudgetType/createTime/updateTime) matches.
  Emulator: summary `arn` in the flat form, so the summary does not match the template's own ARN shape.
  Why: as cause 5, on the list projection.
  Fix: the same ARN builder as read by the ListPrivacyBudgetTemplates summary projection.
  Traces: cleanrooms-privacy-budget-template-lifecycle#task#5.

Cause 8 of 9: GetSchema reports a wrong column type and leaves the schema NOT_READY.
  AWS: Smithy: Schema.columns is a required ColumnList and Schema.schemaStatusDetails is a required SchemaStatusDetailList. Recorded response: the column's `type` is the type of the underlying Glue column ("bigint" for the integer column in this fixture) and schemaStatusDetails[0].status is "READY" once the configured table association and its analysis rule are in place.
  Emulator: that column's type is reported as "string" — every column type collapses to string instead of being carried through from the table reference — and the status stays "NOT_READY".
  Why: a collaborator reading the schema cannot type its query (an integer column appears as text), and a client that waits for READY before starting a protected query waits forever.
  Fix: the schema projection in state — map the underlying table's column types, and derive schemaStatusDetails from the association/analysis-rule readiness — as served by GetSchema.
  Traces: cleanrooms-schema-reads-over-table-association#task#12.

Cause 9 of 9: GetConfiguredTableAssociationAnalysisRule drops `allowedResultReceivers` and rewrites `allowedAdditionalAnalyses` ARNs.
  AWS: Smithy: the operation returns a required ConfiguredTableAssociationAnalysisRule whose v1.list policy carries allowedResultReceivers (account ids) and allowedAdditionalAnalyses. Recorded response: allowedResultReceivers echoes the account id(s) the rule was written with, and an additional-analyses wildcard for a configured model algorithm association is served in the Clean Rooms ML form arn:aws:cleanrooms-ml:<region>:<accountId>:membership/<membershipId>/configured-model-algorithm-association/* — i.e. the `cleanrooms-ml` service namespace and the hyphenated `configured-model-algorithm-association` resource type, preserved as written.
  Emulator: allowedResultReceivers is absent, and the additional-analyses entry is re-rendered as arn:aws:cleanrooms:<region>:<accountId>:membership/<membershipId>/configuredaudiencemodelassociation/* — wrong service namespace and a different resource type.
  Why: the rule read back is not the rule that was written: the receivers list vanishes (so no caller can see who may receive results) and the additional-analyses wildcard names a resource type that does not exist in Clean Rooms ML, so it matches nothing.
  Fix: the ConfiguredTableAssociationAnalysisRule policy serializer/state (store and echo the policy verbatim rather than re-deriving ARNs).
  Traces: cleanrooms-association-list-rule-policy-update#task#15.

Related but NOT covering these: the resolved issues "Clean Rooms create responses drop optional members and mis-set memberStatus" and "Protected-query responses are incomplete..." addressed other members.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout; every step below is 200 -> 200 with a diverging body.

1) analysis-template-list-read-update#task#4 CreateAnalysisTemplate — $.analysisTemplate.validations: missing (expected [{'reasons': [{'message': 'A configured table name is required.'}], 'status': 'UNABLE_TO_VALIDATE', 'type': 'DIFFERENTIAL_PRIVACY'}], got None). 5-step cluster.
2) analysis-template-list-read-update#task#6 GetAnalysisTemplate — same missing validations. 4-step cluster.
3) cleanrooms-protected-job-cancel-settles-cancelled#setup#11 CreateAnalysisTemplate — $.analysisTemplate.description missing (expected ''), $.analysisTemplate.source.artifacts.additionalArtifacts missing (expected []), $.analysisTemplate.sourceMetadata missing (expected {'artifacts': {'additionalArtifactHashes': [], 'entryPointHash': {'sha256': '<digest of the entry-point artifact>'}}}), $.analysisTemplate.validations missing (expected one UNABLE_TO_VALIDATE/DIFFERENTIAL_PRIVACY entry with reason "The analysis template can't be validated because this analysis template does not provide query text. Tables with differential privacy are only supported in analysis templates using text-based source.").
4) cleanrooms-membership-update-and-leave#task#5 ListMembers — $.memberSummaries[0].paymentConfiguration.jobCompute missing (expected {'isResponsible': False}); .machineLearning missing (expected {'modelInference': {'isResponsible': False}, 'modelTraining': {'isResponsible': False}, 'syntheticDataGeneration': {'isResponsible': False}}).
5) cleanrooms-collaboration-privacy-budget-template-member-view#task#3 CreatePrivacyBudgetTemplate — $.privacyBudgetTemplate.arn failed its shape assertion: emitted 'arn:aws:cleanrooms:us-west-2:000000000000:privacybudgettemplate/435b03a6-...' (no membership segment).
6) cleanrooms-privacy-budget-template-lifecycle#task#4 GetPrivacyBudgetTemplate — $.privacyBudgetTemplate.arn: expected '...:membership/11c2e1eb-4de8-4eaf-ba1c-4def784f09b3/privacybudgettemplate/a0fa6aa4-...', got '...:privacybudgettemplate/a0fa6aa4-...'.
7) cleanrooms-privacy-budget-template-lifecycle#task#5 ListPrivacyBudgetTemplates — $.privacyBudgetTemplateSummaries[0] differs only in `arn` (same flat form as 6).
8) cleanrooms-schema-reads-over-table-association#task#12 GetSchema — $.schema.columns[2].type: expected 'bigint', got 'string'; $.schema.schemaStatusDetails[0].status: expected 'READY', got 'NOT_READY'.
9) cleanrooms-association-list-rule-policy-update#task#15 GetConfiguredTableAssociationAnalysisRule — $.analysisRule.policy.v1.list.allowedResultReceivers[0]: missing (expected the rule's account id); .allowedAdditionalAnalyses[0]: expected 'arn:aws:cleanrooms-ml:us-west-2:000000000000:membership/a66f269c-.../configured-model-algorithm-association/*', got 'arn:aws:cleanrooms:us-west-2:000000000000:membership/a66f269c-.../configuredaudiencemodelassociation/*'.

Region, account id, uuids, digests and timestamps above are this run's values; the requirements are the presence/shape of the members and the ARN resource paths.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Causes 1-3: POST /memberships/{id}/analysistemplates (once with a SQL source naming no configured table, once with an artifacts source) and GET the template; inspect validations, description, source.artifacts.additionalArtifacts and sourceMetadata.
3. Cause 4: GET /collaborations/{id}/members for a member created without an explicit paymentConfiguration.
4. Causes 5-7: POST /memberships/{id}/privacybudgettemplates, then GET it and GET /memberships/{id}/privacybudgettemplates; inspect the arn resource path.
5. Cause 8: associate a configured table with an integer column and an analysis rule, then GET /collaborations/{id}/schemas/{name}; inspect columns[].type and schemaStatusDetails[0].status.
6. Cause 9: PATCH a LIST association analysis rule with allowedResultReceivers and a cleanrooms-ml configured-model-algorithm-association wildcard, then GET /memberships/{id}/configuredTableAssociations/{id}/analysisRule/LIST.
