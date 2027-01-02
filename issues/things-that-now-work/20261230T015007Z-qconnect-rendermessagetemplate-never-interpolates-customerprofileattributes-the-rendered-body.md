Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: qconnect.render-catalog-item-id-over-32767-chars-rejected qconnect.render-message-template-shipping-address3-over-32767-characters-rejected
Issue-Shape-Id: com.amazonaws.qconnect#WisdomService
Issue-Key: qconnect.render-catalog-item-id-over-32767-chars-rejected|run#13|AssertionError|assert body == rendered_text, f"a {len(item_id)}-character id rendered {body!r}"
Issue-Key: qconnect.render-message-template-shipping-address3-over-32767-characters-rejected|run#13|AssertionError|assert text == expected, (
Issue-Finder-Service: com.amazonaws.qconnect#WisdomService
Issue-Trace-Services: com.amazonaws.qconnect#WisdomService
Issue-Commit: f4940c32886d758e921d6233495eb405705331a1

# qconnect RenderMessageTemplate never interpolates customerProfileAttributes: the rendered body still carries the raw {{Attributes.Customer.*}} placeholders

> _Note: this issue was identified against the code base at commit `f4940c32886d758e921d6233495eb405705331a1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RenderMessageTemplate

## Description
One root cause, grounded in two failing behavioral checks of the booted, bootstrapped emulator.

AWS: Smithy (services/service-com-amazonaws-qconnect-wisdomservice/smithy-model/com-amazonaws-qconnect-wisdomservice.json) — RenderMessageTemplate (POST /knowledgeBases/{knowledgeBaseId}/messageTemplates/{messageTemplateId}/render) takes a required `attributes` member targeting MessageTemplateAttributes, whose .customerProfileAttributes targets CustomerProfileAttributes (members such as firstName, shippingAddress3, and recommendations -> ProfileRecommendation.catalogItem -> ProfileCatalogItem.id/name/link, each MessageTemplateAttributeValue @length 1..32767). Its output carries the rendered `content` plus `attributesNotInterpolated` (the variable keys it could NOT fill). The operation's whole purpose is substitution: every {{Attributes.Customer.<Member>}} placeholder in the template body is replaced by the corresponding customerProfileAttributes member of the request, in full and regardless of the value's length up to the modeled 32767, and a placeholder that was filled does NOT appear in attributesNotInterpolated.
Emulator: the call succeeds with HTTP 200 but the returned content.sms.body.plainText.content is the template's stored text verbatim — the placeholders are still present. With a template body 'Hello {{Attributes.Customer.FirstName}}, your picks are ready' and attributes={'customerProfileAttributes': {'firstName': 'Jane', 'recommendations': [...]}} the emulator serves the body unchanged instead of 'Hello Jane, your picks are ready'; with 'Your parcel goes to {{Attributes.Customer.ShippingAddress3}} today.' and a 32767-character shippingAddress3 it serves the 67-character template text ending '...goes to {{Attributes.Customer.ShippingAddress3}} today.' instead of the 32794-character body with the address substituted. So no customerProfileAttributes member — neither a scalar such as firstName/shippingAddress3 nor a value reached through recommendations[].catalogItem — is ever interpolated. (Previously fixed issue 20261111T073850Z-qconnect-rendermessagetemplate-stub.md stood the operation up and 20261115T171229Z added its `attachments` member; neither made it substitute attributes, and this is not a refusal — the call returns 200 — so the operation is implemented but renders nothing.)
Why: this is a silent wrong answer on the data plane, the worst failure mode here. A client that renders a template before sending an SMS or email ships the literal text '{{Attributes.Customer.ShippingAddress3}}' to the customer instead of the address; nothing in the response signals the failure, since the status is 200 and the body is well-formed. Any flow that checks attributesNotInterpolated to decide whether a template can be sent is also mis-informed, because the placeholders that were in fact left unfilled were supplied in the request.
Fix: the interpolation step of the RenderMessageTemplate handler (services/service-com-amazonaws-qconnect-wisdomservice/src/ops/render_message_template.rs) and the attribute lookup it uses — it must walk the template's content for every channel subtype, resolve each {{Attributes.Customer.<Member>}} placeholder against the request's attributes.customerProfileAttributes (including values reached through recommendations[].catalogItem), substitute the value in full, and report only the placeholders it could not resolve in attributesNotInterpolated.
Traces: qconnect.render-catalog-item-id-over-32767-chars-rejected (fails at the first render, with a 32767-character recommendations[0].catalogItem.id supplied) and qconnect.render-message-template-shipping-address3-over-32767-characters-rejected (fails at the render with a 32767-character shippingAddress3). Both checks go on to assert the over-limit refusal — ValidationException with "1 validation error detected: Value at '<attributes.customerProfileAttributes...>' failed to satisfy constraint: Member must have length less than or equal to 32767" (value omitted, the members are @sensitive) — and neither reached it, so re-replaying both after this fix will show whether that refusal also diverges.

## Evidence
Suite simparity-behavioral-aws-v1: Total 59/74 passed; qconnect 59/69 (10 failed).

qconnect.render-catalog-item-id-over-32767-chars-rejected
  setup: CreateKnowledgeBase(knowledgeBaseType='MESSAGE_TEMPLATES') -> ACTIVE; CreateMessageTemplate(channelSubtype='SMS', content={'sms': {'body': {'plainText': {'content': 'Hello {{Attributes.Customer.FirstName}}, your picks are ready'}}}})
  call: RenderMessageTemplate(attributes={'customerProfileAttributes': {'firstName': 'Jane', 'recommendations': [{'catalogItem': {'id': 'I'*32767, 'name': 'Rain jacket'}}]}})
  expected: content.sms.body.plainText.content == 'Hello Jane, your picks are ready' and attributesNotInterpolated == []
  actual:   AssertionError: a 32767-character id rendered 'Hello {{Attributes.Customer.FirstName}}, your picks are ready'

qconnect.render-message-template-shipping-address3-over-32767-characters-rejected
  setup: CreateKnowledgeBase(knowledgeBaseType='MESSAGE_TEMPLATES') -> ACTIVE; CreateMessageTemplate(channelSubtype='SMS', content={'sms': {'body': {'plainText': {'content': 'Your parcel goes to {{Attributes.Customer.ShippingAddress3}} today.'}}}})
  call: RenderMessageTemplate(attributes={'customerProfileAttributes': {'shippingAddress3': <32767 characters>}})
  expected: the body with the address substituted (32794 characters here) and attributesNotInterpolated == []
  actual:   AssertionError: the rendered body is 67 characters ending 'rcel goes to {{Attributes.Customer.ShippingAddress3}} today.'; expected 32794 characters with the address filled in

(The exact lengths above come from these two templates; the requirement is that the placeholder is replaced by the supplied value in full, whatever its length up to 32767.)

## Steps to Reproduce
1. CreateKnowledgeBase(name=<unique>, knowledgeBaseType='MESSAGE_TEMPLATES'); poll GetKnowledgeBase until status == 'ACTIVE'.
2. CreateMessageTemplate(knowledgeBaseId=K, name=<unique>, channelSubtype='SMS', content={'sms': {'body': {'plainText': {'content': 'Hello {{Attributes.Customer.FirstName}}, your picks are ready'}}}}).
3. RenderMessageTemplate(knowledgeBaseId=K, messageTemplateId=T, attributes={'customerProfileAttributes': {'firstName': 'Jane'}}) -> 200 whose content.sms.body.plainText.content still contains '{{Attributes.Customer.FirstName}}' instead of 'Hello Jane, your picks are ready'.
4. Repeat with a template body 'Your parcel goes to {{Attributes.Customer.ShippingAddress3}} today.' and attributes={'customerProfileAttributes': {'shippingAddress3': '1 Example Street '*N truncated to 32767 characters}} -> the body comes back unchanged, 67 characters, instead of the 32794-character substituted text; attributesNotInterpolated is also wrong since the attribute WAS supplied.
5. Also render with a value supplied through recommendations[0].catalogItem (id/name/link) to confirm nested customer-profile values interpolate.
