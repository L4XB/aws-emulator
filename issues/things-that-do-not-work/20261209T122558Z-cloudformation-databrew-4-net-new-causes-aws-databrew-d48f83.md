Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__databrew.deploy-databrew-profile-job-runs-into-stack-output-location-update-and-delete cloudformation__databrew.deploy-databrew-profile-job-without-output-location-rejected-then-created cloudformation__databrew.deploy-databrew-project-over-missing-dataset-object-rejected-then-created cloudformation__databrew.deploy-databrew-project-binds-stack-dataset-recipe-role-update-and-delete
Issue-Key: cloudformation__databrew.deploy-databrew-profile-job-runs-into-stack-output-location-update-and-delete|until#19|AssertionError|raise AssertionError(f"not settled after {timeout_s:.0f}s: {result!r}")
Issue-Key: cloudformation__databrew.deploy-databrew-profile-job-without-output-location-rejected-then-created|run#16|AssertionError|assert status == "UPDATE_ROLLBACK_COMPLETE", (
Issue-Key: cloudformation__databrew.deploy-databrew-project-over-missing-dataset-object-rejected-then-created|run#16|AssertionError|assert status == "UPDATE_ROLLBACK_COMPLETE", (
Issue-Key: cloudformation__databrew|ListProjects|NotImplemented
Issue-Commit: 0d3c343d1e7356f9899ac24e3b9751fc389ba6d9

# cloudformation__databrew: 4 net-new causes — AWS::DataBrew::Job is stub-provisioned (UPDATE_COMPLETE but no job in DataBrew), the Job and Project handlers never fail an invalid resource so the stack never rolls back, and databrew ListProjects answers NotImplemented

