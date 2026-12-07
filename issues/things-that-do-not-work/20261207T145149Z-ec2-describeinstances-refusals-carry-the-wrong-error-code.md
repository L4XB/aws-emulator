Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-ecc-traj-instance-reference-mistakes
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-ecc-traj-instance-reference-mistakes ec2-page-describe-instances-tag-filtered-two-pages
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeInstances|4xx->4xx|$.Response.Errors.Error.Message
Issue-Related: 20261103T071133Z-ec2-pagination-and-filter-validation-refusals-use-emulator.md
Issue-Commit: 05a2ea8fc09e1f68c0fc4ca4bd87eeb901526ae4

# ec2 DescribeInstances refusals carry the wrong error code and echo the wrong identifier

> _Note: this issue was identified against the code base at commit `05a2ea8fc09e1f68c0fc4ca4bd87eeb901526ae4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeInstances

## Description
Two unowned replay clusters show DescribeInstances refusing a request with the right HTTP status (400) but the wrong error payload. Neither is blocked by a stub and neither is owned by an open issue; the four open DescribeInstances issues (20261108T011133Z-ec2-5-net-new-root-causes-describeinstances-refuses, 20261113T123420Z-ec2-control-plane-8-net-new-causes-two, 20261116T033416Z-ec2-describeinstances-omits-the-operator-block-and-the, 20261117T053015Z-ec2-describeinstances-reports-a-kms-blocked-launch-as) cover filter support, 501 refusals and success-path projections, not these two refusals.

Cause 1 of 2: the malformed-instance-id refusal echoes an identifier the request did not flag.
AWS: the ec2Query model declares no operation errors for DescribeInstances, so recorded behavior only: AWS answers 400 with Response.Errors.Error.Code unchanged (the emulator already matches it) and Message 'Invalid id: "<id>"'. The fixed text is `Invalid id: "` ... `"`; the variable part is the offending instance id taken from the request, in the order the request lists the InstanceId members - AWS reports the first id it rejects.
Emulator: answers 400 with the same code but substitutes a different instance id from the request into the same template: expected Message 'Invalid id: "i-07d2b6e4a9c1f3e5b"', got 'Invalid id: "i-0f3c9a1e7b2d4c6a8"'. The template is right; the id it names is not the one AWS names.
Why: a client (or a human reading the log) that parses the id out of the message to tell the user which identifier to correct is pointed at an id that is not the problem, and a retry that drops the named id still fails.
Fix: the DescribeInstances request validation, where the rejected InstanceId is selected for the message (it must report the first offending id in request order, not an arbitrary member of the set).
Traces: ec2-ecc-traj-instance-reference-mistakes#task#1.

Cause 2 of 2: an undecodable NextToken is refused with the wrong error code and message.
AWS: Smithy: DescribeInstancesRequest.NextToken is documented "The token returned from a previous paginated request. Pagination continues from the end of the items returned by the previous request." The model declares no operation errors, so recorded behavior only: a token that is not base64 is refused 400 with Code 'InvalidParameterValue' and Message 'Not base64 encoded.' - the whole message is fixed text, with no value interpolated from the request.
Emulator: answers 400 with Code 'InvalidPaginationToken' and Message 'The passed pagination token is invalid'.
Why: clients branch on the error code, not the prose. A paginating client that retries or resets on InvalidParameterValue sees an InvalidPaginationToken it has no handler for and surfaces an unclassified failure; code-based error mapping in the SDKs resolves it to a different exception type than AWS raises.
Fix: the DescribeInstances pagination-token validation, which must classify an undecodable token as InvalidParameterValue with the base64 message rather than minting its own InvalidPaginationToken code.
Traces: ec2-page-describe-instances-tag-filtered-two-pages#task#16.

## Evidence
Replay of simparity-wire-aws-v1; both clusters verdict mismatch, expected 400 / actual 400, owned_by empty, stub_path empty.

Fixture ec2-ecc-traj-instance-reference-mistakes step task#1 (representative), divergence_key service=ec2|DescribeInstances|status=400->400|keys=$.Response.Errors.Error.Message:
  $.Response.Errors.Error.Message: value_mismatch (expected 'Invalid id: "i-07d2b6e4a9c1f3e5b"', got 'Invalid id: "i-0f3c9a1e7b2d4c6a8"')
  (Response.Errors.Error.Code matched, so only the id named in the message diverges.)

Fixture ec2-page-describe-instances-tag-filtered-two-pages step task#16, divergence_key service=ec2|DescribeInstances|status=400->400|keys=$.Response.Errors.Error.Code,$.Response.Errors.Error.Message:
  $.Response.Errors.Error.Code: value_mismatch (expected 'InvalidParameterValue', got 'InvalidPaginationToken')
  $.Response.Errors.Error.Message: value_mismatch (expected 'Not base64 encoded.', got 'The passed pagination token is invalid')

Smithy consulted: DescribeInstancesRequest.NextToken documentation; the ec2Query model binds no errors to DescribeInstances, so the codes/messages above are grounded in the recordings.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the simparity-wire-aws-v1 corpus (replay_wire_corpus).
3. Cause 1: fixture ec2-ecc-traj-instance-reference-mistakes, step task#1 - POST / with Action=DescribeInstances and the recorded InstanceId set containing a malformed id; compare $.Response.Errors.Error.Message, which must name the same id AWS names.
4. Cause 2: fixture ec2-page-describe-instances-tag-filtered-two-pages, step task#16 - POST / with Action=DescribeInstances and a NextToken that is not valid base64; compare $.Response.Errors.Error.Code (must be InvalidParameterValue) and $.Response.Errors.Error.Message (must be 'Not base64 encoded.').
