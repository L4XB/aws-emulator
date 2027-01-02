Issue-Source: trace-sweep-divergence
Issue-Trace: iam-catalog-get-policy
Issue-Step: task#19
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iam-catalog-get-policy iam-catalog-get-policy-version
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam|GetPolicy|2xx->2xx|$.GetPolicyResponse.GetPolicyResult.Policy.CreateDate
Issue-Key: iam|GetPolicy|2xx->2xx|$.GetPolicyResponse.GetPolicyResult.Policy.DefaultVersionId
Issue-Key: iam|GetPolicy|2xx->2xx|$.GetPolicyResponse.GetPolicyResult.Policy.Description
Issue-Key: iam|GetPolicy|2xx->2xx|$.GetPolicyResponse.GetPolicyResult.Policy.PolicyId
Issue-Key: iam|GetPolicy|2xx->2xx|$.GetPolicyResponse.GetPolicyResult.Policy.UpdateDate
Issue-Key: iam|GetPolicyVersion|2xx->2xx|$.GetPolicyVersionResponse.GetPolicyVersionResult.PolicyVersion.Document
Issue-Key: iam|GetPolicyVersion|2xx->2xx|$.GetPolicyVersionResponse.GetPolicyVersionResult.PolicyVersion.CreateDate
Issue-Key: iam|GetPolicyVersion|2xx->4xx|$.GetPolicyVersionResponse
Issue-Key: iam|GetPolicyVersion|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 0292265cc2e9294f6c5beac027099d5c90ca8aa7

# iam: AWS managed policy catalog reads diverge — metadata, documents and NoSuchEntity

