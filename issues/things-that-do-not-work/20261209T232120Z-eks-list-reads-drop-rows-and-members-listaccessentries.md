Issue-Source: trace-sweep-divergence
Issue-Trace: eks-access-entry-standard-lifecycle-with-namespace-policy
Issue-Step: task#13
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: eks-access-entry-standard-lifecycle-with-namespace-policy eks-pod-identity-association-and-fargate-listing-on-private-cluster eks-pod-identity-association-lifecycle-and-cluster-update-listing
Issue-Shape-Id: com.amazonaws.eks#AWSWesleyFrontend
Issue-Key: eks|ListAccessEntries|2xx->2xx|$.accessEntries[*]
Issue-Key: eks|ListPodIdentityAssociations|2xx->2xx|$.associations[*].roleArn
Issue-Commit: 8bf90e30284cf2f2af99bb5a6c0f3d47d94403c7

# eks list reads drop rows and members: ListAccessEntries service-linked role, ListPodIdentityAssociations roleArn

> _Note: this issue was identified against the code base at commit `8bf90e30284cf2f2af99bb5a6c0f3d47d94403c7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAccessEntries

## Description
Two net-new wire divergences in EKS list reads: one list is missing a row AWS always returns, the other is missing a member on the rows it does return. Neither is marked owned by an open issue.

Cause 1 of 2: ListAccessEntries omits the EKS service-linked-role access entry that every cluster has.
AWS: Smithy — ListAccessEntries returns accessEntries, a list of principal ARNs. Recorded behavior: a cluster created with an access-entry-capable authentication mode always has an access entry for the EKS service-linked role, and the list's first element is that principal, arn:aws:iam::<account>:role/aws-service-role/eks.amazonaws.com/AWSServiceRoleForAmazonEKS, with customer-created entries following it. The account id is the caller's; the rest of the ARN path is fixed text.
Emulator: the list's first (and in this state only) element is the customer-created role entry — the service-linked-role entry is absent from the list entirely.
Why: the list is the source of truth for who can authenticate to the cluster. A client that enumerates entries to audit access, or that deletes every entry it finds and then asserts the list is down to the cluster's intrinsic entries, sees a different set than AWS returns: element indexing shifts by one, counts are short by one, and an audit concludes EKS itself has no access entry on the cluster.
Fix: cluster creation must seed the EKS service-linked-role access entry into access-entry state, and ListAccessEntries must project it, in the eks service crate (services/service-com-amazonaws-eks-awswesleyfrontend/src/ops/create_cluster.rs and src/ops/list_access_entries.rs).
Traces: eks-access-entry-standard-lifecycle-with-namespace-policy#task#13 (cluster also covers task#22 of the same fixture).

Cause 2 of 2: ListPodIdentityAssociations omits roleArn from each association summary.
AWS: recorded behavior — the 200 ListPodIdentityAssociations response carries associations[].roleArn, the IAM role ARN of each association. (Note the Smithy doc for PodIdentityAssociationSummary states the summary is simplified by removing roleArn; the recorded wire response nonetheless includes it, and the recording is the contract for the wire.)
Emulator: associations[].roleArn is absent from the 200 response.
Why: a client listing pod-identity associations to report or reconcile which IAM role each service account maps to has to issue a DescribePodIdentityAssociation per row, and any assertion or diff taken directly off the list sees no role at all — so a reconciler cannot detect that an association points at the wrong role.
Fix: the PodIdentityAssociationSummary projection in ListPodIdentityAssociations in the eks service crate (services/service-com-amazonaws-eks-awswesleyfrontend/src/ops/list_pod_identity_associations.rs) — populate roleArn from association state.
Traces: eks-pod-identity-association-and-fargate-listing-on-private-cluster#task#13 (cluster also covers eks-pod-identity-association-lifecycle-and-cluster-update-listing#task#13).

## Evidence
Cause 1 — eks-access-entry-standard-lifecycle-with-namespace-policy#task#13 ListAccessEntries (200/200): $.accessEntries[0] — expected 'arn:aws:iam::<account>:role/aws-service-role/eks.amazonaws.com/AWSServiceRoleForAmazonEKS', got the customer-created role ARN 'arn:aws:iam::<account>:role/<probe access-entry role>'; the service-linked-role entry is absent from the list. Cluster also covers task#22.
Cause 2 — eks-pod-identity-association-and-fargate-listing-on-private-cluster#task#13 ListPodIdentityAssociations (200/200): $.associations[0].roleArn missing — expected the association's IAM role ARN, got None. Cluster also covers eks-pod-identity-association-lifecycle-and-cluster-update-listing#task#13.

## Steps to Reproduce
1. Replay eks-access-entry-standard-lifecycle-with-namespace-policy#task#13 (and task#22) and eks-pod-identity-association-and-fargate-listing-on-private-cluster#task#13 (and eks-pod-identity-association-lifecycle-and-cluster-update-listing#task#13).
2. Cause 1: eks.create_cluster(...) with an access-entry-capable authenticationMode, wait ACTIVE, create one access entry, then eks.list_access_entries(clusterName=<c>) — expect the EKS service-linked-role principal 'arn:aws:iam::<account>:role/aws-service-role/eks.amazonaws.com/AWSServiceRoleForAmazonEKS' to be present as the first element, followed by the customer entry.
3. Cause 2: eks.create_pod_identity_association(clusterName=<c>, namespace=<ns>, serviceAccount=<sa>, roleArn=<role>), then eks.list_pod_identity_associations(clusterName=<c>) — expect associations[0].roleArn to equal <role>.
