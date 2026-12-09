Issue-Source: trace-sweep-divergence
Issue-Trace: ecr-describe-pull-through-cache-rules-prefix-length-bounds
Issue-Step: setup#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ecr-describe-pull-through-cache-rules-prefix-length-bounds ecr-pull-through-cache-rule-prefix-length-bound
Issue-Shape-Id: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Key: ecr|CreatePullThroughCacheRule|2xx->4xx|status
Issue-Key: ecr|CreatePullThroughCacheRule|2xx->4xx|$.createdAt
Issue-Key: ecr|CreatePullThroughCacheRule|2xx->4xx|$.ecrRepositoryPrefix
Issue-Key: ecr|CreatePullThroughCacheRule|2xx->4xx|$.registryId
Issue-Key: ecr|CreatePullThroughCacheRule|2xx->4xx|$.upstreamRegistryUrl
Issue-Key: ecr|CreatePullThroughCacheRule|4xx->4xx|$.message
Issue-Key: ecr|DescribePullThroughCacheRules|2xx->4xx|$.pullThroughCacheRules
Issue-Key: ecr|DescribePullThroughCacheRules|2xx->4xx|status
Issue-Key: ecr|DeletePullThroughCacheRule|2xx->4xx|status
Issue-Key: ecr|DeletePullThroughCacheRule|2xx->4xx|$.createdAt
Issue-Key: ecr|DeletePullThroughCacheRule|2xx->4xx|$.ecrRepositoryPrefix
Issue-Key: ecr|DeletePullThroughCacheRule|2xx->4xx|$.registryId
Issue-Key: ecr|DeletePullThroughCacheRule|2xx->4xx|$.upstreamRegistryUrl
Issue-Commit: 790678ceb6030621ceab3857d3e9679dc94ad01f

# ecr: CreatePullThroughCacheRule refuses a valid cross-region ECR upstream as needing a secret, so no pull-through cache rule can exist (6 causes)

