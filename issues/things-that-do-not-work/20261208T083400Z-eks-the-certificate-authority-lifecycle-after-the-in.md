Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: eks.delete-certificate-authority-in-use-blocked
Issue-Shape-Id: com.amazonaws.eks#AWSWesleyFrontend
Issue-Key: eks.delete-certificate-authority-in-use-blocked|_poll_until#19|AssertionError|raise AssertionError(f"condition not met within {timeout_s}s; last observed={last!r}")
Issue-Commit: 851581396ef5d28ec0f67c5f1f0b157af7d7a689

# eks: the certificate-authority lifecycle after the IN_USE refusal is unreachable — a client spends its whole budget getting an ACTIVE cluster, and the successor CertificateAuthorityUpdate is never observed going terminal

> _Note: this issue was identified against the code base at commit `851581396ef5d28ec0f67c5f1f0b157af7d7a689`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCertificateAuthority

## Description
ONE net-new root cause in the eks emulator (crate services/service-com-amazonaws-eks-awswesleyfrontend), surfaced by the one failing eks check the suite report marks neither "ALREADY FILED" nor "OWNED by".

Cause 1 of 1 — the certificate-authority lifecycle on an ACTIVE cluster cannot be driven to completion by a polling client: the prefix of the flow (create a cluster, wait for ACTIVE, append a successor CA) consumes the client's entire wall-clock budget, so the CertificateAuthorityUpdate returned by CreateCertificateAuthority is never observed reaching a terminal status and the successor's DeleteCertificateAuthority is never reached.

This is the same FAMILY as cause 2 of the open issue 20261205T033635Z-eks-5-net-new-root-causes-no-multi.md (asynchronous Update / certificate-authority settlement) and as cause 3 of 20261029T175608Z-eks-3-net-new-root-causes-startinsightsrefresh-response.md. Neither of those issues carries this check in its Issue-Trace-Ids / Issue-Key list, so this check is net-new work; it is filed here because an open issue that looks similar does not cover it.

