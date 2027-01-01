Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.ena-queue-count-above-m8idn-12xlarge-interface-maximum-rejected ec2.ena-queue-count-above-the-interface-and-card-maximums-rejected-while-both-maximums-launch ec2.ena-queue-sum-above-m8idn-4xlarge-card-pool-rejected
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.ena-queue-count-above-m8idn-12xlarge-interface-maximum-rejected|run#4|AssertionError|assert card.get("DefaultEnaQueueCountPerInterface") == _DEFAULT_PER_INTERFACE, (
Issue-Key: ec2.ena-queue-count-above-the-interface-and-card-maximums-rejected-while-both-maximums-launch|_refusal#11|AssertionError|raise AssertionError(f"the launch was expected to be refused but was accepted: {answer!r}")
Issue-Key: ec2.ena-queue-sum-above-m8idn-4xlarge-card-pool-rejected|_refused#30|AssertionError|raise AssertionError(f"a launch past the ENA queue limit was accepted: {len(ids)} instance(s)")
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: b4a6bdc44de4faa63044279b35b8fd6cb05dd644

# ec2: 2 net-new ENA-queue causes — DescribeInstanceTypes publishes the wrong per-interface ENA queue default for m8idn.12xlarge, and RunInstances accepts a launch whose per-card queue sum exceeds the network card pool

> _Note: this issue was identified against the code base at commit `b4a6bdc44de4faa63044279b35b8fd6cb05dd644`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeInstanceTypes

## Description
Two net-new causes in the emulator's flexible-ENA-queue support: the instance-type catalog publishes a wrong per-interface queue default, and RunInstances performs no per-network-card queue-pool validation at all so an over-pool launch is accepted. Both are ec2 and both live in the same ENA-queue feature, so they are bundled; a fixer must close BOTH causes before submitting.

Cause 1 of 2: DescribeInstanceTypes reports DefaultEnaQueueCountPerInterface = 8 for m8idn.12xlarge where AWS publishes 16.
AWS: Smithy: DescribeInstanceTypes -> InstanceTypeInfo.NetworkInfo (NetworkInfo$NetworkCards -> NetworkCardInfoList of NetworkCardInfo), whose member NetworkCardInfo$DefaultEnaQueueCountPerInterface (xmlName defaultEnaQueueCountPerInterface, integer) is documented "The default number of the ENA queues for each interface.", beside NetworkCardInfo$MaximumEnaQueueCountPerInterface and NetworkCardInfo$MaximumEnaQueueCount. The model states no per-type value, so recorded/published behavior only: for m8idn.12xlarge AWS publishes a per-interface ENA queue default of 16 (per-interface maximum 64). The call succeeds in both cases — this is a response-content divergence, not a refusal.
Emulator: the NetworkCards entry for m8idn.12xlarge carries DefaultEnaQueueCountPerInterface = 8.
Why: the catalog is the only published source a client has for how many queues an interface gets when EnaQueueCount is omitted, and for sizing a launch against the per-interface and per-card maxima. A client that reads 8 provisions half the queues AWS would give it, and any capacity plan or validation derived from the default (default x interface count against the card pool) is computed from the wrong number.
Fix: the DescribeInstanceTypes handler's instance-type catalog — the per-network-card ENA queue metadata for m8idn.12xlarge (DefaultEnaQueueCountPerInterface) in the instance-type data the operation serves.
Traces: failing check ec2.ena-queue-count-above-m8idn-12xlarge-interface-maximum-rejected (the check never reaches its refusal assertion; it fails on the catalog read-back first).

Cause 2 of 2: RunInstances accepts a launch whose summed EnaQueueCount on one network card exceeds that card's queue pool, instead of refusing it.
AWS: Smithy: RunInstances$NetworkInterfaces -> InstanceNetworkInterfaceSpecificationList, each InstanceNetworkInterfaceSpecification carrying DeviceIndex, NetworkCardIndex and the requested ENA queue count; the per-card pool itself is published as NetworkCardInfo$MaximumEnaQueueCount. The model states no numeric bound, so recorded behavior only: when the sum of the requested ENA queue counts over all interfaces placed on one network card exceeds that card's pool, AWS refuses the whole launch with HTTP 400, Code 'InvalidParameterValue', Message 'The sum of ENA queue counts for all interfaces on network card <cardIndex> exceeds the maximum allowed value of <max>' — fixed text 'The sum of ENA queue counts for all interfaces on network card ' and ' exceeds the maximum allowed value of '; the variable parts are the network card index taken from the request's interface specifications and that card's queue-pool maximum published for the requested instance type (64 for both m8i.4xlarge and m8idn.4xlarge, whose per-interface maximum is 16). No instance is launched.
Emulator: the launch is accepted. RunInstances answers HTTP 200 with a reservation and the instances attached (the m8i.4xlarge reservation comes back with NetworkInterfaces whose Attachment carries EnaQueueCount 16 on NetworkCardIndex 0), and for m8idn.4xlarge one instance is created. No refusal of any kind is raised, so neither the status, the code nor the message exists to compare.
Why: the client is told a launch AWS refuses succeeded, and is billed for and left holding instances whose interface/queue layout cannot exist on real AWS. Capacity planning and any pre-flight that relies on this refusal to discover the card pool silently passes, and code written against the emulator breaks the first time it runs against AWS.
Fix: RunInstances' network-interface request validation — add the per-network-card queue-pool check (sum of requested EnaQueueCount per NetworkCardIndex against NetworkCardInfo.MaximumEnaQueueCount for the requested instance type) in the operation's handler/validation, refusing with InvalidParameterValue and AWS's sentence before any instance is created.
Traces: failing checks ec2.ena-queue-count-above-the-interface-and-card-maximums-rejected-while-both-maximums-launch (m8i.4xlarge: 4 interfaces at the 16-queue per-interface maximum plus a 5th interface with 1 queue, i.e. 65 on a 64-queue card) and ec2.ena-queue-sum-above-m8idn-4xlarge-card-pool-rejected (m8idn.4xlarge: the same over-pool sum, 1 instance launched).

