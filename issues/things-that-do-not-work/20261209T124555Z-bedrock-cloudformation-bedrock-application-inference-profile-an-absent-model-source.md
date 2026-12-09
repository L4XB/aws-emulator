Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock__cloudformation.deploy-application-inference-profile-absent-model-source-rejected-and-rolled-back bedrock__cloudformation.deploy-application-inference-profile-reads-back-and-is-gone-after-delete
Issue-Key: bedrock__cloudformation.deploy-application-inference-profile-absent-model-source-rejected-and-rolled-back|run#14|AssertionError|assert status == "ROLLBACK_COMPLETE", f"rejected stack ended {status!r}"
Issue-Key: bedrock__cloudformation.deploy-application-inference-profile-reads-back-and-is-gone-after-delete|run#27|AssertionError|assert models == source_models, (
Issue-Commit: 874b032cdb8ed60c425a1e1c16720db642269156

# Bedrock application inference profile: an absent model source is accepted, and a copied profile keeps only one of the source profile's model routes

> _Note: this issue was identified against the code base at commit `874b032cdb8ed60c425a1e1c16720db642269156`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateInferenceProfile

## Description
Two net-new root causes in the Bedrock + CloudFormation surface.

Cause 1 of 2: an AWS::Bedrock::ApplicationInferenceProfile whose ModelSource is absent is accepted and the stack reaches CREATE_COMPLETE.
AWS: CreateInferenceProfile requires a model source; a template that omits it makes the resource fail and the stack roll back to ROLLBACK_COMPLETE with the resource's validation reason. Recorded behavior only for the CloudFormation path; the recording shows the stack rolled back.
Emulator: the stack settles at `CREATE_COMPLETE` — the refusal never happens.
Why: a client's invalid template deploys, leaving a profile with no model source behind; the deploy reports success where AWS reports failure, so the defect is discovered only at invocation time.
Fix: the AWS::Bedrock::ApplicationInferenceProfile resource provider's property validation / the CreateInferenceProfile handler's required-member check.
Traces: bedrock__cloudformation.deploy-application-inference-profile-absent-model-source-rejected-and-rolled-back.

Cause 2 of 2: an application inference profile copied from a system-defined profile does not carry the source profile's full model list.
AWS: a profile created from a system inference profile routes to the same set of foundation-model ARNs as the source — one entry per region the system profile spans.
Emulator: the copied profile's Models list holds only the single ARN for the calling region, while the source system profile lists one per region (the recording's source listed us-east-1, us-east-2 and us-west-2).
Why: a client that reads the profile back to learn which regions/models its traffic can reach sees a one-region profile, so cross-region capacity planning and failover logic based on the profile are wrong.
Fix: the Bedrock inference-profile state/serializer — carry the source profile's full model list onto the copied application profile (GetInferenceProfile's Models projection).
Traces: bedrock__cloudformation.deploy-application-inference-profile-reads-back-and-is-gone-after-delete.

## Evidence
Cause 1 — `AssertionError: rejected stack ended 'CREATE_COMPLETE'` (expected ROLLBACK_COMPLETE).
Cause 2 — `AssertionError: copied profile routes to ['arn:aws:bedrock:us-west-2::foundation-model/amazon.nova-micro-v1:0'], the source system profile to ['arn:aws:bedrock:us-east-1::foundation-model/amazon.nova-micro-v1:0', 'arn:aws:bedrock:us-east-2::foundation-model/amazon.nova-micro-v1:0', 'arn:aws:bedrock:us-west-2::foundation-model/amazon.nova-micro-v1:0']`.

## Steps to Reproduce
1. Replay the checks in trace_ids.
2. Cause 1: CreateStack with an AWS::Bedrock::ApplicationInferenceProfile that omits ModelSource; observe CREATE_COMPLETE instead of ROLLBACK_COMPLETE.
3. Cause 2: create an application inference profile whose source is a multi-region system inference profile, then GetInferenceProfile on both and compare the Models lists.
