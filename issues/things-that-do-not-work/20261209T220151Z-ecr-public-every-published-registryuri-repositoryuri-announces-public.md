Issue-Source: trace-sweep-divergence
Issue-Trace: api-image-layer-upload-and-push-workflow
Issue-Step: setup#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: api-image-layer-upload-and-push-workflow api-multi-repository-isolation api-repository-creation-catalog-lifecycle api-repository-policy-management api-repository-uri-arn-alias-scoped-regionless api-resource-tagging-workflow api-repository-deletion-and-non-empty-error-paths ecr-public-describe-repositories-max-results-pagination api-registry-level-operations-and-authorization
Issue-Shape-Id: com.amazonaws.ecrpublic#SpencerFrontendService
Issue-Key: ecr-public|CreateRepository|2xx->2xx|$.repository.repositoryUri
Issue-Key: ecr-public|DeleteRepository|2xx->2xx|$.repository.repositoryUri
Issue-Key: ecr-public|DescribeRepositories|2xx->2xx|$.repositories[*].repositoryUri
Issue-Key: ecr-public|DescribeRegistries|2xx->2xx|$.registries[*].registryUri
Issue-Commit: c77974b65db1f43df6da3b09963fe0a64796a729

# ECR Public: every published registryUri/repositoryUri announces public.ecr.aws, a host this emulator does not serve

> _Note: this issue was identified against the code base at commit `c77974b65db1f43df6da3b09963fe0a64796a729`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRepository

## Description
Wire replay of simparity-wire-aws-v1 against this checkout: 16 fixtures / 180 steps, 148 passed, 32 mismatched, 0 errored, 0 blocked, score 82.2%, emulator_up=true, bootstrap_signal=false, divergence_count=7. Two of the seven clusters (both UploadLayerPart) carry owned_by 20261127T122205Z-ecr-public-uploadlayerpart-error-bodies-diverge-unenforced-region.md and are skipped here. The remaining FIVE clusters — 25 mismatched steps across 8 fixtures — are net-new, all on ecr-public, and all report the same per-field verdict host_not_own on a URL-valued response member. This issue bundles those 5 causes and a fixer must close ALL FIVE before submitting; each is named below with its own fixture and step, and the four non-representative ones are repeated in Issue-Trace-Ids so a re-replay exercises every one of them.

=== SHARED ROOT CAUSE (one helper, five response surfaces) ===

The service composes every URI it publishes from a hard-coded constant rather than from the address it is reachable at. services/service-com-amazonaws-ecrpublic-spencerfrontendservice/src/state.rs defines GALLERY_HOST = "public.ecr.aws" and src/state/registry_address.rs builds the published authority from the fixed labels ["public","ecr"] plus the partition zone "aws" (published_gallery_authority), with its module doc stating outright that "nothing here is DIALLED outward" and that "no host:port of this process is a push or pull target". state.rs registry_uri() -> registry_address::registry_uri(authority, registry_alias) and StoredRepository::as_repository() -> registry_address::repository_uri(registry_uri, name) are the two call sites every one of the five causes flows through. So the emulator answers with a value whose authority belongs to the real AWS public gallery — an address this process does not and cannot serve — which is exactly the host_not_own verdict the replay reports, and the same defect family this project has already filed for CloudFormation custom-resource ResponseURL / WaitConditionHandle Ref (20261109T223435Z-cloudformation-5-net-new-causes-custom-resource-responseurl.md) and for MSK GetBootstrapBrokers (20261206T173328Z-kafka-reopens-getbootstrapbrokers-again-publishes-per-broker-hosts-b.md).

Note the already-open BEHAVIORAL issue 20261205T234024Z-ecr-public-registryuri-and-repositoryuri-are-built-from.md: it reports the opposite leg of the same helper (the authority used to be the bare listener host:port, which failed the public.ecr.<domain> SHAPE), and it does NOT carry any of this corpus's replay keys, so it does not cover these clusters. Both constraints must hold at once and they are compatible: the authority has to KEEP the ECR Public shape (leading labels public.ecr., a non-empty domain, no account id, no dkr label, no region label) while naming a host this emulator actually answers on — the same thing src/state/logo_socket.rs already does for the catalog logoUrl, and the same reading registry_address::names_this_emulator already accepts on the way IN. Neither the recorded alias nor any host:port from one run is the requirement.

What is NOT a requirement, in any of the five causes: the registry-alias segment itself. The recordings carry alias 'a6g2m9v2' and the emulator mints 'n7v9k4n5' (state.rs default_registry_alias() = a deterministic 8-char digest of the owning account id). AWS documents the alias as an opaque identifier the service assigns the account when its first public repository is created (RegistryAlias$defaultRegistryAlias, RegistryAlias$primaryRegistryAlias: "displayed in both the repository URL and the image URI used in the docker pull commands"), so it is an account-specific value a live run produces and the difference between the two literals is NOT filed here. The authority in front of it is.

