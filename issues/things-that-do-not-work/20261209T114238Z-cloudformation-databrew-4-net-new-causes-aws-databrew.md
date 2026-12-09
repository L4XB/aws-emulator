Issue-Severity: HIGH
Issue-Commit: 744953589f5915c04c9653917abcd2087aa01c72

# cloudformation__databrew: 4 net-new causes — AWS::DataBrew::Job is stub-provisioned (UPDATE_COMPLETE but no job in DataBrew), the Job and Project handlers never refuse an invalid resource (stack reports UPDATE_COMPLETE where AWS rolls back), and databrew ListProjects is an unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `744953589f5915c04c9653917abcd2087aa01c72`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateStack

## Description
Four distinct root causes, all reached through CloudFormation stacks that declare AWS::DataBrew::Job / AWS::DataBrew::Project resources. The open issue 20261109T155800Z-cloudformation-databrew-2-net-new-causes-aws-databrew.md covers the SAME family for AWS::DataBrew::Dataset/::Ruleset/::Recipe/::Schedule on create, plus databrew ListRecipes; it does not name AWS::DataBrew::Job, AWS::DataBrew::Project, handler-side refusal/rollback, or ListProjects, so none of the four below is covered by it. No other open issue mentions them.

=== Cause 1 of 4: AWS::DataBrew::Job is stub-provisioned — a stack update that adds the job reports UPDATE_COMPLETE and resolves its Ref, but no job is ever created in DataBrew ===
Failing check ids: cloudformation__databrew.deploy-databrew-profile-job-runs-into-stack-output-location-update-and-delete

AWS: a CloudFormation resource type's create handler calls the owning service's control-plane API, so once the stack reports UPDATE_COMPLETE the job is a first-class DataBrew resource visible through DataBrew's own reads. Smithy (com-amazonaws-databrew-awsgluedatabrew): ListJobs -> GET /jobs, HTTP 200, output member Jobs is @required (JobList) and paginated {inputToken: NextToken, outputToken: NextToken, items: Jobs, pageSize: MaxResults}; its only modeled error is ValidationException (400). DescribeJob -> GET /jobs/{Name}, 200. So for a stack whose AWS::DataBrew::Job named N reached UPDATE_COMPLETE, AWS answers ListJobs (all pages) with an entry whose Name is N and equal to the resource's Ref, and DescribeJob(Name=N) answers 200 carrying the templated Type/DatasetName/RoleArn/JobSample/EncryptionMode/LogSubscription/MaxCapacity/MaxRetries/Timeout/Outputs and the propagated stack tags.

Emulator: the AWS::DataBrew::Job resource type IS registered (UpdateStack is accepted, the stack settles UPDATE_COMPLETE and the stack Outputs resolve BucketRef/RoleArn/JobRef), but nothing is written into DataBrew's state. Replay evidence: ListJobs paged in full, polled for 46 s, never returns any entry for the stack's job name — AssertionError: not settled after 46s: []. Everything the check does afterwards (DescribeJob readback of the templated settings, StartJobRun, the profile JSON under the templated output prefix, the Timeout/Tags update keeping CreateDate, and the post-delete ResourceNotFoundException "Job <name> wasn't found.") is unreachable.

Why: a client that deploys DataBrew jobs through CloudFormation gets a green stack and a usable Ref, then every DataBrew call against that job name returns nothing or refuses. Jobs cannot be listed, described, started or profiled; teardown verification is indistinguishable from the create having silently done nothing; IaC pipelines that assert on post-deploy readback break while CloudFormation reports success.