> _Note: this issue was identified against the code base at commit `0292265cc2e9294f6c5beac027099d5c90ca8aa7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPolicyVersion

## Description
The emulator's AWS-managed-policy catalog (arn:aws:iam::aws:policy/...) is not the catalog AWS serves: its per-policy metadata is synthesized rather than the AWS-side facts, its version documents are wrong or absent, and most version reads are refused outright. Four distinct causes, all on the catalog read paths.

Cause 1 of 4: GetPolicy on an AWS managed policy returns synthesized metadata instead of the catalog entry.
AWS: Smithy: GetPolicy -> Policy { PolicyId (idType, pattern ^[\w]+$, length 16..128), DefaultVersionId (pattern ^v[1-9][0-9]*(\.[A-Za-z0-9-]*)?$), Description (policyDescriptionType, 0..1000 — the model notes it 'is included in the response to the GetPolicy operation'), CreateDate, UpdateDate }. For an AWS managed policy these are fixed AWS-side facts, identical in every account: the ANPA-class PolicyId AWS assigned to that policy, AWS's published Description, the DefaultVersionId of the policy's current default version, the date AWS created the policy and the (later, distinct) date of its most recent version. The recorded read of the X-Ray daemon write-access managed policy expects PolicyId 'ANPAIOE47HSUE5AVBNEDM', DefaultVersionId 'v2', Description "Allow the AWS X-Ray Daemon to relay raw trace segments data to the service's API and retrieve sampling data (rules, targets, etc.) to be used by the X-Ray SDK.", CreateDate 2018-08-28T23:00:33Z and UpdateDate 2024-02-13T21:58:30Z.
Emulator: status 200, but Policy.Description is absent altogether, DefaultVersionId is 'v1' regardless of how many versions the policy really has, PolicyId is a locally minted id ('ANPA9QZTKWVMLH3YPRJ7B' in the replay) rather than the id AWS assigned, and CreateDate and UpdateDate are the same instant ('2018-08-28T23:00:09Z' for both) instead of creation vs. last-version dates.
Why: a client that reads a managed policy to learn which version is default, then calls GetPolicyVersion with that DefaultVersionId, fetches the wrong document; console/IaC tooling that displays or diffs the AWS description sees an empty one, and anything keyed on the policy's stable ANPA id cannot correlate it with the real policy.
Fix: the managed-policy catalog seed data plus the GetPolicy handler — serve the catalog entry's recorded metadata instead of synthesizing a CreatePolicy-shaped record at read time.

Cause 2 of 4: GetPolicyVersion returns a PolicyVersion.Document that is not the managed policy's document.
AWS: Smithy: GetPolicyVersion -> PolicyVersion.Document (policyDocumentType, 1..131072); the model states the document 'is returned in the response to the GetPolicyVersion ... operation' and is 'URL-encoded compliant with RFC 3986'. For an AWS managed policy the document is the exact statement set AWS publishes for that version (e.g. the ReadOnlyAccess-style Sid/Action lists the recording expects, URL-encoded).
Emulator: status 200, but PolicyVersion.Document at the requested version carries different content from the published document. 30 catalog steps in this cluster.
Why: policy-analysis and least-privilege tooling (simulators, policy linters, permission diffing) reads managed-policy documents to decide what a principal can do; a substituted document makes every such verdict wrong while still looking successful.
Fix: the managed-policy catalog seed data consumed by the GetPolicyVersion handler — the per-version document must come from the catalog verbatim.

Cause 3 of 4: GetPolicyVersion omits PolicyVersion.Document (and CreateDate) entirely for catalog policies.
AWS: as Cause 2 — Document is part of the GetPolicyVersion response, and PolicyVersion.CreateDate is the date AWS created that version.
Emulator: status 200 with PolicyVersion present but Document missing (got None) and CreateDate diverging; the response is a version stub with no policy body. 18 catalog steps in this cluster.
Why: a client decoding the returned document (URL-decode then JSON-parse) gets nothing to decode and fails on a 200 response, which is harder to handle than an error.
Fix: same component as Cause 2 — the catalog lookup behind GetPolicyVersion, which currently yields a version record with no document for these policies.

Cause 4 of 4: GetPolicyVersion answers 404 NoSuchEntity for versions AWS serves 200.
AWS: Smithy: GetPolicyVersion errors are InvalidInputException (400/InvalidInput), NoSuchEntityException (404/NoSuchEntity) and ServiceFailureException (500); NoSuchEntity is correct only when the policy or the named version does not exist. The recorded reads name real versions of real AWS managed policies (e.g. VersionId 'v15', IsDefaultVersion true) and AWS answers 200 with the version's Document.
Emulator: status 404 (the NoSuchEntityException mapping) with no GetPolicyVersionResponse body at all, for versions of managed policies that exist. 75 catalog steps in this cluster.
Why: any client that enumerates a managed policy's versions and then reads them — or that reads the default version reported by GetPolicy — gets a hard not-found for a policy the same emulator lists, so the read path is unusable rather than merely inaccurate.
Fix: the managed-policy catalog's version table and the GetPolicyVersion handler's lookup — only versions genuinely absent from the catalog may take the NoSuchEntity arm.

Traces: iam-catalog-get-policy#task#19 (Cause 1); iam-catalog-get-policy-version#task#3 (Cause 2, 30 steps); iam-catalog-get-policy-version#task#5 (Cause 3, 18 steps); iam-catalog-get-policy-version#task#8 (Cause 4, 75 steps).

## Evidence
Cause 1 — fixture iam-catalog-get-policy step task#19, GetPolicy, expected 200 / actual 200:
  $.GetPolicyResponse.GetPolicyResult.Policy.UpdateDate: expected '2024-02-13T21:58:30Z', got '2018-08-28T23:00:09Z'
  $.GetPolicyResponse.GetPolicyResult.Policy.DefaultVersionId: expected 'v2', got 'v1'
  $.GetPolicyResponse.GetPolicyResult.Policy.PolicyId: expected 'ANPAIOE47HSUE5AVBNEDM', got 'ANPA9QZTKWVMLH3YPRJ7B'
  $.GetPolicyResponse.GetPolicyResult.Policy.Description: expected "Allow the AWS X-Ray Daemon to relay raw trace segments data to the service's API and retrieve sampling data (rules, targets, etc.) to be used by the X-Ray SDK.", got None
  $.GetPolicyResponse.GetPolicyResult.Policy.CreateDate: expected '2018-08-28T23:00:33Z', got '2018-08-28T23:00:09Z'

Cause 2 — fixture iam-catalog-get-policy-version step task#3, GetPolicyVersion, expected 200 / actual 200, 30 affected steps:
  $.GetPolicyVersionResponse.GetPolicyVersionResult.PolicyVersion.Document: value_mismatch (expected the URL-encoded managed-policy document beginning %7B%22Version%22%3A%222012-10-17%22%2C%22Statement%22%3A%5B%7B%22Sid%22%3A%22ReadOnlyActionsGroup1%22...)

Cause 3 — fixture iam-catalog-get-policy-version step task#5, GetPolicyVersion, expected 200 / actual 200, 18 affected steps:
  $.GetPolicyVersionResponse.GetPolicyVersionResult.PolicyVersion.Document: missing (expected the URL-encoded CloudWatchReadOnlyAccess-style document, got None); CreateDate also diverges

Cause 4 — fixture iam-catalog-get-policy-version step task#8, GetPolicyVersion, expected 200 / actual 404, 75 affected steps:
  status: expected 200, got 404
  $.GetPolicyVersionResponse: missing (expected PolicyVersion VersionId 'v15', IsDefaultVersion 'true', Document '%7B%0A%09%22Version%22%3A%20%222012-10-17%22...')

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Cause 1: replay fixture iam-catalog-get-policy, step task#19 — GetPolicy on the AWS managed X-Ray daemon write-access policy; compare Policy.PolicyId/DefaultVersionId/Description/CreateDate/UpdateDate with the recorded response.
3. Causes 2-4: replay fixture iam-catalog-get-policy-version, steps task#3, task#5 and task#8 — GetPolicyVersion on AWS managed policies; task#3 returns a different Document, task#5 returns no Document, task#8 returns 404 NoSuchEntity where AWS returns 200 with version v15.
