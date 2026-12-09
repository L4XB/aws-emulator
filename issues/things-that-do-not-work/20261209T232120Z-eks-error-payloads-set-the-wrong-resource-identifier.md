Issue-Source: trace-sweep-divergence
Issue-Trace: cluster-trust-bundle-rotation-and-kro-capability-lifecycle
Issue-Step: task#27
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cluster-trust-bundle-rotation-and-kro-capability-lifecycle eks-access-entry-standard-lifecycle-with-namespace-policy eks-fargate-profile-create-describe-delete-on-private-cluster eks-pod-identity-association-and-fargate-listing-on-private-cluster eks-pod-identity-association-lifecycle-and-cluster-update-listing
Issue-Shape-Id: com.amazonaws.eks#AWSWesleyFrontend
Issue-Key: eks|DeleteCertificateAuthority|4xx->4xx|$.clusterName
Issue-Key: eks|CreateAccessEntry|4xx->4xx|$.clusterName
Issue-Key: eks|AssociateAccessPolicy|4xx->4xx|$.clusterName
Issue-Key: eks|AssociateAccessPolicy|4xx->4xx|$.message
Issue-Key: eks|CreateFargateProfile|4xx->4xx|$.clusterName
Issue-Key: eks|DescribePodIdentityAssociation|4xx->4xx|$.clusterName
Issue-Key: eks|UpdatePodIdentityAssociation|4xx->4xx|$.clusterName
Issue-Commit: 8bf90e30284cf2f2af99bb5a6c0f3d47d94403c7

# eks error payloads set the wrong resource-identifier members (clusterName) and one wrong message across five operations

