Issue-Source: trace-sweep-divergence
Issue-Trace: iotwireless-multicast-group-device-disassociation-listing
Issue-Step: task#9
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iotwireless-multicast-group-device-disassociation-listing iotwireless-multicast-group-device-membership iotwireless-position-estimate-lte-cell-count-bound
Issue-Shape-Id: com.amazonaws.iotwireless#iotwireless
Issue-Key: iotwireless|ListWirelessDevices|2xx->2xx|$.NextToken
Issue-Key: iotwireless|GetPositionEstimate|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.iotwireless#iotwireless
Issue-Trace-Services: com.amazonaws.iotwireless#iotwireless
Issue-Commit: a2f83cf17454d97bc6c2f0a4df57f4fce2093cc3

# iotwireless: 2 net-new causes — multicast-filtered ListWirelessDevices drops AWS's empty NextToken, and the LTE list inside the ValidationException Value segment is rendered unlike AWS

> _Note: this issue was identified against the code base at commit `a2f83cf17454d97bc6c2f0a4df57f4fce2093cc3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListWirelessDevices

## Description
Two distinct iotwireless response-body fidelity defects found by replaying the wire corpus (simparity-wire-aws-v1) against the emulator booted from this checkout. Both are 200/400-status-correct responses whose BODY diverges from the recording. Both causes are net-new and BOTH must be closed before this issue is submitted.

Cause 1 of 2: ListWirelessDevices filtered by multicastGroupId omits the NextToken member entirely, where AWS returns it present with the empty string. Fixture iotwireless-multicast-group-device-disassociation-listing, step task#9.
AWS: Smithy (services/service-com-amazonaws-iotwireless-iotwireless/smithy-model/com-amazonaws-iotwireless-iotwireless.json) — ListWirelessDevices, GET /wireless-devices, success 200, input member MulticastGroupId bound @httpQuery("multicastGroupId") (@length 0..256), output members WirelessDeviceList (WirelessDeviceStatisticsList) and NextToken (string @length 0..4096), @paginated {inputToken: NextToken, outputToken: NextToken, pageSize: MaxResults}. The model does not distinguish the filtered listing from the unfiltered one, so this is RECORDED BEHAVIOR ONLY: in the recorded 200 responses for the multicast-group membership listing (GET /wireless-devices?multicastGroupId=<id>) the body carries a NextToken member whose value is the empty string alongside WirelessDeviceList — the member is PRESENT with value "". (The unfiltered/FUOTA-filtered listings record the opposite, the member absent; that asymmetry is the recording, not a choice the emulator may make.)
Emulator: for the same request and the same HTTP 200 the replay reports `$.NextToken: missing (expected '', got None)` — the member is not serialized at all. WirelessDeviceList contents and status match; only the member's presence diverges. It reproduces on both multicast-filtered listing fixtures in the corpus, so it is the response path for this filter and not one scenario's state.
Why: a client that reads the key out of the body (a hand-written REST client, a golden-body comparison, an SDK round-trip assertion, or a paginator that distinguishes "token key present but empty" from "key absent") sees a body AWS never serves for this call; the membership listing therefore cannot be diffed against the real service, and any code branching on key presence takes the wrong arm.
Note: the RESOLVED issue 20261228T223424Z-iotwireless-listwirelessdevices-serializes-an-empty-nexttoken-instead-of.md moved this serializer the other way (it covered the unfiltered/FUOTA-filtered terminal pages, where AWS omits the member). A resolved issue does not cover this failure: the fix must keep that omission for those listings AND restore the recorded empty-string member for the multicastGroupId-filtered listing, rather than applying one blanket rule.
Fix: the ListWirelessDevices handler/response serializer in the iotwireless crate (services/service-com-amazonaws-iotwireless-iotwireless/src/ops/list_wireless_devices.rs) — the terminal-page token rendering must follow the request's filter, not a single global omit/emit choice.
Traces: iotwireless-multicast-group-device-disassociation-listing#task#9 (representative); also iotwireless-multicast-group-device-membership#task#11. Cluster key service=iotwireless|ListWirelessDevices|status=200->200|keys=$.NextToken.

Cause 2 of 2: the GetPositionEstimate LTE cell-count refusal now carries a Value '<v>' segment, but the way the offending Lte list is rendered inside it does not match AWS. Fixture iotwireless-position-estimate-lte-cell-count-bound, step task#2.
AWS: Smithy — GetPositionEstimate, POST /position-estimate, models ValidationException @httpError 400; CellTowers.Lte is a list with @length(min:1, max:16) and its member LteObj declares Mcc/Mnc/EutranCid (@required), Tac, LteLocalId, LteTimingAdvance, Rsrp, Rsrq, NrCapable (@default false), LteNmr. When the request sends more than 16 LTE cells, AWS refuses HTTP 400 ValidationException. The message's FIXED text is "1 validation error detected: Value '" … "' at '" … "' failed to satisfy constraint: Member must have length less than or equal to " … ; its VARIABLE parts are the serialized offending list (from the request), the member's wire path (cellTowers.lte) and the limit from the model (16). Recorded behavior only for the rendering of that list: each element is printed as AWS's internal struct toString — `LteObj(mcc=<Mcc>, mnc=<Mnc>, eutranCid=<EutranCid>, tac=<Tac>, lteLocalId=<LteLocalId>, lteTimingAdvance=<LteTimingAdvance>, rsrp=<Rsrp>, rsrq=<Rsrq>, nrCapable=<NrCapable>, lteNmr=<LteNmr>, nrNmr=<NrNmr>)` — in that fixed member order, with lower-camel member names, every member the request did not set printed as the literal `null`, the defaulted boolean printed as `false`, and ALL elements joined with ", " inside one pair of square brackets (the message is not truncated however long the list is). Note `nrNmr` appears in AWS's rendering although the public model's LteObj does not declare it; that is part of the recorded text.
Emulator: answers the correct 400 and the correct ValidationException code, and the replay reports only `$.message: value_mismatch` on this step — the rendered message text differs from the recording, i.e. the `Value '[...]'` segment's rendering of the LTE list is not AWS's. Status, code and member path are right; the message is the only divergence.
Why: the message is part of the refusal contract. A client or harness that asserts on AWS's exact ValidationException sentence (or that parses the offending value back out of it to show the operator which cells it sent) does not recognize the emulator's text, so a request refused for the right reason still reads as a different failure.
Fix: the shared iotwireless constraint-violation message formatter (the value-rendering half of it, reached from GetPositionEstimate's pre-handler validation — GetPositionEstimate itself is still a scaffold stub, so the refusal is produced before the handler) — structure elements inside the Value segment must be rendered in AWS's member order with `null` for unset members and the default for NrCapable, and the whole list rendered unabridged.
Note: the RESOLVED issue 20261229T213148Z-iotwireless-validationexception-message-omits-the-offending-value-v.md listed this same fixture and step while fixing the ABSENT Value segment; it is resolved and does not cover this residual rendering divergence.
Traces: iotwireless-position-estimate-lte-cell-count-bound#task#2. Cluster key service=iotwireless|GetPositionEstimate|status=400->400|keys=$.message.

## Evidence
Cause 1 — iotwireless-multicast-group-device-disassociation-listing#task#9, operation ListWirelessDevices, verdict mismatch, expected_status 200, actual_status 200.
  replay detail, verbatim: `$.NextToken: missing (expected '', got None)`
  expected (AWS recording): 200 body carries "NextToken": "" beside WirelessDeviceList
  actual (emulator): 200 body carries WirelessDeviceList only, no NextToken key
  affected_count 2 — also iotwireless-multicast-group-device-membership#task#11
  divergence_key: service=iotwireless|ListWirelessDevices|status=200->200|keys=$.NextToken

Cause 2 — iotwireless-position-estimate-lte-cell-count-bound#task#2, operation GetPositionEstimate, verdict mismatch, expected_status 400, actual_status 400.
  replay detail, verbatim: `$.message: value_mismatch (expected "1 validation error detected: Value '[LteObj(mcc=310, mnc=410, eutranCid=100000, tac=1200, lteLocalId=null, lteTimingAdvance=null, rsrp=null, rsrq=null, nrCapable=false, lteNmr=null, nrNmr=null), LteObj(mcc=310, mnc=410, eutranCid=100001, tac=1201, ...), ... ]` (the recorded expectation continues with one LteObj(...) rendering per submitted cell and closes with the member path and the length-constraint clause; the replay detail is clipped mid-value).
  The mcc/mnc/eutranCid/tac numbers shown are this fixture's request values filling the template; the requirement is the rendering form (member order, lower-camel names, `null` for unset, `false` for the NrCapable default, ", "-joined inside one bracket pair), the member path cellTowers.lte and the limit 16 from the model — not these digits.
  Status 400 and code ValidationException match; only $.message diverges.
  affected_count 1
  divergence_key: service=iotwireless|GetPositionEstimate|status=400->400|keys=$.message

## Steps to Reproduce
Boot the emulator from this checkout and replay the simparity-wire-aws-v1 iotwireless fixtures, or drive the data listener directly:

Cause 1: create a multicast group and associate one or more wireless devices with it, then GET /wireless-devices?multicastGroupId=<groupId> (ListWirelessDevices filtered by the group), including after disassociating a device. AWS: HTTP 200 whose body contains WirelessDeviceList and "NextToken": "". Emulator: HTTP 200 whose body contains WirelessDeviceList and no NextToken key. Equivalently replay iotwireless-multicast-group-device-disassociation-listing step task#9 (and iotwireless-multicast-group-device-membership step task#11) and observe the $.NextToken mismatch. Check that the unfiltered listing still omits the member, so the fix does not regress 20261228T223424Z.

Cause 2: POST /position-estimate with CellTowers.Lte carrying more than 16 LteObj entries (the fixture sends sequential entries with Mcc=310, Mnc=410, increasing EutranCid/Tac and no optional members). AWS: HTTP 400 ValidationException whose message is "1 validation error detected: Value '[LteObj(mcc=..., mnc=..., eutranCid=..., tac=..., lteLocalId=null, lteTimingAdvance=null, rsrp=null, rsrq=null, nrCapable=false, lteNmr=null, nrNmr=null), ...]' at 'cellTowers.lte' failed to satisfy constraint: Member must have length less than or equal to 16", with every submitted cell rendered. Emulator: HTTP 400 ValidationException with a differently rendered message. Equivalently replay iotwireless-position-estimate-lte-cell-count-bound step task#2 and diff $.message.
