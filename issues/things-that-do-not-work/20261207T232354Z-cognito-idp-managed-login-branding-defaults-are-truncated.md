Issue-Source: trace-sweep-divergence
Issue-Trace: cognito-idp-managed-login-branding-crud
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cognito-idp-managed-login-branding-crud cognito-idp-managed-login-branding-lifecycle cognito-idp-ui-customization-crud cognito-idp-ui-customization-global-and-client cognito-idp-ui-customization-lifecycle cognito-idp-ui-customization-round-trip
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp|DescribeManagedLoginBranding|2xx->2xx|$.ManagedLoginBranding.Assets[*]
Issue-Key: cognito-idp|DescribeManagedLoginBranding|2xx->2xx|$.ManagedLoginBranding.Settings.componentClasses.dropDown.darkMode.match.itemTextColor
Issue-Key: cognito-idp|DescribeManagedLoginBranding|2xx->2xx|$.ManagedLoginBranding.Settings.componentClasses.statusIndicator.darkMode.pending.indicatorColor
Issue-Key: cognito-idp|DescribeManagedLoginBranding|2xx->2xx|$.ManagedLoginBranding.Settings.componentClasses.statusIndicator.lightMode.pending.indicatorColor
Issue-Key: cognito-idp|DescribeManagedLoginBranding|2xx->2xx|$.ManagedLoginBranding.Settings.components.idpButton.standard.darkMode.defaults.borderColor
Issue-Key: cognito-idp|DescribeManagedLoginBranding|2xx->2xx|$.ManagedLoginBranding.Settings.components.idpButton.standard.darkMode.defaults.textColor
Issue-Key: cognito-idp|DescribeManagedLoginBranding|2xx->2xx|$.ManagedLoginBranding.Settings.components.idpButton.standard.lightMode.defaults.borderColor
Issue-Key: cognito-idp|DescribeManagedLoginBranding|2xx->2xx|$.ManagedLoginBranding.Settings.components.idpButton.standard.lightMode.defaults.textColor
Issue-Key: cognito-idp|DescribeManagedLoginBranding|2xx->2xx|$.ManagedLoginBranding.Settings.components.pageFooter.darkMode.background.color
Issue-Key: cognito-idp|DescribeManagedLoginBranding|2xx->2xx|$.ManagedLoginBranding.Settings.components.pageFooter.lightMode.borderColor
Issue-Key: cognito-idp|DescribeManagedLoginBranding|2xx->2xx|$.ManagedLoginBranding.Settings.components.pageHeader.darkMode.background.color
Issue-Key: cognito-idp|DescribeManagedLoginBranding|2xx->2xx|$.ManagedLoginBranding.Settings.components.pageHeader.lightMode.borderColor
Issue-Key: cognito-idp|DescribeManagedLoginBranding|2xx->2xx|$.ManagedLoginBranding.Settings.components.primaryButton.darkMode.disabled.backgroundColor
Issue-Key: cognito-idp|DescribeManagedLoginBranding|2xx->2xx|$.ManagedLoginBranding.Settings.components.primaryButton.darkMode.disabled.borderColor
Issue-Key: cognito-idp|DescribeManagedLoginBranding|2xx->2xx|$.ManagedLoginBranding.Settings.components.primaryButton.lightMode.disabled.backgroundColor
Issue-Key: cognito-idp|DescribeManagedLoginBranding|2xx->2xx|$.ManagedLoginBranding.Settings.components.primaryButton.lightMode.disabled.borderColor
Issue-Key: cognito-idp|DescribeManagedLoginBrandingByClient|2xx->2xx|$.ManagedLoginBranding.Assets[*]
Issue-Key: cognito-idp|DescribeManagedLoginBrandingByClient|2xx->2xx|$.ManagedLoginBranding.Settings.componentClasses.dropDown.darkMode.match.itemTextColor
Issue-Key: cognito-idp|DescribeManagedLoginBrandingByClient|2xx->2xx|$.ManagedLoginBranding.Settings.componentClasses.statusIndicator.darkMode.pending.indicatorColor
Issue-Key: cognito-idp|DescribeManagedLoginBrandingByClient|2xx->2xx|$.ManagedLoginBranding.Settings.componentClasses.statusIndicator.lightMode.pending.indicatorColor
Issue-Key: cognito-idp|DescribeManagedLoginBrandingByClient|2xx->2xx|$.ManagedLoginBranding.Settings.components.idpButton.standard.darkMode.defaults.borderColor
Issue-Key: cognito-idp|DescribeManagedLoginBrandingByClient|2xx->2xx|$.ManagedLoginBranding.Settings.components.idpButton.standard.darkMode.defaults.textColor
Issue-Key: cognito-idp|DescribeManagedLoginBrandingByClient|2xx->2xx|$.ManagedLoginBranding.Settings.components.idpButton.standard.lightMode.defaults.borderColor
Issue-Key: cognito-idp|DescribeManagedLoginBrandingByClient|2xx->2xx|$.ManagedLoginBranding.Settings.components.idpButton.standard.lightMode.defaults.textColor
Issue-Key: cognito-idp|DescribeManagedLoginBrandingByClient|2xx->2xx|$.ManagedLoginBranding.Settings.components.pageFooter.darkMode.background.color
Issue-Key: cognito-idp|DescribeManagedLoginBrandingByClient|2xx->2xx|$.ManagedLoginBranding.Settings.components.pageFooter.lightMode.borderColor
Issue-Key: cognito-idp|DescribeManagedLoginBrandingByClient|2xx->2xx|$.ManagedLoginBranding.Settings.components.pageHeader.darkMode.background.color
Issue-Key: cognito-idp|DescribeManagedLoginBrandingByClient|2xx->2xx|$.ManagedLoginBranding.Settings.components.pageHeader.lightMode.borderColor
Issue-Key: cognito-idp|DescribeManagedLoginBrandingByClient|2xx->2xx|$.ManagedLoginBranding.Settings.components.primaryButton.darkMode.disabled.backgroundColor
Issue-Key: cognito-idp|DescribeManagedLoginBrandingByClient|2xx->2xx|$.ManagedLoginBranding.Settings.components.primaryButton.darkMode.disabled.borderColor
Issue-Key: cognito-idp|DescribeManagedLoginBrandingByClient|2xx->2xx|$.ManagedLoginBranding.Settings.components.primaryButton.lightMode.disabled.backgroundColor
Issue-Key: cognito-idp|DescribeManagedLoginBrandingByClient|2xx->2xx|$.ManagedLoginBranding.Settings.components.primaryButton.lightMode.disabled.borderColor
Issue-Key: cognito-idp|SetUICustomization|2xx->2xx|$.UICustomization.CSSUrl
Issue-Key: cognito-idp|GetUICustomization|2xx->2xx|$.UICustomization.CSSUrl
Issue-Commit: 0f1fc9bc883beb03e0a7ebb57f30326f88db895b

