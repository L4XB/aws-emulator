Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: wafv2.captcha-and-challenge-serve-an-html-script-interstitial-to-an-html-client wafv2.cookie-match-pattern-selects-cookies-by-exact-case-sensitive-key wafv2.custom-response-interpolates-client-ip-label-value-and-request-id wafv2.geo-match-count-rule-labels-every-request-for-a-namespace-label-rule wafv2.hash-comment-and-forgiving-base64-transformations-decide-the-block wafv2.header-order-is-matched-as-colon-joined-names wafv2.ipset-forwarded-ip-reads-the-source-address-the-edge-forwards-when-the-client-sends-no-header wafv2.ipset-rule-without-forwarded-config-matches-the-connection-source-not-xff wafv2.pre-parse-transformations-rewrite-the-query-before-argument-match-blocked wafv2.targeted-bot-control-token-absent-label-match-tokenless-browser-request-blocked
Issue-Shape-Id: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Key: wafv2.captcha-and-challenge-serve-an-html-script-interstitial-to-an-html-client|run#28|AssertionError|assert ctype.split(";")[0].strip().lower() == "text/html", (
Issue-Key: wafv2.cookie-match-pattern-selects-cookies-by-exact-case-sensitive-key|_settled#22|AssertionError|raise AssertionError(
Issue-Key: wafv2.custom-response-interpolates-client-ip-label-value-and-request-id|run#19|AssertionError|assert headers.get("x-tier") == "gold", (
Issue-Key: wafv2.geo-match-count-rule-labels-every-request-for-a-namespace-label-rule|_settle#10|AssertionError|raise AssertionError(f"{what}: never {runs}x {want}; last statuses {seen[-10:]!r}")
Issue-Key: wafv2.hash-comment-and-forgiving-base64-transformations-decide-the-block|run#24|AssertionError|assert got == _EXPECTED, f"per-rule outcomes {got!r}, expected {_EXPECTED!r}"
Issue-Key: wafv2.header-order-is-matched-as-colon-joined-names|_settled#18|AssertionError|raise AssertionError(f"{what}: wanted {want} on {runs} successive requests within "
Issue-Key: wafv2.ipset-forwarded-ip-reads-the-source-address-the-edge-forwards-when-the-client-sends-no-header|run#18|AssertionError|assert unlisted == [200, 200, 200], f"a valid unlisted forwarded address was blocked: {unlisted!r}"
Issue-Key: wafv2.ipset-rule-without-forwarded-config-matches-the-connection-source-not-xff|run#23|AssertionError|assert claimed == [200, 200, 200], (
Issue-Key: wafv2.pre-parse-transformations-rewrite-the-query-before-argument-match-blocked|run#15|AssertionError|assert (status, headers.get("x-matched-rule")) == (403, rule), (
Issue-Key: wafv2.targeted-bot-control-token-absent-label-match-tokenless-browser-request-blocked|_settled#34|AssertionError|raise AssertionError(f"{what}: wanted {runs} successive {status}, recent statuses "
Issue-Finder-Service: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Trace-Services: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Commit: e35d31dd1af54e4bb84b0d2c968d4d6806306a1e

# wafv2 data plane: 10 net-new causes — cookie, header-order, geo-label, bot-token and transformation rules never match, IP matching reads the wrong address, the CAPTCHA interstitial is JSON, and custom-response placeholders are not interpolated

