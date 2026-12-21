Issue-Source: trace-sweep-divergence
Issue-Trace: eks-access-entry-standard-lifecycle-with-namespace-policy
Issue-Step: task#13
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: eks-access-entry-standard-lifecycle-with-namespace-policy
Issue-Shape-Id: com.amazonaws.eks#AWSWesleyFrontend
Issue-Key: eks|ListAccessEntries|2xx->2xx|$.accessEntries[*]
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 29362664935adf2aa519680a64fad689be3968a2

# eks: ListAccessEntries omits the cluster's auto-created service-linked-role access entry

> _Note: this issue was identified against the code base at commit `29362664935adf2aa519680a64fad689be3968a2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAccessEntries

## Description
ONE net-new root cause in the eks emulator (crate services/service-com-amazonaws-eks-awswesleyfrontend). This is the only divergence in the simparity-wire-aws-v1 replay whose cluster carries neither a stub_path nor an owned_by owner; the other 15 eks clusters are owned by 20261217T083332Z-eks-maxresults-range-refusals-use-one-generic-sentence.md, 20261209T003343Z-eks-catalog-reads-omit-and-mis-render-published.md, 20261217T083332Z-eks-listaccesspolicies-omits-the-sagemaker-hyperpod-cluster-access.md and 20261217T083332Z-eks-cluster-scoped-writes-skip-tag-count-validation.md. The open behavioral issue 20261217T004949Z-eks-access-entry-refusals-use-the-wrong-error.md also touches access entries, but only their refusal codes/messages and access-scope projection — it does not cover the MEMBERSHIP of the access-entry listing, so this is filed separately.

Cause 1 of 1: the access-entry listing of a cluster is missing the access entry EKS creates for itself, so the listing's membership (and therefore its first element) is wrong.
AWS:      Smithy com.amazonaws.eks ListAccessEntries: GET /clusters/{clusterName}/access-entries, 200, output accessEntries: StringList of principal ARNs (the model constrains neither the membership nor the order of that list). Recorded behavior only for the membership: a cluster's access-entry listing contains, besides every entry a caller created with CreateAccessEntry, the access entry EKS itself provisions for the Amazon EKS service-linked role — principal ARN arn:<partition>:iam::<account>:role/aws-service-role/eks.amazonaws.com/AWSServiceRoleForAmazonEKS (the account is the caller's account and the partition the endpoint's; the rest of that ARN is fixed text). In the recording that entry is the element the listing reports first, ahead of the caller-created principal ARNs.
Emulator: the listing contains only the caller-created entries. ListAccessEntries answers 200 with accessEntries[0] = the role ARN the fixture created its STANDARD entry for (recorded as 'arn:aws:iam::000000000000:role/sim2real-probe-eks-ae-<suffix>'; the generated name and account are per-run values, the point is that it is the caller-created principal), and the service-linked-role entry is absent from the list entirely. Status and shape are otherwise correct, so the divergence is purely the set of principals returned.
Why:      ListAccessEntries is how a client enumerates who may reach a cluster's Kubernetes API. A client that reconciles access entries against a desired set (the standard install/upgrade pattern: list, diff, create the missing, delete the extra) sees EKS's own service-linked-role entry as an entry it did not ask for — against AWS it is simply never there to be deleted, and against the emulator a reconciler that trusts the listing instead believes the cluster has no service-linked-role access at all. Code that indexes the listing positionally, or that asserts the principal count after creating N entries, reads a different principal on the emulator than on AWS.
Fix:      the eks crate's cluster-creation state seeding, which must register the service-linked-role access entry alongside the cluster, and the ListAccessEntries handler that projects stored access entries into accessEntries (including the order in which it emits them). No change to validation or to the error surface.
Traces:   eks-access-entry-standard-lifecycle-with-namespace-policy#task#13 and #task#22 — the two ListAccessEntries steps of the standard access-entry lifecycle fixture.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout: 780 steps, 676 passed, 103 mismatched, score 86.7%, emulator_up=true, bootstrap_signal=false.

Cluster service=eks|ListAccessEntries|status=200->200|keys=$.accessEntries[0] (2 affected steps, no stub_path, no owned_by):
  fixture eks-access-entry-standard-lifecycle-with-namespace-policy, step task#13 (also task#22)
  expected status 200, actual status 200
  $.accessEntries[0]: missing (expected 'arn:aws:iam::000000000000:role/aws-service-role/eks.amazonaws.com/AWSServiceRoleForAmazonEKS', got 'arn:aws:iam::000000000000:role/sim2real-probe-eks-ae-c24cb37b')

Expected: the listing includes arn:<partition>:iam::<account>:role/aws-service-role/eks.amazonaws.com/AWSServiceRoleForAmazonEKS, reported ahead of the caller-created principal ARNs.
Actual: that principal is not in the listing at all; the caller-created access entry is the only, and therefore first, element.
(The concrete role name and the 000000000000 account in the quoted values are per-run fixture values, not requirements; the requirement is the presence of the service-linked-role principal in the listing.)

Smithy consulted: ListAccessEntries input {clusterName @httpLabel @required, associatedPolicyArn, maxResults @range min 1 max 100, nextToken}, output {accessEntries: StringList, nextToken}, http GET /clusters/{clusterName}/access-entries code 200, paginated items=accessEntries; CreateAccessEntry input {clusterName, principalArn @required, kubernetesGroups, tags, username, type}. The model says nothing about which principals a cluster starts with, hence 'recorded behavior only' for the membership rule.

## Steps to Reproduce
Boot the emulator and point a boto3 eks client at it.
1. Create the cluster fixture the lifecycle uses (VPC + two subnets in two AZs, a cluster role) and eks.create_cluster(...) with accessConfig.authenticationMode 'API'; wait for ACTIVE.
2. eks.create_access_entry(clusterName=<cluster>, principalArn=<a role in the account>, type='STANDARD') and associate a namespaced access policy with it, as the fixture does.
3. eks.list_access_entries(clusterName=<cluster>) -> accessEntries must contain arn:<partition>:iam::<account>:role/aws-service-role/eks.amazonaws.com/AWSServiceRoleForAmazonEKS in addition to the principal created in step 2, with the service-linked-role principal reported first. Observed: only the step-2 principal is returned, and it is accessEntries[0].
4. Replay fixture eks-access-entry-standard-lifecycle-with-namespace-policy steps task#13 and task#22 to confirm the fix.
