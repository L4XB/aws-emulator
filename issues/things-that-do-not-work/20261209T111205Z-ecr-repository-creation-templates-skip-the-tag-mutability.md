Issue-Source: trace-sweep-divergence
Issue-Trace: ecr-repository-creation-template-create-parameter-refusals
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ecr-repository-creation-template-create-parameter-refusals ecr-repository-creation-template-kms-key-arn-form
Issue-Shape-Id: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Key: ecr|CreateRepositoryCreationTemplate|4xx->2xx|$.__type
Issue-Key: ecr|CreateRepositoryCreationTemplate|4xx->2xx|$.message
Issue-Key: ecr|CreateRepositoryCreationTemplate|4xx->2xx|status
Issue-Key: ecr|CreateRepositoryCreationTemplate|4xx->4xx|$.__type
Issue-Key: ecr|CreateRepositoryCreationTemplate|2xx->4xx|$.registryId
Issue-Key: ecr|CreateRepositoryCreationTemplate|2xx->4xx|$.repositoryCreationTemplate
Issue-Key: ecr|CreateRepositoryCreationTemplate|2xx->4xx|status
Issue-Key: ecr|DescribeRepositoryCreationTemplates|2xx->2xx|$.repositoryCreationTemplates[*]
Issue-Key: ecr|DescribeRepositoryCreationTemplates|2xx->2xx|$.repositoryCreationTemplates[*].description
Issue-Key: ecr|DescribeRepositoryCreationTemplates|2xx->2xx|$.repositoryCreationTemplates[*].imageTagMutabilityExclusionFilters
Issue-Key: ecr|DescribeRepositoryCreationTemplates|2xx->2xx|$.repositoryCreationTemplates[*].resourceTags
Issue-Key: ecr|DeleteRepositoryCreationTemplate|2xx->2xx|$.repositoryCreationTemplate.description
Issue-Key: ecr|DeleteRepositoryCreationTemplate|2xx->2xx|$.repositoryCreationTemplate.imageTagMutabilityExclusionFilters
Issue-Key: ecr|DeleteRepositoryCreationTemplate|2xx->2xx|$.repositoryCreationTemplate.resourceTags
Issue-Key: ecr|CreateRepositoryCreationTemplate|2xx->2xx|$.repositoryCreationTemplate.encryptionConfiguration.kmsKey
Issue-Key: ecr|DescribeRepositoryCreationTemplates|2xx->2xx|$.repositoryCreationTemplates[*].encryptionConfiguration.kmsKey
Issue-Key: ecr|DeleteRepositoryCreationTemplate|2xx->2xx|$.repositoryCreationTemplate.encryptionConfiguration.kmsKey
Issue-Related: 20261209T111205Z-ecr-request-refusals-pick-the-wrong-error-type.md
Issue-Commit: 790678ceb6030621ceab3857d3e9679dc94ad01f

# ecr: repository creation templates skip the tag-mutability exclusion-filter rules and drop modeled members on read-back (9 causes)