=== Cause 1 of 5: CreateRepository.repository.repositoryUri ===
AWS: Smithy com.amazonaws.ecrpublic#Repository$repositoryUri, target Url, doc "The URI for the repository. You can use this URI for container image push and pull operations." The value is therefore a usable push/pull target for the registry that answered the call: authority + "/" + <primary registry alias> + "/" + <repositoryName>. Status 200.
Emulator: status 200 and the whole body agree except $.repository.repositoryUri, which is published on the real AWS gallery authority public.ecr.aws — a host the emulator does not serve. Verdict host_not_own (expected 'public.ecr.aws/<recorded-alias>/<name>', got 'public.ecr.aws/n7v9k4n5/<name>').
Why: a client reads repositoryUri straight into a `docker push` target or an image reference. Against the emulator that reference resolves to the real public ECR gallery (or to nothing, where egress is refused), so the push leaves the emulator entirely; a test that creates a repository and pushes to the URI the API just handed it cannot reach the registry that owns it.
Fix: the published-authority helper in state/registry_address.rs (published_gallery_authority) feeding state.rs registry_uri()/repository_uri() — it must derive the authority from the endpoint this emulator is reached on, not from the GALLERY_HOST/AWS_GALLERY_ZONE constants. The alias and name path segments appended after it are already correct.
Traces: api-image-layer-upload-and-push-workflow#setup#1 (representative); same cluster (8 steps): api-multi-repository-isolation#setup#1, api-multi-repository-isolation#setup#2, api-repository-creation-catalog-lifecycle#setup#1, api-repository-policy-management#setup#1, api-repository-uri-arn-alias-scoped-regionless#task#2, api-repository-uri-arn-alias-scoped-regionless#task#4, api-resource-tagging-workflow#setup#1.

=== Cause 2 of 5: DeleteRepository.repository.repositoryUri ===
AWS: DeleteRepository echoes the deleted Repository shape, so Repository$repositoryUri (target Url, same doc as above) is reported with the same authority the create reported — a delete is the last reader of the record and must not disagree with it. Status 200.
Emulator: status 200, $.repository.repositoryUri again on public.ecr.aws. Verdict host_not_own (expected 'public.ecr.aws/<recorded-alias>/<name>', got 'public.ecr.aws/n7v9k4n5/<name>').
Why: teardown and audit paths compare the URI a delete returns against the one they recorded at create time, or log it as the resource they removed; the value names a registry the emulator does not serve, so the pair is unusable for confirming WHICH repository went away.
Fix: same helper as Cause 1, reached through StoredRepository::as_repository(&registry_uri) in state.rs — fixing the authority once must fix this reader with no per-operation special case.
Traces: api-image-layer-upload-and-push-workflow#teardown#17 (representative); same cluster (8 steps): api-multi-repository-isolation#task#12, api-multi-repository-isolation#teardown#15, api-repository-creation-catalog-lifecycle#teardown#8, api-repository-deletion-and-non-empty-error-paths#task#14, api-repository-deletion-and-non-empty-error-paths#task#23, api-repository-policy-management#teardown#11, api-resource-tagging-workflow#teardown#11.

=== Cause 3 of 5: DescribeRepositories.repositories[*].repositoryUri, multi-repository page ===
AWS: DescribeRepositories returns RepositoryList of Repository, each carrying repositoryUri built on the same registry authority; EVERY element of a page carries it, so a listing of N repositories yields N usable push/pull targets. Status 200.
Emulator: status 200, both elements of the page diverge — $.repositories[0].repositoryUri and $.repositories[1].repositoryUri — each on public.ecr.aws. Verdict host_not_own on both keys.
Why: a client that enumerates a registry and then pulls from each listed repository gets a whole page of references pointed away from the emulator, so discovery-then-pull workflows break for every repository at once rather than for one.
Fix: same helper; the listing serializer must not be given a second, list-specific authority source.
Traces: api-multi-repository-isolation#task#11 (representative); same cluster (2 steps): ecr-public-describe-repositories-max-results-pagination#task#5.

=== Cause 4 of 5: DescribeRepositories.repositories[0].repositoryUri, single-repository and paginated pages ===
AWS: same member and doc as Cause 3; the authority does not change with page size, with maxResults or with a nextToken-resumed page. Status 200.
Emulator: status 200, $.repositories[0].repositoryUri on public.ecr.aws. Verdict host_not_own (expected 'public.ecr.aws/<recorded-alias>/<name>', got 'public.ecr.aws/n7v9k4n5/<name>').
Why: the defect survives pagination, so a client cannot work around it by narrowing the query — a one-repository describe and a maxResults-limited page are equally unusable as pull targets.
Fix: same helper; it is this cluster's separate divergence_key only because the page carries one element, so it must be re-replayed separately to confirm the fix.
Traces: api-multi-repository-isolation#task#14 (representative); same cluster (5 steps): api-repository-creation-catalog-lifecycle#task#2, api-repository-deletion-and-non-empty-error-paths#task#12, ecr-public-describe-repositories-max-results-pagination#task#3, ecr-public-describe-repositories-max-results-pagination#task#4.

