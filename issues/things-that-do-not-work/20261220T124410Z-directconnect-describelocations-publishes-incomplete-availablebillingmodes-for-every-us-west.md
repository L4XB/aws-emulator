Issue-Source: trace-sweep-divergence
Issue-Trace: directconnect-catalog-describe-locations
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: directconnect-catalog-describe-locations
Issue-Shape-Id: com.amazonaws.directconnect#OvertureService
Issue-Key: directconnect|DescribeLocations|2xx->2xx|$.locations[*]
Issue-Finder-Service: com.amazonaws.directconnect#OvertureService
Issue-Trace-Services: com.amazonaws.directconnect#OvertureService
Issue-Commit: 804fc3610c307c7d6cf9e1e3f606c103eaa222c2

# DescribeLocations publishes incomplete availableBillingModes for every us-west-2 location offering a flat-rate mode

> _Note: this issue was identified against the code base at commit `804fc3610c307c7d6cf9e1e3f606c103eaa222c2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeLocations

## Description
One cause (Cause 1 of 1): DescribeLocations answers 200 in the signed Region us-west-2, but the `availableBillingModes` it publishes for every location of that Region that offers a flat-rate billing mode disagrees with the recorded response. Eight of the Region's ten published elements diverge -- the replay cluster's key names $.locations[2] through $.locations[9] -- and the only two that match ($.locations[0] and $.locations[1], the Westin Building Exchange demarcations) are exactly the two rows that publish the usage-based mode alone and therefore render no flat-rate band at all. The fault is in the catalogued flat-rate band data, not in the per-request rendering: each diverging element is correct in its locationCode, locationName, region, availablePortSpeeds, availableProviders and availableMacSecPortSpeeds, and wrong only inside the availableBillingModes list.

AWS: recorded behavior only. The model constrains nothing here -- DescribeLocations takes smithy.api#Unit and returns Locations$locations (LocationList); AvailableBillingMode$includedRegions targets IncludedRegionList (member Region), a plain string list with no @length, no @pattern and no enum (smithy_query shape=AvailableBillingMode / IncludedRegionList), and BillingMode's value set (PayAsYouGo, FlatRateTier1..5, PortPairFlatRateTier1..5) does not say which modes a location offers or which Regions a mode's fee includes. So which Regions a tier names is published catalog data, and the recording is the only authority. The recorded element for locationCode `SNAP` (`Switch SUPERNAP 8, Las Vegas, NV`, region us-west-2) publishes a five-tier ladder whose FlatRateTier5 includedRegions are, in published order: ap-southeast-6, me-south-1, ap-southeast-7, ap-southeast-3, me-central-1, ap-southeast-5, me-west-1, ap-east-2 -- eight Regions, with me-west-1 published between ap-southeast-5 and ap-east-2. Status 200, no error code, no error message: this is a success-path body divergence, not a fault.

Emulator: the same call returns 200 with the same element, but its FlatRateTier5 includedRegions carry only seven Regions -- ap-southeast-6, me-south-1, ap-southeast-7, ap-southeast-3, me-central-1, ap-southeast-5, ap-east-2 -- omitting me-west-1 entirely. Every other member of that element (its usage-based mode on ["100G","1G","10G"], each flat-rate tier on ["10G","100G"], tiers 1-4's Region bands, the nine-name provider roster, the MACsec speeds ["100G","10G"]) matches the recording, so the omitted Region is the whole difference for that element. Because the band set is shared, the same omission is published for every us-west-2 element carrying a five-tier ladder, and the replay reports all eight flat-rate-bearing elements of the Region as diverging. Hypothesis (the cluster's detail string is truncated after the first element, so only $.locations[2] is verified value-by-value): the remaining elements diverge for the same catalogued-band reason -- the Pacific Northwest band set carried by $.locations[3..5] likewise omits me-west-1 from its own FlatRateTier5, and $.locations[9] is a row the emulator itself documents as a catalogued placeholder standing where the recording publishes a location whose identity the catalog does not hold, so that element's published identity and bands cannot match the recording at all.

Why: DescribeLocations is the catalog a client reads before CreateConnection/CreateInterconnect, and includedRegions is how a client decides whether a flat-rate fee covers the Region it intends to move data to. A client that enumerates the published bands to answer "is flat-rate transfer to me-west-1 covered at this location?" gets no for every Direct Connect location in us-west-2, where AWS answers yes at tier 5; cost-model and placement logic built on the published bands therefore picks a different location, or falls back to usage-based pricing, against the emulator and not against AWS. Code that asserts the published band set round-trips (a test pinning the catalog, or one that unions the tiers and expects every Region to be named by exactly one band) fails against the emulator only.

Fix: the service's state -- the catalogued location data, not the handler or the serializer. `DescribeLocations` itself is a pure read that renders what the store holds, and the rendering of a billing mode is derived correctly; the wrong values are written on the catalog's flat-rate band constants, so the band rows are what must be corrected (and the placeholder row standing at the Region's last published position replaced with the recorded element) for the Region's published list to match. Nothing in the request or in per-request state is involved.

Traces: directconnect-catalog-describe-locations#task#1 -- DescribeLocations in us-west-2, expected 200 / actual 200, mismatch on $.locations[2] (verified: FlatRateTier5 missing me-west-1) and on $.locations[3] through $.locations[9].

## Evidence
Fixture directconnect-catalog-describe-locations, step task#1, verdict mismatch, expected_status 200, actual_status 200.

Divergence key: service=directconnect|DescribeLocations|status=200->200|keys=$.locations[2],$.locations[3],$.locations[4],$.locations[5],$.locations[6],$.locations[7],$.locations[8],$.locations[9]

Expected $.locations[2] (locationCode SNAP, locationName "Switch SUPERNAP 8, Las Vegas, NV", region us-west-2), availableBillingModes entry billingMode=FlatRateTier5, availablePortSpeeds ["10G","100G"], includedRegions:
  ["ap-southeast-6", "me-south-1", "ap-southeast-7", "ap-southeast-3", "me-central-1", "ap-southeast-5", "me-west-1", "ap-east-2"]

Actual, same element and same billingMode:
  ["ap-southeast-6", "me-south-1", "ap-southeast-7", "ap-southeast-3", "me-central-1", "ap-southeast-5", "ap-east-2"]

Difference: me-west-1 is not published; it belongs between ap-southeast-5 and ap-east-2 in the recorded order. Tiers 1-4 of that element match the recording exactly (FlatRateTier1 ["us-west-1"]; FlatRateTier2 ["us-east-2","eu-west-1","us-east-1","us-west-2"]; FlatRateTier3 13 Regions; FlatRateTier4 9 Regions), as do PayAsYouGo on ["100G","1G","10G"], availablePortSpeeds ["100G","1G","10G"], availableMacSecPortSpeeds ["100G","10G"] and the nine-name availableProviders roster.

Scope: $.locations[0] and $.locations[1] pass -- they are the only two us-west-2 elements publishing no flat-rate mode. All eight elements that do publish one ($.locations[2]..[9]) diverge. The emulator's own band constants are shared across those rows, which is why one wrong band shows up on several elements.

No existing open issue owns this step (the replay reports owned_by empty and stub_path empty). The open directconnect issues concern other operations (CreateStack resource types, PROPERTY_VALIDATION reason text, DescribeConnections by connectionId) and do not cover DescribeLocations.

## Steps to Reproduce
1. Boot the emulator from this checkout and point an AWS SDK/CLI at it with the signed Region set to us-west-2.
2. Call DescribeLocations (no input members).
3. Read the element whose locationCode is SNAP (region us-west-2) and select its availableBillingModes entry with billingMode == "FlatRateTier5".
4. Observe includedRegions has 7 entries and does not contain "me-west-1"; the recorded AWS response publishes 8, with me-west-1 between ap-southeast-5 and ap-east-2.
5. Repeat for every element of the Region carrying availableBillingModes beyond PayAsYouGo ($.locations[2] through $.locations[9]) and compare each against the recorded response; only the two elements publishing PayAsYouGo alone match.
6. Equivalent one-shot check: replay fixture directconnect-catalog-describe-locations, step task#1.