# cognito-idp: managed-login branding defaults are truncated and the UI-customization CSSUrl is the emulator's own listener address

> _Note: this issue was identified against the code base at commit `0f1fc9bc883beb03e0a7ebb57f30326f88db895b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeManagedLoginBranding

## Description
4 net-new root causes in the cognito-idp service, all on the hosted-UI / managed-login read paths, grounded in four wire divergence clusters (12 steps) the replay report marks neither ALREADY FILED nor OWNED. Causes are numbered below and ALL FOUR must be closed before this issue is submitted as fixed. Smithy citations are from services/service-com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice/smithy-model/com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice.json.

=== Cause 1 of 4: DescribeManagedLoginBranding serves a truncated default asset set and incomplete default Settings. ===
AWS: Smithy DescribeManagedLoginBranding answers 200 with ManagedLoginBranding -> ManagedLoginBrandingType {ManagedLoginBrandingId, UserPoolId, UseCognitoProvidedValues, Settings (a Document), Assets (AssetListType, @length 0..40 of AssetType{Category @required, ColorMode @required, Extension @required, Bytes, ResourceId}), CreationDate, LastModifiedDate}. When a branding style is created with UseCognitoProvidedValues=true, AWS materializes the COMPLETE Cognito-provided default style and the describe path returns it in full: the recorded default asset list runs to index 37 (38 entries, within the @length max of 40), and the default Settings document carries a value for every component/componentClass slot Cognito defaults populate. The requirement is the completeness and internal consistency of the default style — every asset slot present with its Category/ColorMode/Extension/Bytes, and every defaulted Settings colour slot present — not the particular base64 image bytes or colour literals of one recording.
Emulator: answers 200 but the asset list stops at 30 entries — Assets[30] through Assets[37] are absent entirely — and a set of defaulted Settings values diverge or are absent, specifically Settings.componentClasses.dropDown.darkMode.match.itemTextColor, Settings.componentClasses.statusIndicator.{darkMode,lightMode}.pending.indicatorColor, Settings.components.idpButton.standard.{darkMode,lightMode}.defaults.{borderColor,textColor}, Settings.components.pageFooter.darkMode.background.color, Settings.components.pageFooter.lightMode.borderColor, Settings.components.pageHeader.darkMode.background.color, Settings.components.pageHeader.lightMode.borderColor and Settings.components.primaryButton.{darkMode,lightMode}.disabled.{backgroundColor,borderColor}. Hypothesis: the Cognito-provided default style is seeded from a hard-coded table that was transcribed only partially.
Why: a client that reads the default style to seed its branding editor, or that round-trips Describe -> UpdateManagedLoginBranding, loses eight asset roles and a dozen defaulted colours; the resulting style is written back incomplete, and code that indexes the asset list by role or reads a specific component colour gets a missing key where AWS always has a value.
Fix: the managed-login branding default-style table / state seeded when a branding style is created with UseCognitoProvidedValues, and DescribeManagedLoginBranding's serializer that projects it.
Traces: cognito-idp-managed-login-branding-crud#task#6.

=== Cause 2 of 4: DescribeManagedLoginBrandingByClient serves the same truncated default style. ===
AWS: DescribeManagedLoginBrandingByClient resolves the style bound to an app client and answers 200 with the same ManagedLoginBrandingType payload, complete — the full default asset list (entries through index 37) and the fully populated default Settings document.
Emulator: the by-client read returns the identical truncation as cause 1 — Assets[30]..[37] absent and the same defaulted Settings colour slots diverging or absent.
Why: the by-client path is the one the hosted-UI/managed-login client actually uses to resolve its style, so a client resolving branding by app client id renders without the missing asset roles and colours.
Fix: same default-style state as cause 1 plus DescribeManagedLoginBrandingByClient's serializer; it is listed separately because it is a distinct operation and resolves the style by client, so fixing the by-id path does not automatically exercise it.
Traces: cognito-idp-managed-login-branding-lifecycle#task#6.

=== Cause 3 of 4: SetUICustomization returns a CSSUrl rooted at the emulator's own data listener instead of the pool's hosted-UI asset distribution. ===
AWS: SetUICustomization answers 200 with UICustomization (@required) -> UICustomizationType {UserPoolId, ClientId, ImageUrl, CSS, CSSVersion, CreationDate, LastModifiedDate}; the CSSUrl member the recordings assert is not in the model, so it is recorded behavior only. Recorded behavior: CSSUrl is an absolute https URL whose host is the hosted-UI asset distribution serving that pool — the same *.cloudfront.net distribution host DescribeUserPoolDomain reports in DomainDescription.CloudFrontDistribution — and whose path is <userPoolId>/<clientId-or-ALL>/<cssVersion>/assets/CSS/custom-css.css. The requirement is the kind of host (the pool's hosted-UI asset distribution host, an address that serves the asset) and the path structure; the particular distribution id and the CSS version stamp are per-environment/per-run values and are NOT requirements.
Emulator: returns a CSSUrl whose authority is its own loopback data listener (https://127.0.0.1:<port>/...), and not even the listener this replay reaches it on, so the announced address is neither AWS-shaped nor the address the emulator is served on. The path structure after the authority matches.
Why: a client that fetches or caches the hosted-UI stylesheet from CSSUrl, or that validates it against the pool's domain before embedding it in a page, gets an address AWS never serves from and that no browser outside the emulator host can resolve; CDN/CSP configuration derived from that host is wrong.
Fix: SetUICustomization's response serializer — compose CSSUrl from the pool's hosted-UI asset distribution host (the same host DescribeUserPoolDomain publishes) rather than from the request's Host header or the process's own bind address.
Traces: cognito-idp-ui-customization-crud#task#4.

=== Cause 4 of 4: GetUICustomization returns the same emulator-local CSSUrl on the read path. ===
AWS: GetUICustomization answers 200 with UICustomization (@required) -> UICustomizationType and, per recorded behavior, the same CSSUrl form as cause 3 — hosted-UI asset distribution host plus <userPoolId>/<clientId-or-ALL>/<cssVersion>/assets/CSS/custom-css.css — reporting the version stamped by the last SetUICustomization.
Emulator: serves the loopback authority (https://127.0.0.1:<port>/...) here too, including for the pool-wide ('ALL') customization.
Why: the read path is what a client polls to pick up a stylesheet change, so every later resolution of the hosted-UI stylesheet points at the emulator's own bind address instead of the pool's asset host.
Fix: GetUICustomization's response serializer, same host derivation as cause 3; listed separately because it is a distinct operation with its own projection of the stored customization. Note the differing CSS version stamp in this cluster is a clock value and is explicitly NOT part of the finding.
Traces: cognito-idp-ui-customization-lifecycle#task#6.

## Evidence
Cause 1 — DescribeManagedLoginBranding, cognito-idp-managed-login-branding-crud#task#6, 200->200: $.ManagedLoginBranding.Assets[30] missing (expected an AssetType object with base64 Bytes, got None), and likewise Assets[31]..Assets[37]; plus diverging/absent $.ManagedLoginBranding.Settings.componentClasses.dropDown.darkMode.match.itemTextColor, .componentClasses.statusIndicator.darkMode.pending.indicatorColor, .componentClasses.statusIndicator.lightMode.pending.indicatorColor, .components.idpButton.standard.darkMode.defaults.borderColor, .components.idpButton.standard.darkMode.defaults.textColor, .components.idpButton.standard.lightMode.defaults.borderColor, .components.idpButton.standard.lightMode.defaults.textColor, .components.pageFooter.darkMode.background.color, .components.pageFooter.lightMode.borderColor, .components.pageHeader.darkMode.background.color, .components.pageHeader.lightMode.borderColor, .components.primaryButton.darkMode.disabled.backgroundColor, .components.primaryButton.darkMode.disabled.borderColor, .components.primaryButton.lightMode.disabled.backgroundColor, .components.primaryButton.lightMode.disabled.borderColor. Divergence key service=cognito-idp|DescribeManagedLoginBranding|status=200->200.

Cause 2 — DescribeManagedLoginBrandingByClient, cognito-idp-managed-login-branding-lifecycle#task#6, 200->200: the identical key set (Assets[30]..[37] missing plus the same Settings slots). Divergence key service=cognito-idp|DescribeManagedLoginBrandingByClient|status=200->200.

Cause 3 — SetUICustomization, cognito-idp-ui-customization-crud#task#4 (cluster of 6 steps, also cognito-idp-ui-customization-global-and-client#task#4 and #task#6, cognito-idp-ui-customization-lifecycle#task#5 and #task#7, cognito-idp-ui-customization-round-trip#task#5), 200->200: $.UICustomization.CSSUrl value_mismatch — expected 'https://<asset-distribution-host>.cloudfront.net/us-west-2_bdf8caf32/0baf8a0d3dce4c09bad043080e/{{css_version}}/assets/CSS/custom-css.css', got 'https://127.0.0.1:41787/us-west-2_bdf8caf32/0baf8a0d3dce4c09bad043080e/{{css_version}}/assets/CSS/custom-css.css'. Only the scheme authority diverges; the distribution id and the css version are per-run values and are not asserted as requirements.

Cause 4 — GetUICustomization, cognito-idp-ui-customization-lifecycle#task#6 (also #task#8), 200->200: $.UICustomization.CSSUrl resource_not_identified — expected 'https://<asset-distribution-host>.cloudfront.net/us-west-2_4246dbaa3/ALL/<cssVersion>/assets/CSS/custom-css.css', got 'https://127.0.0.1:40975/us-west-2_4246dbaa3/ALL/<cssVersion>/assets/CSS/custom-css.css'. The version stamp also differs but is a clock value and is not part of this finding.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Cause 1: replay fixture cognito-idp-managed-login-branding-crud step task#6 — DescribeManagedLoginBranding for the style created with UseCognitoProvidedValues — and count ManagedLoginBranding.Assets (38 expected, 30 served) and diff the Settings document against the recorded one.
3. Cause 2: replay fixture cognito-idp-managed-login-branding-lifecycle step task#6 — DescribeManagedLoginBrandingByClient — and repeat the same two checks.
4. Cause 3: replay fixture cognito-idp-ui-customization-crud step task#4 — SetUICustomization — and inspect UICustomization.CSSUrl's scheme and authority.
5. Cause 4: replay fixture cognito-idp-ui-customization-lifecycle step task#6 — GetUICustomization for the pool-wide ('ALL') customization — and inspect UICustomization.CSSUrl's scheme and authority.
6. For causes 3 and 4, compare the CSSUrl authority with the host DescribeUserPoolDomain reports in DomainDescription.CloudFrontDistribution for the same pool, and with the data-listener address the replay reaches the emulator on.
