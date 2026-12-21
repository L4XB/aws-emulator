Issue-Source: trace-sweep-divergence
Issue-Trace: networkmanager-customer-gateway-association-lifecycle
Issue-Step: task#19
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: networkmanager-customer-gateway-association-lifecycle
Issue-Shape-Id: com.amazonaws.networkmanager#NetworkManager
Issue-Key: networkmanager|AssociateCustomerGateway|4xx->4xx|$.Message
Issue-Key: networkmanager|AssociateCustomerGateway|4xx->4xx|$.Reason
Issue-Key: networkmanager|AssociateCustomerGateway|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: networkmanager|AssociateCustomerGateway|4xx->4xx|status
Issue-Key: networkmanager|DisassociateCustomerGateway|4xx->4xx|$.ResourceId
Issue-Finder-Service: com.amazonaws.networkmanager#NetworkManager
Issue-Trace-Services: com.amazonaws.networkmanager#NetworkManager
Issue-Commit: 8affe03053d82e2979b1fa891b4685678fbfc287

# networkmanager customer gateway association errors use the wrong exception shape and resource id

> _Note: this issue was identified against the code base at commit `8affe03053d82e2979b1fa891b4685678fbfc287`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociateCustomerGateway

## Description
The emulator's customer-gateway association error path in NetworkManager is wrong in two independent ways: re-associating an already-associated customer gateway is reported with the wrong exception shape/status/message, and the ResourceNotFoundException raised for an unknown association reports a composite key as its ResourceId instead of the resource's own identifier. 2 causes.

Cause 1 of 2: AssociateCustomerGateway for a customer gateway that is already associated must be refused as ValidationException, not ConflictException.
AWS: Smithy: AssociateCustomerGateway errors include both ValidationException (@httpError 400) and ConflictException (@httpError 409); ValidationException members are Message (required), Reason (ValidationExceptionReason enum: UnknownOperation|CannotParse|FieldValidationFailed|Other), Fields, ReasonCode. The recorded response shows AWS classifying an already-associated customer gateway as a 400 ValidationException whose Reason is "Other" and whose Message is "Customer gateway <customerGatewayArn> has already been associated." — the fixed text is "Customer gateway " ... " has already been associated." and the single variable part is the CustomerGatewayArn taken verbatim from the request (the recording's arn:aws:ec2:us-west-2:000000000000:customer-gateway/cgw-00000000000000091 is just that run's value, not part of the template).
Emulator: answers HTTP 409 with x-amzn-errortype: ConflictException, no Reason member at all, and the message "customer gateway <arn> is already associated with device <deviceId> and link <linkId>" — lowercase, differently worded, and leaking the owning device/link ids.
Why: a client that branches on the modeled ValidationException (or on HTTP 400 plus Reason == "Other") never sees this refusal; it surfaces as a conflict/retryable condition instead of an input-validation failure, and code reading ValidationException.Reason gets a null. Error-message assertions and user-facing text also differ.
Fix: the AssociateCustomerGateway handler's duplicate-association check — it must raise the service's ValidationException (400, Reason "Other", AWS's message template) rather than ConflictException.
Traces: networkmanager-customer-gateway-association-lifecycle#task#19 (expected 400, got 409).

Cause 2 of 2: DisassociateCustomerGateway's ResourceNotFoundException reports a composite "<globalNetworkId>/<customerGatewayArn>" ResourceId.
AWS: Smithy: DisassociateCustomerGateway binds GlobalNetworkId and CustomerGatewayArn as @httpLabel members and models ResourceNotFoundException (@httpError 404) with required Message, ResourceId and ResourceType. The recording shows ResourceId carrying the customer gateway ARN alone — i.e. the identifier of the resource that was not found, taken from the request's CustomerGatewayArn label — with GlobalNetworkId not folded into it.
Emulator: returns the correct 404 and ResourceType but sets ResourceId to the concatenation of the global network id and the ARN, e.g. "<globalNetworkId>/<customerGatewayArn>" — its internal association lookup key rather than the resource identifier.
Why: ResourceId is the documented, required handle a client uses to report or retry against the missing resource; a composite key is not a valid customer gateway ARN, so any client that echoes it, logs it, or feeds it back into another call (EC2 DescribeCustomerGateways, a retry of the disassociate) works with an identifier that names nothing.
Fix: the DisassociateCustomerGateway handler's not-found path (the error construction, where the state-map lookup key is reused as ResourceId) — populate ResourceId from the request's CustomerGatewayArn only.
Traces: networkmanager-customer-gateway-association-lifecycle#task#22 ($.ResourceId value_mismatch).

## Evidence
Replay of trace set simparity-wire-aws-v1 (57 fixtures, 522 steps).

Cause 1 — fixture networkmanager-customer-gateway-association-lifecycle, step task#19, operation AssociateCustomerGateway:
  status: expected 400, got 409
  $.Message: expected 'Customer gateway arn:aws:ec2:us-west-2:000000000000:customer-gateway/cgw-00000000000000091 has already been associated.', got 'customer gateway arn:aws:ec2:us-west-2:000000000000:customer-gateway/cgw-00000000000000091 is already associated with device device-00000000000000003 and link link-00000000000000005'
  $.Reason: missing (expected 'Other', got None)
  $headers.x-amzn-errortype: expected the modeled ValidationException shape, got 'ConflictException'
  Model: AssociateCustomerGateway errors = [AccessDenied 403, Conflict 409, InternalServer 500, ResourceNotFound 404, ServiceQuotaExceeded 402, Throttling 429, Validation 400]; ValidationException.Reason enum = UnknownOperation|CannotParse|FieldValidationFailed|Other.

Cause 2 — fixture networkmanager-customer-gateway-association-lifecycle, step task#22, operation DisassociateCustomerGateway:
  status 404 matched; $.ResourceId: expected 'arn:aws:ec2:us-west-2:000000000000:customer-gateway/cgw-00000000000000091', got 'global-network-00000000000000001/arn:aws:ec2:us-west-2:000000000000:customer-gateway/cgw-00000000000000091'
  Model: ResourceNotFoundException requires Message, ResourceId, ResourceType; DisassociateCustomerGateway takes GlobalNetworkId and CustomerGatewayArn as separate @httpLabel members.

The ARNs, device/link ids and global network id above are this run's generated values; the requirement is the shape, status, error code and message template, not those literals.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay fixture networkmanager-customer-gateway-association-lifecycle from trace set simparity-wire-aws-v1.
3. Cause 1 — step task#19: create a global network, device and link, call AssociateCustomerGateway for a customer gateway ARN, then call AssociateCustomerGateway again with the same CustomerGatewayArn. Expect HTTP 400 / ValidationException with Reason "Other" and Message "Customer gateway <arn> has already been associated."; observe HTTP 409 / ConflictException with a lowercase message naming the owning device and link and no Reason member.
4. Cause 2 — step task#22: call DisassociateCustomerGateway for a CustomerGatewayArn that has no association in that global network. Expect HTTP 404 ResourceNotFoundException whose ResourceId is the customer gateway ARN alone; observe ResourceId set to "<globalNetworkId>/<customerGatewayArn>".
