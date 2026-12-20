Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: eks.deploy-pod-identity-association-grants-role eks.delete-certificate-authority-in-use-blocked eks.addon-configuration-values-reach-the-in-cluster-workload
Issue-Shape-Id: com.amazonaws.eks#AWSWesleyFrontend
Issue-Key: eks.deploy-pod-identity-association-grants-role|run#26|AssertionError|assert message == expected_message, f"expected {expected_message!r}, got {message!r}"
Issue-Key: eks.delete-certificate-authority-in-use-blocked|_poll_until#19|AssertionError|raise AssertionError(f"condition not met within {timeout_s}s; last observed={last!r}")
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 25208730feb4a9edc212952d5e0098fe67f1a24d

# eks: 3 net-new causes — the sts:AssumeRole trust-policy denial appends the authorization-details console trailer, and the certificate-authority and add-on configurationValues flows reach no verdict inside a client session

> _Note: this issue was identified against the code base at commit `25208730feb4a9edc212952d5e0098fe67f1a24d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssumeRole (+ CreateCertificateAuthority / DescribeUpdate, CreateAddon)

## Description
Three distinct root causes surfaced by the EKS behavioral checks. None of them is marked ALREADY FILED or OWNED by an open issue in the replay report, so none of them is bound to an existing work item; related-looking open issues are named per cause below.

Cause 1 of 3: the AccessDenied served for an sts:AssumeRole refused by the ROLE'S TRUST POLICY carries AWS's authorization-details console trailer, which AWS does not send for that denial class.
AWS: STS AssumeRole (Smithy: AssumeRole models errors ExpiredTokenException, InvalidContextAssertionException, MalformedPolicyDocumentException, PackedPolicyTooLargeException, RegionDisabledException — no AccessDenied; the denial is the service-common authorization refusal, HTTP 403, Error.Code 'AccessDenied'). For a role whose trust policy does not admit the caller, the recorded message is exactly the one sentence, with no trailing pointer: fixed text 'User: ' + '<caller ARN>' + ' is not authorized to perform: sts:AssumeRole on resource: ' + '<role ARN>'. The two variable parts are the signing identity's ARN (as GetCallerIdentity reports it) and the request's RoleArn; everything else is fixed text. Recorded behavior only for the absence of the trailer — the model says nothing about message text.
Emulator: it serves the correct sentence and then appends a second sentence: '. Go to https://<region>.console.aws.amazon.com/iam/home?region=<region>#/authorization-details/<authorization id> for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: <authorization id>'. In the replay the full served message was 'User: arn:aws:iam::000000000000:user/emulator is not authorized to perform: sts:AssumeRole on resource: arn:aws:iam::000000000000:role/sim2real-eks-pod-role-3cc33b6b946c. Go to https://us-west-2.console.aws.amazon.com/iam/home?region=us-west-2#/authorization-details/4syg6hex5x4t2k4dnfh86jsmn for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: 4syg6hex5x4t2k4dnfh86jsmn' where only the first sentence belongs (the ARNs, the region and the authorization id are per-run values, the extra sentence itself is the defect). The code (AccessDenied) and the status are right.
Why: a client that matches or surfaces the denial reason — a CDK/eksctl diagnostic, a test asserting the AWS sentence, or a log scraper keyed on the message — reads a message AWS never sends for a trust-policy denial, and is pointed at a console URL and a GetRequestAuthorizationDetails authorization id that do not exist for this refusal. The trailer belongs to identity-policy denials, not to the resource-side trust-policy refusal of AssumeRole.
Fix: the sts AssumeRole handler's trust-policy denial path (the AccessDenied renderer it shares with the identity-policy denial) must not attach the authorization-details trailer for this denial class. Related open issues describe the same trailer defect reached through other service combinations and do NOT carry this check's replay key: 20261218T080313Z-lambda-sns-sqs-sts-assumerole-trust-policy-denial-appends-the-authorization.md, 20261218T091530Z-lambda-rds-secretsmanager-sts-assumerole-on-a-service-principal-only-trust.md, 20261218T091530Z-iam-lambda-sts-sts-assumerole-on-a-role-that-does-not.md, 20261218T095935Z-redshift-sqs-the-sts-assumerole-accessdenied-message-for.md, 20261126T141645Z-iam-2-net-new-causes-the-accessdenied-authorization.md.
Traces: eks.deploy-pod-identity-association-grants-role.

Cause 2 of 3: the certificate-authority arm of a cluster reaches no verdict — a client session is wholly consumed before the successor-CA CertificateAuthorityUpdate can be observed settling.
AWS: CreateCluster returns a cluster in CREATING that reaches ACTIVE, CreateCertificateAuthority appends a successor CA in signingStatus NOT_USED together with an update whose DescribeUpdate status moves to Successful (or Failed), and DeleteCertificateAuthority on that not-yet-activated successor then succeeds and removes it from ListCertificateAuthorities, after which DescribeCertificateAuthority answers ResourceNotFoundException. Recorded behavior only for the timings; the recording completes all of this within one session.
Emulator: the blocked-delete arm answers correctly (DeleteCertificateAuthority on the IN_USE CA is refused ResourceInUseException with 'Cannot delete the active certificate authority. Activate a different CA first.' and the CA stays listed IN_USE), but by the time the check reaches the successor arm the session budget is gone: the DescribeUpdate poll is entered with a computed timeout of 0.0s and raises 'AssertionError: condition not met within 0.0s; last observed=None' without a single probe. The preceding waits — the cluster's CREATING -> ACTIVE poll above all — consumed the whole session.
Why: every consequence of appending and deleting a successor CA (the update settling, the CA leaving the listing, the deleted CA reading back ResourceNotFoundException) is unobservable to a client that polls within a normal session, so a CA-rotation client can never confirm its rotation and hangs on the poll instead.
Fix: the EKS cluster state machine's activation settlement and the CertificateAuthorityUpdate state machine must converge in bounded, client-observable time. Related open issues describe cluster-activation/asynchronous-settlement symptoms but do not carry this check's replay key: 20261205T033635Z-eks-5-net-new-root-causes-no-multi.md, 20261217T141759Z-eks-4-net-new-causes-maxresults-and-nexttoken.md, 20261029T175608Z-eks-3-net-new-root-causes-startinsightsrefresh-response.md.
Traces: eks.delete-certificate-authority-in-use-blocked.

Cause 3 of 3: the add-on configurationValues -> in-cluster workload flow reaches no verdict at all — the whole check is killed at its 60s process budget.
AWS: CreateAddon/UpdateAddon for metrics-server accept configurationValues, the add-on reaches ACTIVE, and the values reach the in-cluster Deployment kube-system/metrics-server as read back through the cluster's Kubernetes API; DeleteAddon removes it. Recorded behavior only — the recording completes the create/observe/update/delete cycle.
Emulator: the check never produces a response to assert on; the replay reports 'the check timed out: its process outlived its 60s budget and was killed'. No arm of the add-on flow — add-on creation settling, the served Deployment read, the configurationValues propagation — reaches a verdict.
Why: a client that installs an add-on with configuration and then waits for it cannot tell whether its configuration was applied, because neither the add-on nor the workload it manages ever becomes observable within a session.
Fix: the CreateAddon/UpdateAddon/DeleteAddon handlers and the add-on -> served-cluster-data-plane projection must settle in bounded time. Related open issues describing the same flow do not carry this check's replay key: 20261218T031108Z-eks-an-add-on-s-configurationvalues-never-reach.md, 20261218T015133Z-eks-2-net-new-causes-the-add-on.md.
Traces: eks.addon-configuration-values-reach-the-in-cluster-workload.

## Evidence
Cause 1 — check eks.deploy-pod-identity-association-grants-role, assertion at check line 100:
  expected 'User: arn:aws:iam::000000000000:user/emulator is not authorized to perform: sts:AssumeRole on resource: arn:aws:iam::000000000000:role/sim2real-eks-pod-role-3cc33b6b946c'
  got      'User: arn:aws:iam::000000000000:user/emulator is not authorized to perform: sts:AssumeRole on resource: arn:aws:iam::000000000000:role/sim2real-eks-pod-role-3cc33b6b946c. Go to https://us-west-2.console.aws.amazon.com/iam/home?region=us-west-2#/authorization-details/4syg6hex5x4t2k4dnfh86jsmn for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: 4syg6hex5x4t2k4dnfh86jsmn'
  Error.Code 'AccessDenied' and the 403 status match; only the appended second sentence diverges. (ARNs, region and authorization id shown are this run's values; the requirement is the single-sentence template.)

Cause 2 — check eks.delete-certificate-authority-in-use-blocked:
  the IN_USE refusal arm passed (ResourceInUseException, 'Cannot delete the active certificate authority. Activate a different CA first.', CA still listed IN_USE),
  then: File "check_eks_delete_certificate_authority_in_use_blocked.py", line 52, in run -> _poll_until(...) ->
  AssertionError: condition not met within 0.0s; last observed=None
  The poll's timeout is max(0.0, min(1800.0, time_left - 60.0)), so time_left had already fallen to <=60s before the successor-CA update could be probed once.

Cause 3 — check eks.addon-configuration-values-reach-the-in-cluster-workload:
  Error: the check timed out: its process outlived its 60s budget and was killed (expected: add-on reaches ACTIVE and kube-system/metrics-server reflects configurationValues).

## Steps to Reproduce
Cause 1: create an IAM role whose trust policy allows only Service 'pods.eks.amazonaws.com' (condition ArnEquals aws:SourceArn = the cluster ARN), then call sts:AssumeRole on it with the run's own user credentials. Expect 403 AccessDenied with exactly 'User: <caller ARN> is not authorized to perform: sts:AssumeRole on resource: <role ARN>'; observe the appended '. Go to https://<region>.console.aws.amazon.com/iam/home?...#/authorization-details/<id> ... authorization id: <id>' sentence.

Cause 2: create an EKS cluster and wait for ACTIVE, assert DeleteCertificateAuthority on the IN_USE CA is refused, then CreateCertificateAuthority and poll DescribeUpdate for the returned update id until Successful/Failed, then DeleteCertificateAuthority on the successor and poll again. Observe the session budget is already exhausted when the first DescribeUpdate poll is entered.

Cause 3: run the shared-cluster add-on check: CreateAddon('metrics-server') with configurationValues, poll for ACTIVE, then read /apis/apps/v1/namespaces/kube-system/deployments/metrics-server through the cluster's Kubernetes API. Observe the check never completes and is killed at its budget.