Fix: the CloudFormation resource provisioner for AWS::DataBrew::Job (the resource-type registry's create/update/delete handlers in the cloudformation service crate) must drive the real DataBrew control-plane operations — CreateProfileJob/CreateRecipeJob on create, UpdateProfileJob/UpdateRecipeJob on update (keeping the job rather than replacing it, so CreateDate is preserved), DeleteJob on delete — writing into the databrew crate's state store (services/service-com-amazonaws-databrew-awsgluedatabrew/src/state.rs), and must propagate the stack-level and resource-level Tags so DescribeJob reads them back.

=== Cause 2 of 4: the AWS::DataBrew::Job handler accepts a PROFILE job with no OutputLocation — the stack reports UPDATE_COMPLETE where AWS fails the resource and rolls the stack back ===
Failing check ids: cloudformation__databrew.deploy-databrew-profile-job-without-output-location-rejected-then-created

AWS: the CloudFormation resource schema for AWS::DataBrew::Job does not require OutputLocation (the property serves both RECIPE and PROFILE jobs), so a template omitting it passes early template validation — the check asserts CloudFormation reported NO validation rows — and the resource is handed to the handler. The handler then calls DataBrew CreateProfileJob, whose Smithy input declares OutputLocation (S3Location) @required. DataBrew refuses with HTTP 400 ValidationException worded as its standard validation sentence: "1 validation error detected: Value null at 'outputLocation' failed to satisfy constraint: Member must not be null". CloudFormation surfaces that as the resource's ResourceStatusReason in its handler form, 'Resource handler returned message: "<the DataBrew message> (Service: DataBrew, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)" (RequestToken: <uuid>, HandlerErrorCode: InvalidRequest)' — fixed text: "1 validation error detected: Value null at '" + "' failed to satisfy constraint: Member must not be null", "(Service: DataBrew, Status Code: 400, Request ID: ", "(SDK Attempt Count: ", "Resource handler returned message: ", "(RequestToken: ", "HandlerErrorCode: "; variable parts: the member name taken from the request ('outputLocation'), and the per-run request id, attempt count and request token, which are NOT part of the requirement. The resource therefore fails and the stack ends UPDATE_ROLLBACK_COMPLETE with no job existing (DescribeJob refuses ResourceNotFoundException "Job <name> wasn't found.", ListJobs does not list it); the identical update WITH an OutputLocation then reaches UPDATE_COMPLETE and creates the job.

Emulator: the update is accepted outright. The stack settles UPDATE_COMPLETE — AssertionError: job update with no output location ended 'UPDATE_COMPLETE': [] — with an empty *_FAILED event list, so there is no CREATE_FAILED row for the Job resource, no handler reason and no rollback. The invalid resource is reported as successfully provisioned.

Why: a client cannot tell a valid DataBrew job template from an invalid one. CloudFormation's contract is that a resource its handler refuses fails the stack and the stack rolls back to its previous state; here a template that AWS rejects deploys green, so CI gates that rely on a failed stack to catch malformed DataBrew properties pass, and the stack's reported state no longer matches what exists. Combined with Cause 1 the stack claims a job that neither exists nor could be valid.

Fix: the AWS::DataBrew::Job provisioner must validate the resource through the DataBrew operation it maps to (CreateProfileJob / UpdateProfileJob — OutputLocation and RoleArn @required, Name len 1..240) and, on a refusal, report the resource CREATE_FAILED/UPDATE_FAILED carrying the handler reason in CloudFormation's 'Resource handler returned message: "..." (RequestToken: ..., HandlerErrorCode: InvalidRequest)' form so the stack engine performs its normal rollback to UPDATE_ROLLBACK_COMPLETE.

=== Cause 3 of 4: the AWS::DataBrew::Project handler accepts a project over a dataset whose S3 object does not exist — the stack reports UPDATE_COMPLETE where AWS fails the resource and rolls the stack back ===
Failing check ids: cloudformation__databrew.deploy-databrew-project-over-missing-dataset-object-rejected-then-created

AWS: creating a DataBrew project opens an interactive session over the dataset, so DataBrew reads the dataset's S3 object as the project's RoleArn at CreateProject time. When the key holds no object the read fails and CreateProject refuses with HTTP 400 ValidationException whose message is "<the project's role ARN> received an error when calling s3:GetObject for location s3://<bucket>/<key>. Error: Not Found" — fixed text: " received an error when calling s3:GetObject for location s3://", "/", ". Error: Not Found"; variable parts: the role ARN from the request's RoleArn and the bucket and key taken from the dataset's S3InputDefinition. CloudFormation reports it as the Project resource's reason in the same handler form as Cause 2, with HandlerErrorCode InvalidRequest and the "(Service: DataBrew, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)" suffix, after NO early template-validation rows. The stack ends UPDATE_ROLLBACK_COMPLETE; DescribeProject then refuses ResourceNotFoundException "The project <name> wasn't found." and ListProjects does not list it. Once the object is uploaded the identical update reaches UPDATE_COMPLETE and the project binds the templated DatasetName/RecipeName/RoleArn.

Emulator: the update is accepted outright — AssertionError: project update over a missing object ended 'UPDATE_COMPLETE': [] — with an empty *_FAILED event list: no UPDATE_FAILED row for the Project resource, no handler reason, no rollback.

Why: the same loss of CloudFormation's failure contract as Cause 2, for a different resource type and a different (state-dependent, not schema-dependent) refusal class. A project whose dataset points at a nonexistent object is unusable, yet the stack reports success, so a client gets a green deploy over an estate that cannot be opened and no diagnostic naming the missing s3://bucket/key.

Fix: the AWS::DataBrew::Project provisioner must drive DataBrew CreateProject/UpdateProject including its read of the dataset's object, and surface the ValidationException as a resource failure with the handler-form reason so the stack rolls back — rather than synthesizing a physical id and reporting success.

=== Cause 4 of 4: databrew ListProjects answers NotImplemented ===
Failing check ids: cloudformation__databrew.deploy-databrew-project-binds-stack-dataset-recipe-role-update-and-delete

AWS: Smithy models ListProjects as an ordinary paginated read — GET /projects, HTTP 200, output Projects @required (ProjectList) plus optional NextToken, paginated {inputToken: NextToken, outputToken: NextToken, items: Projects, pageSize: MaxResults}, input NextToken (len 1..2000) and MaxResults (1..100) as query parameters. Its ONLY modeled error is ValidationException (400). There is no modeled failure mode in which a well-formed ListProjects is refused: AWS answers 200 with the project list, an empty list when the account has none.

Emulator: ListProjects is a scaffold stub and refuses outright — ClientError (NotImplemented) when calling the ListProjects operation: "operation ListProjects is scaffolded but not implemented in this emulator". NotImplemented is not a member of the operation's error union at all, and the message is emulator prose rather than any AWS error text.

Why: every client that enumerates DataBrew projects breaks, including paginator-driven ones that cannot distinguish "no projects" from "the service refuses". It also masks Causes 1 and 3: the project round-trip check dies on ListProjects before it can reach any DescribeProject readback, so project provisioning fidelity is untestable until the stub is filled in.

Fix: implement the ListProjects handler in the databrew service crate (move it out of services/service-com-amazonaws-databrew-awsgluedatabrew/src/scaffolded.rs into src/ops/), reading projects from the crate's state store, honouring the maxResults/nextToken query parameters and always emitting the required Projects member.

## Evidence
Suite: 15/26 passed. Per-service: cloudformation__databrew 0/7 (0%), 7 failed — 3 of them OWNED by 20261109T155800Z-cloudformation-databrew-2-net-new-causes-aws-databrew.md and skipped here; the 4 below are net-new.

Cause 1, check deploy-databrew-profile-job-runs-into-stack-output-location-update-and-delete [mismatch]:
  CreateStack(Bucket + IAM Role + AWS::DataBrew::Dataset) -> CREATE_COMPLETE; PutObject the dataset's key; UpdateStack adding AWS::DataBrew::Job {Type: PROFILE, DatasetName: {Ref Dataset}, RoleArn: {Fn::GetAtt Role.Arn}, OutputLocation: {Bucket: {Ref Bucket}, Key: <prefix>}, JobSample: {Mode: CUSTOM_ROWS, Size: 3}, Timeout: 30} -> stack reaches UPDATE_COMPLETE and Outputs resolve JobRef.
  Expected (AWS): ListJobs (all pages) == [JobRef] == [<job name>]; then DescribeJob 200 with the templated settings and the stack tags.
  Actual (emulator): ListJobs never lists it — AssertionError: not settled after 46s: []  (polled every 2 s for 46 s)

Cause 2, check deploy-databrew-profile-job-without-output-location-rejected-then-created [mismatch]:
  UpdateStack adding AWS::DataBrew::Job {Type: PROFILE, DatasetName, RoleArn, LogSubscription: DISABLE} with NO OutputLocation.
  Expected (AWS): stack ends UPDATE_ROLLBACK_COMPLETE; zero early-validation rows; the Job resource's reason normalises to ('1 validation error detected: Value null at \'outputLocation\' failed to satisfy constraint: Member must not be null (Service: DataBrew, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)', 'InvalidRequest'); DescribeJob then refuses ResourceNotFoundException "Job <name> wasn't found." and ListJobs does not list it.
  Actual (emulator): AssertionError: job update with no output location ended 'UPDATE_COMPLETE': []   (the [] is the stack's *_FAILED event list — empty, so no handler reason exists at all)

Cause 3, check deploy-databrew-project-over-missing-dataset-object-rejected-then-created [mismatch]:
  UpdateStack adding AWS::DataBrew::Project {Name, DatasetName: {Ref Dataset}, RecipeName: {Ref Recipe}, RoleArn: {Fn::GetAtt Role.Arn}} while the dataset's key "drops/turbines.csv" holds no object.
  Expected (AWS): stack ends UPDATE_ROLLBACK_COMPLETE; zero early-validation rows; the Project resource's reason normalises to ('arn:<partition>:iam::<account>:role/<name> received an error when calling s3:GetObject for location s3://<name>/drops/turbines.csv. Error: Not Found (Service: DataBrew, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)', 'InvalidRequest'); DescribeProject then refuses ResourceNotFoundException "The project <name> wasn't found.".
  Actual (emulator): AssertionError: project update over a missing object ended 'UPDATE_COMPLETE': []   (empty *_FAILED event list)

Cause 4, check deploy-databrew-project-binds-stack-dataset-recipe-role-update-and-delete [error]:
  After the stack settles, databrew.ListProjects via the paginator.
  Expected (AWS): HTTP 200 with the required Projects member (Smithy: ListProjects GET /projects, 200, errors = {ValidationException}).
  Actual (emulator): botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the ListProjects operation: operation ListProjects is scaffolded but not implemented in this emulator

Note on values: the per-run name suffixes, request ids, request tokens, SDK attempt counts and account/partition in the messages above are request/state/per-run values filling the message templates, not part of the requirement.

## Steps to Reproduce
Cause 1:
1. cloudformation.CreateStack(Capabilities=[CAPABILITY_IAM]) with {Bucket: AWS::S3::Bucket, Role: AWS::IAM::Role assumable by databrew.amazonaws.com with s3:Get/Put/List on the bucket, Dataset: AWS::DataBrew::Dataset {Name: <ds>, Format: CSV, Input.S3InputDefinition {Bucket: {Ref Bucket}, Key: <key>}}} and Outputs Ref-ing Bucket plus GetAtt Role.Arn. Poll DescribeStacks to CREATE_COMPLETE.
2. s3.PutObject the dataset's key.
3. cloudformation.UpdateStack with the same template plus Job: AWS::DataBrew::Job {Name: <job>, Type: PROFILE, DatasetName: {Ref Dataset}, RoleArn: {Fn::GetAtt Role.Arn}, OutputLocation: {Bucket: {Ref Bucket}, Key: <prefix>}, JobSample {Mode: CUSTOM_ROWS, Size: 3}, EncryptionMode: SSE-S3, LogSubscription: DISABLE, MaxCapacity: 2, MaxRetries: 0, Timeout: 30} and an Output Ref-ing Job. Poll to UPDATE_COMPLETE (it reaches it).
4. databrew.ListJobs (all pages) filtered on Name == <job> -> empty; databrew.DescribeJob(Name=<job>) does not resolve either.

Cause 2:
1. Steps 1-2 above.
2. cloudformation.UpdateStack adding Job: AWS::DataBrew::Job {Name: <job>, Type: PROFILE, DatasetName: {Ref Dataset}, RoleArn: {Fn::GetAtt Role.Arn}, LogSubscription: DISABLE} and NO OutputLocation property.
3. Poll DescribeStacks: the emulator reaches UPDATE_COMPLETE. Expected UPDATE_ROLLBACK_COMPLETE with a CREATE_FAILED event for logical id "Job" whose ResourceStatusReason is 'Resource handler returned message: "1 validation error detected: Value null at \'outputLocation\' failed to satisfy constraint: Member must not be null (Service: DataBrew, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)" (RequestToken: <uuid>, HandlerErrorCode: InvalidRequest)'.
4. DescribeStackEvents: the emulator records no *_FAILED row at all.

Cause 3:
1. cloudformation.CreateStack(Capabilities=[CAPABILITY_IAM]) with {Bucket, Role (s3:GetObject/ListBucket on it), Dataset: AWS::DataBrew::Dataset over Key "drops/turbines.csv", Recipe: AWS::DataBrew::Recipe with one LOWER_CASE step} -> CREATE_COMPLETE. Do NOT upload the object.
2. cloudformation.UpdateStack adding Project: AWS::DataBrew::Project {Name: <p>, DatasetName: {Ref Dataset}, RecipeName: {Ref Recipe}, RoleArn: {Fn::GetAtt Role.Arn}}.
3. Poll DescribeStacks: the emulator reaches UPDATE_COMPLETE. Expected UPDATE_ROLLBACK_COMPLETE with an UPDATE_FAILED/CREATE_FAILED event for logical id "Project" naming the s3:GetObject "Error: Not Found" over s3://<bucket>/drops/turbines.csv with HandlerErrorCode InvalidRequest.

Cause 4:
1. Call databrew.ListProjects (e.g. the list_projects paginator) against the emulator with no other setup.
2. Observe error code NotImplemented with the message "operation ListProjects is scaffolded but not implemented in this emulator" instead of a 200 carrying the required Projects member.
