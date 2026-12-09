Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.checkip-address-authorizes-as-a-32-ingress-source-and-a-repeat-is-refused ec2.instance-type-offerings-unissued-next-token-rejected ec2.volume-modifications-page-size-below-five-rejected
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.checkip-address-authorizes-as-a-32-ingress-source-and-a-repeat-is-refused|run#2|AssertionError|assert resp.status_code == 200, f"the address host answered {resp.status_code}"
Issue-Key: ec2.instance-type-offerings-unissued-next-token-rejected|run#10|AssertionError|assert code == "InvalidPaginationToken.Malformed", f"an unissued NextToken answered {code!r}"
Issue-Key: ec2.volume-modifications-page-size-below-five-rejected|_refusal#12|AssertionError|raise AssertionError(f"expected the call to be refused, but it answered {result!r}")
Issue-Commit: 790678ceb6030621ceab3857d3e9679dc94ad01f

# ec2: 3 net-new causes — the checkip.amazonaws.com public-address host answers 404, DescribeInstanceTypeOfferings drops the .Malformed suffix on an unissued NextToken, and DescribeVolumesModifications accepts MaxResults below the floor

> _Note: this issue was identified against the code base at commit `790678ceb6030621ceab3857d3e9679dc94ad01f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeVolumesModifications

## Description
Three distinct net-new root causes in the EC2 slice. None of the three failing checks is marked ALREADY FILED or OWNED by an open issue; the nearest open pagination/refusal bundles (20261117T185234Z-ec2-10-net-new-refusal-message-causes-associatesubnetcidrblock.md, 20261117T185234Z-ec2-7-net-new-over-permissive-causes-describeaddressesattribute.md) do not carry these replay keys.

Cause 1 of 3: the documented public-address host is not served.
AWS: recorded behavior only — https://checkip.amazonaws.com/ answers HTTP 200 with a body that is exactly one canonical IPv4 dotted quad followed by a single newline (the caller's public address), which customers paste straight into a security-group /32 ingress rule (documented in the AWS Tools for PowerShell security-group guide). The body is a per-run value; the requirement is the status, the single-dotted-quad-plus-newline body shape, and that the address parses as a canonical IPv4.
Emulator: the endpoint answers HTTP 404 with no address body, so the check fails at the first assertion.
Why: a client following the documented procedure to discover its own address gets no address at all, so it cannot build the /32 ingress rule — and any script that pipes this host's output into AuthorizeSecurityGroupIngress breaks before it reaches EC2.
Fix: the emulator component that serves the non-API AWS-owned public-address host alongside the EC2 service — it must route https://checkip.amazonaws.com/ to a handler returning 200 and the caller's address plus a newline. (This is an endpoint the emulator is reached on and answers; it is not a runner-side network failure.)
Traces: ec2.checkip-address-authorizes-as-a-32-ingress-source-and-a-repeat-is-refused

Cause 2 of 3: DescribeInstanceTypeOfferings refuses an unissued NextToken with the wrong error code.
AWS: recorded behavior only for the code (the EC2 model declares no errors on the operation; Smithy: DescribeInstanceTypeOfferings input NextToken targets NextToken, MaxResults targets DITOMaxResults @range min 5 max 1000). A NextToken the service never issued is refused with HTTP 400, error code `InvalidPaginationToken.Malformed` and message `Unable to parse NextToken` — both are fixed text with no variable part.
Emulator: the call is refused, but the error code is `InvalidPaginationToken` — the `.Malformed` qualifier is missing.
Why: EC2 clients and SDK retry/branching logic key on the full dotted error code; a caller that distinguishes a malformed token (restart the listing) from other pagination failures never matches `InvalidPaginationToken.Malformed` and falls through to generic error handling.
Fix: the DescribeInstanceTypeOfferings handler's NextToken validation (the error code it emits for an unparseable token).
Traces: ec2.instance-type-offerings-unissued-next-token-rejected

Cause 3 of 3: DescribeVolumesModifications accepts a MaxResults below the service floor instead of refusing it.
AWS: recorded behavior only — the EC2 model types DescribeVolumesModifications.MaxResults as a plain Integer with no @range, and the service enforces the floor at runtime: MaxResults=4 is refused with HTTP 400, error code `InvalidParameterValue` and message `Value ( 4 ) for parameter MaxResults is invalid. Expecting a value greater than 5.` — fixed text `Value ( ` / ` ) for parameter MaxResults is invalid. Expecting a value greater than 5.` with the rejected value taken from the request. (Sibling operations state the same floor in the model: DescribeInstanceTypeOfferings' DITOMaxResults and GetTransitGatewayMulticastDomainAssociations' TransitGatewayMaxResults are both @range min 5 max 1000.)
Emulator: the call succeeds with HTTP 200 and returns a VolumesModifications page (one modification row in the recorded run), so the refusal never happens.
Why: the request is over-permissive — a client probing the page-size floor, or one that accidentally passes a too-small MaxResults, gets a silent success in the emulator and a 400 against AWS, so code validated here fails in production.
Fix: input validation in the DescribeVolumesModifications handler (reject MaxResults below the floor before listing).
Traces: ec2.volume-modifications-page-size-below-five-rejected

## Evidence
Cause 1 — expected: GET https://checkip.amazonaws.com/ -> 200 with body matching `(?:[0-9]{1,3}\.){3}[0-9]{1,3}\n`. Actual: AssertionError: the address host answered 404.

Cause 2 — expected: (code, message) == ('InvalidPaginationToken.Malformed', 'Unable to parse NextToken') for describe_instance_type_offerings(MaxResults=5, NextToken='not-a-token', LocationType='availability-zone', Filters=[instance-type in t3.micro/t3.small/t3.medium]). Actual: AssertionError: an unissued NextToken answered 'InvalidPaginationToken'.

Cause 3 — expected: describe_volumes_modifications(Filters=[volume-id=<own volume>], MaxResults=4) refused with ('InvalidParameterValue', 'Value ( 4 ) for parameter MaxResults is invalid. Expecting a value greater than 5.'). Actual: HTTP 200 — AssertionError: expected the call to be refused, but it answered {'VolumesModifications': [{'VolumeId': 'vol-...', 'ModificationState': 'modifying', 'TargetSize': 2, ...}], 'ResponseMetadata': {'HTTPStatusCode': 200, ...}} (the volume id, sizes and timestamps are per-run values; the 200 instead of a 400 refusal is the divergence).

## Steps to Reproduce
1. Replay the behavioral suite and re-run the checks listed in trace_ids.
2. Cause 1: GET https://checkip.amazonaws.com/ against the emulator and observe 404 instead of 200 with one dotted quad plus a newline.
3. Cause 2: call ec2 DescribeInstanceTypeOfferings(LocationType='availability-zone', MaxResults=5, NextToken='not-a-token') and read the error code — it is 'InvalidPaginationToken', not 'InvalidPaginationToken.Malformed'.
4. Cause 3: CreateVolume (gp3, Size=1), wait for available, ModifyVolume(Size=2), then call DescribeVolumesModifications(Filters=[{'Name':'volume-id','Values':[<vol>]}], MaxResults=4) — it returns 200 instead of InvalidParameterValue.
