Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ds.connector-smart-card-toggle-and-dual-stack-upgrade ds.delete-ad-assessment-never-started-id-accepted ds.disable-radius-without-radius-configured-rejected
Issue-Shape-Id: com.amazonaws.directoryservice#DirectoryService_20150416
Issue-Key: ds.connector-smart-card-toggle-and-dual-stack-upgrade|run#12|AssertionError|assert managed.get("NetworkType", "IPv4") == "IPv4", (
Issue-Key: directory-service|DeleteADAssessment|EntityDoesNotExistException
Issue-Key: ds.disable-radius-without-radius-configured-rejected|run#10|AssertionError|assert (code, message) == (
Issue-Commit: f435937e472eb25d0a2cdcf033226b58357f9309

# ds: 3 net-new causes — an omitted NetworkType defaults to Dual-stack, DeleteADAssessment refuses a never-started id, and DisableRadius's not-enabled sentence is emulator-authored

> _Note: this issue was identified against the code base at commit `f435937e472eb25d0a2cdcf033226b58357f9309`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteADAssessment

## Description
Three net-new, independent behavioral root causes in the Directory Service (ds) control plane, found by replaying suite simparity-behavioral-aws-v1 against this checkout. They sit in three different places (CreateMicrosoftAD's NetworkType default, DeleteADAssessment's existence gate, DisableRadius's refusal message) and a fixer must close ALL THREE before submitting.

--------------------------------------------------------------------
Cause 1 of 3 — a directory created WITHOUT NetworkType is reported as 'Dual-stack' when its subnets happen to carry an IPv6 block; the documented default is never Dual-stack.

AWS: Smithy: CreateMicrosoftAD.NetworkType is an OPTIONAL member targeting the NetworkType enum, whose values are exactly ["Dual-stack", "IPv4", "IPv6"]. Its own documentation states the default: "The network type for your domain. The default value is IPv4 or IPv6 based on the provided subnet capabilities." The default is therefore one of the two SINGLE-family values — IPv4 or IPv6 — and never the dual value; 'Dual-stack' is a state a directory only reaches when the request asks for it, or later through UpdateDirectorySetup(UpdateType=NETWORK, NetworkUpdateSettings={NetworkType: Dual-stack}). DirectoryDescription.NetworkType ("The network type of the directory.") is what DescribeDirectories reports it back on, and DirectoryDescription.DnsIpv6Addrs is only populated for a directory that actually serves DNS over IPv6. Recorded behavior: for a CreateMicrosoftAD placed in subnets that each carry BOTH an IPv4 CidrBlock and an Ipv6CidrBlock, and that names no NetworkType, the directory settles Active reporting NetworkType 'IPv4' and no DnsIpv6Addrs.
Emulator: for exactly that request the settled DescribeDirectories record reports NetworkType 'Dual-stack'. The handler stores the request's member verbatim (network_type: input.network_type) and the read path then derives the reported value from the resolved subnets' capabilities (crate::state::Directory::reported_network_type), so a subnet pair that is dual-capable is reported as a Dual-stack directory. That inference produces a value the documented default rule cannot produce at all.
Why: 'Dual-stack' is the observable signal a client uses to decide that the directory answers DNS on IPv6 and that the IPv6 upgrade has already been applied. A client that reads NetworkType to decide whether to call UpdateDirectorySetup for the NETWORK upgrade skips it, then finds no DnsIpv6Addrs to resolve against; a client that pins its IPv6 firewalling to the reported network type opens rules for an address family the directory does not serve. It also makes the upgrade itself unobservable: the before and after states are indistinguishable.
Fix: the directory read path's network-type projection — CreateMicrosoftAD must record the requested NetworkType (or, where none is named, the single-family default chosen from the subnets' capabilities, i.e. IPv4 where the subnets have IPv4 capability and IPv6 only where they are IPv6-only), and the describe projection must report that recorded value rather than re-deriving a dual value from subnet capabilities. See services/service-com-amazonaws-directoryservice-directoryservice-20150416/src/ops/create_microsoft_ad.rs around lines 426-433 and crate::state::Directory::reported_network_type in src/state.rs.
Traces: ds.connector-smart-card-toggle-and-dual-stack-upgrade (assertion: "a directory created without NetworkType reports 'Dual-stack', expected IPv4").

