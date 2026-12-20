Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm__cloudformation__ec2__iam__s3.deploy-ec2-enclave-certificate-iam-role-association-unknown-certificate-rejected
Issue-Key: acm__cloudformation__ec2__iam__s3.deploy-ec2-enclave-certificate-iam-role-association-unknown-certificate-rejected|run#28|AssertionError|assert got == _REJECTED, f"handler reason {got!r}, expected {_REJECTED!r}"
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.acm#CertificateManager com.amazonaws.cloudformation#CloudFormation com.amazonaws.ec2#AmazonEC2 com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.s3#AmazonS3
Issue-Commit: 0467b0c3c30b7089ae1d48ff49d998b15ffe0e4b

# cloudformation: an EC2-refused resource's CREATE_FAILED reason uses the legacy SDK v1 error wrapper and is classified NotFound instead of InvalidRequest (2 causes)

> _Note: this issue was identified against the code base at commit `0467b0c3c30b7089ae1d48ff49d998b15ffe0e4b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociateEnclaveCertificateIamRole

## Description
Two net-new root causes, both on the way CloudFormation renders a resource whose provisioning call EC2 refused. The replay deploys a stack containing an AWS::EC2::EnclaveCertificateIamRoleAssociation whose CertificateArn is a well-formed ACM certificate ARN in the caller's own account and Region that names no certificate; the stack correctly reaches ROLLBACK_COMPLETE and the Binding resource correctly reaches CREATE_FAILED, but the DescribeStackEvents ResourceStatusReason for that row diverges in two independent ways.

Cause 1 of 2: the wrapped service-error suffix inside ResourceStatusReason is rendered in the AWS SDK for Java v1 shape.
AWS: for a resource handler refused by a downstream service, the CREATE_FAILED ResourceStatusReason is 'Resource handler returned message: "<inner>" (RequestToken: <token>, HandlerErrorCode: <code>)', and the <inner> carries the service's own message followed by the AWS SDK for Java v2 suffix. For this refusal the inner message is, with fixed text exactly as written and the bracketed parts taken from the request/response: 'CertificateArnNotFound (Service: Ec2, Status Code: 400, Request ID: <request id>) (SDK Attempt Count: <n>)'. The fixed text is 'CertificateArnNotFound', the literal field names 'Service:', 'Status Code:', 'Request ID:' and 'SDK Attempt Count:', the comma-and-space separators between the first three fields, and the trailing ' (SDK Attempt Count: <n>)' group; the variable parts are the service id (Ec2), the HTTP status of the refusal (400 in the recording), the per-request id and the per-run attempt count. Smithy: services/service-com-amazonaws-ec2-amazonec2 models AssociateEnclaveCertificateIamRole with NO modeled errors, so the error code 'InvalidCertificateArn.NotFound' and status 400 are recorded behavior only.
Emulator: renders 'CertificateArnNotFound (Service: Ec2; Status Code: 400; Error Code: InvalidCertificateArn.NotFound; Request ID: <request id>; Proxy: null)' — semicolon separators instead of commas, two extra fields ('Error Code:' and 'Proxy: null') that AWS does not emit, and no trailing '(SDK Attempt Count: <n>)' group. That is the AWS SDK for Java v1 AmazonServiceException rendering, not the v2 rendering CloudFormation actually wraps.
Why: a client or CI gate that parses the failure reason of a rolled-back stack — the standard way to find out why a deployment failed — reads field names and a separator shape that never appear in real CloudFormation output, so reason-matching assertions and operator tooling keyed on the documented format do not match, and the stray 'Proxy: null'/'Error Code:' fields leak an SDK-internal shape to callers.
Fix: the CloudFormation resource-provisioning error wrapper that formats a downstream service error into ResourceStatusReason — it must emit the v2 field list and separators and must not append Error Code or Proxy.
Traces: acm__cloudformation__ec2__iam__s3.deploy-ec2-enclave-certificate-iam-role-association-unknown-certificate-rejected.

Cause 2 of 2: the HandlerErrorCode for this refusal is misclassified.
AWS: the same ResourceStatusReason ends '(RequestToken: <token>, HandlerErrorCode: InvalidRequest)' — a downstream 400 refusal of the handler's create call is classified InvalidRequest. Recorded behavior only: the Smithy model carries no handler-error-code mapping.
Emulator: classifies it 'NotFound'.
Why: HandlerErrorCode is the machine-readable classification CloudFormation (and Cloud Control, which surfaces the same code as ErrorCode) hands to callers to decide whether a failure is retryable, a caller input problem, or a missing resource; reporting NotFound tells automation the addressed resource vanished rather than that the request itself was invalid, so retry/repair logic branches the wrong way.
Fix: the handler-error-code classification in the same CloudFormation resource-provisioning error path, for a downstream service refusal of a create call.
Traces: acm__cloudformation__ec2__iam__s3.deploy-ec2-enclave-certificate-iam-role-association-unknown-certificate-rejected.

## Evidence
Check acm__cloudformation__ec2__iam__s3.deploy-ec2-enclave-certificate-iam-role-association-unknown-certificate-rejected, [mismatch].
The stack status is correct (ROLLBACK_COMPLETE) and the Binding resource correctly reaches CREATE_FAILED; only the reason diverges.
Assertion (check line 348): `assert got == _REJECTED` where _REJECTED = ('CertificateArnNotFound (Service: Ec2, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)', 'InvalidRequest').
Got: ('CertificateArnNotFound (Service: Ec2; Status Code: 400; Error Code: InvalidCertificateArn.NotFound; Request ID: <id>; Proxy: null)', 'NotFound').
Diff, cause 1 — separator ';' vs ',', extra 'Error Code: InvalidCertificateArn.NotFound' field, extra 'Proxy: null' field, missing trailing ' (SDK Attempt Count: <n>)'.
Diff, cause 2 — HandlerErrorCode 'NotFound' vs 'InvalidRequest'.
The request id and attempt count in the recording are per-run values the check already normalises to <id>/<n>; they are not part of the requirement. The certificate id in the ARN is a per-run uuid, likewise not part of the requirement.
Smithy (services/service-com-amazonaws-ec2-amazonec2/smithy-model/com-amazonaws-ec2-amazonec2.json): AssociateEnclaveCertificateIamRole input {CertificateArn required, RoleArn required, DryRun}, errors [] — no modeled error, so the 400/InvalidCertificateArn.NotFound refusal itself is recorded behavior and is NOT what diverges here.

## Steps to Reproduce
1. Import a self-signed RSA-2048 certificate into ACM and create an IAM role trusted for EC2 enclave certificate access (the positive control in the check).
2. CreateStack with CAPABILITY_NAMED_IAM for a template whose AWS::EC2::EnclaveCertificateIamRoleAssociation names a well-formed but non-existent ACM certificate ARN in the same account and Region: arn:aws:acm:<region>:<account>:certificate/<random uuid>.
3. Wait for the stack to settle — it reaches ROLLBACK_COMPLETE as AWS does.
4. DescribeStackEvents and read the ResourceStatusReason of the Binding resource's CREATE_FAILED row.
5. Observe the inner service message is rendered with ';' separators plus 'Error Code:' and 'Proxy: null' and without '(SDK Attempt Count: <n>)' (cause 1), and that HandlerErrorCode is 'NotFound' instead of 'InvalidRequest' (cause 2).
6. Re-replay acm__cloudformation__ec2__iam__s3.deploy-ec2-enclave-certificate-iam-role-association-unknown-certificate-rejected to confirm.
