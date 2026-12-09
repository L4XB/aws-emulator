Issue-Source: trace-sweep-divergence
Issue-Trace: delete-lifecycle-policy-parameter-refusals
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: delete-lifecycle-policy-parameter-refusals get-lifecycle-policy-parameter-refusals ecr-replication-backfill-results-parameter-refusals ecr-stop-replication-backfill-identifier-constraints ecr-start-replication-backfill-destination-region-constraints ecr-start-replication-backfill-destination-registry-id-pattern ecr-describe-image-replication-status-image-tag-length-bounds ecr-put-image-tag-length-bound ecr-describe-pull-through-cache-rules-prefix-length-bounds ecr-pull-through-cache-rule-prefix-length-bound ecr-repository-creation-template-describe-parameter-refusals image-scan-findings-request-validation
Issue-Shape-Id: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Key: ecr|DeleteLifecyclePolicy|4xx->4xx|$.message
Issue-Key: ecr|GetLifecyclePolicy|4xx->4xx|$.message
Issue-Key: ecr|DescribeReplicationBackfillResults|4xx->4xx|$.message
Issue-Key: ecr|StopReplicationBackfill|4xx->4xx|$.message
Issue-Key: ecr|StartReplicationBackfill|4xx->4xx|$.message
Issue-Key: ecr|DescribeImageReplicationStatus|4xx->4xx|$.message
Issue-Key: ecr|PutImage|4xx->4xx|$.message
Issue-Key: ecr|DescribePullThroughCacheRules|4xx->4xx|$.message
Issue-Key: ecr|DescribeRepositoryCreationTemplates|4xx->4xx|$.message
Issue-Key: ecr|DescribeImageScanFindings|4xx->4xx|$.message
Issue-Commit: 790678ceb6030621ceab3857d3e9679dc94ad01f

# ecr: InvalidParameterException constraint messages diverge from AWS across ten validation paths (10 causes)