=== Cause 5 of 5: DescribeRegistries.registries[0].registryUri ===
AWS: Smithy Registry$registryUri is @required, target Url, doc "The URI of a public registry. The URI contains a universal prefix and the registry alias." So it is the authority scoped by the alias, with no repository segment, and it must agree with repositoryUri's prefix: registryUri + "/" + repositoryName == repositoryUri. Status 200.
Emulator: status 200, $.registries[0].registryUri = 'public.ecr.aws/n7v9k4n5'. The fixture asserts no literal for this member (expected '<shaped-not-asserted>'), and the divergence is reported purely as host_not_own — the authority the emulator announces is not one it serves. This is the cause that shows the finding is about host ownership and not about the alias literal.
Why: registryUri is the field tooling splits to recover the registry alias and to decide whether it is talking to a public or a private ECR registry before composing any reference; a registry-wide value naming an address the emulator does not answer on mis-aims every reference derived from it, and a client that validates registryUri by connecting to it fails before it ever lists a repository.
Fix: same helper, via ComAmazonawsEcrpublicSpencerfrontendserviceState::registry_uri() in state.rs — the registry-level and repository-level values must keep being derived from ONE authority so they stay consistent after the fix.
Traces: api-registry-level-operations-and-authorization#task#3 (representative); same cluster (2 steps): api-repository-uri-arn-alias-scoped-regionless#task#1.

## Evidence
Replay summary (simparity-wire-aws-v1): {"kind":"summary","trace_set_id":"simparity-wire-aws-v1","emulator_up":true,"bootstrap_signal":false,"fixtures_replayed":16,"steps_total":180,"steps_passed":148,"steps_mismatched":32,"steps_errored":0,"steps_blocked":0,"not_implemented":0,"score_pct":82.2,"divergence_count":7}. emulator_detail: "/__admin/health answered 200 and the :34731 data listener accepts". ecr-public IS stood up (get_bootstrap_status reports service-com-amazonaws-ecrpublic-spencerfrontendservice in the bootstrapped set and an EMPTY pending set), so these are fidelity defects, not a bootstrap gap.

Cause 1 — divergence_key "service=ecr-public|CreateRepository|status=200->200|keys=$.repository.repositoryUri", verdict mismatch, expected_status 200, actual_status 200, stub_path "", owned_by []. Representative api-image-layer-upload-and-push-workflow#setup#1, affected_count 8. detail:
  $.repository.repositoryUri: host_not_own (expected 'public.ecr.aws/a6g2m9v2/sim2real-probe-ecr-public-push-repo-02c1a31d', got 'public.ecr.aws/n7v9k4n5/sim2real-probe-ecr-public-push-repo-02c1a31d')

Cause 2 — divergence_key "service=ecr-public|DeleteRepository|status=200->200|keys=$.repository.repositoryUri", verdict mismatch, 200->200, stub_path "", owned_by []. Representative api-image-layer-upload-and-push-workflow#teardown#17, affected_count 8. detail:
  $.repository.repositoryUri: host_not_own (expected 'public.ecr.aws/a6g2m9v2/sim2real-probe-ecr-public-push-repo-02c1a31d', got 'public.ecr.aws/n7v9k4n5/sim2real-probe-ecr-public-push-repo-02c1a31d')

Cause 3 — divergence_key "service=ecr-public|DescribeRepositories|status=200->200|keys=$.repositories[0].repositoryUri,$.repositories[1].repositoryUri", verdict mismatch, 200->200, stub_path "", owned_by []. Representative api-multi-repository-isolation#task#11, affected_count 2. detail:
  $.repositories[0].repositoryUri: host_not_own (expected 'public.ecr.aws/a6g2m9v2/sim2real-probe-ecr-public-frontend-repo-27ed4f43', got 'public.ecr.aws/n7v9k4n5/sim2real-probe-ecr-public-frontend-repo-27ed4f43')
  $.repositories[1].repositoryUri: host_not_own (expected 'public.ecr.aws/a6g2m9v2/sim2real-probe-ecr-public-backend-repo-27ed4f43', got 'public.ecr.aws/n7v9k4n5/sim2real-probe-ecr-public-backend-repo-27ed4f43')

