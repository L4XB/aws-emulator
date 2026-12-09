Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.op-contract-enableFastLaunch
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.op-contract-enableFastLaunch|run#15|AssertionError|assert nf_code == "InvalidRequest", f"expected InvalidRequest, got {nf_code}"
Issue-Commit: c77974b65db1f43df6da3b09963fe0a64796a729

# EnableFastLaunch on an image id that names no AMI answers InvalidAMIID.NotFound instead of InvalidRequest with the Fast Launch "is not valid" message

> _Note: this issue was identified against the code base at commit `c77974b65db1f43df6da3b09963fe0a64796a729`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
EnableFastLaunch

## Description
One net-new root cause (Cause 1 of 1), grounded in the failing check ec2.op-contract-enableFastLaunch.

Cause 1 of 1: EnableFastLaunch misclassifies an unresolvable ImageId as a generic AMI-lookup failure instead of as a Fast Launch request refusal.

AWS: Smithy (com.amazonaws.ec2#AmazonEC2, EnableFastLaunch) models input ImageId (target ImageId, required) and declares errors == [] — EC2 refusals are ec2Query wire codes, documented rather than modeled, so the recorded behavior is the requirement. For EnableFastLaunch the recording shows AWS folding image resolution into the operation's own request validation: an ImageId that resolves to no image is refused HTTP 400 with error code `InvalidRequest` and the message `Can't enable EC2 Fast Launch. Image ID: <ImageId> is not valid.` In that message the fixed text is `Can't enable EC2 Fast Launch. Image ID: ` and ` is not valid.`; the only variable part is the image id taken verbatim from the request's ImageId member (in the recording, the all-zero placeholder `ami-00000000000000000`). This is the same refusal class the operation uses for its other request-level rejection — a non-Windows AMI is refused `InvalidRequest` with `Can't enable EC2 Fast Launch. EC2 Fast Launch is only available for the Windows operating system platform.` — and the emulator already answers that one correctly, as well as the DryRun path (`DryRunOperation` / `Request would have succeeded, but DryRun flag is set.`), so only the unknown-image branch diverges.

Emulator: the call is refused with error code `InvalidAMIID.NotFound` — the generic EC2 AMI-lookup code — rather than `InvalidRequest`, and therefore cannot be carrying AWS's Fast Launch message either. Replay output: `AssertionError: expected InvalidRequest, got InvalidAMIID.NotFound`.

Why: a client that distinguishes "this request is not a valid Fast Launch request" (InvalidRequest, non-retryable, surfaced to the operator together with the Fast Launch explanation) from "this AMI id does not exist" (InvalidAMIID.NotFound, which callers commonly treat as an image-propagation/eventual-consistency condition and retry, or route into AMI-cleanup logic) takes the wrong branch: error-code-keyed handlers and retry policies see an AMI-not-found condition where AWS reports a rejected Fast Launch request, and the operator-facing message loses the Fast Launch wording entirely.

Fix: the ImageId resolution/validation branch of the EnableFastLaunch handler (services/service-com-amazonaws-ec2-amazonec2/src/ops/enable_fast_launch.rs) — an ImageId that resolves to no image must be refused with code `InvalidRequest` and the message template above (image id interpolated from the request), not delegated to the shared AMI-lookup not-found refusal. Note the two already-fixed issues 20261022T235108Z-ec2-sql-ha-application-status-check-fast-launch.md (DisableFastLaunch and eight other operations answering NotImplemented) and 20261030T063325Z-ec2-vpc-verified-access-public-ipv4-pool-and.md (DescribeFastLaunchImages refusing a valid read) touch the fast-launch family but neither carries this operation or this refusal: EnableFastLaunch is implemented here and its DryRun and non-Windows paths pass, so this is a net-new defect and not a reopen of either.

Traces: ec2.op-contract-enableFastLaunch (assertion at check line 50, after the DryRun and non-Windows-platform refusals passed).

## Evidence
Failing check ec2.op-contract-enableFastLaunch, verdict mismatch.

Expected (AWS, as pinned by the check): calling ec2:EnableFastLaunch with ImageId='ami-00000000000000000' is refused with Error.Code == 'InvalidRequest' and Error.Message == "Can't enable EC2 Fast Launch. Image ID: ami-00000000000000000 is not valid." (fixed text plus the request's ImageId).

Actual (emulator): Error.Code == 'InvalidAMIID.NotFound'.

Replay output:
  File "check_ec2_op_contract_enableFastLaunch.py", line 50, in run
    assert nf_code == "InvalidRequest", f"expected InvalidRequest, got {nf_code}"
  AssertionError: expected InvalidRequest, got InvalidAMIID.NotFound

Passing control points in the same check (so the divergence is isolated to the unknown-image branch): EnableFastLaunch(ImageId=<owned AMI>, DryRun=True) -> DryRunOperation / 'Request would have succeeded, but DryRun flag is set.'; EnableFastLaunch(ImageId=<owned non-Windows AMI>) -> InvalidRequest / "Can't enable EC2 Fast Launch. EC2 Fast Launch is only available for the Windows operating system platform."; DescribeFastLaunchImages(ImageIds=[<that AMI>]) -> empty FastLaunchImages.

## Steps to Reproduce
1. Replay the behavioral check ec2.op-contract-enableFastLaunch against the emulator.
2. Minimal repro: create a 1 GiB gp3 volume, snapshot it, and ec2:RegisterImage a minimal x86_64 HVM AMI from that snapshot (no Platform, i.e. Linux/UNIX). Confirm ec2:EnableFastLaunch(ImageId=<that AMI>, DryRun=True) answers DryRunOperation and ec2:EnableFastLaunch(ImageId=<that AMI>) answers InvalidRequest with the Windows-only message.
3. Call ec2:EnableFastLaunch(ImageId='ami-00000000000000000').
4. Observe the refusal carries Code 'InvalidAMIID.NotFound'; AWS answers Code 'InvalidRequest' with the message "Can't enable EC2 Fast Launch. Image ID: ami-00000000000000000 is not valid."
