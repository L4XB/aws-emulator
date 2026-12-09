Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3.s3-oc-create-bucket-object-writer-public-read-rejected-by-block-public-access
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3.s3-oc-create-bucket-object-writer-public-read-rejected-by-block-public-access|run#5|AssertionError|assert (code, message) == (_WANT_CODE, _WANT_MESSAGE), (
Issue-Commit: e1a7eeb88bd8dde6ae97876240aa4b601f8ad9f2

# s3 CreateBucket with a public canned ACL is refused AccessDenied with the PutBucketAcl Block-Public-Acls sentence instead of InvalidBucketAclWithBlockPublicAccessError

> _Note: this issue was identified against the code base at commit `e1a7eeb88bd8dde6ae97876240aa4b601f8ad9f2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateBucket

## Description
Cause 1 of 1: CreateBucket that names a public canned ACL while the new bucket's default Block Public Access posture is in force is refused under the wrong error code and the wrong message. Failing check: s3.s3-oc-create-bucket-object-writer-public-read-rejected-by-block-public-access.

AWS: Smithy com.amazonaws.s3#CreateBucket models input members ACL (target BucketCannedACL, header x-amz-acl) and ObjectOwnership (target ObjectOwnership, header x-amz-object-ownership), and models only BucketAlreadyExists and BucketAlreadyOwnedByYou as errors — so this refusal is NOT modeled and is recorded behavior only. The recording shows that a CreateBucket carrying ObjectOwnership=ObjectWriter together with a public canned ACL (ACL=public-read) is refused by Block Public Access, not by Object Ownership, and that the refusal carries error code `InvalidBucketAclWithBlockPublicAccessError` with the message `Bucket cannot have public ACLs set with BlockPublicAccess enabled`. That message is entirely FIXED text: it names no bucket, no principal, no action and no setting, so there is nothing in it taken from the request or from state. Hypothesis: AWS serves this client-class refusal with HTTP 400 (the recording asserts only the code and message, so the status is not established by it). The recording further requires that the refused create leaves no bucket behind (HeadBucket after the refusal finds nothing) and that the same create with ACL=private succeeds and reads back GetBucketOwnershipControls Rules == [ObjectWriter].

Emulator: the create is refused, but with code `AccessDenied` and the IAM-style, request-and-state-interpolated sentence `User: arn:aws:iam::<account>:user/<user> is not authorized to perform: s3:PutBucketAcl on resource: "arn:aws:s3:::<bucket>" because public ACLs are prevented by the BlockPublicAcls setting in S3 Block Public Access.` (the replayed run shows `('AccessDenied', 'User: arn:aws:iam::000000000000:user/emulator is not authorized to perform: s3:PutBucketAcl on resource: "arn:aws:s3:::sim2real-oc-cbbpa-509e544778ad" because public ACLs are prevented by the BlockPublicAcls setting in S3 Block Public Access.')`; the account id, user name and bucket name there are per-run values, the divergence is the code and the shape of the sentence). The handler reaches this by routing the create through the shared ACL-bearing-write guardrail: services/service-com-amazonaws-s3-amazons3/src/ops/create_bucket.rs lines 632-671 call crate::service::object_write::public_acl_refusal with crate::state::block_public_acls_denial(&caller.arn, PUT_BUCKET_ACL_ACTION, &resource) as the refusal text — i.e. CreateBucket borrows the PutBucketAcl-on-an-existing-bucket refusal instead of serving its own.

Why: a client that branches on the error code cannot tell a Block-Public-Access rejection of its create from an IAM authorization failure. `AccessDenied` tells an operator that the caller's policy is missing s3:PutBucketAcl and sends them to fix IAM permissions, when the actual and only fix is to stop asking for a public ACL (or to relax BlockPublicAcls). Infrastructure tooling and CDK/Terraform-style error mapping keyed on `InvalidBucketAclWithBlockPublicAccessError` never matches, so a deterministic, retry-pointless rejection is reported as a permissions problem and may be retried or escalated wrongly.

Fix: the Block Public Access gate inside the CreateBucket handler's validation path — it must answer CreateBucket's own refusal (code InvalidBucketAclWithBlockPublicAccessError, fixed message `Bucket cannot have public ACLs set with BlockPublicAccess enabled`) rather than delegating to the shared PutBucketAcl public-ACL denial text; the existing ordering (refuse before the bucket is recorded, so nothing is created) is correct and must be kept, as must the ACL=private positive path that leaves GetBucketOwnershipControls reporting ObjectWriter. No open issue covers this: a keyword search of the open issues for 'BlockPublicAcls' and 'ownership' returns nothing, and the nearest neighbours (20261103T080052Z-s3control-s3-policy-enforcement-and-batch-operations-diverge.md and 20261124T090456Z-s3control-the-modeled-accountid-host-prefix-is-unserved.md) are about ACCOUNT-level BlockPublicPolicy/RestrictPublicBuckets reached through s3control, not about CreateBucket's refusal wording.

Traces: s3.s3-oc-create-bucket-object-writer-public-read-rejected-by-block-public-access; emulator code at services/service-com-amazonaws-s3-amazons3/src/ops/create_bucket.rs:632-671.

## Evidence
Failing check (verdict: mismatch): s3.s3-oc-create-bucket-object-writer-public-read-rejected-by-block-public-access

Replay output:
  AssertionError: a public ACL with ACLs enabled must be refused by Block Public Access; got ('AccessDenied', 'User: arn:aws:iam::000000000000:user/emulator is not authorized to perform: s3:PutBucketAcl on resource: "arn:aws:s3:::sim2real-oc-cbbpa-509e544778ad" because public ACLs are prevented by the BlockPublicAcls setting in S3 Block Public Access.')

Expected per the recording:
  error code    = InvalidBucketAclWithBlockPublicAccessError
  error message = Bucket cannot have public ACLs set with BlockPublicAccess enabled   (fixed text in full; no variable parts)
  and then: HeadBucket on the requested name finds nothing (the refused create created no bucket); CreateBucket of the same name with ObjectOwnership=ObjectWriter and ACL=private succeeds and GetBucketOwnershipControls reports Rules == [ObjectWriter].

Actual from the emulator:
  error code    = AccessDenied
  error message = the IAM-authorization sentence for s3:PutBucketAcl quoted above, whose variable parts (caller ARN, bucket ARN) are filled from the request and the emulator's identity — AWS's message for this class has no variable parts at all.

The assertion fails at the first comparison, so the later HeadBucket-absence and ACL=private positive-control assertions in the same check were not reached.

Emulator source carrying the divergence: services/service-com-amazonaws-s3-amazons3/src/ops/create_bucket.rs:632-671 — the create's public-ACL gate calls crate::service::object_write::public_acl_refusal with crate::state::block_public_acls_denial(&caller.arn, PUT_BUCKET_ACL_ACTION, &resource), i.e. the PutBucketAcl refusal text, as CreateBucket's own refusal.

## Steps to Reproduce
Boot the emulator and replay s3.s3-oc-create-bucket-object-writer-public-read-rejected-by-block-public-access from suite simparity-behavioral-aws-v1, or by hand against the emulator's S3 endpoint:
1. Pick an unused bucket name <b>.
2. s3.create_bucket(Bucket=<b>, ObjectOwnership='ObjectWriter', ACL='public-read') (plus CreateBucketConfiguration={'LocationConstraint': <region>} in any region other than us-east-1).
   AWS: refused with Error.Code 'InvalidBucketAclWithBlockPublicAccessError' and Error.Message 'Bucket cannot have public ACLs set with BlockPublicAccess enabled'.
   Emulator: refused with Error.Code 'AccessDenied' and an IAM-style message naming the caller ARN, s3:PutBucketAcl, the bucket ARN and the BlockPublicAcls setting.
3. s3.head_bucket(Bucket=<b>) — must report the bucket does not exist (404 / NoSuchBucket), confirming the refused create wrote nothing.
4. s3.create_bucket(Bucket=<b>, ObjectOwnership='ObjectWriter', ACL='private') — must succeed; s3.get_bucket_ownership_controls(Bucket=<b>) must report OwnershipControls.Rules == [{'ObjectOwnership': 'ObjectWriter'}].
