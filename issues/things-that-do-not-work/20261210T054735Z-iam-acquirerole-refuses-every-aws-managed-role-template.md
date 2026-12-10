Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam.acquire-role-changed-value-keeps-first-rendering
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam|AcquireRole|NoSuchEntity
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 0491ce73ad3c472eebb053042bf7494540dd6b80

# iam AcquireRole refuses every AWS-managed role template with 404 NoSuchEntity — the role-template catalog is empty, so no template role can be acquired, rendered or conflict-checked

> _Note: this issue was identified against the code base at commit `0491ce73ad3c472eebb053042bf7494540dd6b80`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AcquireRole

## Description
One cause.

Cause 1 of 1: IAM's AcquireRole cannot resolve any AWS-managed role template, so the whole template-role flow (first rendering, idempotent re-acquire, changed-value NameConflict refusal, and the first rendering surviving that refusal) is unreachable. Failing check: iam.acquire-role-changed-value-keeps-first-rendering.

AWS: Smithy (service-com-amazonaws-iam-awsidentitymanagementv20100508): operation AcquireRole — input AcquireRoleRequest{TemplateArn (arnType, required, @length 20..2048), TemplateMinorVersion (integer), ReplacementValues (map, @length 0..30)}, output AcquireRoleResponse{Role (required)}. Its documentation: "Creates an IAM role from the specified role template. The new role takes its configuration — including its name, path, trust policy, inline and managed policies, permissions boundary, tags, and maximum session duration — from the role template version that you specify... If the template version defines parameters, use the ReplacementValues parameter to supply the values that the service substitutes into the role during creation." Modeled errors include NoSuchEntityException (404, awsQueryError NoSuchEntity), NameConflictException (409, awsQueryError NameConflict, documented as "The request was rejected because the resulting role name conflicts with an existing role in the account."), RoleTemplateDisabledException (400), RoleModifiedException (409), InvalidInputException (400). Shape Role carries SourceRoleTemplate{TemplateArn (required), TemplateMinorVersion (required)}, present only for roles created by AcquireRole, and RoleId is idType @pattern ^[\w]+$.

AWS therefore serves a published catalog of service-managed role templates addressed as arn:aws:iam::aws:role-template/<service-principal>/<TemplateName>:<majorVersion>; acquiring one of them is a success, not a 404. The recorded behavior this check asserts (recorded behavior only for the parts the model does not state): acquiring arn:aws:iam::aws:role-template/rds.amazonaws.com/AmazonRDSExportToS3RoleTemplate:1 succeeds and returns a Role whose RoleId matches ^AROA[A-Z0-9]+$ and whose Arn is arn:aws:iam::<account>:role/<the template's path>/<RoleName replacement value> — the template's path being /service-role/; the template's parameters (RoleName, accountId, bucketName) are substituted into the rendered inline policy (policy name RDSExportPolicy), whose Resource list is the bucket ARN and the bucket ARN plus /* derived from the bucketName value; a second AcquireRole with identical ReplacementValues is idempotent and returns the SAME RoleId rather than creating or replacing a role; an AcquireRole with a CHANGED replacement value for an already-rendered role name is refused with error code NameConflict at HTTP 409 and the message "A role with this name exists but was created with different parameters. Pass a unique roleName to create a new role." — that whole sentence pair is the error class's fixed text and carries no per-request values; after that refusal GetRole still returns the first rendering (same RoleId, SourceRoleTemplate.TemplateArn equal to the acquired template ARN) and ListRolePolicies still returns exactly the one rendered inline policy, unchanged.

Emulator: the very FIRST AcquireRole call is refused. botocore raises NoSuchEntityException: An error occurred (NoSuchEntity) when calling the AcquireRole operation: Role template not found: arn:aws:iam::aws:role-template/rds.amazonaws.com/AmazonRDSExportToS3RoleTemplate:1 — i.e. HTTP 404 with error code NoSuchEntity and a message of the emulator's own fixed text "Role template not found: " followed by the request's TemplateArn. The template ARN in that message is the value from the request; the "Role template not found: " prefix is emulator-authored text. Because the call is refused, nothing downstream of it was exercised: the rendered /service-role/ ARN and AROA RoleId, the ReplacementValues substitution into the RDSExportPolicy inline policy, the idempotent re-acquire, the 409 NameConflict refusal and its message, GetRole's SourceRoleTemplate member, and the post-refusal survival of the first rendering are all unverified and must be checked once the template resolves.