--------------------------------------------------------------------
Cause 2 of 3 — DeleteADAssessment refuses a well-formed assessment id the account never started, instead of accepting it and echoing the id.

AWS: recorded behavior only for the acceptance. Smithy: DeleteADAssessment takes AssessmentId @required with @pattern ^da-[0-9a-f]{18}$, returns DeleteADAssessmentResult{AssessmentId} and models ClientException / EntityDoesNotExistException / InvalidParameterException / ServiceException / UnsupportedOperationException (all client errors HTTP 400). The recording shows the delete of a well-formed id that this account never started answered 200 with AssessmentId echoing the id that was passed — i.e. the delete is tolerant of an absent record — while DescribeADAssessment on the same id is refused EntityDoesNotExistException both before and after that delete, with the message "Assessment Id " <assessment id> " does not exist." followed by the envelope's " : RequestId: " <request id> (fixed text as quoted; the only variable parts are the id, taken from the request, and the per-run request id). Only an id OUTSIDE the modeled pattern is refused, by validation, with ValidationException "1 validation error detected: Value '" <value> "' at 'assessmentId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^da-[0-9a-f]{18}$".
Emulator: DeleteADAssessment(AssessmentId=<well-formed id no assessment of this account holds>) is refused HTTP 400 EntityDoesNotExistException "Assessment Id da-0f1e2d3c4b5a697887 does not exist. : RequestId: ..." — the handler gates the delete on store.assessments.get(&input.assessment_id) and converts the miss into a refusal. The DescribeADAssessment legs of the same check pass, so the wording is right; it is the DELETE's existence gate that AWS does not have.
Why: the delete is the teardown path. A client that reconciles or cleans up assessments (or retries a delete whose first attempt already succeeded) gets a hard 400 where AWS returns 200, so idempotent teardown and "delete if present" reconcilers abort instead of converging. Because the call is refused, nothing downstream of it in a client's flow — including the pattern-validation refusal for a malformed id, which this replay never reached — is exercised either.
Fix: DeleteADAssessment's handler must not refuse an absent record: drop the EntityDoesNotExistException gate on the store lookup and answer 200 echoing the requested AssessmentId when no record is held (the UnsupportedOperationException gate for a system-initiated assessment still applies to records that ARE held). services/service-com-amazonaws-directoryservice-directoryservice-20150416/src/ops/delete_ad_assessment.rs, lines 159-192.
Traces: ds.delete-ad-assessment-never-started-id-accepted.

--------------------------------------------------------------------
Cause 3 of 3 — DisableRadius's "RADIUS is not configured" refusal is an emulator-authored sentence instead of AWS's text.

AWS: Smithy: DisableRadius takes DirectoryId @required @pattern ^d-[0-9a-f]{10}$, has an empty output, and models ClientException / EntityDoesNotExistException (client, HTTP 400) and ServiceException. Calling it on an Active directory that never had RADIUS configured is refused with ClientException and HTTP 400. Message template — fixed text: "Cannot disable as radius is not enabled for directory " <directory id> "." then the envelope's " : RequestId: " <request id>; the ONLY variable parts are the directory id, taken verbatim from the request, and the per-run request id. The leading "Cannot disable", the absence of a colon after "directory", and the terminating full stop are all fixed text.
Emulator: the error code (ClientException) and the HTTP 400 are right, but the message is "Could not disable radius as it is not enabled for directory: d-003ba5fe5a : RequestId: ..." — "Could not disable radius as it is not enabled" instead of "Cannot disable as radius is not enabled", an extra colon after "directory", and no terminating full stop. The sentence comes from the shared builder crate::state::radius_not_enabled, called from the handler's directory.radius.is_none() branch.
Why: ClientException is this family's catch-all class — the same code covers several unrelated refusals — so the MESSAGE is the only signal a caller has to tell "there is no RADIUS configuration to withdraw" (benign, treat the disable as already done) apart from the other ClientException cases. A client matching AWS's sentence never matches, so an idempotent "ensure RADIUS off" step fails instead of converging. The rest of the check's contract holds: the directory stays Active, reports neither RadiusSettings nor RadiusStatus after the refusal, and still accepts tagging.
Fix: DisableRadius's refusal branch / the shared message builder it calls — emit AWS's sentence. services/service-com-amazonaws-directoryservice-directoryservice-20150416/src/ops/disable_radius.rs lines 171-176 and crate::state::radius_not_enabled in src/state.rs.

