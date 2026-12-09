Issue-Source: trace-sweep-divergence
Issue-Trace: deadline-fleet-update-and-list
Issue-Step: task#9
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: deadline-fleet-update-and-list deadline-service-managed-fleet-persistent-volume-listing deadline-queue-get-and-update
Issue-Shape-Id: com.amazonaws.deadline#Deadline
Issue-Key: deadline|GetFleet|2xx->2xx|$.arn
Issue-Key: deadline|GetFleet|2xx->2xx|$.capabilities
Issue-Key: deadline|GetFleet|2xx->2xx|$.configuration.customerManaged.tagPropagationMode
Issue-Key: deadline|GetFleet|2xx->2xx|$.description
Issue-Key: deadline|GetQueue|2xx->2xx|$.arn
Issue-Key: deadline|GetQueue|2xx->2xx|$.schedulingConfiguration
Issue-Commit: ac8c51a0194ad48869d0c02e9625331baa973d48

# deadline fleet capabilities and queue schedulingConfiguration are never returned

> _Note: this issue was identified against the code base at commit `ac8c51a0194ad48869d0c02e9625331baa973d48`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetFleet

## Description
Three failing clusters in which a read drops a whole modeled sub-structure of the resource. All three must be closed.

Cause 1 of 3: GetFleet omits `capabilities` and the customerManaged configuration's `tagPropagationMode`.
AWS: Smithy GetFleet output declares capabilities (FleetCapabilities) and configuration (FleetConfiguration, required). For a customer-managed fleet created with worker capabilities, AWS returns capabilities as the fleet's amounts/attributes requirement set - amounts entries {name, min, max} such as amount.worker.vcpu and amount.worker.memory, and attributes entries {name, values} such as attr.worker.os.family and attr.worker.cpu.arch - echoing the capabilities the fleet was created with. configuration.customerManaged also carries tagPropagationMode, whose value for a fleet created without tag propagation is 'NO_PROPAGATION'. The member names and the enum value are fixed; the amounts/attributes themselves come from the fleet's own configuration.
Emulator: GetFleet returns neither - both keys are absent.
Why: capabilities is what a worker agent and a scheduler match a job's host requirements against; with no capabilities a client cannot tell what the fleet can run, and a round-trip of CreateFleet -> GetFleet -> UpdateFleet loses the fleet's requirement set and its tag-propagation setting.
Fix: the fleet state must retain the capabilities and tagPropagationMode supplied at create/update, and GetFleet's output assembly must serialize them.
Traces: deadline-fleet-update-and-list#task#9 (ListFleets shows the same tagPropagationMode gap at deadline-fleet-update-and-list#task#6, filed with the arn issue).

Cause 2 of 3: the same GetFleet omission on a service-managed fleet, which additionally drops `description`.
AWS: capabilities for a service-managed fleet includes the storage amounts the service derives from the fleet's instance configuration (amount.worker.storage.root.sizegib / .iops / .throughputmib, each with its min) alongside the vcpu/memory amounts and the os-family/cpu-arch attributes. `description` has model @length min 0, so a fleet created with no description reports the EMPTY STRING, not an absent member.
Emulator: capabilities and description are both absent.
Why: as cause 1; plus a client reading fleet['description'] gets a KeyError where AWS gives "".
Fix: the same GetFleet assembly, including the derived service-managed storage amounts and the empty-string description default.
Traces: deadline-service-managed-fleet-persistent-volume-listing#task#6.

Cause 3 of 3: GetQueue omits `schedulingConfiguration`.
AWS: Smithy GetQueue output declares schedulingConfiguration (SchedulingConfiguration). A queue created with the default scheduling mode reports it as {'priorityFifo': {}} - the member is present with the active mode as an empty structure, which is how a client learns which scheduling discipline the queue uses.
Emulator: the key is absent from GetQueue's reply.
Why: a client cannot read back the queue's scheduling mode, so a get-modify-put of a queue drops it and nothing can confirm the queue is priority-FIFO scheduled.
Fix: the queue state must hold the scheduling configuration (defaulting to priorityFifo) and GetQueue's output assembly must serialize it.
Traces: deadline-queue-get-and-update#task#3 (also task#5 and task#8 of the same fixture).

## Evidence
Cause 1 - deadline-fleet-update-and-list#task#9 (GetFleet, 200 vs 200):
  $.configuration.customerManaged.tagPropagationMode expected 'NO_PROPAGATION', got None
  $.capabilities expected {'amounts': [{'name': 'amount.worker.vcpu', 'min': 1.0, 'max': 4.0}, {'name': 'amount.worker.memory', 'min': 1024.0, 'max': 8192.0}], 'attributes': [{'name': 'attr.worker.os.family', 'values': ['linux']}, {'name': 'attr.worker.cpu.arch', 'values': ['x86_64']}]}, got None
  $.arn missing
Cause 2 - deadline-service-managed-fleet-persistent-volume-listing#task#6 (GetFleet):
  $.capabilities expected amounts [amount.worker.vcpu 2-4, amount.worker.memory 4096-8192, amount.worker.storage.root.sizegib min 250, amount.worker.storage.root.iops min 3000, amount.worker.storage.root.throughputmib min 125] + attributes [attr.worker.os.family ['linux'], attr.worker.cpu.arch ['x86_64']], got None
  $.description expected '' (empty string), got None
  $.arn missing
Cause 3 - deadline-queue-get-and-update#task#3 (GetQueue):
  $.schedulingConfiguration expected {'priorityFifo': {}}, got None
  $.arn missing
All three matched on status (200). The numeric amounts above are the fleets' own configured requirements, not literals of one run.

## Steps to Reproduce
Cause 1: CreateFarm; CreateFleet (customer-managed, with worker capabilities amount.worker.vcpu 1-4, amount.worker.memory 1024-8192, attr.worker.os.family linux, attr.worker.cpu.arch x86_64, no tag propagation); GetFleet - capabilities and configuration.customerManaged.tagPropagationMode are absent.
Cause 2: CreateFarm; CreateFleet (service-managed EC2 with a root volume), wait ACTIVE; GetFleet - capabilities and description are absent.
Cause 3: CreateFarm; CreateQueue with default scheduling; GetQueue - schedulingConfiguration is absent.