Cause 4 — divergence_key "service=ecr-public|DescribeRepositories|status=200->200|keys=$.repositories[0].repositoryUri", verdict mismatch, 200->200, stub_path "", owned_by []. Representative api-multi-repository-isolation#task#14, affected_count 5. detail:
  $.repositories[0].repositoryUri: host_not_own (expected 'public.ecr.aws/a6g2m9v2/sim2real-probe-ecr-public-backend-repo-27ed4f43', got 'public.ecr.aws/n7v9k4n5/sim2real-probe-ecr-public-backend-repo-27ed4f43')

Cause 5 — divergence_key "service=ecr-public|DescribeRegistries|status=200->200|keys=$.registries[0].registryUri", verdict mismatch, 200->200, stub_path "", owned_by []. Representative api-registry-level-operations-and-authorization#task#3, affected_count 2. detail:
  $.registries[0].registryUri: host_not_own (expected '<shaped-not-asserted>', got 'public.ecr.aws/n7v9k4n5')
This cluster asserts NO literal for the member, so the only check that can have failed is the host-ownership one: the emulator announced an authority it does not serve.

Expected (AWS/emulator contract): every Url-valued ecr-public response member — Registry$registryUri (@required) and Repository$repositoryUri — names an authority this emulator answers on, shaped as an ECR Public universal prefix (leading labels public.ecr., non-empty domain, no account id, no dkr label, no region label), followed by the registry's primary alias and, for a repository, the repositoryName.
Actual (emulator): the constant authority 'public.ecr.aws' from services/service-com-amazonaws-ecrpublic-spencerfrontendservice/src/state.rs (GALLERY_HOST) via src/state/registry_address.rs (GALLERY_HOST_LABELS + AWS_GALLERY_ZONE, published_gallery_authority) — the real AWS gallery, which this process does not serve; registry_address.rs's own module doc records the decision that "no host:port of this process is a push or pull target either".
Not requirements: the alias literal ('a6g2m9v2' recorded vs 'n7v9k4n5' minted by state.rs default_registry_alias from the owning account id) is an account-specific value a live run produces, and the repository names and the emulator's own port in these recordings are per-run values. The requirement is that the announced authority be one the emulator serves.

## Steps to Reproduce
1. Clone this checkout, build and boot the emulator, then replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus). 32 of 180 steps mismatch; 7 belong to the already-owned UploadLayerPart issue and the other 25 are the five clusters below.
2. Cause 1 — replay fixture api-image-layer-upload-and-push-workflow, step setup#1: CreateRepository(repositoryName=<name>) and read $.repository.repositoryUri. Expected: an authority this emulator answers on, ECR-Public-shaped (public.ecr.<served domain>, no port-bearing bare listener address, no account id, no dkr/region label), then /<primary alias>/<name>. Observed: 'public.ecr.aws/<alias>/<name>' — the real AWS gallery host, which this emulator does not serve.
3. Cause 5 — replay fixture api-registry-level-operations-and-authorization, step task#3: DescribeRegistries() and read $.registries[0].registryUri. Observed 'public.ecr.aws/<alias>'. Confirm it names the same authority as repositoryUri and that registryUri + "/" + repositoryName == repositoryUri still holds after the fix.
4. Cause 3 — replay fixture api-multi-repository-isolation, step task#11: create two repositories, DescribeRepositories() and check EVERY element of the page, not just the first: $.repositories[0].repositoryUri and $.repositories[1].repositoryUri must both carry the served authority.
5. Cause 4 — replay fixture api-multi-repository-isolation, step task#14 and fixture ecr-public-describe-repositories-max-results-pagination, steps task#3 and task#4: a single-repository describe and a maxResults/nextToken-paged describe must carry the same authority, so the value does not depend on page size or on resuming a page.
6. Cause 2 — replay fixture api-image-layer-upload-and-push-workflow, step teardown#17: DeleteRepository(force) and read $.repository.repositoryUri; the echoed URI must match what CreateRepository reported for the same repository.
7. Reachability check (what host_not_own is about): take the repositoryUri CreateRepository returns and resolve/connect to its authority. It must be an address this emulator answers on, so a client that composes a container reference from the URI the API handed it stays inside the emulator instead of being aimed at the real public ECR gallery.
8. Regression guard: the alias segment must stay the registry's own primary alias from DescribeRegistries (do not substitute a recorded account's alias), the ecr-public ARNs must stay region-less (arn:aws:ecr-public::<acct>:repository/<name>), and the authority must keep the public.ecr. labels so the BEHAVIORAL issue 20261205T234024Z-ecr-public-registryuri-and-repositoryuri-are-built-from.md does not regress to a bare host:port.
9. Re-replay the step named in Issue-Trace/Issue-Step and each step in Issue-Trace-Ids (api-image-layer-upload-and-push-workflow#teardown#17, api-multi-repository-isolation#task#11, api-multi-repository-isolation#task#14, api-registry-level-operations-and-authorization#task#3) and confirm all 25 previously mismatched steps of these five clusters pass.