Note: none of the three is covered by an open ds issue. 20261102T102235Z-ds-eight-refusal-messages-are-emulator-authored-instead.md records the same CLASS of defect as cause 3 for eight OTHER refusal sites (ShareDirectory, certificates, conditional forwarders, trusts, DescribeDirectories, EnableLDAPS) and names none of the check ids above; 20261209T114707Z-ds-read-responses-omit-members-the-recorded-wire.md covers other read-projection members, not NetworkType's default.
Traces: ds.disable-radius-without-radius-configured-rejected.

## Evidence
Behavioral replay of suite simparity-behavioral-aws-v1 against this checkout (ds: 152/164 passed). Expected = AWS, actual = emulator. RequestIds, directory ids, host, port and timestamps are per-run values and are not part of any requirement.

Cause 1 — ds.connector-smart-card-toggle-and-dual-stack-upgrade [mismatch]
  Setup: a VPC with an IPv6 block; subnets each created with BOTH CidrBlock and Ipv6CidrBlock; CreateMicrosoftAD(Name, ShortName, Password, Description, Edition=Standard, VpcSettings={VpcId, SubnetIds=<pair>}, Tags) — NetworkType is NOT named.
  Poll DescribeDirectories until Stage == 'Active', then read NetworkType.
  expected: NetworkType == 'IPv4' (and DnsIpv6Addrs absent/empty)
  actual:   NetworkType == 'Dual-stack'
  Failure: AssertionError: a directory created without NetworkType reports 'Dual-stack', expected IPv4 (check line 230).
  Model: CreateMicrosoftADRequest.NetworkType doc — "The default value is IPv4 or IPv6 based on the provided subnet capabilities"; NetworkType enum values ["Dual-stack","IPv4","IPv6"]. Code: src/ops/create_microsoft_ad.rs:433 stores `network_type: input.network_type` with the comment at 426-432 delegating the default to `Directory::reported_network_type`.
  Downstream (not reached, same check): after UpdateDirectorySetup(UpdateType='NETWORK', NetworkUpdateSettings={NetworkType:'Dual-stack'}) the directory must report Dual-stack, keep its IPv4 DnsIpAddrs unchanged, and publish one DnsIpv6Addrs entry per domain controller inside the VPC's own IPv6 block.

Cause 2 — ds.delete-ad-assessment-never-started-id-accepted [error]
  AssessmentId used: a well-formed id matching ^da-[0-9a-f]{18}$ that this account never started.
  Legs that PASS: DescribeADAssessment(<that id>) -> 400 EntityDoesNotExistException "Assessment Id <id> does not exist. : RequestId: <rid>"; ListADAssessments does not name it.
  expected: DeleteADAssessment(AssessmentId=<that id>) -> HTTP 200, body {"AssessmentId": "<that id>"} (the id echoed back)
  actual:   HTTP 400 EntityDoesNotExistException — botocore.errorfactory.EntityDoesNotExistException: An error occurred (EntityDoesNotExistException) when calling the DeleteADAssessment operation: Assessment Id da-0f1e2d3c4b5a697887 does not exist. : RequestId: <rid>
  The id in that message is the value from the request; the message WORDING is correct, the refusal itself is the defect.
  Code: src/ops/delete_ad_assessment.rs:159-163 — `store.assessments.get(&input.assessment_id).ok_or_else(|| ...EntityDoesNotExistException(...no_such_assessment...))?`.
  Not reached because of the above: DeleteADAssessment on an id OUTSIDE the pattern must answer ValidationException "1 validation error detected: Value '<value>' at 'assessmentId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^da-[0-9a-f]{18}$".