> _Note: this issue was identified against the code base at commit `790678ceb6030621ceab3857d3e9679dc94ad01f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteLifecyclePolicy

## Description
Ten net-new root causes in the ecr emulator, all wire divergences of the SAME component: the shared message builder that renders a modeled constraint violation into InvalidParameterException's `message`. In every one of them the HTTP status (400) and the error code (`__type: InvalidParameterException`) already match the recording; only the message text diverges, and the message text is a requirement. Four systematic differences recur: (a) the emulator prefixes the constraint clause with the word "Member " where AWS does not for a top-level scalar member; (b) it quotes the model's ANCHORED pattern (^...$) where AWS quotes the pattern body without anchors; (c) when the violated member sits inside a list or a nested structure, it names the LEAF member and reports only the single violated clause, where AWS names the LIST/declared member and reports the member's whole constraint set bracketed; (d) for imageTag it reports a length clause where AWS reports a regular-expression clause. Each cause below must be closed separately; a fixer should re-replay every fixture#step named under Traces.

=== Cause 1 of 10: DeleteLifecyclePolicy repositoryName under-length message inserts "Member " ===
AWS: Smithy: DeleteLifecyclePolicy.repositoryName -> RepositoryName, required, @length min 2 max 256, @pattern ^[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*(\/[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*)*$; modeled error InvalidParameterException (httpError 400). Recorded message: "Invalid parameter at 'repositoryName' failed to satisfy constraint: 'must have length greater than or equal to 2'". Fixed text: "Invalid parameter at '<member>' failed to satisfy constraint: 'must have length greater than or equal to <min>'"; the variable parts are the rejected member name, taken from the request, and the minimum, taken from the model.
Emulator: same 400 / InvalidParameterException, message "Invalid parameter at 'repositoryName' failed to satisfy constraint: 'Member must have length greater than or equal to 2'" — the clause is prefixed with "Member ".
Why: a client that matches the refusal sentence (an SDK retry/branching rule, a test assertion, a log-based alarm on the constraint wording) does not recognise the emulator's sentence, so a correctly-refused request is reported as an unknown refusal.
Fix: ECR's shared request-validation message formatter — emit "Member " only where AWS does (inside a bracketed list-member constraint set), not for a top-level scalar member.
Traces: delete-lifecycle-policy-parameter-refusals#task#1 (same cluster: task#2, task#5).

=== Cause 2 of 10: GetLifecyclePolicy repositoryName under-length message inserts "Member " ===
AWS: Smithy: GetLifecyclePolicy.repositoryName -> RepositoryName, required, @length min 2 max 256; InvalidParameterException 400. Recorded message: "Invalid parameter at 'repositoryName' failed to satisfy constraint: 'must have length greater than or equal to 2'" (same template as cause 1).
Emulator: "...failed to satisfy constraint: 'Member must have length greater than or equal to 2'".
Why: as cause 1 — the refusal is right, its wording is not, so message-matching clients mis-classify it.
Fix: same shared validation message formatter, reached from GetLifecyclePolicy's input validation.
Traces: get-lifecycle-policy-parameter-refusals#task#1 (same cluster: task#2, task#5).

=== Cause 3 of 10: DescribeReplicationBackfillResults quotes the replicationBackfillId pattern WITH ^ and $ anchors ===
AWS: Smithy: DescribeReplicationBackfillResults input replicationBackfillId -> ReplicationBackfillId, @pattern ^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$; InvalidParameterException 400. Recorded message: "Invalid parameter at 'replicationBackfillId' failed to satisfy constraint: 'Member must satisfy regular expression pattern: [0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}'". Fixed text is the "Invalid parameter at '<member>' failed to satisfy constraint: 'Member must satisfy regular expression pattern: <pattern>'" template; the variable parts are the member name and the pattern, and AWS renders the pattern WITHOUT the model's leading ^ and trailing $.
Emulator: same status and code, but the pattern is rendered anchored: '...pattern: ^[0-9a-fA-F]{8}-...-[0-9a-fA-F]{12}$'.
Why: a client that echoes or compares the advertised pattern (to build its own pre-flight check, or to assert the service's contract) is handed a different regular expression than AWS publishes in the refusal.
Fix: the pattern-clause renderer in ECR's validation message formatter — strip the anchors the Smithy @pattern trait carries before interpolating it into the message.
Traces: ecr-replication-backfill-results-parameter-refusals#task#1.

=== Cause 4 of 10: StopReplicationBackfill quotes the replicationBackfillId pattern WITH anchors ===
AWS: Smithy: StopReplicationBackfill input replicationBackfillId -> ReplicationBackfillId with the same @pattern; InvalidParameterException 400. Recorded message is the unanchored form, exactly as in cause 3.
Emulator: the anchored ^...$ form.
Why: as cause 3.
Fix: same pattern-clause renderer, reached from StopReplicationBackfill's input validation.
Traces: ecr-stop-replication-backfill-identifier-constraints#task#1.

=== Cause 5 of 10: StartReplicationBackfill orders destination.region's two constraint clauses the wrong way round and anchors the pattern ===
AWS: Smithy: StartReplicationBackfill.destination -> ReplicationDestination (required), whose region member carries both a @length minimum of 2 and a @pattern; InvalidParameterException 400. Recorded message, for a region that violates BOTH: "Invalid parameter at 'destination.region' failed to satisfy constraint: 'Member must satisfy regular expression pattern: [0-9a-z-]{2,25}'; Invalid parameter at 'destination.region' failed to satisfy constraint: 'Member must have length greater than or equal to 2'" — the PATTERN clause is emitted first, the clauses are joined with "; ", and the pattern is unanchored.
Emulator: the same two clauses with the LENGTH clause first and the pattern rendered anchored (^[0-9a-z-]{2,25}$).
Why: a client that reads only the first clause of a multi-violation refusal (a common pattern when surfacing one reason to a user) is told the wrong reason for the rejection.
Fix: the multi-violation assembly in ECR's validation message formatter — emit pattern violations before length violations for a member that violates both, and reuse the unanchored pattern renderer of cause 3.
Traces: ecr-start-replication-backfill-destination-region-constraints#task#1 (same cluster: task#2, task#3, task#5, and ecr-start-replication-backfill-destination-registry-id-pattern#task#1, #task#2).

=== Cause 6 of 10: DescribeImageReplicationStatus names 'imageId.imageTag' and reports a length clause for an over-long tag ===
AWS: Smithy: DescribeImageReplicationStatus.imageId -> ImageIdentifier{imageDigest, imageTag}; ImageIdentifier.imageTag -> ImageTag @length min 1 max 300. InvalidParameterException 400. Recorded message: "Invalid parameter at 'imageTag' failed to satisfy constraint: 'must satisfy regular expression '^[a-zA-Z0-9-_.]{1,300}$''" — recorded behavior only for the choice of clause: AWS refuses an over-300-character tag with a REGULAR-EXPRESSION clause naming the bare member 'imageTag', not with a length clause, and that regex (quoted in single quotes, anchored, with the 1,300 bound inline) is the fixed text; only the member name comes from the request.
Emulator: "Invalid parameter at 'imageId.imageTag' failed to satisfy constraint: 'Member must have length less than or equal to 300'" — it qualifies the member with its enclosing structure and reports the length constraint instead.
Why: a client keying off the member path ('imageTag' vs 'imageId.imageTag') to point a user at the offending field, or off the clause kind to explain WHY the tag is invalid, is given a path AWS never emits and a different reason.
Fix: ImageIdentifier.imageTag validation in ECR's input validation — report the bare member name and AWS's regular-expression clause for the tag-shape violation.
Traces: ecr-describe-image-replication-status-image-tag-length-bounds#task#3.

=== Cause 7 of 10: PutImage reports a length clause for an over-long imageTag where AWS reports the regex clause ===
AWS: Smithy: PutImage.imageTag -> ImageTag @length min 1 max 300; InvalidParameterException 400. Recorded message: "Invalid parameter at 'imageTag' failed to satisfy constraint: 'must satisfy regular expression '^[a-zA-Z0-9-_.]{1,300}$''" (same fixed text as cause 6).
Emulator: "Invalid parameter at 'imageTag' failed to satisfy constraint: 'Member must have length less than or equal to 300'".
Why: as cause 6 — the reason given for the refusal is not the one AWS gives, so a client cannot distinguish a too-long tag from a tag containing an illegal character the way AWS's single regex clause lets it.
Fix: PutImage's imageTag validation, via the same tag-shape clause used for cause 6.
Traces: ecr-put-image-tag-length-bound#task#8 (same cluster: task#9).

=== Cause 8 of 10: DescribePullThroughCacheRules names the scalar 'ecrRepositoryPrefix' and reports one clause instead of the list member's whole constraint set ===
AWS: Smithy: DescribePullThroughCacheRules.ecrRepositoryPrefixes -> PullThroughCacheRuleRepositoryPrefixList (@length 1..100) whose member is PullThroughCacheRuleRepositoryPrefix (@length 2..30, @pattern ^([a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*(\/[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*)*\/?|ROOT)$); InvalidParameterException 400. Recorded message: "Invalid parameter at 'ecrRepositoryPrefixes' failed to satisfy constraint: 'Member must satisfy constraint: [Member must have length less than or equal to 30, Member must have length greater than or equal to 2, Member must satisfy regular expression pattern: ^([a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*(\/[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*)*\/?|ROOT)$]'" — for a LIST member AWS names the list member as declared in the input and reports the element shape's ENTIRE constraint set inside brackets, in max-length, min-length, pattern order, each clause prefixed "Member ".
Emulator: "Invalid parameter at 'ecrRepositoryPrefix' failed to satisfy constraint: 'Member must have length less than or equal to 30'" — singular member name, single clause, no bracketed set.
Why: a client that locates the offending request field by the name in the message looks for a member the request never had ('ecrRepositoryPrefix' is DeletePullThroughCacheRule's member, not this operation's), and loses the rest of the element contract AWS publishes.
Fix: the list-member branch of ECR's validation message formatter — key the message on the declared list member name and render the element shape's full constraint set bracketed.
Traces: ecr-describe-pull-through-cache-rules-prefix-length-bounds#task#3 (same cluster: #task#5, ecr-pull-through-cache-rule-prefix-length-bound#task#6).

=== Cause 9 of 10: DescribeRepositoryCreationTemplates names 'prefix' instead of the list member 'prefixes' and drops the bracketed constraint set ===
AWS: Smithy: DescribeRepositoryCreationTemplates.prefixes -> PrefixList whose member is Prefix (@length 1..256, @pattern ^([a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*(\/[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*)*\/?|ROOT)$); InvalidParameterException 400. Recorded message: "Invalid parameter at 'prefixes' failed to satisfy constraint: 'Member must satisfy constraint: [Member must have length less than or equal to 256, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: ^([a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*(\/[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*)*\/?|ROOT)$]'".
Emulator: "Invalid parameter at 'prefix' failed to satisfy constraint: 'Member must satisfy regular expression pattern: ^([a-z0-9]+...|ROOT)$'" — singular name, single clause.
Why: as cause 8; here the singular name 'prefix' is CreateRepositoryCreationTemplate's member, so the refusal points at a field this request does not contain.
Fix: same list-member branch of the validation message formatter, reached from DescribeRepositoryCreationTemplates' input validation.
Traces: ecr-repository-creation-template-describe-parameter-refusals#task#6.

=== Cause 10 of 10: DescribeImageScanFindings refuses a malformed imageDigest with an emulator-authored sentence ===
AWS: Smithy: DescribeImageScanFindings.imageId -> ImageIdentifier (required); ImageIdentifier.imageDigest -> ImageDigest (no modeled length/pattern); InvalidParameterException 400. Recorded message: "Invalid parameter at 'imageDigest' failed to satisfy constraint: 'must satisfy regular expression '[a-zA-Z0-9-_+.]{1,20}:[a-fA-F0-9]{1,128}''" — recorded behavior only, since the model states no constraint: the fixed text is the whole sentence including that unanchored regex, and only the member name is request-derived.
Emulator: "Invalid parameter at 'imageIds' failed to satisfy constraint: imageDigest 'c3c3...' must be of the form <algorithm>:<hex digest>" — a hand-authored explanation, naming a member ('imageIds') this operation does not have, embedding the rejected value, and omitting the quoting of the constraint clause.
Why: a client cannot recover the digest grammar AWS publishes, and the member name points at a list member that exists on BatchGetImage/BatchDeleteImage rather than on this operation.
Fix: DescribeImageScanFindings' imageId validation — refuse through the shared constraint formatter with AWS's digest regular-expression clause on member 'imageDigest', instead of a bespoke sentence.
Traces: image-scan-findings-request-validation#task#6.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the booted emulator: 103 fixtures replayed, 778 steps, 677 passed, 101 mismatched, score 87.0%. All ten clusters below are verdict=mismatch with expected_status == actual_status == 400 and the diverging key $.message (causes 6, 8, 9, 10 also diverge only on $.message).

1) delete-lifecycle-policy-parameter-refusals#task#1 (DeleteLifecyclePolicy, 400->400)
   Expected $.message: "Invalid parameter at 'repositoryName' failed to satisfy constraint: 'must have length greater than or equal to 2'"
   Actual   $.message: "Invalid parameter at 'repositoryName' failed to satisfy constraint: 'Member must have length greater than or equal to 2'"
   Also affected: delete-lifecycle-policy-parameter-refusals#task#2, #task#5.

2) get-lifecycle-policy-parameter-refusals#task#1 (GetLifecyclePolicy, 400->400) — identical expected/actual pair as (1). Also affected: #task#2, #task#5.

3) ecr-replication-backfill-results-parameter-refusals#task#1 (DescribeReplicationBackfillResults, 400->400)
   Expected: "...constraint: 'Member must satisfy regular expression pattern: [0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}'"
   Actual:   "...constraint: 'Member must satisfy regular expression pattern: ^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$'"

4) ecr-stop-replication-backfill-identifier-constraints#task#1 (StopReplicationBackfill, 400->400) — same anchored-vs-unanchored pair as (3).

5) ecr-start-replication-backfill-destination-region-constraints#task#1 (StartReplicationBackfill, 400->400)
   Expected: "Invalid parameter at 'destination.region' failed to satisfy constraint: 'Member must satisfy regular expression pattern: [0-9a-z-]{2,25}'; Invalid parameter at 'destination.region' failed to satisfy constraint: 'Member must have length greater than or equal to 2'"
   Actual:   the same two clauses with the length clause FIRST and the pattern anchored (^[0-9a-z-]{2,25}$).
   Also affected: #task#2, #task#3, #task#5, ecr-start-replication-backfill-destination-registry-id-pattern#task#1, #task#2.

6) ecr-describe-image-replication-status-image-tag-length-bounds#task#3 (DescribeImageReplicationStatus, 400->400)
   Expected: "Invalid parameter at 'imageTag' failed to satisfy constraint: 'must satisfy regular expression '^[a-zA-Z0-9-_.]{1,300}$''"
   Actual:   "Invalid parameter at 'imageId.imageTag' failed to satisfy constraint: 'Member must have length less than or equal to 300'"

7) ecr-put-image-tag-length-bound#task#8 (PutImage, 400->400)
   Expected: "Invalid parameter at 'imageTag' failed to satisfy constraint: 'must satisfy regular expression '^[a-zA-Z0-9-_.]{1,300}$''"
   Actual:   "Invalid parameter at 'imageTag' failed to satisfy constraint: 'Member must have length less than or equal to 300'"
   Also affected: #task#9.

8) ecr-describe-pull-through-cache-rules-prefix-length-bounds#task#3 (DescribePullThroughCacheRules, 400->400)
   Expected: "Invalid parameter at 'ecrRepositoryPrefixes' failed to satisfy constraint: 'Member must satisfy constraint: [Member must have length less than or equal to 30, Member must have length greater than or equal to 2, Member must satisfy regular expression pattern: ^([a-z0-9]+((\\.|_|__|-+)[a-z0-9]+)*(\\/[a-z0-9]+((\\.|_|__|-+)[a-z0-9]+)*)*\\/?|ROOT)$]'"
   Actual:   "Invalid parameter at 'ecrRepositoryPrefix' failed to satisfy constraint: 'Member must have length less than or equal to 30'"
   Also affected: #task#5, ecr-pull-through-cache-rule-prefix-length-bound#task#6.

9) ecr-repository-creation-template-describe-parameter-refusals#task#6 (DescribeRepositoryCreationTemplates, 400->400)
   Expected: "Invalid parameter at 'prefixes' failed to satisfy constraint: 'Member must satisfy constraint: [Member must have length less than or equal to 256, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: ^(...|ROOT)$]'"
   Actual:   "Invalid parameter at 'prefix' failed to satisfy constraint: 'Member must satisfy regular expression pattern: ^(...|ROOT)$'"

10) image-scan-findings-request-validation#task#6 (DescribeImageScanFindings, 400->400)
   Expected: "Invalid parameter at 'imageDigest' failed to satisfy constraint: 'must satisfy regular expression '[a-zA-Z0-9-_+.]{1,20}:[a-fA-F0-9]{1,128}''"
   Actual:   "Invalid parameter at 'imageIds' failed to satisfy constraint: imageDigest '<digest from the request>' must be of the form <algorithm>:<hex digest>"

Smithy consulted (services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json): RepositoryName @length 2..256 + @pattern; ImageTag @length 1..300; ImageDigest (unconstrained); ReplicationBackfillId @pattern ^[0-9a-fA-F]{8}-...$; PullThroughCacheRuleRepositoryPrefix @length 2..30 + @pattern; Prefix @length 1..256 + @pattern; every operation above models InvalidParameterException with httpError 400.

## Steps to Reproduce
Against the booted emulator, region us-west-2 (all requests are signed ECR JSON 1.1 calls; any AWS CLI/SDK works):

Cause 1: aws ecr delete-lifecycle-policy --repository-name a            -> 400 InvalidParameterException; compare $.message against "Invalid parameter at 'repositoryName' failed to satisfy constraint: 'must have length greater than or equal to 2'".
Cause 2: aws ecr get-lifecycle-policy --repository-name a               -> same comparison.
Cause 3: aws ecr describe-replication-backfill-results --replication-backfill-id not-a-uuid   -> the pattern in $.message must be unanchored.
Cause 4: aws ecr stop-replication-backfill --replication-backfill-id not-a-uuid               -> same.
Cause 5: aws ecr start-replication-backfill --destination region=A,registryId=000000000000     -> two clauses, PATTERN clause first, pattern unanchored.
Cause 6: aws ecr describe-image-replication-status --repository-name <existing repo> --image-id imageTag=<301 characters>  -> member must be 'imageTag' and the clause must be the regular-expression clause.
Cause 7: aws ecr put-image --repository-name <existing repo> --image-manifest <manifest> --image-tag <301 characters>      -> same clause.
Cause 8: aws ecr describe-pull-through-cache-rules --ecr-repository-prefixes <31-character prefix>  -> member must be 'ecrRepositoryPrefixes' with the bracketed three-clause constraint set.
Cause 9: aws ecr describe-repository-creation-templates --prefixes 'Bad_Prefix!'                    -> member must be 'prefixes' with the bracketed three-clause constraint set.
Cause 10: aws ecr describe-image-scan-findings --repository-name <existing repo> --image-id imageDigest=c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3  -> member must be 'imageDigest' with AWS's digest regular-expression clause.

In every case the status (400) and the error code (InvalidParameterException) are already correct; only $.message must change.
