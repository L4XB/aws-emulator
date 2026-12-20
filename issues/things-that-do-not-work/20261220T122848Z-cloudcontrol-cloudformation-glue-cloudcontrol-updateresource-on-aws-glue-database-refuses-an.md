Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudcontrol__cloudformation__glue.lake-formation-tag-association-update-rejected-while-database-patch-applies
Issue-Key: cloudcontrol__cloudformation__glue|UpdateResource|ResourceNotFoundException
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.cloudcontrol#CloudApiService com.amazonaws.cloudformation#CloudFormation com.amazonaws.glue#AWSGlue
Issue-Commit: 5dec78e22d76f9a913b8238707777eb05d9100d8

# cloudcontrol: UpdateResource on AWS::Glue::Database refuses an existing database with ResourceNotFoundException, so the FULLY_MUTABLE patch path is unreachable

> _Note: this issue was identified against the code base at commit `5dec78e22d76f9a913b8238707777eb05d9100d8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateResource

## Description
One cause.

Attribution note: the suite lists this check under the combined heading `cloudcontrol__cloudformation__glue`, which is the service token carried here. get_bootstrap_status() reports no pending bootstraps, and the diverging response is produced by the Cloud Control API (UpdateResource) over Glue catalog state.

Cause 1 of 1: Cloud Control UpdateResource on the FULLY_MUTABLE type AWS::Glue::Database, naming a database that exists in the Glue catalog, is refused as not found instead of applying its patch.

AWS: Smithy com.amazonaws.cloudcontrol#UpdateResource takes required TypeName, Identifier (@length 1-1024) and PatchDocument, returns a ProgressEvent, and models ResourceNotFoundException (httpError 404) alongside NotUpdatableException/UnsupportedActionException (405). For a type DescribeType reports as ProvisioningType FULLY_MUTABLE — AWS::Glue::Database, which the same check verifies before this call — UpdateResource resolves Identifier through the type's read handler against the live service state and applies the RFC-6902 patch through its update handler, so the returned ProgressEvent settles OperationStatus SUCCESS and the change is visible through the service's own API (glue GetDatabase reports the patched Description). A resource created directly through the service API is as resolvable as one Cloud Control created: the handler reads the Glue catalog, not a Cloud Control-private registry. ResourceNotFoundException is reserved for an Identifier that names no such resource. Recorded behavior only for the identifier form accepted (the database's own name) and for the subsequent ListResourceRequests entry.

Emulator: the call is refused 404 ResourceNotFoundException with message `AWS::Glue::Database Handler returned status FAILED: Resource of type 'AWS::Glue::Database' with identifier '<database name>' was not found. (HandlerErrorCode: NotFound, RequestToken: <request token>)` for a database that was just created with glue CreateDatabase and that glue GetDatabase resolves. In that message the fixed text is "AWS::Glue::Database Handler returned status FAILED: Resource of type 'AWS::Glue::Database' with identifier '" ... "' was not found. (HandlerErrorCode: NotFound, RequestToken: " ... ")"; the identifier is the Identifier from the request and the request token is a per-run value. The earlier steps of the same flow all behave correctly: DescribeType reports AWS::LakeFormation::TagAssociation IMMUTABLE with handlers create/delete/list/read, AWS::Glue::Database FULLY_MUTABLE, and UpdateResource on the IMMUTABLE type is correctly refused 405 UnsupportedActionException leaving no recorded request.

Why: every client that uses Cloud Control as the uniform CRUD plane over resources it did not itself create — the Terraform awscc provider, drift remediation, generic resource tooling — cannot patch any Glue database at all; it sees a 404 for a resource that demonstrably exists and takes its create path or errors out. It also makes the IMMUTABLE-vs-FULLY_MUTABLE distinction ungradable, because the positive control that proves the same call shape IS supported on a mutable type can never run, and it leaves no UPDATE entry in ListResourceRequests for a resource the caller did patch.

Fix: the AWS::Glue::Database resource handler behind Cloud Control's UpdateResource — identifier resolution must read the database out of the Glue catalog state by name (as the read handler does) instead of only matching resources Cloud Control itself provisioned, and then apply the patch document to DatabaseInput and record the UPDATE request.

Traces: cloudcontrol__cloudformation__glue.lake-formation-tag-association-update-rejected-while-database-patch-applies.

## Evidence
Replay of simparity-behavioral-aws-v1: 757/1018 passed.

[error] cloudcontrol__cloudformation__glue.lake-formation-tag-association-update-rejected-while-database-patch-applies
check line: token = cc.update_resource(TypeName=DATABASE_TYPE, Identifier=db_name, PatchDocument=patch)["ProgressEvent"]["RequestToken"]
  botocore.errorfactory.ResourceNotFoundException: An error occurred (ResourceNotFoundException) when calling the UpdateResource operation: AWS::Glue::Database Handler returned status FAILED: Resource of type 'AWS::Glue::Database' with identifier 'sim2real_xsvc_cclf_cff168e4ea1e' was not found. (HandlerErrorCode: NotFound, RequestToken: 8038c9ac-3f3f-4d7b-ac4f-07661bad918e)

Expected (AWS): HTTP 200 with a ProgressEvent carrying a RequestToken; GetResourceRequestStatus settles OperationStatus SUCCESS; glue GetDatabase then reports Description 'after'; ListResourceRequests filtered to UPDATE holds exactly that one request for TypeName AWS::Glue::Database and Identifier <database name>.
Actual (emulator): HTTP 404 ResourceNotFoundException, HandlerErrorCode NotFound, for a database created moments earlier through glue CreateDatabase; no ProgressEvent, no patch applied, no recorded request.

The preceding assertions in the same check pass, so the divergence is isolated to UpdateResource against an existing Glue database: DescribeType(AWS::LakeFormation::TagAssociation) -> IMMUTABLE with handlers [create, delete, list, read]; DescribeType(AWS::Glue::Database) -> FULLY_MUTABLE; UpdateResource on AWS::LakeFormation::TagAssociation -> 405 UnsupportedActionException 'Resource type AWS::LakeFormation::TagAssociation does not support UPDATE action' with no stray resource request.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-behavioral-aws-v1 behavioral suite.
2. Run check cloudcontrol__cloudformation__glue.lake-formation-tag-association-update-rejected-while-database-patch-applies, or by hand:
   a. glue CreateDatabase with DatabaseInput={"Name": "<db>", "Description": "before"}.
   b. Confirm glue GetDatabase(Name="<db>") resolves it.
   c. cloudcontrol UpdateResource with TypeName="AWS::Glue::Database", Identifier="<db>", PatchDocument='[{"op":"replace","path":"/DatabaseInput/Description","value":"after"}]'.
3. Observe HTTP 404 ResourceNotFoundException "AWS::Glue::Database Handler returned status FAILED: Resource of type 'AWS::Glue::Database' with identifier '<db>' was not found. (HandlerErrorCode: NotFound, ...)"; expected a 200 ProgressEvent that settles SUCCESS.
4. Confirm nothing changed: glue GetDatabase(Name="<db>") still reports Description 'before', and cloudcontrol ListResourceRequests with ResourceRequestStatusFilter={"Operations":["UPDATE"]} holds no entry for the database.
