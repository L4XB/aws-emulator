Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-instance-event-notification-attributes-register-deregister
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-instance-event-notification-attributes-register-deregister ec2-instance-event-notification-attributes-registration
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DeregisterInstanceEventNotificationAttributes|2xx->2xx|$.DeregisterInstanceEventNotificationAttributesResponse.instanceTagAttribute.instanceTagKeySet
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: f0df583143ba196cef2d241bd4f844f29d457a52

# ec2 DeregisterInstanceEventNotificationAttributes answers with an empty instanceTagKeySet

> _Note: this issue was identified against the code base at commit `f0df583143ba196cef2d241bd4f844f29d457a52`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeregisterInstanceEventNotificationAttributes

## Description
Cause 1 of 1: the DeregisterInstanceEventNotificationAttributes response omits the tag keys.
AWS: the operation returns InstanceTagAttribute (ec2#InstanceTagNotificationAttribute) whose instanceTagKeySet member is documented as 'The registered tag keys' and whose result member is documented as 'The resulting set of tag keys'; the model states nothing more, so the recording is the authority — recorded behavior only. The recording shows the response carrying instanceTagAttribute.instanceTagKeySet with one item, namely the tag key the request deregistered (the request's own tag key, a value taken from the request, not a fixed string). The fixed part of the response is the instanceTagAttribute/instanceTagKeySet/item element structure; the variable part is the key name itself.
Emulator: answers HTTP 200 with instanceTagAttribute present but instanceTagKeySet serialized as an empty value (''), i.e. no item element at all. The handler returns the registration that REMAINS after the removal (services/service-com-amazonaws-ec2-amazonec2/src/ops/deregister_instance_event_notification_attributes.rs, the Ok(...) at the end of handle(), which builds the output from `left` — the post-removal registration), so when the deregistered key was the only registered key the set is empty.
Why: a client that reads the deregistered keys back from the response (to confirm which keys the call took effect on, or to log them) sees nothing, and an SDK model binding that expects a non-empty list gets an empty string where a list element is expected — a shape divergence inside a 200 response, so the client has no error to react to.
Fix: the DeregisterInstanceEventNotificationAttributes handler's response construction (it must report the tag keys the recording shows for this response rather than the remaining registration); the state transition itself (removing the key from the Region's registration) is correct.
Traces: ec2-instance-event-notification-attributes-register-deregister#task#3 (representative; the same cluster also covers ec2-instance-event-notification-attributes-registration#task#3).
No open issue owns this replay key (the replay reports no owner, and no open issue mentions InstanceEventNotification at all).

## Evidence
Fixture ec2-instance-event-notification-attributes-register-deregister, step task#3 (cluster also contains ec2-instance-event-notification-attributes-registration#task#3): expected HTTP 200, got HTTP 200, but
$.DeregisterInstanceEventNotificationAttributesResponse.instanceTagAttribute.instanceTagKeySet: type_mismatch — expected {'item': '<the tag key named in the request>'}, got '' (empty).
The recorded expectation carries exactly one item element whose value is the request's tag key; the emulator's response carries the instanceTagKeySet element with no item child.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Replay fixture ec2-instance-event-notification-attributes-register-deregister: step task#1/#2 register an instance event notification tag key for the Region, then step task#3 calls DeregisterInstanceEventNotificationAttributes with InstanceTagAttribute.InstanceTagKeys naming that key.
3. The call answers HTTP 200 but instanceTagAttribute.instanceTagKeySet is empty, where the recording has it carrying one item: the deregistered tag key.
4. The same divergence reproduces on fixture ec2-instance-event-notification-attributes-registration step task#3.