AWS:      Smithy (com.amazonaws.eks#AWSWesleyFrontend): CreateCertificateAuthority (POST /clusters/{clusterName}/certificate-authorities, 200) returns {update: Update, certificateAuthority: CertificateAuthoritySummary}; a freshly appended CA starts signingStatus NOT_USED (CertificateAuthoritySummary$signingStatus = IN_USE|ACTIVATING|NOT_USED, $distributionStatus = IN_PROGRESS|COMPLETE|FAILED|DELETING). The returned Update (updateType CertificateAuthorityUpdate) walks on its own to a terminal UpdateStatus (InProgress|Failed|Cancelled|Successful) and is readable through DescribeUpdate (GET /clusters/{name}/updates/{updateId}, 200) with no further prompting. Once that update is terminal, DeleteCertificateAuthority (DELETE /clusters/{clusterName}/certificate-authorities/{certificateAuthorityId}, 200) on a NOT_USED CA is ACCEPTED and returns its own Update, which also goes terminal; afterwards the id leaves ListCertificateAuthorities and DescribeCertificateAuthority answers ResourceNotFoundException (httpError 404). DeleteCertificateAuthority on the cluster's current signer is refused with ResourceInUseException (httpError 409). AWS's clusters and CA updates are slow in absolute terms, which is why a client polls — but each stage does settle, and a client that polls DescribeUpdate/DescribeCluster from the moment the write is accepted sees a terminal value without the preceding stages eating its whole session.

Emulator: the control-plane refusal half of this flow is CORRECT and is not the complaint — the check observes exactly one IN_USE CA on a fresh cluster, DeleteCertificateAuthority on it refused with code ResourceInUseException and the message "Cannot delete the active certificate authority. Activate a different CA first." (all fixed text, no variable parts), the blocked CA still listed and still IN_USE, and CreateCertificateAuthority returning a successor with signingStatus NOT_USED. The check then dies at its first DescribeUpdate poll for the successor's CertificateAuthorityUpdate: "AssertionError: condition not met within 0.0s; last observed=None". The 0.0s is derived, not configured — the check computes its poll deadline as max(0.0, min(1800.0, ctx.time_left() - 60.0)), so the deadline collapsing to 0.0 means under 60 s of the client's budget remained when the flow reached that point, and the loop body never probed once (last observed=None). Everything the check does before that point is six control-plane calls plus two waits: the CreateCluster retry loop that absorbs InvalidParameterException for up to 60 s at 2 s intervals, and the DescribeCluster poll for ACTIVE at 20 s intervals. Hypothesis (the replay reports the exhausted budget, not which call held it): the emulator either keeps refusing CreateCluster with InvalidParameterException for tens of seconds after the IAM role exists, or serves the new cluster in CREATING for at least one 20 s poll interval, so the cluster-activation prefix alone burns the session and no CertificateAuthorityUpdate settlement is ever reachable. The second half of the flow — a NOT_USED successor CA being deletable, its delete Update going Successful, the id leaving ListCertificateAuthorities, and DescribeCertificateAuthority then answering ResourceNotFoundException — is therefore entirely unverified against the emulator.

Why:      a client rotating an EKS signing CA uses these APIs exactly one way: append a successor, wait on the returned update id, activate, then delete the retired CA. Against the emulator that client never gets past the wait — CA rotation is undrivable, and the only thing it can observe is the refusal that blocks the one thing it must not do. The same prefix (CreateCluster, then poll to ACTIVE) gates every other EKS flow, so a cluster that does not settle promptly for a polling client makes the whole control plane unusable inside one client session.

Fix:      the owed-transition/settlement machinery of the eks crate's cluster and certificate-authority slices in its state — when a created cluster leaves CREATING for ACTIVE, when CreateCluster stops answering InvalidParameterException for a just-created role, and when a CertificateAuthorityUpdate (and the Update returned by DeleteCertificateAuthority) reaches a terminal UpdateStatus together with the CA's signingStatus/distributionStatus move and its removal from ListCertificateAuthorities — so each stage is terminal on a prompt poll instead of consuming a client's whole budget.

Traces:   eks.delete-certificate-authority-in-use-blocked.

## Evidence
Suite simparity-behavioral-aws-v1: 324/365 passed; eks 288/319 with 31 failures, of which this is the only one the report marks neither "ALREADY FILED" nor "OWNED by".

[mismatch] eks.delete-certificate-authority-in-use-blocked
  File "check_eks_delete_certificate_authority_in_use_blocked.py", line 52, in run
    _poll_until(
  File "check_eks_delete_certificate_authority_in_use_blocked.py", line 149, in _poll_until
    raise AssertionError(f"condition not met within {timeout_s}s; last observed={last!r}")
  AssertionError: condition not met within 0.0s; last observed=None

Line 52 is the FIRST poll after CreateCertificateAuthority:
  _poll_until(lambda: eks.describe_update(name=cluster_name, updateId=successor_update_id)["update"],
              lambda u: u["status"] in ("Successful", "Failed"),
              timeout_s=_ca_update_deadline(ctx), interval_s=2)
with _ca_update_deadline(ctx) = max(0.0, min(1800.0, ctx.time_left() - 60.0)). timeout_s == 0.0 therefore means ctx.time_left() <= 60.0 at that moment, and last observed=None means the loop never issued a single DescribeUpdate — the client's budget was already gone before the CA update could be polled. The check's own intent is a 1800 s wait, i.e. it is not impatient.

Expected (AWS): DescribeUpdate on the successor's CertificateAuthorityUpdate reaches Successful; DeleteCertificateAuthority on that NOT_USED successor is accepted (200) and its Update reaches Successful; the successor id disappears from ListCertificateAuthorities; DescribeCertificateAuthority for it then fails with ResourceNotFoundException (404).
Actual (emulator): none of those four facts is ever reached. What IS observed, and matches AWS: ListCertificateAuthorities on a fresh cluster shows exactly one CA with signingStatus IN_USE; DeleteCertificateAuthority on it returns ResourceInUseException with message "Cannot delete the active certificate authority. Activate a different CA first."; that CA remains listed with signingStatus IN_USE; CreateCertificateAuthority returns a successor with signingStatus NOT_USED.
The divergence is thus confined to settlement/latency: the cluster-activation prefix (CreateCluster + poll to ACTIVE, 20 s probe interval, with an InvalidParameterException retry loop of up to 60 s) consumes the whole session, and no CertificateAuthorityUpdate is ever seen going terminal.

## Steps to Reproduce
Boot the emulator and point a boto3 eks client (plus iam/ec2 for the fixtures) at it.
1. iam.create_role with the eks.amazonaws.com trust policy and attach AmazonEKSClusterPolicy.
2. eks.create_cluster(name=<new>, roleArn=<that role>, resourcesVpcConfig={'subnetIds': [>=2 AZ-distinct subnets]}) — retrying only InvalidParameterException — then poll eks.describe_cluster(name=...) until status == 'ACTIVE'. Time how long steps 1-2 take: the cluster must reach ACTIVE promptly enough that a client still has its session left (AWS is slow but the emulator should not spend a client's whole budget here, and it should stop answering InvalidParameterException for a role that already exists).
3. eks.list_certificate_authorities(clusterName=...) -> exactly one CA with signingStatus 'IN_USE'.
4. eks.delete_certificate_authority(clusterName=..., certificateAuthorityId=<that IN_USE id>) -> expect 409 ResourceInUseException, message "Cannot delete the active certificate authority. Activate a different CA first.", and the CA still listed as IN_USE (this part already passes).
5. eks.create_certificate_authority(clusterName=...) -> a successor with signingStatus 'NOT_USED' and an update id; poll eks.describe_update(name=<cluster>, updateId=<that id>) until status in ('Successful','Failed') -> must reach 'Successful'.
6. eks.delete_certificate_authority(clusterName=..., certificateAuthorityId=<successor id>) -> 200 with an Update; poll describe_update until 'Successful'; then list_certificate_authorities must no longer contain the successor id and eks.describe_certificate_authority for it must raise ResourceNotFoundException (404).
Replay eks.delete-certificate-authority-in-use-blocked to confirm.