> _Note: this issue was identified against the code base at commit `e35d31dd1af54e4bb84b0d2c968d4d6806306a1e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetWebACL

## Description
Ten net-new root causes in how the wafv2 data plane evaluates a web ACL at a protected resource, each grounded in a failing behavioral check of wafv2. In every one of them the web ACL's control-plane state is correct and the protected resource answers — the divergence is in the rule evaluation or the response WAF serves.

Cause 1 of 10: the CAPTCHA/Challenge interstitial is served as JSON, not as the HTML script interstitial.
AWS: when a CAPTCHA (or Challenge) action terminates a request from a client whose Accept header asks for HTML, WAF serves the interstitial page: a text/html body carrying the challenge script, not a JSON document. The content type is what decides whether a browser can solve the challenge at all.
Emulator: the CAPTCHA answer to an HTML client has `content-type: application/json`, so no interstitial is served.
Why: a browser cannot solve a challenge it is handed as JSON — the viewer sees a raw document and the request can never be admitted, which is the whole point of CAPTCHA rather than Block.
Fix: the CAPTCHA/Challenge response rendering in the data-plane action handler — content negotiation on Accept and the HTML interstitial body.
Traces: wafv2.captcha-and-challenge-serve-an-html-script-interstitial-to-an-html-client.

Cause 2 of 10: a Cookies FieldToMatch with a MatchPattern never matches, so a cookie-keyed rule never acts.
AWS: a ByteMatchStatement over FieldToMatch Cookies with a MatchPattern (IncludedCookies/ExcludedCookies) and MatchScope VALUE inspects exactly the named cookies, matching the cookie key by exact, case-sensitive comparison; a request whose named cookie holds the search string is blocked (403).
Emulator: the protected endpoint answers 200 to every such request — ten consecutive requests, none of them 403 — so the cookie rule matches nothing at all and neither the selection nor its case-sensitivity can be observed.
Why: cookie-based rules (session markers, feature flags, bot cookies) are inert, so a web ACL that relies on them lets through exactly the traffic it was written to stop.
Fix: the Cookies FieldToMatch extraction and MatchPattern/MatchScope handling in the data-plane statement evaluator.
Traces: wafv2.cookie-match-pattern-selects-cookies-by-exact-case-sensitive-key.

Cause 3 of 10: custom-response header placeholders are emitted literally instead of being interpolated.
AWS: a CustomResponse (or CustomRequestHandling) header value may carry placeholders that WAF substitutes when it serves the response — a label placeholder `${awswaf:<account>:webacl:<acl>:<label>}` is replaced by the label's terminal value, and the client-IP and request-id placeholders by the viewer's address and the request's id. The served header holds the substituted value, never the placeholder text.
Emulator: the header is served with the placeholder verbatim — `x-tier: ${awswaf:<account>:webacl:<acl>:app:tier:}` where AWS serves the label's terminal value (`gold` in the recording; the value comes from the label the request carried).
Why: the placeholder is how a client passes WAF's decision to the application or to the viewer. Downstream code reading the header gets template text instead of the value, so label-driven routing and per-IP diagnostics are broken at the edge.
Fix: the custom-response/custom-request-handling header rendering in the data-plane action handler — placeholder resolution against the request's labels, client IP and request id.
Traces: wafv2.custom-response-interpolates-client-ip-label-value-and-request-id.

Cause 4 of 10: a geo-match Count rule does not label requests, so a label-match rule chained to it never blocks.
AWS: a GeoMatchStatement with the Count action labels every request it evaluates with the country label in the web ACL's namespace, and a later LabelMatchStatement rule keyed on that namespace blocks every request so labelled — so every request from the covered countries is answered 403.
Emulator: every request is answered 200; the 403 the label-match rule should produce never appears in ten consecutive requests, so the geo rule produces no label.
Why: count-then-label-then-act is the documented pattern for geo policies. If the Count rule emits no label, the acting rule never fires, and a client reading only the control plane believes its geo policy is enforced.
Fix: label emission in the geo-match evaluation and the label namespace a LabelMatchStatement resolves against, in the data-plane evaluator.
Traces: wafv2.geo-match-count-rule-labels-every-request-for-a-namespace-label-rule.

Cause 5 of 10: the text transformations that decide a match are not applied.
AWS: TextTransformations are applied to the inspected component in Priority order before the match is evaluated, each with its documented semantics — REPLACE_COMMENTS, BASE64_DECODE, BASE64_DECODE_EXT (the forgiving variant that also decodes input strict decoding rejects), MD5 and its hex/base64 renderings, SHA-family — so for a fixed set of header values each rule's verdict follows precisely from its transformation (some match, some do not).
Emulator: every rule in the set reports no match: per-rule outcomes {'x-rc': False, 'x-rcc': False, 'x-b64x': False, 'x-b64': False, 'x-md5': False, 'x-md5hex': False, 'x-md5b64': False, 'x-sha': False, 'x-shahex': False, 'x-shab64': False} where AWS matches x-rc, x-rcc, x-b64x, x-md5 and x-sha. The transformations are evidently not applied at all, so the matches that depend on them never happen (and the non-matches agree only by accident).
Why: transformations are what make WAF rules evasion-resistant — a comment-stripping or base64-decoding rule is written precisely because the attacker encodes the payload. With them inert, every such rule is bypassed by the encoding it exists to defeat.
Fix: the TextTransformation pipeline in the data-plane evaluator — the per-type implementations and their priority ordering.
Traces: wafv2.hash-comment-and-forgiving-base64-transformations-decide-the-block.

Cause 6 of 10: HEADER_ORDER is not matched as the colon-joined list of header names.
AWS: the FieldToMatch HeaderOrder presents the request's header NAMES, lower-cased and joined by ':' in the order sent, as one string, so a CONTAINS search for 'x-first:x-second' matches a request that sent those two headers adjacently in that order and the rule blocks it (403).
Emulator: fifteen consecutive requests sending x-first then x-second are all answered 200 — the header-order string is never matched.
Why: header-order fingerprinting is a primary bot signal; a rule written on it silently admits every client it was meant to catch.
Fix: the HeaderOrder FieldToMatch extraction in the data-plane evaluator (name list, lower-casing, ':' joining, original order).
Traces: wafv2.header-order-is-matched-as-colon-joined-names.

Cause 7 of 10: an IPSet rule with a ForwardedIPConfig blocks an address the set does not list.
AWS: when an IPSetReferenceStatement carries an IPSetForwardedIPConfig, WAF reads the configured header's address (or, when the client sends no such header, the address the edge forwards) and matches THAT against the set; an address that is not in the set is not matched, so the request falls through to the default action and is served.
Emulator: a valid forwarded address that the set does not list is blocked — three consecutive 403s — so the statement matches an address the set does not contain.
Why: an allow/deny list keyed on the forwarded client address denies traffic it should admit; a client cannot rely on the set's contents to decide who is blocked.
Fix: the IPSetReferenceStatement evaluation with ForwardedIPConfig — which address is selected and how it is compared against the set's CIDRs.
Traces: wafv2.ipset-forwarded-ip-reads-the-source-address-the-edge-forwards-when-the-client-sends-no-header.

Cause 8 of 10: an IPSet rule WITHOUT a forwarded-IP config reads X-Forwarded-For.
AWS: without an IPSetForwardedIPConfig, an IPSetReferenceStatement matches the connection's source address only; an address a client merely claims in X-Forwarded-For is ignored, so a request from an unlisted source claiming a listed address in that header is served.
Emulator: such a request is blocked — three consecutive 403s — so the statement read the header although it has no forwarded-IP configuration.
Why: this is a spoofing hole in the direction that matters: any client can put a listed address in X-Forwarded-For and change the web ACL's decision. In an allow-list topology it also admits traffic AWS would block, and here it blocks traffic AWS would allow.
Fix: the address-source selection in the IPSetReferenceStatement evaluation — the connection source unless a ForwardedIPConfig is present.
Traces: wafv2.ipset-rule-without-forwarded-config-matches-the-connection-source-not-xff.

Cause 9 of 10: pre-parse transformations do not rewrite the query string before the argument match.
AWS: PreParseTextTransformations rewrite the raw query string BEFORE WAF parses it into arguments, so a rule matching on a single query argument sees the arguments produced from the rewritten string, and a request whose raw query becomes a matching argument set is blocked (403) with the matching rule named.
Emulator: `GET /q?a=1&x=2&a=3` is answered 200 with no matched rule, where AWS answers 403 from the rule.
Why: pre-parse transformations exist to defeat parameter-pollution and encoding tricks in the query string. With them inert, the evasion they target works.
Fix: the PreParseTextTransformations stage of query-string handling in the data-plane evaluator (it must run before argument parsing).
Traces: wafv2.pre-parse-transformations-rewrite-the-query-before-argument-match-blocked.

Cause 10 of 10: targeted Bot Control does not emit the token-absent label, so a label-match rule on it never fires.
AWS: with Bot Control at InspectionLevel TARGETED, a browser-like request that carries no WAF token is labelled with the token-absent label (awswaf:managed:token:absent), and a rule matching that label terminates it with its configured action — here a custom 409.
Emulator: fifteen consecutive tokenless browser GETs are all answered 200; the label is never produced, so the rule never acts.
Why: the token-absent label is the documented way to require WAF's token (challenge/CAPTCHA SDK) before serving a client. Without it, every tokenless client is served as if it had a token, and targeted bot protection does nothing.
Fix: the Bot Control TARGETED evaluation's label emission (token presence/validity) and the LabelMatchStatement resolution against managed labels, in the data-plane evaluator.
Traces: wafv2.targeted-bot-control-token-absent-label-match-tokenless-browser-request-blocked.

## Evidence
Cause 1 — wafv2.captcha-and-challenge-serve-an-html-script-interstitial-to-an-html-client [mismatch]:
  AssertionError: the captcha response to an HTML client is not text/html: content-type 'application/json'

Cause 2 — wafv2.cookie-match-pattern-selects-cookies-by-exact-case-sensitive-key [mismatch]:
  AssertionError: GET <stage>/exc never answered 403 on 3 consecutive requests; recent statuses [200, 200, 200, 200, 200, 200, 200, 200, 200, 200]

Cause 3 — wafv2.custom-response-interpolates-client-ip-label-value-and-request-id [mismatch]:
  AssertionError: x-tier was '${awswaf:<account>:webacl:<acl>:app:tier:}', expected the label's terminal value 'gold'

Cause 4 — wafv2.geo-match-count-rule-labels-every-request-for-a-namespace-label-rule [mismatch]:
  AssertionError: every request to be blocked on its country label: never 6x 403; last statuses [200, 200, 200, 200, 200, 200, 200, 200, 200, 200]

Cause 5 — wafv2.hash-comment-and-forgiving-base64-transformations-decide-the-block [mismatch]:
  AssertionError: per-rule outcomes {'x-rc': False, 'x-rcc': False, 'x-b64x': False, 'x-b64': False, 'x-md5': False, 'x-md5hex': False, 'x-md5b64': False, 'x-sha': False, 'x-shahex': False, 'x-shab64': False}, expected {'x-rc': True, 'x-rcc': True, 'x-b64x': True, 'x-b64': False, 'x-md5': True, 'x-md5hex': False, 'x-md5b64': False, 'x-sha': True, 'x-shahex': False, 'x-shab64': False}

Cause 6 — wafv2.header-order-is-matched-as-colon-joined-names [mismatch]:
  AssertionError: x-first then x-second under CONTAINS 'x-first:x-second': wanted 403 on 3 successive requests within 36s, statuses were [200 x15]

Cause 7 — wafv2.ipset-forwarded-ip-reads-the-source-address-the-edge-forwards-when-the-client-sends-no-header [mismatch]:
  AssertionError: a valid unlisted forwarded address was blocked: [403, 403, 403]

Cause 8 — wafv2.ipset-rule-without-forwarded-config-matches-the-connection-source-not-xff [mismatch]:
  AssertionError: a listed address claimed only in X-Forwarded-For was blocked, so the rule read the header though it has no forwarded-IP config: [403, 403, 403]

Cause 9 — wafv2.pre-parse-transformations-rewrite-the-query-before-argument-match-blocked [mismatch]:
  AssertionError: GET /q?a=1&x=2&a=3 answered 200 with x-matched-rule None, expected 403 from rule 'combined'

Cause 10 — wafv2.targeted-bot-control-token-absent-label-match-tokenless-browser-request-blocked [mismatch]:
  AssertionError: the token-absent label rule refusing the tokenless browser GET: wanted 3 successive 409, recent statuses [200 x15]

In all ten, the control-plane calls that set the web ACL up succeeded and the protected resource answered; hosts, ports, stage ids and generated names in the messages above are per-run values.

## Steps to Reproduce
Each cause: create a REGIONAL web ACL with the single rule named below, associate it with a protected resource (an API Gateway stage), then send the described request.
1. CAPTCHA action rule + request with Accept: text/html — the answer's content-type is application/json, not text/html.
2. ByteMatchStatement on FieldToMatch Cookies {MatchPattern {IncludedCookies:[<name>]}, MatchScope VALUE} with Block — a request sending that cookie with the search value is answered 200.
3. Block with CustomResponse whose ResponseHeaders carry '${awswaf:<account>:webacl:<acl>:app:tier:}' plus the client-IP/request-id placeholders, after a rule that applies the label — the served header holds the placeholder text.
4. GeoMatchStatement with Count, then a LabelMatchStatement rule on that namespace with Block — requests are answered 200.
5. Rules whose ByteMatchStatements use REPLACE_COMMENTS / BASE64_DECODE_EXT / MD5 / SHA transformations on distinct headers — none match.
6. ByteMatchStatement CONTAINS 'x-first:x-second' on FieldToMatch HeaderOrder — requests sending those headers in order are answered 200.
7. IPSetReferenceStatement with an IPSetForwardedIPConfig — a forwarded address the set does not list is answered 403.
8. IPSetReferenceStatement with NO forwarded-IP config — a request from an unlisted source claiming a listed address in X-Forwarded-For is answered 403.
9. A rule with PreParseTextTransformations over the query string and a SingleQueryArgument match — GET /q?a=1&x=2&a=3 is answered 200.
10. Bot Control at InspectionLevel TARGETED plus a LabelMatchStatement on the token-absent label with a custom 409 — a tokenless browser-like GET is answered 200.
Or replay the checks named in trace_ids.