> _Note: this issue was identified against the code base at commit `790678ceb6030621ceab3857d3e9679dc94ad01f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRepositoryCreationTemplate

## Description
Nine net-new root causes in the ecr emulator's repository-creation-template surface: two missing cross-member validations around imageTagMutability/imageTagMutabilityExclusionFilters, one valid request wrongly refused, one listing that shows a template AWS would never have created, two read-backs that drop modeled members, and three responses that serialize an EMPTY-STRING kmsKey where AWS omits the member. Each cause must be closed separately; re-replay every fixture#step named under Traces.

=== Cause 1 of 9: CreateRepositoryCreationTemplate accepts imageTagMutability=IMMUTABLE_WITH_EXCLUSION with no imageTagMutabilityExclusionFilters ===
AWS: Smithy: CreateRepositoryCreationTemplate.imageTagMutability -> ImageTagMutability enum [MUTABLE, IMMUTABLE, IMMUTABLE_WITH_EXCLUSION, MUTABLE_WITH_EXCLUSION]; imageTagMutabilityExclusionFilters -> ImageTagMutabilityExclusionFilters, OPTIONAL at the shape level with @length 1..5; InvalidParameterException 400 modeled. Recorded behavior: the exclusion filters are conditionally required — a template whose imageTagMutability is IMMUTABLE_WITH_EXCLUSION and which supplies no filters is refused 400 with __type InvalidParameterException and message "Invalid parameter at 'imageTagMutabilityExclusionFilters' failed to satisfy constraint: 'ImageTagMutabilityExclusionFilters can't be null when imageTagMutability is set as IMMUTABLE_WITH_EXCLUSION'" (the whole clause is fixed text; the member name is the rejected member).
Emulator: HTTP 200 — the template is CREATED, with no __type and no message, and persists in registry state.
Whee: see Why.
Why: a client gets a template that claims an exclusion-based mutability mode with no exclusions, so every repository later created on push under that prefix gets a mutability configuration AWS would have rejected; and because the template is stored, the caller's next create collides with it (cause 2) and the listing reports a template that should not exist (cause 4).
Fix: CreateRepositoryCreationTemplate's input validation — enforce the conditional requirement between imageTagMutability and imageTagMutabilityExclusionFilters before any state write.
Traces: ecr-repository-creation-template-create-parameter-refusals#task#6.

=== Cause 2 of 9: CreateRepositoryCreationTemplate does not reject imageTagMutabilityExclusionFilters supplied with imageTagMutability=IMMUTABLE ===
AWS: same model members as cause 1. Recorded behavior: exclusion filters are only legal with the *_WITH_EXCLUSION modes — supplying them with IMMUTABLE is refused 400 with __type InvalidParameterException and message "Invalid parameter at 'imageTagMutabilityExclusionFilters' failed to satisfy constraint: 'ImageTagMutabilityExclusionFilters are not allowed when imageTagMutability is set as IMMUTABLE'" (fixed text; member name from the request).
Emulator: 400 but with __type 'TemplateAlreadyExistsException' and message "A repository creation template with prefix '<prefix>' already exists in the registry with id '<registryId>'" — the illegal combination is never examined, and the prefix-collision check (against the template cause 1 wrongly stored) answers first.
Why: the error CODE is what clients dispatch on: TemplateAlreadyExistsException tells a client its template is already provisioned (so it should move on or call Update), while InvalidParameterException tells it the request is malformed. An IaC/idempotency loop that treats AlreadyExists as success silently proceeds with the wrong template.
Fix: CreateRepositoryCreationTemplate's validation ordering — validate the imageTagMutability/filters combination before the prefix-collision lookup, and raise InvalidParameterException with AWS's sentence.
Traces: ecr-repository-creation-template-create-parameter-refusals#task#7.

=== Cause 3 of 9: CreateRepositoryCreationTemplate refuses a template that is within every modeled bound ===
AWS: Smithy: prefix -> Prefix @length 1..256 + @pattern (required); description -> RepositoryTemplateDescription @length 0..256; resourceTags -> TagList; imageTagMutabilityExclusionFilters @length 1..5 of ImageTagMutabilityExclusionFilter{filterType (required enum), filter (required, @length 1..128, @pattern ^[0-9a-zA-Z._*-]{1,128}$}; appliedFor -> RCTAppliedForList (required); encryptionConfiguration -> EncryptionConfigurationForRepositoryCreationTemplate. Recorded behavior: a request with a 251-character description, 50 resourceTags, encryptionType AES256, imageTagMutability IMMUTABLE_WITH_EXCLUSION, one WILDCARD exclusion filter and appliedFor [CREATE_ON_PUSH] is accepted with 200, returning registryId and the full repositoryCreationTemplate.
Emulator: HTTP 400, with $.registryId and $.repositoryCreationTemplate both absent. Hypothesis: the tag guard rejects at 50 rather than above 50 (an off-by-one on the documented 50-resource-tag ceiling that cause 5 of the companion refusal-wording issue also touches), since the request is otherwise inside every modeled bound.
Why: the largest legal template — maximum tag set plus a near-maximum description — cannot be created at all, so a client that provisions templates at the documented limits is blocked with a refusal AWS does not issue.
Fix: CreateRepositoryCreationTemplate's bound checks — make the resourceTags ceiling inclusive at 50 and confirm the description/filter bounds against the model's @length ranges before refusing.
Traces: ecr-repository-creation-template-create-parameter-refusals#task#10.

=== Cause 4 of 9: DescribeRepositoryCreationTemplates lists a template AWS never created ===
AWS: Smithy: DescribeRepositoryCreationTemplates returns registryId, repositoryCreationTemplates -> RepositoryCreationTemplateList and nextToken (200). Recorded behavior: after the refused creates above, the registry holds NO template for the fixture's prefix, so repositoryCreationTemplates has no entry for it.
Emulator: 200 with an extra entry {prefix, encryptionConfiguration:{encryptionType:'AES256'}, imageTagMutability:'IMMUTABLE_WITH_EXCLUSION', appliedFor:['CREATE_ON_PUSH'], createdAt, updatedAt} — the template wrongly stored by cause 1.
Why: a client reconciling its templates against the registry sees a template it never successfully created (and whose mutability mode is internally inconsistent), so drift detection and "does this prefix already have a template" checks both answer wrongly.
Fix: no separate listing change is expected once cause 1 refuses the create; this is listed as its own cause so the listing is re-replayed and the leaked state is confirmed gone.
Traces: ecr-repository-creation-template-create-parameter-refusals#task#9.

=== Cause 5 of 9: DescribeRepositoryCreationTemplates omits description, imageTagMutabilityExclusionFilters and resourceTags ===
AWS: Smithy: RepositoryCreationTemplate carries prefix, description, encryptionConfiguration, resourceTags, imageTagMutability, imageTagMutabilityExclusionFilters, repositoryPolicy, lifecyclePolicy, appliedFor, customRoleArn, createdAt, updatedAt. Recorded response: the listed template carries its description (the string supplied at create), its imageTagMutabilityExclusionFilters ([{filter, filterType:'WILDCARD'}]) and its full resourceTags list.
Emulator: 200 with $.repositoryCreationTemplates[0].description, .imageTagMutabilityExclusionFilters and .resourceTags all absent.
Why: a client that reads a template to learn which tags and which mutability exclusions newly-pushed repositories will inherit, or that round-trips a template through Describe->Update, loses those members and would silently clear them on the next update.
Fix: the RepositoryCreationTemplate serializer / the template state record — persist and emit description, resourceTags and imageTagMutabilityExclusionFilters on every template projection.
Traces: ecr-repository-creation-template-create-parameter-refusals#task#11.

=== Cause 6 of 9: DeleteRepositoryCreationTemplate's response drops the same three members ===
AWS: DeleteRepositoryCreationTemplate returns registryId and the deleted repositoryCreationTemplate, which carries description, imageTagMutabilityExclusionFilters and resourceTags exactly as the listing does (same RepositoryCreationTemplate shape).
Emulator: 200 with $.repositoryCreationTemplate.description, .imageTagMutabilityExclusionFilters and .resourceTags absent.
Why: the delete response is a client's last chance to capture what the template contained (for an audit record or to recreate it elsewhere); the three members that describe its tagging and mutability policy are lost.
Fix: the same RepositoryCreationTemplate projection as cause 5, on the delete path.
Traces: ecr-repository-creation-template-create-parameter-refusals#task#12.

=== Cause 7 of 9: CreateRepositoryCreationTemplate serializes encryptionConfiguration.kmsKey as an empty string ===
AWS: Smithy: EncryptionConfigurationForRepositoryCreationTemplate = {encryptionType (required enum), kmsKey -> KmsKeyForRepositoryCreationTemplate @length 0..2048 @pattern ^$|arn:aws[a-z0-9-]*:kms:[a-z0-9-]+:[0-9]{12}:key\/[a-z0-9-]+$}. Recorded behavior: when no KMS key applies, the created template's encryptionConfiguration has NO kmsKey member at all — absent, not an empty string.
Emulator: 200 with $.repositoryCreationTemplate.encryptionConfiguration.kmsKey = '' (present and empty).
Why: absent and empty are different on the wire. A client that tests for the member's presence to decide "is this template KMS-encrypted with a specific key" sees a key field it must then special-case, and a comparison against the request (idempotency or IaC drift) reports a member it never set.
Fix: the EncryptionConfigurationForRepositoryCreationTemplate serializer — omit kmsKey when it holds no key rather than emitting the empty string.
Traces: ecr-repository-creation-template-kms-key-arn-form#task#4.

=== Cause 8 of 9: DescribeRepositoryCreationTemplates serializes the same empty kmsKey ===
AWS: as cause 7 — the listed template's encryptionConfiguration omits kmsKey.
Emulator: 200 with $.repositoryCreationTemplates[0].encryptionConfiguration.kmsKey = ''.
Why: as cause 7, on the read path a reconciling client actually polls.
Fix: same serializer, reached from the listing.
Traces: ecr-repository-creation-template-kms-key-arn-form#task#6.

=== Cause 9 of 9: DeleteRepositoryCreationTemplate serializes the same empty kmsKey ===
AWS: as cause 7 — the deleted template's encryptionConfiguration omits kmsKey.
Emulator: 200 with $.repositoryCreationTemplate.encryptionConfiguration.kmsKey = ''.
Why: as cause 7, on the delete response.
Fix: same serializer, reached from the delete path.
Traces: ecr-repository-creation-template-kms-key-arn-form#task#8.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the booted emulator: 103 fixtures, 778 steps, 677 passed, 101 mismatched, score 87.0%. All nine clusters are verdict=mismatch.

1) ecr-repository-creation-template-create-parameter-refusals#task#6 (CreateRepositoryCreationTemplate)
   Expected status 400 with $.__type 'InvalidParameterException' and $.message "Invalid parameter at 'imageTagMutabilityExclusionFilters' failed to satisfy constraint: 'ImageTagMutabilityExclusionFilters can't be null when imageTagMutability is set as IMMUTABLE_WITH_EXCLUSION'"; actual status 200 with both members absent.

2) ecr-repository-creation-template-create-parameter-refusals#task#7 (CreateRepositoryCreationTemplate, 400->400)
   Expected $.__type 'InvalidParameterException', $.message "Invalid parameter at 'imageTagMutabilityExclusionFilters' failed to satisfy constraint: 'ImageTagMutabilityExclusionFilters are not allowed when imageTagMutability is set as IMMUTABLE'"
   Actual   $.__type 'TemplateAlreadyExistsException', $.message "A repository creation template with prefix '<prefix>' already exists in the registry with id '000000000000'"

3) ecr-repository-creation-template-create-parameter-refusals#task#10 (CreateRepositoryCreationTemplate)
   Expected status 200 with $.registryId and $.repositoryCreationTemplate = {appliedFor:['CREATE_ON_PUSH'], createdAt:<shaped>, description:<251-char string>, encryptionConfiguration:{encryptionType:'AES256'}, imageTagMutability:'IMMUTABLE_WITH_EXCLUSION', imageTagMutabilityExclusionFilters:[{filter:'latest', filterType:'WILDCARD'}], prefix:<prefix>, resourceTags:[50 Key/Value pairs]}; actual status 400 with both members absent.

4) ecr-repository-creation-template-create-parameter-refusals#task#9 (DescribeRepositoryCreationTemplates, 200->200)
   Expected: no $.repositoryCreationTemplates[0]; actual an entry {prefix, encryptionConfiguration:{encryptionType:'AES256'}, imageTagMutability:'IMMUTABLE_WITH_EXCLUSION', appliedFor:['CREATE_ON_PUSH'], createdAt, updatedAt}.

5) ecr-repository-creation-template-create-parameter-refusals#task#11 (DescribeRepositoryCreationTemplates, 200->200)
   Missing: $.repositoryCreationTemplates[0].description, .imageTagMutabilityExclusionFilters (expected [{filter:'latest', filterType:'WILDCARD'}]) and .resourceTags (expected the 50-pair list).

6) ecr-repository-creation-template-create-parameter-refusals#task#12 (DeleteRepositoryCreationTemplate, 200->200)
   Missing: $.repositoryCreationTemplate.description, .imageTagMutabilityExclusionFilters and .resourceTags — same three members as (5).

7) ecr-repository-creation-template-kms-key-arn-form#task#4 (CreateRepositoryCreationTemplate, 200->200)
   $.repositoryCreationTemplate.encryptionConfiguration.kmsKey: unexpected_present — expected absent, got ''.

8) ecr-repository-creation-template-kms-key-arn-form#task#6 (DescribeRepositoryCreationTemplates, 200->200)
   $.repositoryCreationTemplates[0].encryptionConfiguration.kmsKey: unexpected_present — expected absent, got ''.

9) ecr-repository-creation-template-kms-key-arn-form#task#8 (DeleteRepositoryCreationTemplate, 200->200)
   $.repositoryCreationTemplate.encryptionConfiguration.kmsKey: unexpected_present — expected absent, got ''.

Smithy consulted (services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json): ImageTagMutability enum values MUTABLE | IMMUTABLE | IMMUTABLE_WITH_EXCLUSION | MUTABLE_WITH_EXCLUSION; ImageTagMutabilityExclusionFilters @length 1..5; RepositoryTemplateDescription @length 0..256; Prefix @length 1..256; RepositoryCreationTemplate members include description, resourceTags and imageTagMutabilityExclusionFilters; EncryptionConfigurationForRepositoryCreationTemplate.kmsKey @pattern ^$|arn:aws[a-z0-9-]*:kms:... ; CreateRepositoryCreationTemplate models InvalidParameterException 400 and TemplateAlreadyExistsException 400 as distinct errors.

## Steps to Reproduce
Against the booted emulator, region us-west-2, account 000000000000:

Cause 1: aws ecr create-repository-creation-template --prefix rct-a --applied-for CREATE_ON_PUSH \
             --image-tag-mutability IMMUTABLE_WITH_EXCLUSION
         Observe 200 (template created). AWS answers 400 InvalidParameterException "...'imageTagMutabilityExclusionFilters' ... 'ImageTagMutabilityExclusionFilters can't be null when imageTagMutability is set as IMMUTABLE_WITH_EXCLUSION'".

Cause 2: aws ecr create-repository-creation-template --prefix rct-a --applied-for CREATE_ON_PUSH \
             --image-tag-mutability IMMUTABLE \
             --image-tag-mutability-exclusion-filters filterType=WILDCARD,filter=latest
         Observe 400 TemplateAlreadyExistsException. AWS answers 400 InvalidParameterException "...'ImageTagMutabilityExclusionFilters are not allowed when imageTagMutability is set as IMMUTABLE'".

Cause 3: aws ecr create-repository-creation-template --prefix rct-b --applied-for CREATE_ON_PUSH \
             --encryption-configuration encryptionType=AES256 \
             --image-tag-mutability IMMUTABLE_WITH_EXCLUSION \
             --image-tag-mutability-exclusion-filters filterType=WILDCARD,filter=latest \
             --description '<251-character description>' \
             --resource-tags <exactly 50 Key=..,Value=.. pairs>
         Observe 400. AWS answers 200 with registryId and the full repositoryCreationTemplate.

Cause 4: aws ecr describe-repository-creation-templates --prefixes rct-a
         Observe the template leaked by cause 1. AWS returns no entry for a prefix whose create was refused.

Cause 5: after a successful create carrying a description, resourceTags and exclusion filters:
         aws ecr describe-repository-creation-templates --prefixes rct-b
         Observe description, resourceTags and imageTagMutabilityExclusionFilters absent from the entry.

Cause 6: aws ecr delete-repository-creation-template --prefix rct-b
         Observe the same three members absent from repositoryCreationTemplate.

Causes 7-9: create a template with --encryption-configuration encryptionType=AES256 (no KMS key), then read it back with
         describe-repository-creation-templates and finally delete-repository-creation-template.
         Observe encryptionConfiguration.kmsKey == '' on all three responses; AWS omits the member.
