Issue-Source: trace-sweep-divergence
Issue-Trace: get-authorization-token-registry-ids-count-bound
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: get-authorization-token-registry-ids-count-bound ecr-describe-pull-through-cache-rules-prefix-length-bounds ecr-pull-through-cache-rule-prefix-length-bound api-image-scanning-and-findings
Issue-Shape-Id: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Key: ecr|GetAuthorizationToken|2xx->2xx|$.authorizationData[*].proxyEndpoint
Issue-Key: ecr|DescribePullThroughCacheRules|2xx->2xx|$.pullThroughCacheRules[*].updatedAt
Issue-Key: ecr|DescribePullThroughCacheRules|2xx->2xx|$.pullThroughCacheRules[*].upstreamRegistry
Issue-Key: ecr|DescribeImageScanFindings|2xx->2xx|$.imageScanStatus.description
Issue-Finder-Service: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Trace-Services: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Commit: 15691492992fabcf7254e48c5d19c5176c92d562

# ECR response members diverge from AWS: proxyEndpoint, pull-through-cache rule members and scan-status description

> _Note: this issue was identified against the code base at commit `15691492992fabcf7254e48c5d19c5176c92d562`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAuthorizationToken

## Description
Three net-new root causes in this replay, all in ECR response projection: successful (200) responses carry members that are absent, or whose value does not have the form AWS gives it. All three are serializer/state defects, not request-handling defects — the requests are accepted and answered 200, exactly as AWS answers them; only what comes back is wrong. THREE causes must be closed before this issue is submitted.