Cause 3 — ds.disable-radius-without-radius-configured-rejected [mismatch]
  Setup: CreateMicrosoftAD(Edition=Standard) in a private VPC, polled to Stage 'Active'; the directory reports neither RadiusSettings nor RadiusStatus. Then DisableRadius(DirectoryId=<that directory>).
  Error code: ClientException — matches. HTTP 400 — matches. Only Error.Message diverges:
  expected: "Cannot disable as radius is not enabled for directory <directory id>. : RequestId: <rid>"
  actual:   "Could not disable radius as it is not enabled for directory: d-003ba5fe5a : RequestId: <rid>"
  Fixed text diverging: "Cannot disable as radius is not enabled" vs "Could not disable radius as it is not enabled"; the added ":" after "directory"; the missing terminating ".". The only request-derived value is the directory id.
  Legs that PASS in the same check: the directory stays Active after the refusal, still reports no RadiusSettings/RadiusStatus, DisableRadius on a never-created directory answers EntityDoesNotExistException "Directory: '<id>' does not exist. : RequestId: <rid>", and the AddTags/ListTags control round-trips.
  Code: src/ops/disable_radius.rs:171-176 calls `crate::state::radius_not_enabled(&input.directory_id)`.

## Steps to Reproduce
0. Clone this checkout and replay suite simparity-behavioral-aws-v1 against the booted emulator (the three checks below are the grounding ones).

Cause 1 — ds.connector-smart-card-toggle-and-dual-stack-upgrade:
1. ec2:CreateVpc with an IPv4 CIDR and an Amazon-provided IPv6 block; create two subnets in two Availability Zones, each with BOTH CidrBlock and Ipv6CidrBlock.
2. ds:CreateMicrosoftAD(Name=<fqdn>, ShortName=<netbios>, Password=<policy-conformant>, Edition='Standard', VpcSettings={VpcId, SubnetIds=[<the two subnets>]}) — do NOT pass NetworkType.
3. Poll ds:DescribeDirectories(DirectoryIds=[<new id>]) until Stage=='Active' and read NetworkType: the emulator reports 'Dual-stack'; AWS reports the single-family default 'IPv4' and publishes no DnsIpv6Addrs.
4. Then ds:UpdateDirectorySetup(DirectoryId=<id>, UpdateType='NETWORK', NetworkUpdateSettings={NetworkType:'Dual-stack'}) and re-read: only now may NetworkType be 'Dual-stack', with DnsIpAddrs unchanged and one IPv6 DNS address per controller inside the VPC's IPv6 block.

Cause 2 — ds.delete-ad-assessment-never-started-id-accepted:
5. Pick an AssessmentId matching ^da-[0-9a-f]{18}$ that no assessment of the account holds (e.g. one never produced by StartADAssessment).
6. ds:DescribeADAssessment(AssessmentId=<that id>) — 400 EntityDoesNotExistException "Assessment Id <id> does not exist." (already correct); ds:ListADAssessments does not name it.
7. ds:DeleteADAssessment(AssessmentId=<that id>) — the emulator answers 400 EntityDoesNotExistException; AWS answers 200 with AssessmentId echoing the requested id.
8. Repeat step 6 (still absent) and then ds:DeleteADAssessment(AssessmentId='da-0f1e2d3c4b5a69788z') — an id one character outside the hex alphabet must be refused ValidationException with the pattern sentence quoted in the description.

Cause 3 — ds.disable-radius-without-radius-configured-rejected:
9. ec2:CreateVpc + two subnets in two zones; ds:CreateMicrosoftAD(Edition='Standard', VpcSettings={...}); poll DescribeDirectories to Stage=='Active'. Never call EnableRadius.
10. ds:DisableRadius(DirectoryId=<that directory>) and read Error.Code / Error.Message: code ClientException and HTTP 400 are right; the message must be "Cannot disable as radius is not enabled for directory <directory id>. : RequestId: <rid>" and is instead "Could not disable radius as it is not enabled for directory: <directory id> : RequestId: <rid>".
11. Confirm the rest still holds: the directory remains Active with no RadiusSettings/RadiusStatus, and DisableRadius on a well-formed id no directory holds answers EntityDoesNotExistException "Directory: '<id>' does not exist.".
