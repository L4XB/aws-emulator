Issue-Source: trace-sweep-divergence
Issue-Trace: networkmonitor-create-monitor-destination-port-bounds
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: networkmonitor-create-monitor-destination-port-bounds networkmonitor-create-monitor-packet-size-bounds networkmonitor-create-probe-destination-length-bounds networkmonitor-create-probe-tag-key-length-bounds networkmonitor-create-probe-packet-size-bounds
Issue-Shape-Id: com.amazonaws.networkmonitor#NetworkMonitor
Issue-Key: networkmonitor|CreateMonitor|4xx->4xx|$.message
Issue-Key: networkmonitor|CreateMonitor|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: networkmonitor|CreateProbe|4xx->4xx|$.message
Issue-Key: networkmonitor|CreateProbe|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: networkmonitor|CreateProbe|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.networkmonitor#NetworkMonitor
Issue-Trace-Services: com.amazonaws.networkmonitor#NetworkMonitor
Issue-Commit: 7c892294bcdec5c957f6d59b92db7685bc78928a

# CreateMonitor and CreateProbe resolve subnets and monitors before validating the probe body, and refuse valid bodies as BadRequestException

> _Note: this issue was identified against the code base at commit `7c892294bcdec5c957f6d59b92db7685bc78928a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateMonitor

## Description
Five causes, all of one fault family: for a CreateMonitor/CreateProbe request that is bad in some way, the emulator picks the WRONG verdict, because it orders request-body validation against resource resolution (EC2 subnet lookup, monitor lookup) differently from AWS, and because its pre-handler body check rejects probe field values AWS accepts, using an error type this service does not model at all.

Cause 1 of 5 — CreateMonitor: an out-of-bounds probe field (probes[].destinationPort / probes[].packetSize) is reported as a subnet failure instead of a body failure.
AWS: rejects the request body before it resolves probes[].sourceArn against EC2, answering HTTP 400 with the message 'Invalid request body' (fixed text, no variable parts). Smithy: CreateMonitor.probes -> CreateMonitorProbeInputList, member ProbeInput.destinationPort target Port @range(min:0,max:65536), ProbeInput.packetSize target PacketSize @range(min:56,max:8500); doc: 'destinationPort ... must be a number between 1 and 65536', 'packetSize ... must be a number between 56 and 8500'. Status/message taken from the recorded response.
Emulator: HTTP 400 with x-amzn-errortype ValidationException and message 'The specified subnet subnet-0f00000000000000d does not exist or could not be found.' — i.e. it accepted the out-of-range value and failed on the subnet instead. The subnet id in that message is a value from the request, not part of the template ('The specified subnet <subnetId> does not exist or could not be found.').
Why: a client that sends a malformed probe is told its subnet does not exist. It will chase an EC2/VPC problem that does not exist and never correct the field it actually got wrong; code that keys on the error message to re-prompt for a port/packet size never fires.
Fix: CreateMonitor's validation/handler ordering — the body verdict must be reached before probes[].sourceArn is resolved against EC2.
Traces: networkmonitor-create-monitor-destination-port-bounds#task#4 (cluster also covers networkmonitor-create-monitor-packet-size-bounds#task#2).

Cause 2 of 5 — CreateMonitor: the 'destinationPort only for TCP' rule is pre-empted by the same subnet lookup.
AWS: HTTP 400 with the message 'Destination port should only be provided for TCP protocol.' — all fixed text, no variable parts. Smithy states the rule in prose only (ProbeInput.destinationPort: 'This is required only if the protocol is TCP'; ProbeInput.protocol: 'must be either TCP or ICMP'); the status and message are the recorded response's.
Emulator: HTTP 400 ValidationException 'The specified subnet <subnetId> does not exist or could not be found.' — same precedence defect: the semantic port/protocol rule (crate::state::validate_probe_spec) runs only after crate::state::resolve_source_subnet.
Why: a client that attached a port to an ICMP probe is told the wrong thing and cannot discover the real rule from the response.
Fix: same ordering fix in CreateMonitor's handler; the probe-spec rules must be judged on the request alone, before EC2 is consulted.
Traces: networkmonitor-create-monitor-destination-port-bounds#task#5 (cluster also covers #task#6).

Cause 3 of 5 — CreateProbe: a malformed probe.destination is reported as a missing monitor.
AWS: HTTP 400 with message 'destination must be a valid IPv4 or IPv6 address: [<destination>]' — fixed text 'destination must be a valid IPv4 or IPv6 address: [' + the destination value sent in the request + ']'. Smithy: ProbeInput.destination target Destination @length(1..255), doc 'The destination IP address. This must be either IPV4 or IPV6.' (the address-format rule is prose/recorded only); CreateProbe models ValidationException (400) and ResourceNotFoundException (404).
Emulator: HTTP 404 with x-amzn-errortype ResourceNotFoundException and message 'No existing monitor found for account <accountId> and monitorName <monitorName>.' — the monitor existence check (create_probe.rs, store.monitor(...).is_none()) runs before crate::state::validate_probe_spec, so the body verdict never happens. Status diverges too: 400 expected, 404 returned.
Why: a retry loop that treats 404 as 'create the monitor first' will create a monitor and then fail again forever, because the real fault is the destination field. The status class is also wrong, so client-side retry/abort classification is wrong.
Fix: CreateProbe's handler ordering — validate the probe body before resolving monitorName in state.
Traces: networkmonitor-create-probe-destination-length-bounds#task#2 (cluster also covers #task#3 and networkmonitor-create-probe-tag-key-length-bounds#task#1, #task#2).

Cause 4 of 5 — CreateProbe: a probe body AWS accepts is refused with an unmodeled BadRequestException.
AWS: accepts the body and answers on the resource instead — HTTP 404, message 'No existing monitor found for account <accountId> and monitorName <monitorName>.' (fixed text around the account id and monitor name taken from the caller identity and the request). Smithy: ProbeInput.packetSize @range(min:56,max:8500) — the bound values are INSIDE the range, so a boundary packetSize is a valid body.
Emulator: HTTP 400 with x-amzn-errortype 'BadRequestException' and message 'Invalid request body'. BadRequestException is not a member of this service's error set at all (model errors for CreateProbe: AccessDeniedException 403, InternalServerException 500, ResourceNotFoundException 404, ServiceQuotaExceededException 402, ThrottlingException 429, ValidationException 400), so no generated SDK can model it. Hypothesis: the pre-handler constraint check treats the @range bounds as exclusive, so boundary-legal packet sizes are refused.
Why: a client probing the documented packet-size limits gets a 400 with an error type its SDK cannot deserialize, instead of creating the probe (or learning the monitor is absent). Boundary values AWS supports become unusable.
Fix: the CreateProbe input validation (range bound inclusivity) and the error envelope it raises — a client-side body refusal for this service is the modeled ValidationException, never BadRequestException.
Traces: networkmonitor-create-probe-packet-size-bounds#task#3.

Cause 5 of 5 — CreateProbe: the same over-strict body refusal masks the subnet error.
AWS: HTTP 400, message 'The specified subnet <subnetId> does not exist or could not be found.' — fixed text with the subnet id taken from probe.sourceArn.
Emulator: HTTP 400, x-amzn-errortype BadRequestException, message 'Invalid request body' — the body is refused before the sourceArn is resolved, so the caller never learns the subnet is the problem.
Why: the status matches by accident but the error type and message are both wrong, so a client cannot distinguish 'fix your subnet' from 'fix your body'.
Fix: same as cause 4 (input validation bounds + modeled error envelope); once the body is accepted the subnet resolution message must surface.
Traces: networkmonitor-create-probe-packet-size-bounds#task#7.

## Evidence
Cause 1: fixture networkmonitor-create-monitor-destination-port-bounds step task#4 — expected 400 / $.message 'Invalid request body'; actual 400 / x-amzn-errortype ValidationException / $.message 'The specified subnet subnet-0f00000000000000d does not exist or could not be found.' (cluster: networkmonitor-create-monitor-packet-size-bounds#task#2).
Cause 2: networkmonitor-create-monitor-destination-port-bounds task#5 — expected $.message 'Destination port should only be provided for TCP protocol.'; actual 'The specified subnet subnet-0f00000000000000d does not exist or could not be found.' (cluster: #task#6).
Cause 3: networkmonitor-create-probe-destination-length-bounds task#2 — expected status 400 / $.message 'destination must be a valid IPv4 or IPv6 address: [d]'; actual status 404 / x-amzn-errortype ResourceNotFoundException / $.message 'No existing monitor found for account 000000000000 and monitorName sim2real-probe-nwm-dst-absent-b3c04ff2.' (cluster: #task#3, networkmonitor-create-probe-tag-key-length-bounds#task#1 and #task#2).
Cause 4: networkmonitor-create-probe-packet-size-bounds task#3 — expected status 404 / $.message 'No existing monitor found for account 000000000000 and monitorName sim2real-probe-nwm-pkt-absent-14f1ee7f.'; actual status 400 / x-amzn-errortype BadRequestException / $.message 'Invalid request body'.
Cause 5: networkmonitor-create-probe-packet-size-bounds task#7 — expected $.message 'The specified subnet subnet-0f1e2d3c4b5a69788 does not exist or could not be found.'; actual x-amzn-errortype BadRequestException / $.message 'Invalid request body'.
Code: services/service-com-amazonaws-networkmonitor-networkmonitor/src/ops/create_monitor.rs lines 328-332 resolve every probes[].sourceArn against EC2, while validate_probe_spec only runs at lines 388-395; src/ops/create_probe.rs line 301 resolves the subnet and lines 319-328 return ResourceNotFoundException before validate_probe_spec at line 334.

## Steps to Reproduce
1. git clone the repo, boot the emulator, replay the wire corpus (replay_wire_corpus).
2. Cause 1/2: POST /monitors (CreateMonitor) with a probes[] entry whose destinationPort or packetSize is outside the modeled range, or whose destinationPort is set with protocol ICMP, naming a subnet the emulator's EC2 does not hold — fixtures networkmonitor-create-monitor-destination-port-bounds steps task#4/task#5 and networkmonitor-create-monitor-packet-size-bounds task#2.
3. Cause 3: POST /monitors/{monitorName}/probes (CreateProbe) naming a monitor that does not exist AND a probe.destination that is not an IPv4/IPv6 address — fixture networkmonitor-create-probe-destination-length-bounds task#2.
4. Cause 4/5: CreateProbe with a boundary-legal probe.packetSize (56 / 8500) against an absent monitor, then against an absent subnet — fixture networkmonitor-create-probe-packet-size-bounds steps task#3 and task#7.
5. Compare status, x-amzn-errortype and $.message against the recorded responses.