> _Note: this issue was identified against the code base at commit `8bf90e30284cf2f2af99bb5a6c0f3d47d94403c7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteCertificateAuthority

## Description
Six net-new wire divergences in which the emulator's modeled EKS error bodies populate the optional resource-identifier member clusterName differently from AWS — set where AWS leaves it absent (four cases) and absent where AWS sets it (two cases) — plus one wrongly worded validation message. The HTTP status and error code match in all six; only the error payload diverges. None is marked owned by an open issue.

AWS background for all six: Smithy — ResourceInUseException (409), ResourceNotFoundException (404), InvalidRequestException (400) and ResourceLimitExceededException (400) each declare clusterName ('The Amazon EKS cluster associated with the exception'), alongside nodegroupName / fargateProfileName / addonName / subscriptionId and message. These members are optional and AWS sets them only on the paths where it does; whether each is serialized is part of the wire contract, and the recorded responses are the authority for which paths set clusterName.

Cause 1 of 6: DeleteCertificateAuthority's 409 ResourceInUseException sets clusterName, which AWS leaves absent.
AWS: recorded behavior — the 409 refusal of deleting a certificate authority that is still in use carries message only; clusterName is not serialized.
Emulator: the 409 body additionally carries clusterName set to the cluster from the request.
Why: a client that keys on the presence of clusterName to decide the error is cluster-scoped (rather than CA-scoped) mis-attributes the conflict, and strict response-shape comparisons fail.
Fix: the ResourceInUseException construction in the DeleteCertificateAuthority handler in the eks service crate (services/service-com-amazonaws-eks-awswesleyfrontend/src/ops/delete_certificate_authority.rs).
Traces: cluster-trust-bundle-rotation-and-kro-capability-lifecycle#task#27.

Cause 2 of 6: CreateAccessEntry's 409 ResourceInUseException sets clusterName, which AWS leaves absent.
AWS: recorded behavior — creating an access entry for a principal that already has one is refused 409 ResourceInUseException with message only, no clusterName.
Emulator: clusterName is set to the cluster from the request.
Why: same as Cause 1 — the error payload is over-populated, so shape assertions and presence-based branching diverge.
Fix: the duplicate-entry refusal in the CreateAccessEntry handler in the eks service crate (services/service-com-amazonaws-eks-awswesleyfrontend/src/ops/create_access_entry.rs).
Traces: eks-access-entry-standard-lifecycle-with-namespace-policy#task#11.

Cause 3 of 6: AssociateAccessPolicy's 400 refusal of a namespace-scoped policy with no namespaces sets clusterName and uses the wrong message.
AWS: recorded behavior — associating an access policy with accessScope.type 'namespace' and no namespaces is refused 400 with the message 'At least 1 namespace must be provided if the type is set as namespace' and no clusterName member. The whole sentence is fixed text; it has no variable part.
Emulator: 400 with clusterName set and the message 'accessScope.namespaces is required for the namespace access scope.' — framework-style wording naming the member path rather than EKS's sentence.
Why: operators and clients match this class of refusal on its message (logs, alerting, test assertions); the emulator's sentence differs in every word, so message-based handling and documentation examples both break.
Fix: the accessScope validation and its error rendering in the AssociateAccessPolicy handler in the eks service crate (services/service-com-amazonaws-eks-awswesleyfrontend/src/ops/associate_access_policy.rs) — emit EKS's sentence and omit clusterName.
Traces: eks-access-entry-standard-lifecycle-with-namespace-policy#task#17.

Cause 4 of 6: CreateFargateProfile's 409 ResourceInUseException sets clusterName, which AWS leaves absent.
AWS: recorded behavior — the 409 refusal (a Fargate profile of that name already exists / the cluster has a conflicting operation in flight) carries message only.
Emulator: clusterName is set to the cluster from the request.
Why: as Cause 1; additionally, for Fargate the discriminating member AWS would use is fargateProfileName, so the emulator's payload points at the wrong resource dimension.
Fix: the conflict refusal in the CreateFargateProfile handler in the eks service crate (services/service-com-amazonaws-eks-awswesleyfrontend/src/ops/create_fargate_profile.rs).
Traces: eks-fargate-profile-create-describe-delete-on-private-cluster#task#12.

Cause 5 of 6: DescribePodIdentityAssociation's 404 ResourceNotFoundException omits clusterName, which AWS sets.
AWS: recorded behavior — describing a pod-identity association that does not exist is refused 404 ResourceNotFoundException whose body sets clusterName to the cluster from the request, alongside the message.
Emulator: the 404 body has no clusterName member.
Why: the reverse of Causes 1-4 — a client that reports or routes on the cluster named in the error has nothing to read, so the failure cannot be attributed to a cluster without re-deriving it from the request.
Fix: the ResourceNotFoundException construction in the DescribePodIdentityAssociation handler in the eks service crate (services/service-com-amazonaws-eks-awswesleyfrontend/src/ops/describe_pod_identity_association.rs) — populate clusterName from the request.
Traces: eks-pod-identity-association-and-fargate-listing-on-private-cluster#task#19.

Cause 6 of 6: UpdatePodIdentityAssociation's 404 ResourceNotFoundException omits clusterName, which AWS sets.
AWS: recorded behavior — updating a non-existent pod-identity association is refused 404 ResourceNotFoundException with clusterName set to the cluster from the request.
Emulator: clusterName is absent from the 404 body.
Why: as Cause 5.
Fix: the ResourceNotFoundException construction in the UpdatePodIdentityAssociation handler in the eks service crate (services/service-com-amazonaws-eks-awswesleyfrontend/src/ops/update_pod_identity_association.rs).
Traces: eks-pod-identity-association-lifecycle-and-cluster-update-listing#task#22.

## Evidence
Cause 1 — cluster-trust-bundle-rotation-and-kro-capability-lifecycle#task#27 DeleteCertificateAuthority (409/409): $.clusterName type_mismatch — expected None, got the cluster name from the request.
Cause 2 — eks-access-entry-standard-lifecycle-with-namespace-policy#task#11 CreateAccessEntry (409/409): $.clusterName type_mismatch — expected None, got the cluster name.
Cause 3 — eks-access-entry-standard-lifecycle-with-namespace-policy#task#17 AssociateAccessPolicy (400/400): $.clusterName type_mismatch (expected None, got the cluster name); $.message value_mismatch — expected 'At least 1 namespace must be provided if the type is set as namespace', got 'accessScope.namespaces is required for the namespace access scope.'.
Cause 4 — eks-fargate-profile-create-describe-delete-on-private-cluster#task#12 CreateFargateProfile (409/409): $.clusterName type_mismatch — expected None, got the cluster name.
Cause 5 — eks-pod-identity-association-and-fargate-listing-on-private-cluster#task#19 DescribePodIdentityAssociation (404/404): $.clusterName missing — expected the cluster name from the request, got None.
Cause 6 — eks-pod-identity-association-lifecycle-and-cluster-update-listing#task#22 UpdatePodIdentityAssociation (404/404): $.clusterName missing — expected the cluster name from the request, got None.

## Steps to Reproduce
1. Replay cluster-trust-bundle-rotation-and-kro-capability-lifecycle#task#27, eks-access-entry-standard-lifecycle-with-namespace-policy#task#11 and #task#17, eks-fargate-profile-create-describe-delete-on-private-cluster#task#12, eks-pod-identity-association-and-fargate-listing-on-private-cluster#task#19, eks-pod-identity-association-lifecycle-and-cluster-update-listing#task#22.
2. Cause 1: on a cluster whose certificate authority is still the signer, eks.delete_certificate_authority(...) — expect 409 ResourceInUseException whose body has NO clusterName member.
3. Cause 2: eks.create_access_entry(clusterName=<c>, principalArn=<p>) twice — the second call must be 409 ResourceInUseException with no clusterName member.
4. Cause 3: eks.associate_access_policy(clusterName=<c>, principalArn=<p>, policyArn=<namespace-scoped policy>, accessScope={'type': 'namespace'}) — expect 400 with message exactly 'At least 1 namespace must be provided if the type is set as namespace' and no clusterName member.
5. Cause 4: eks.create_fargate_profile(...) twice with the same profile name — the second call must be 409 ResourceInUseException with no clusterName member.
6. Causes 5 and 6: eks.describe_pod_identity_association(clusterName=<c>, associationId=<an id that does not exist>) and eks.update_pod_identity_association(clusterName=<c>, associationId=<same>, roleArn=<role>) — each must be 404 ResourceNotFoundException whose body sets clusterName to <c>.