Related but NOT covering these: the open issues 20261229T034022Z-ec2-runinstances-network-interface-and-ena-queue-validation.md, 20261228T162551Z-ec2-7-net-new-causes-per-network-card.md, 20261224T112456Z-ec2-runinstances-ena-queue-limits-and-dryrun-ordering.md, 20261223T050836Z-ec2-ena-queue-limits-unenforced-runinstances-accepts-per.md and 20261218T114440Z-ec2-flexible-ena-queues-describeinstancetypes-omits-the-ena.md all describe ENA-queue gaps, but the replay reports all three checks above as unowned, so none of them carries these replay keys.

## Evidence
Cause 1 — check ec2.ena-queue-count-above-m8idn-12xlarge-interface-maximum-rejected:
AssertionError: m8idn.12xlarge reports a per-interface default of 8, documented as 16
  (assertion: card.get("DefaultEnaQueueCountPerInterface") == 16, read from DescribeInstanceTypes -> InstanceTypeInfo.NetworkInfo.NetworkCards[]). Expected DefaultEnaQueueCountPerInterface 16; actual 8. The check's documented per-interface maximum for the type is 64.

Cause 2 — check ec2.ena-queue-count-above-the-interface-and-card-maximums-rejected-while-both-maximums-launch (m8i.4xlarge, per-interface max 16, card pool 64):
AssertionError: the launch was expected to be refused but was accepted: {'ReservationId': 'r-...', 'OwnerId': '...', 'Instances': [{'NetworkInterfaces': [{'Attachment': {'DeviceIndex': 0, 'NetworkCardIndex': 0, 'EnaQueueCount': 16, ...}}, ...]}]}
Expected: HTTP 400, Code 'InvalidParameterValue', Message 'The sum of ENA queue counts for all interfaces on network card 0 exceeds the maximum allowed value of 64' and no instance created. Actual: HTTP 200 with a reservation and the instances attached.

Cause 2 — check ec2.ena-queue-sum-above-m8idn-4xlarge-card-pool-rejected (m8idn.4xlarge, per-interface max 16, card pool 64, 4 interfaces at the pool plus an over-pool request):
AssertionError: a launch past the ENA queue limit was accepted: 1 instance(s)
Expected: HTTP 400, Code 'InvalidParameterValue', Message 'The sum of ENA queue counts for all interfaces on network card 0 exceeds the maximum allowed value of 64'. Actual: RunInstances succeeded and returned 1 instance.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay the simparity-behavioral-aws-v1 suite (run_behavioral_suite).
3. Cause 1: call DescribeInstanceTypes for m8idn.12xlarge and read InstanceTypeInfo.NetworkInfo.NetworkCards[0].DefaultEnaQueueCountPerInterface — it is 8, AWS publishes 16. Check: ec2.ena-queue-count-above-m8idn-12xlarge-interface-maximum-rejected.
4. Cause 2: create a VPC/subnet, then call RunInstances for m8i.4xlarge with five NetworkInterfaces all on NetworkCardIndex 0 — four at the per-interface maximum of 16 ENA queues and one at 1 queue (65 queues on a 64-queue card). The call is accepted and returns a reservation; AWS refuses it with 400 InvalidParameterValue 'The sum of ENA queue counts for all interfaces on network card 0 exceeds the maximum allowed value of 64'. Checks: ec2.ena-queue-count-above-the-interface-and-card-maximums-rejected-while-both-maximums-launch and ec2.ena-queue-sum-above-m8idn-4xlarge-card-pool-rejected (same shape on m8idn.4xlarge).