Why: a client that uses AWS's documented AcquireRole path to obtain a service role from a published role template never gets a role at all — it gets a 404 that reads as "this template does not exist", which is indistinguishable from a genuinely bad TemplateArn. Service-role provisioning flows that depend on AWS-managed templates (RDS export to S3 being one of them) cannot be emulated, and callers cannot exercise either the idempotent re-acquire contract or the NameConflict guard that protects an already-rendered role from being silently re-rendered with different parameters.

Fix: IAM's role-template state must carry the AWS-managed role-template catalog (templates addressed by arn:aws:iam::aws:role-template/<service-principal>/<name>:<version>, each with its path, trust policy, inline/managed policies and declared parameters), and the AcquireRole handler must resolve a TemplateArn against it, render the template with ReplacementValues, record SourceRoleTemplate on the created role for GetRole to serialize, return the existing role unchanged for an identical re-acquire, and refuse a changed-parameter re-acquire from its validation path with NameConflictException at 409 without mutating the stored rendering. NoSuchEntity should remain only for a TemplateArn that is genuinely absent from the catalog.

Traces: iam.acquire-role-changed-value-keeps-first-rendering (verdict: error).

## Evidence
Failing check: [error] iam.acquire-role-changed-value-keeps-first-rendering

Expected (AWS / recorded): AcquireRole(TemplateArn="arn:aws:iam::aws:role-template/rds.amazonaws.com/AmazonRDSExportToS3RoleTemplate:1", ReplacementValues={RoleName, accountId, bucketName}) returns HTTP 200 with Role{RoleId ~ ^AROA[A-Z0-9]+$, Arn = arn:aws:iam::<account>:role/service-role/<RoleName>}; a repeat with identical values returns the same RoleId; a repeat with a changed bucketName is refused with Code="NameConflict", HTTP 409, Message="A role with this name exists but was created with different parameters. Pass a unique roleName to create a new role."; GetRole afterwards still shows the first RoleId and SourceRoleTemplate.TemplateArn = the template ARN, and the rendered inline policy RDSExportPolicy still lists exactly [arn:aws:s3:::<bucket>, arn:aws:s3:::<bucket>/*].

Actual (emulator): the first AcquireRole is refused —
  botocore.errorfactory.NoSuchEntityException: An error occurred (NoSuchEntity) when calling the AcquireRole operation: Role template not found: arn:aws:iam::aws:role-template/rds.amazonaws.com/AmazonRDSExportToS3RoleTemplate:1
(HTTP 404, Code NoSuchEntity). No role is created, so every later assertion in the check is unreached.

Smithy grounding: AcquireRole models NoSuchEntityException (404) AND NameConflictException (409, "the resulting role name conflicts with an existing role in the account"), RoleTemplateDisabledException (400) and RoleModifiedException (409); Role models SourceRoleTemplate{TemplateArn, TemplateMinorVersion} "present only for roles created with AcquireRole" — a model surface that is unreachable while the template catalog resolves nothing.

## Steps to Reproduce
1. Point an IAM client at the emulator.
2. Create a bucket (any name; the template substitutes it) and call:
   aws iam acquire-role \
     --template-arn arn:aws:iam::aws:role-template/rds.amazonaws.com/AmazonRDSExportToS3RoleTemplate:1 \
     --replacement-values 'RoleName={Values=[<role-name>]},accountId={Values=[<account>]},bucketName={Values=[<bucket>]}'
3. Observe HTTP 404 / NoSuchEntity with "Role template not found: arn:aws:iam::aws:role-template/rds.amazonaws.com/AmazonRDSExportToS3RoleTemplate:1" instead of a 200 carrying the rendered role.
4. On AWS, repeat the same call with identical values and observe the SAME RoleId; then repeat with a different bucketName value and observe HTTP 409 / NameConflict with "A role with this name exists but was created with different parameters. Pass a unique roleName to create a new role.", after which get-role still returns the first rendering (same RoleId, SourceRoleTemplate.TemplateArn set) and list-role-policies still returns only RDSExportPolicy whose Resource list is the ORIGINAL bucket's two ARNs.
5. Re-replay iam.acquire-role-changed-value-keeps-first-rendering to confirm the whole sequence, not just the first call.