> _Note: this issue was identified against the code base at commit `0d3c343d1e7356f9899ac24e3b9751fc389ba6d9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateStack

## Description
Four distinct root causes, all reached through CloudFormation stacks that declare AWS::DataBrew::* resources.

NOTE ON EXISTING ISSUES: 20261109T155800Z-cloudformation-databrew-2-net-new-causes-aws-databrew.md covers the same family for AWS::DataBrew::Dataset/::Ruleset/::Recipe/::Schedule on CREATE plus databrew ListRecipes — the suite marks three of this service's seven failures OWNED by it and those are skipped here. 20261209T114238Z-cloudformation-databrew-4-net-new-causes-aws-databrew.md describes the same four symptoms as below; the suite did NOT report the four checks below as OWNED by or ALREADY FILED, so they are filed here and that issue is named for cross-reference rather than assumed to cover them.

=== Cause 1 of 4: AWS::DataBrew::Job is stub-provisioned — the stack update that adds the job reports UPDATE_COMPLETE and resolves its Ref, but no job is ever created in DataBrew ===
Failing check ids: cloudformation__databrew.deploy-databrew-profile-job-runs-into-stack-output-location-update-and-delete

AWS: a CloudFormation resource type's create handler calls the owning service's control-plane API, so once a stack reports UPDATE_COMPLETE the resource is a first-class DataBrew object visible through DataBrew's own reads. Smithy (service-com-amazonaws-databrew-awsgluedatabrew): ListJobs -> GET /jobs, 200, output member Jobs @required (JobList), paginated {inputToken: NextToken, outputToken: NextToken, items: Jobs, pageSize: MaxResults}, only modeled error ValidationException (400); DescribeJob -> GET /jobs/{Name}, 200, errors {ResourceNotFoundException 404, ValidationException 400}, output carrying Name @required plus Type/DatasetName/RoleArn/JobSample/EncryptionMode/LogSubscription/MaxCapacity/MaxRetries/Timeout/Outputs/Tags/CreateDate. So for a stack whose AWS::DataBrew::Job named N reached UPDATE_COMPLETE, AWS answers ListJobs (all pages) with an entry whose Name is N and equal to the resource's Ref, and DescribeJob(Name=N) answers 200 with the templated settings and the propagated stack tags.

Emulator: the AWS::DataBrew::Job resource type IS registered — UpdateStack is accepted, the stack settles UPDATE_COMPLETE, and the stack Outputs resolve BucketRef/RoleArn/JobRef — but nothing is written into DataBrew's state. ListJobs, paged in full and polled for 46 s, never returns any entry for the stack's job name: AssertionError: not settled after 46s: []. Everything after that in the check (DescribeJob readback of the templated settings, StartJobRun, the profile JSON under the templated output prefix, the Timeout/Tags update that must keep CreateDate, and the post-delete ResourceNotFoundException) is unreachable.

Why: a client that deploys DataBrew jobs through IaC gets a green stack and a usable Ref, then every DataBrew call against that job name returns nothing or refuses. Jobs cannot be listed, described, started or profiled; a teardown is indistinguishable from a create that silently did nothing; pipelines that assert post-deploy readback break while CloudFormation reports success.

Fix: the CloudFormation resource provisioner for AWS::DataBrew::Job (the resource-type registry's create/update/delete handlers in the cloudformation service crate) must drive the real DataBrew control-plane operations — CreateProfileJob/CreateRecipeJob on create, UpdateProfileJob/UpdateRecipeJob on update (updating in place so CreateDate is preserved), DeleteJob on delete — writing into the databrew crate's state store, and must propagate stack-level and resource-level Tags so DescribeJob reads them back.

=== Cause 2 of 4: the AWS::DataBrew::Job handler accepts a PROFILE job with no OutputLocation — the stack reports UPDATE_COMPLETE where AWS fails the resource and rolls the stack back ===
Failing check ids: cloudformation__databrew.deploy-databrew-profile-job-without-output-location-rejected-then-created

AWS: the AWS::DataBrew::Job resource schema does not require OutputLocation (the property serves both RECIPE and PROFILE jobs), so a template omitting it passes early template validation — the check asserts CloudFormation reported NO validation rows — and the resource reaches the handler. The handler calls DataBrew CreateProfileJob, whose Smithy input declares OutputLocation (S3Location) @required (alongside Name, DatasetName and RoleArn @required), with ValidationException @httpError 400 among its modeled errors. DataBrew refuses HTTP 400 ValidationException with its standard validation sentence: "1 validation error detected: Value null at '<member>' failed to satisfy constraint: Member must not be null" — fixed text "1 validation error detected: Value null at '" + "' failed to satisfy constraint: Member must not be null"; the single variable part is the member name taken from the request (here outputLocation). CloudFormation surfaces it as the resource's ResourceStatusReason in handler form: 'Resource handler returned message: "<the DataBrew message> (Service: DataBrew, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)" (RequestToken: <uuid>, HandlerErrorCode: InvalidRequest)' — fixed text "Resource handler returned message: ", "(Service: DataBrew, Status Code: 400, Request ID: ", "(SDK Attempt Count: ", "(RequestToken: ", "HandlerErrorCode: "; the request id, attempt count and request token are per-run values and NOT part of the requirement. The resource fails, the stack ends UPDATE_ROLLBACK_COMPLETE, no job exists (DescribeJob refuses ResourceNotFoundException, ListJobs does not list it), and the identical update WITH an OutputLocation then reaches UPDATE_COMPLETE and creates the job.

Emulator: the update is accepted outright. The stack settles UPDATE_COMPLETE — AssertionError: job update with no output location ended 'UPDATE_COMPLETE': [] — where the trailing [] is the stack's *_FAILED event list, i.e. there is no CREATE_FAILED/UPDATE_FAILED row for the Job resource, no handler reason text, and no rollback. An invalid resource is reported as successfully provisioned.

Why: CloudFormation's contract is that a resource its handler refuses fails the stack and the stack rolls back to its previous state. Here a template AWS rejects deploys green, so a client cannot tell a valid DataBrew job template from an invalid one, CI gates that rely on a failed stack to catch malformed DataBrew properties pass, and the stack's reported state no longer matches what exists.

Fix: the AWS::DataBrew::Job provisioner must validate the resource through the DataBrew operation it maps to (CreateProfileJob/UpdateProfileJob: OutputLocation, RoleArn, DatasetName, Name @required; Name @length 1..240) and, on a refusal, mark the resource CREATE_FAILED/UPDATE_FAILED carrying the handler reason in CloudFormation's 'Resource handler returned message: "..." (RequestToken: ..., HandlerErrorCode: InvalidRequest)' form, so the stack engine performs its normal rollback to UPDATE_ROLLBACK_COMPLETE.

=== Cause 3 of 4: the AWS::DataBrew::Project handler accepts a project over a dataset whose S3 object does not exist — the stack reports UPDATE_COMPLETE where AWS fails the resource and rolls the stack back ===
Failing check ids: cloudformation__databrew.deploy-databrew-project-over-missing-dataset-object-rejected-then-created

AWS: creating a DataBrew project opens an interactive session over the dataset, so DataBrew reads the dataset's S3 object using the project's RoleArn at CreateProject time (Smithy CreateProject: POST /projects, 200, input DatasetName/Name/RecipeName/RoleArn @required, errors {ConflictException 409, InternalServerException 500, ServiceQuotaExceededException 402, ValidationException 400}). When the key holds no object the read fails and CreateProject refuses HTTP 400 ValidationException with the message "<role ARN> received an error when calling s3:GetObject for location s3://<bucket>/<key>. Error: Not Found" — fixed text " received an error when calling s3:GetObject for location s3://", "/", ". Error: Not Found"; variable parts are the role ARN from the request's RoleArn and the bucket and key taken from the dataset's S3InputDefinition. CloudFormation reports it as the Project resource's reason in the same handler form as Cause 2 with HandlerErrorCode InvalidRequest, after NO early template-validation rows; the stack ends UPDATE_ROLLBACK_COMPLETE and DescribeProject then refuses ResourceNotFoundException. Once the object is uploaded the identical update reaches UPDATE_COMPLETE and the project binds the templated DatasetName/RecipeName/RoleArn.

Emulator: the update is accepted outright — AssertionError: project update over a missing object ended 'UPDATE_COMPLETE': [] — again with an empty *_FAILED event list: no failed row for the Project resource, no handler reason, no rollback.

Why: the same loss of CloudFormation's failure contract as Cause 2, for a different resource type and a state-dependent (rather than schema-dependent) refusal class. A project whose dataset points at a nonexistent object cannot be opened, yet the stack reports success and no diagnostic naming the missing s3://bucket/key is produced anywhere.

Fix: the AWS::DataBrew::Project provisioner must drive DataBrew CreateProject/UpdateProject including their read of the dataset's object, and surface a ValidationException as a resource failure with the handler-form reason so the stack rolls back — rather than synthesizing a physical id and reporting success.

=== Cause 4 of 4: databrew ListProjects answers NotImplemented ===
Failing check ids: cloudformation__databrew.deploy-databrew-project-binds-stack-dataset-recipe-role-update-and-delete

AWS: Smithy models ListProjects as an ordinary paginated read — GET /projects, success 200, output Projects @required (ProjectList) plus optional NextToken (@length 1..2000), input NextToken (@httpQuery nextToken, @length 1..2000) and MaxResults (@httpQuery maxResults, @range 1..100), paginated {inputToken: NextToken, outputToken: NextToken, items: Projects, pageSize: MaxResults}. Its ONLY modeled error is ValidationException (400). There is no modeled mode in which a well-formed ListProjects is refused: AWS answers 200 with the project list, an empty list when the account has none.

Emulator: ListProjects is a scaffold stub and refuses outright — botocore ClientError, error code NotImplemented, message "operation ListProjects is scaffolded but not implemented in this emulator". NotImplemented is not a member of the operation's error union at all, and the message is emulator prose rather than any AWS error text.

Why: every client that enumerates DataBrew projects breaks, including paginator-driven ones that cannot distinguish "no projects" from "the service refuses". It also masks Causes 1 and 3: the project round-trip check dies on ListProjects before reaching any DescribeProject readback, so project provisioning fidelity stays untestable until the stub is filled in.

Fix: implement the ListProjects handler in the databrew service crate (move it out of the crate's scaffolded module into its ops module), reading projects from the crate's state store, honouring the maxResults/nextToken query parameters and always emitting the required Projects member.

Traces: the four failing check ids named per cause above. Per-run name suffixes, request ids, request tokens, SDK attempt counts and the account/partition inside the quoted messages are request/state/per-run values filling the templates, not part of the requirement.

## Evidence
Suite: 15/26 passed (57.7%). Per-service: cloudformation__databrew 0/7 (0%), 7 failed — 3 of them OWNED by 20261109T155800Z-cloudformation-databrew-2-net-new-causes-aws-databrew.md and skipped; the 4 below are the surviving ones.

Cause 1 — [mismatch] cloudformation__databrew.deploy-databrew-profile-job-runs-into-stack-output-location-update-and-delete:
  CreateStack(Bucket + IAM Role + AWS::DataBrew::Dataset) -> CREATE_COMPLETE; PutObject the dataset's key; UpdateStack adding AWS::DataBrew::Job {Type: PROFILE, DatasetName: {Ref Dataset}, RoleArn: {Fn::GetAtt Role.Arn}, OutputLocation: {Bucket: {Ref Bucket}, Key: <prefix>}, JobSample: {Mode: CUSTOM_ROWS, Size: 3}, Timeout: 30} -> stack reaches UPDATE_COMPLETE and Outputs resolve JobRef.
  Expected (AWS): ListJobs (all pages) lists the job, [name] == [JobRef]; DescribeJob 200 with the templated settings and the stack tags.
  Actual (emulator): ListJobs never lists it — AssertionError: not settled after 46s: []   (polled every 2 s for 46 s, paginated in full)

Cause 2 — [mismatch] cloudformation__databrew.deploy-databrew-profile-job-without-output-location-rejected-then-created:
  UpdateStack adding AWS::DataBrew::Job {Type: PROFILE, DatasetName, RoleArn, LogSubscription: DISABLE} with NO OutputLocation.
  Expected (AWS): zero early-validation rows; stack ends UPDATE_ROLLBACK_COMPLETE; the Job resource's reason normalises to ('1 validation error detected: Value null at \'outputLocation\' failed to satisfy constraint: Member must not be null (Service: DataBrew, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)', 'InvalidRequest'); DescribeJob then refuses ResourceNotFoundException and ListJobs does not list it.
  Actual (emulator): AssertionError: job update with no output location ended 'UPDATE_COMPLETE': []   (the [] is the stack's *_FAILED event list — empty, so no handler reason exists at all)

Cause 3 — [mismatch] cloudformation__databrew.deploy-databrew-project-over-missing-dataset-object-rejected-then-created:
  UpdateStack adding AWS::DataBrew::Project {Name, DatasetName: {Ref Dataset}, RecipeName: {Ref Recipe}, RoleArn: {Fn::GetAtt Role.Arn}} while the dataset's key holds no object.
  Expected (AWS): zero early-validation rows; stack ends UPDATE_ROLLBACK_COMPLETE; the Project resource's reason normalises to ('<role arn> received an error when calling s3:GetObject for location s3://<bucket>/<key>. Error: Not Found (Service: DataBrew, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)', 'InvalidRequest'); DescribeProject then refuses ResourceNotFoundException.
  Actual (emulator): AssertionError: project update over a missing object ended 'UPDATE_COMPLETE': []   (empty *_FAILED event list)

Cause 4 — [error] cloudformation__databrew.deploy-databrew-project-binds-stack-dataset-recipe-role-update-and-delete:
  After the stack settles, databrew.ListProjects via the list_projects paginator.
  Expected (AWS): HTTP 200 with the @required Projects member (Smithy: ListProjects GET /projects, 200, errors == {ValidationException 400}).
  Actual (emulator): botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the ListProjects operation: operation ListProjects is scaffolded but not implemented in this emulator

Status/code/message requirements quoted above: HTTP 400 + ValidationException for Causes 2 and 3 (DataBrew side); CloudFormation terminal status UPDATE_ROLLBACK_COMPLETE with a *_FAILED resource event and HandlerErrorCode InvalidRequest; HTTP 200 for ListProjects (NotImplemented is not in its modeled error union).

## Steps to Reproduce
Cause 1:
1. cloudformation.CreateStack(Capabilities=[CAPABILITY_IAM]) with {Bucket: AWS::S3::Bucket; Role: AWS::IAM::Role assumable by databrew.amazonaws.com with s3:GetObject/PutObject/ListBucket on the bucket; Dataset: AWS::DataBrew::Dataset {Name: <ds>, Format: CSV, Input.S3InputDefinition {Bucket: {Ref Bucket}, Key: <key>}}} and Outputs Ref-ing Bucket plus Fn::GetAtt Role.Arn. Poll DescribeStacks to CREATE_COMPLETE.
2. s3.PutObject the dataset's key.
3. cloudformation.UpdateStack with the same template plus Job: AWS::DataBrew::Job {Name: <job>, Type: PROFILE, DatasetName: {Ref Dataset}, RoleArn: {Fn::GetAtt Role.Arn}, OutputLocation: {Bucket: {Ref Bucket}, Key: <prefix>}, JobSample {Mode: CUSTOM_ROWS, Size: 3}, EncryptionMode: SSE-S3, LogSubscription: DISABLE, MaxCapacity: 2, MaxRetries: 0, Timeout: 30} and an Output Ref-ing Job. Poll to UPDATE_COMPLETE (it reaches it).
4. databrew.ListJobs across all pages, filtered on Name == <job> -> empty. databrew.DescribeJob(Name=<job>) does not resolve either.

Cause 2:
1. Steps 1-2 of Cause 1.
2. cloudformation.UpdateStack adding Job: AWS::DataBrew::Job {Name: <job>, Type: PROFILE, DatasetName: {Ref Dataset}, RoleArn: {Fn::GetAtt Role.Arn}, LogSubscription: DISABLE} and NO OutputLocation property.
3. Poll DescribeStacks: the emulator reaches UPDATE_COMPLETE. Expected UPDATE_ROLLBACK_COMPLETE with a CREATE_FAILED event for logical id "Job" whose ResourceStatusReason is 'Resource handler returned message: "1 validation error detected: Value null at \'outputLocation\' failed to satisfy constraint: Member must not be null (Service: DataBrew, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)" (RequestToken: <uuid>, HandlerErrorCode: InvalidRequest)'.
4. cloudformation.DescribeStackEvents (all pages): the emulator records no *_FAILED row at all.

Cause 3:
1. cloudformation.CreateStack(Capabilities=[CAPABILITY_IAM]) with {Bucket; Role with s3:GetObject/ListBucket on it; Dataset: AWS::DataBrew::Dataset over a key such as "drops/turbines.csv"; Recipe: AWS::DataBrew::Recipe with one LOWER_CASE step} -> CREATE_COMPLETE. Do NOT upload the object.
2. cloudformation.UpdateStack adding Project: AWS::DataBrew::Project {Name: <p>, DatasetName: {Ref Dataset}, RecipeName: {Ref Recipe}, RoleArn: {Fn::GetAtt Role.Arn}}.
3. Poll DescribeStacks: the emulator reaches UPDATE_COMPLETE. Expected UPDATE_ROLLBACK_COMPLETE with a failed event for logical id "Project" naming the s3:GetObject "Error: Not Found" over s3://<bucket>/<key> and HandlerErrorCode InvalidRequest.

Cause 4:
1. Call databrew.ListProjects (e.g. the list_projects paginator) against the emulator with no other setup.
2. Observe error code NotImplemented with the message "operation ListProjects is scaffolded but not implemented in this emulator" instead of HTTP 200 carrying the required Projects member.