Cause 1 of 3: GetAuthorizationToken publishes authorizationData[*].proxyEndpoint as the emulator's own listener address instead of an ECR registry URL.
AWS: Smithy: ECR GetAuthorizationToken -> GetAuthorizationTokenResponse.authorizationData : AuthorizationDataList of AuthorizationData{authorizationToken, expiresAt, proxyEndpoint}; input registryIds @length min 1 max 10 (deprecated); errors InvalidParameterException 400, ServerException 500. AuthorizationData$proxyEndpoint is documented as "The registry URL to use for this authorization token in a docker login command. The Amazon ECR registry URL format is https://aws_account_id.dkr.ecr.region.amazonaws.com". The fixed part of that template is the scheme plus the `.dkr.ecr.` and `.amazonaws.com` labels and the absence of a port; the variable parts are the registry id (the caller's account, or each requested registryIds entry) and the serving region. It is the SAME registry authority the service reports in Repository$repositoryUri. Status 200.
Emulator: the step is answered 200 and one authorizationData element is returned per requested registry id (10 here), but EVERY element's proxyEndpoint is `https://<emulator-host>:<port>` — a bare loopback host and port with no registry id and no region, where AWS returns `https://<registryId>.dkr.ecr.<region>.amazonaws.com`. The replay reports this as resource_not_identified on authorizationData[0..9].proxyEndpoint. The recorded IP/port are per-environment values and are not the requirement; the absence of any registry authority is.
Why: docker-login flows take proxyEndpoint verbatim as the registry to authenticate against and then push/pull `<repositoryUri>:<tag>`, so the credential is scoped to an authority no image reference ever uses; clients that parse proxyEndpoint to recover the registry id or the region get neither out of a bare IP and either fail or mis-address the registry. It is also internally inconsistent: the same emulator reports repositoryUri on a `<registryId>.dkr.ecr.<region>.amazonaws.com` authority.
Fix: the GetAuthorizationToken handler and the announced-registry-endpoint composer in the ECR crate's state module that it calls to build the login URL — compose `https://<registryId>.dkr.ecr.<region>.amazonaws.com` for the registry each element is issued for (the same authority already used for Repository$repositoryUri) instead of echoing the listener address.
Related open issue that does NOT cover this step: 20261121T083658Z-ecr-getauthorizationtoken-announces-a-proxyendpoint-that-is-not.md carries only fixture api-account-settings-and-authorization-token#task#6 as its replay key (the single-element, no-registryIds case); it does not carry this fixture step, and this cluster additionally shows the defect on every element of a multi-registryIds request.
Traces: get-authorization-token-registry-ids-count-bound#task#1.

Cause 2 of 3: DescribePullThroughCacheRules omits the modeled upstreamRegistry and updatedAt members from every returned rule.
AWS: Smithy: ECR DescribePullThroughCacheRules -> DescribePullThroughCacheRulesResponse.pullThroughCacheRules : PullThroughCacheRuleList of PullThroughCacheRule{ecrRepositoryPrefix, upstreamRegistryUrl, createdAt, registryId, credentialArn, customRoleArn, upstreamRoleArn, upstreamRepositoryPrefix, upstreamRegistry, updatedAt}. PullThroughCacheRule$upstreamRegistry is "The name of the upstream source registry associated with the pull through cache rule" (enum UpstreamRegistry — the value is the registry the rule was created for, e.g. the `ecr` member for an ECR upstream) and PullThroughCacheRule$updatedAt is "The date and time, in JavaScript date format, when the pull through cache rule was last updated". AWS populates both on a rule created through CreatePullThroughCacheRule; errors InvalidParameterException 400, PullThroughCacheRuleNotFoundException 400, ValidationException 400, ServerException 500. Status 200.
Emulator: the step is answered 200 with the rule present, but pullThroughCacheRules[0].upstreamRegistry and pullThroughCacheRules[0].updatedAt are both absent from the JSON (replay: "missing (expected 'ecr', got None)" and "missing (expected <timestamp>, got None)"). The emulator does not retain the upstream registry kind, nor any update timestamp, for a pull-through cache rule.
Why: a client that lists rules to decide how to authenticate to, or re-create, the upstream (the upstream registry kind drives whether a credentialArn/upstreamRoleArn is required) sees no upstreamRegistry at all and either treats the rule as malformed or falls back to a wrong upstream kind; anything reconciling rules by last-modified time (drift detection, IaC refresh) has no updatedAt to compare and reports permanent drift or none at all.
Fix: the pull-through-cache rule record in the ECR crate's state (it must store the upstream registry kind supplied at CreatePullThroughCacheRule and a last-updated timestamp, set at create and refreshed on update) plus the DescribePullThroughCacheRules serializer that projects the rule.
Traces: ecr-describe-pull-through-cache-rules-prefix-length-bounds#task#2, ecr-pull-through-cache-rule-prefix-length-bound#task#5.

Cause 3 of 3: DescribeImageScanFindings reports the wrong imageScanStatus.description text for an UNSUPPORTED_IMAGE scan.
AWS: Smithy: ECR DescribeImageScanFindings -> DescribeImageScanFindingsResponse.imageScanStatus : ImageScanStatus{status : ScanStatus enum (IN_PROGRESS, COMPLETE, FAILED, UNSUPPORTED_IMAGE, ACTIVE, PENDING, SCAN_ELIGIBILITY_EXPIRED, FINDINGS_UNAVAILABLE, LIMIT_EXCEEDED, IMAGE_ARCHIVED, IMAGE_SIZE_EXCEEDED), description : ScanStatusDescription}; the model documents description only as "The description of the image scan status" and does not fix its text, so the required wording is recorded behavior only. The recording shows that for an image ECR cannot scan the description is the fixed text `UnsupportedImageError: The image is not supported.` — the whole string is fixed text for this status class (it carries no values from the request or from state). Status 200.
Emulator: the step is answered 200 with the right status, but imageScanStatus.description is the fixed text `UnsupportedImageError: The operating system and/or package manager are not supported.` — a different sentence after the same `UnsupportedImageError: ` prefix. Hypothesis: the handler hard-codes the basic-scan OS/package-manager wording for every unsupported-image outcome.
Why: the description is the only place ECR explains WHY a scan produced no findings; clients and CI gates that match on it to distinguish an unsupported image from a transient failure (and operators reading it) are given a reason that does not match the one AWS reports for this condition.
Fix: the DescribeImageScanFindings handler's scan-status projection in the ECR crate (the constant it emits alongside ScanStatus::UNSUPPORTED_IMAGE).
Traces: api-image-scanning-and-findings#task#10.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: 158 fixtures, 1097 steps, 1086 passed, 11 mismatched, 9 divergence clusters, score 99.0%, bootstrap_signal false, emulator_up true. Six clusters are already owned by open issues; the three below are net-new and all carry service=ecr.

Cause 1 — fixture get-authorization-token-registry-ids-count-bound, step task#1, operation GetAuthorizationToken, verdict mismatch, expected_status 200 / actual_status 200, affected_count 1.
Divergence key: service=ecr|GetAuthorizationToken|status=200->200|keys=$.authorizationData[0].proxyEndpoint,...,$.authorizationData[9].proxyEndpoint
Detail (same for indices 0..9): $.authorizationData[N].proxyEndpoint: resource_not_identified (expected 'https://000000000000.dkr.ecr.us-west-2.amazonaws.com', got 'https://127.0.0.1:41643')
Expected: 200 with every authorizationData[*].proxyEndpoint = `https://<registryId>.dkr.ecr.<region>.amazonaws.com` (fixed: scheme, `.dkr.ecr.`, `.amazonaws.com`, no port; variable: the registry id and the serving region).
Actual: 200 with every element's proxyEndpoint = the emulator's own listener authority `https://<host>:<port>`, carrying no registry id and no region. The literal IP and port in the recording are per-environment and are not the requirement.

Cause 2 — fixture ecr-describe-pull-through-cache-rules-prefix-length-bounds, step task#2, operation DescribePullThroughCacheRules, verdict mismatch, expected_status 200 / actual_status 200, affected_count 2 (ecr-describe-pull-through-cache-rules-prefix-length-bounds#task#2, ecr-pull-through-cache-rule-prefix-length-bound#task#5).
Divergence key: service=ecr|DescribePullThroughCacheRules|status=200->200|keys=$.pullThroughCacheRules[0].updatedAt,$.pullThroughCacheRules[0].upstreamRegistry
Detail:
  $.pullThroughCacheRules[0].updatedAt: missing (expected '<shaped-not-asserted>', got None)
  $.pullThroughCacheRules[0].upstreamRegistry: missing (expected 'ecr', got None)
Expected: 200 with each rule carrying upstreamRegistry (the UpstreamRegistry enum value the rule was created for) and updatedAt (a timestamp).
Actual: 200 with both members absent from the rule object.

Cause 3 — fixture api-image-scanning-and-findings, step task#10, operation DescribeImageScanFindings, verdict mismatch, expected_status 200 / actual_status 200, affected_count 1.
Divergence key: service=ecr|DescribeImageScanFindings|status=200->200|keys=$.imageScanStatus.description
Detail: $.imageScanStatus.description: value_mismatch (expected 'UnsupportedImageError: The image is not supported.', got 'UnsupportedImageError: The operating system and/or package manager are not supported.')
Expected: 200 with imageScanStatus.description exactly `UnsupportedImageError: The image is not supported.` (entirely fixed text for this status class — no request or state values).
Actual: 200 with imageScanStatus.description `UnsupportedImageError: The operating system and/or package manager are not supported.`

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Replay trace set simparity-wire-aws-v1 and observe the three ECR clusters below.
3. Cause 1: replay fixture get-authorization-token-registry-ids-count-bound, step task#1 — or by hand, call ECR GetAuthorizationToken with 10 registryIds and read each authorizationData[*].proxyEndpoint; observe `https://<emulator-host>:<port>` instead of `https://<registryId>.dkr.ecr.<region>.amazonaws.com`. Compare with the repositoryUri DescribeRepositories returns in the same account: the authorities differ.
4. Cause 2: replay fixture ecr-describe-pull-through-cache-rules-prefix-length-bounds, step task#2 (also ecr-pull-through-cache-rule-prefix-length-bound, step task#5) — or by hand, CreatePullThroughCacheRule with an ECR upstream, then DescribePullThroughCacheRules and observe the returned rule has no upstreamRegistry and no updatedAt member.
5. Cause 3: replay fixture api-image-scanning-and-findings, step task#10 — or by hand, push an image ECR cannot scan, then DescribeImageScanFindings for it and read imageScanStatus.description; observe the OS/package-manager sentence instead of 'UnsupportedImageError: The image is not supported.'