> _Note: this issue was identified against the code base at commit `790678ceb6030621ceab3857d3e9679dc94ad01f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePullThroughCacheRule

## Description
Six net-new root causes in the ecr emulator's pull-through-cache-rule path. The primary one makes the whole feature unreachable on the wire: a CreatePullThroughCacheRule whose upstream is another ECR registry is refused as requiring Secrets Manager credentials, so no rule is ever stored and every subsequent describe/delete of that rule fails too. Each cause below must be closed separately; re-replay every fixture#step under Traces.

=== Cause 1 of 6: CreatePullThroughCacheRule(upstreamRegistry=ecr) is refused for a missing credentialArn ===
AWS: Smithy: CreatePullThroughCacheRule requires ecrRepositoryPrefix (PullThroughCacheRuleRepositoryPrefix, @length 2..30 + @pattern) and upstreamRegistryUrl (Url); upstreamRegistry is an OPTIONAL enum whose values include 'ecr'; credentialArn (@length 50..612, @pattern ^arn:aws(-\w+)*:secretsmanager:...:secret:ecr\-pullthroughcache\/...$) is likewise OPTIONAL. Modeled errors: InvalidParameterException 400, LimitExceededException 400, PullThroughCacheRuleAlreadyExistsException 400, SecretNotFoundException 400, UnableToAccessSecretException 400, UnableToDecryptSecretValueException 400, UnsupportedUpstreamRegistryException 400, ValidationException 400, ServerException 500. Recorded behavior: a rule with upstreamRegistry='ecr' and upstreamRegistryUrl '<registryId>.dkr.ecr.<region>.amazonaws.com' pointing at another REGION of the same account is accepted with HTTP 200, and the response carries createdAt, ecrRepositoryPrefix, registryId and upstreamRegistryUrl. An ECR upstream is authenticated by the registry's own IAM identity, so no secret is involved.
Emulator: HTTP 400 for the same request, with message 'The specified upstream registry requires authentication. Specify a valid Secrets Manager ARN containing the upstream registry credentials and try again.' — it treats every upstream as credential-bearing and demands credentialArn.
Why: no pull-through cache rule for an ECR (or any credential-free) upstream can be created at all, so every client that configures cross-region/cross-account ECR caching — directly or through CloudFormation's AWS::ECR::PullThroughCacheRule — fails at create time with an error about credentials it is not supposed to supply.
Fix: CreatePullThroughCacheRule's handler/validation — gate the credential requirement on the upstream registry kind (ECR and other identity-authenticated upstreams need none) instead of requiring credentialArn unconditionally.
Traces: ecr-describe-pull-through-cache-rules-prefix-length-bounds#setup#1.

=== Cause 2 of 6: the same refusal blocks the second fixture's rule creation ===
AWS: as cause 1 — CreatePullThroughCacheRule with an ECR upstream answers 200 with ecrRepositoryPrefix, registryId, upstreamRegistryUrl and createdAt populated.
Emulator: 400, and the response carries none of $.createdAt, $.ecrRepositoryPrefix, $.registryId, $.upstreamRegistryUrl.
Why: as cause 1; recorded separately because this step is reached on a different request shape (a maximum-length ecrRepositoryPrefix) and must be re-replayed on its own to confirm the fix covers the boundary prefix as well as the ordinary one.
Fix: same handler gate as cause 1.
Traces: ecr-pull-through-cache-rule-prefix-length-bound#task#4.

=== Cause 3 of 6: the self-referential upstream check is missing, so the wrong refusal is returned ===
AWS: recorded behavior: when upstreamRegistryUrl names the CALLER's own registry (the cache registry itself), ECR refuses with InvalidParameterException 400 and the fixed message 'Upstream registry URL cannot be the same as the cache registry.' — the sentence has no variable parts.
Emulator: 400 with the credential sentence of cause 1 ('The specified upstream registry requires authentication. Specify a valid Secrets Manager ARN containing the upstream registry credentials and try again.'), because the credential demand fires before any same-registry check — which does not exist.
Why: a client told it needs a Secrets Manager secret will go and create one, and the request will still be invalid; the actual defect (it pointed the cache at itself) is never reported, so the misconfiguration is undiagnosable.
Fix: CreatePullThroughCacheRule's validation — add the self-reference check comparing upstreamRegistryUrl against the caller's own registry authority and raise InvalidParameterException with AWS's fixed sentence.
Traces: ecr-pull-through-cache-rule-prefix-length-bound#task#3.

=== Cause 4 of 6: DescribePullThroughCacheRules cannot read back a rule that was never created ===
AWS: Smithy: DescribePullThroughCacheRules takes optional ecrRepositoryPrefixes and returns pullThroughCacheRules -> PullThroughCacheRuleList (200). Recorded response: one rule entry with createdAt, ecrRepositoryPrefix, registryId, updatedAt, upstreamRegistry='ecr' and upstreamRegistryUrl '<registryId>.dkr.ecr.<region>.amazonaws.com'.
Emulator: HTTP 400 with no pullThroughCacheRules member at all, because the rule the fixture created in setup was refused (cause 1), so the lookup finds nothing.
Why: the read path reports a client error where AWS returns the rule, so a client that lists its cache rules to reconcile configuration sees a failed call rather than its rules.
Fix: fixing cause 1 restores the state this read needs; this step is listed as its own cause so that a fixer re-replays the read path (and confirms DescribePullThroughCacheRules' 200 shape and its updatedAt/upstreamRegistry members) rather than only the create.
Traces: ecr-describe-pull-through-cache-rules-prefix-length-bounds#task#2 (same cluster: ecr-pull-through-cache-rule-prefix-length-bound#task#5).

=== Cause 5 of 6: DeletePullThroughCacheRule in teardown fails for the same reason ===
AWS: Smithy: DeletePullThroughCacheRule requires ecrRepositoryPrefix and returns 200 echoing ecrRepositoryPrefix, registryId, upstreamRegistryUrl and createdAt; PullThroughCacheRuleNotFoundException 400 is modeled for a prefix with no rule. Recorded: 200.
Emulator: 400.
Why: a client cannot clean up the rule it believes it created; teardown of any cache configuration leaves an error behind.
Fix: as cause 1 for the state, plus confirming DeletePullThroughCacheRule's 200 response shape once a rule exists.
Traces: ecr-describe-pull-through-cache-rules-prefix-length-bounds#teardown#6.

=== Cause 6 of 6: DeletePullThroughCacheRule returns none of its modeled output members ===
AWS: as cause 5 — the 200 response carries $.createdAt, $.ecrRepositoryPrefix, $.registryId and $.upstreamRegistryUrl.
Emulator: 400 with all four members absent.
Why: a client that reads the deleted rule's upstream URL out of the delete response (to log or to re-create it elsewhere) gets nothing.
Fix: as cause 5; listed separately because this step asserts the delete RESPONSE members on the boundary-prefix fixture and must be re-replayed on its own.
Traces: ecr-pull-through-cache-rule-prefix-length-bound#task#7.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the booted emulator: 103 fixtures, 778 steps, 677 passed, 101 mismatched, score 87.0%. All six clusters are verdict=mismatch.

1) ecr-describe-pull-through-cache-rules-prefix-length-bounds#setup#1 (CreatePullThroughCacheRule)
   Expected status 200, actual 400.

2) ecr-pull-through-cache-rule-prefix-length-bound#task#4 (CreatePullThroughCacheRule)
   Expected status 200, actual 400; additionally $.createdAt, $.ecrRepositoryPrefix, $.registryId and $.upstreamRegistryUrl are all missing (expected present, with upstreamRegistryUrl '<registryId>.dkr.ecr.us-east-1.amazonaws.com' and registryId the caller's account).

3) ecr-pull-through-cache-rule-prefix-length-bound#task#3 (CreatePullThroughCacheRule, 400->400, key $.message)
   Expected: 'Upstream registry URL cannot be the same as the cache registry.'
   Actual:   'The specified upstream registry requires authentication. Specify a valid Secrets Manager ARN containing the upstream registry credentials and try again.'
   This actual message is also what the 400s in (1), (2), (5) and (6) carry.

4) ecr-describe-pull-through-cache-rules-prefix-length-bounds#task#2 (DescribePullThroughCacheRules)
   Expected status 200 with pullThroughCacheRules = [{createdAt: <shaped>, ecrRepositoryPrefix: '<prefix>', registryId: '<account>', updatedAt: <shaped>, upstreamRegistry: 'ecr', upstreamRegistryUrl: '<account>.dkr.ecr.us-east-1.amazonaws.com'}]; actual 400 with pullThroughCacheRules absent.
   Also affected: ecr-pull-through-cache-rule-prefix-length-bound#task#5.

5) ecr-describe-pull-through-cache-rules-prefix-length-bounds#teardown#6 (DeletePullThroughCacheRule)
   Expected status 200, actual 400.

6) ecr-pull-through-cache-rule-prefix-length-bound#task#7 (DeletePullThroughCacheRule)
   Expected status 200 with createdAt/ecrRepositoryPrefix/registryId/upstreamRegistryUrl present; actual 400 with all four missing.

Smithy consulted (services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json): CreatePullThroughCacheRule's required members are ecrRepositoryPrefix and upstreamRegistryUrl only — credentialArn, upstreamRegistry, customRoleArn, upstreamRoleArn and upstreamRepositoryPrefix are all optional; UpstreamRegistry enum includes 'ecr'; CreatePullThroughCacheRule models SecretNotFoundException/UnableToAccessSecretException/UnableToDecryptSecretValueException as distinct from InvalidParameterException, i.e. the credential path is a separate concern from parameter validity.

## Steps to Reproduce
Against the booted emulator, account 000000000000:

Cause 1/2 (create with an ECR upstream, no secret):
  aws ecr create-pull-through-cache-rule --region us-west-2 \
      --ecr-repository-prefix ptc-ecr \
      --upstream-registry ecr \
      --upstream-registry-url 000000000000.dkr.ecr.us-east-1.amazonaws.com
  Observe: 400 'The specified upstream registry requires authentication. Specify a valid Secrets Manager ARN ...'. AWS answers 200 with createdAt, ecrRepositoryPrefix, registryId and upstreamRegistryUrl. Repeat with a 30-character ecrRepositoryPrefix for cause 2.

Cause 3 (upstream == the cache registry):
  aws ecr create-pull-through-cache-rule --region us-west-2 \
      --ecr-repository-prefix ptc-self \
      --upstream-registry ecr \
      --upstream-registry-url 000000000000.dkr.ecr.us-west-2.amazonaws.com
  Observe: the credential sentence. AWS answers 400 InvalidParameterException 'Upstream registry URL cannot be the same as the cache registry.'

Cause 4 (read back):
  aws ecr describe-pull-through-cache-rules --ecr-repository-prefixes ptc-ecr
  Observe: 400. AWS answers 200 with one rule carrying createdAt, updatedAt, upstreamRegistry and upstreamRegistryUrl.

Cause 5/6 (delete):
  aws ecr delete-pull-through-cache-rule --ecr-repository-prefix ptc-ecr
  Observe: 400. AWS answers 200 echoing ecrRepositoryPrefix, registryId, upstreamRegistryUrl and createdAt.
