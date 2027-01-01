// SPDX-License-Identifier: CC0-1.0

//! Amazon Simple Notification Service's published default-quota catalog.

use super::*;

/// One Amazon SNS per-API request-rate quota: the transactions per second SNS serves
/// calls of that one API at.
///
/// SNS publishes a rate quota for each of its API actions, and every member of such a row
/// but the action's own name and the value is the same across the class: the window is one
/// second, the usage metric is that action's `AWS/Usage` `CallCount`
/// ([`call_count_metric`]) under the service's `AWS/Usage` display name, and the
/// `Description` is the sentence this service words a request-rate quota with
/// ([`sns_transaction_rate_description`]). Those are the quota's published members, so one
/// constructor fills them and two rows of the class cannot drift apart.
///
/// ADJUSTABILITY is not one of them: the recorded listing publishes some of these rates as
/// adjustable and others as fixed, so it is a fact of the row rather than of the class and
/// each row states it ([`QuotaRow::fixed`]).
fn sns_transaction_rate(code: &str, api_name: &str, transactions_per_second: f64) -> QuotaRow {
    quota(
        format!("{api_name} Transactions per Second"),
        transactions_per_second,
    )
    .code(code)
    .period(1, "SECOND")
    .metric(call_count_metric(SNS_USAGE_SERVICE, api_name))
    .describe(&sns_transaction_rate_description(api_name))
}

/// One Amazon SNS DELIVERY-RATE quota: the messages per second SNS delivers to the endpoints
/// of one delivery channel.
///
/// SNS publishes this class beside its per-API rates and words it differently: the row counts
/// MESSAGES DELIVERED to a channel's endpoints per second rather than the calls of an action,
/// so it carries no action's `AWS/Usage` call count. The window is the one second the rate is
/// published over.
///
/// SOURCE: the recorded default-quota listing of `sns`, which publishes the EMAIL delivery rate
/// under `L-7E62C088` with exactly this sentence around the endpoints it delivers to.
///
/// `quota_name` is the row's published name and `endpoints` the endpoints phrase that name
/// states, as the sentence words it.
fn sns_delivery_rate(
    code: &str,
    quota_name: &str,
    endpoints: &str,
    messages_per_second: f64,
) -> QuotaRow {
    quota(quota_name, messages_per_second)
        .code(code)
        .period(1, "SECOND")
        .describe(&format!(
            "The maximum number of messages delivered to {endpoints} endpoints per second."
        ))
}

/// The `Description` Amazon SNS publishes for one of its SMS DELIVERY-RATE quotas: a count of
/// the messages of one SMS class delivered per second, with that class named in it.
///
/// SOURCE: the recorded default-quota listing of `sns`, which carries this exact sentence for
/// the TRANSACTIONAL and the PROMOTIONAL SMS delivery rates. SNS words the SMS classes as the
/// messages delivered per second rather than as the messages delivered TO a channel's endpoints
/// ([`sns_delivery_rate`], the voice of its email rate), so the two wordings are constructors of
/// their own and neither is reworded into the other.
fn sms_delivery_rate_description(message_class: &str) -> String {
    format!("The maximum number of {message_class} messages delivered per second.")
}

/// The `Description` Amazon SNS publishes for one of its per-API transaction-rate quotas,
/// with the action it throttles named in it.
///
/// SOURCE: the recorded default-quota listing of `sns`, which carries this exact sentence
/// for the rate quota of its `CreatePlatformApplication` action. SNS words the fact as the
/// number of TIMES AN ACTION MAY BE CALLED per second, which is not how other services
/// word the same fact ([`request_rate_description`], [`api_rate_description`]); it is the
/// wording of the whole SNS class, so one constructor fills it and two rows of the class
/// cannot drift apart.
fn sns_transaction_rate_description(api_name: &str) -> String {
    format!("The maximum number of times the {api_name} action can be called per second.")
}

/// The default limit AWS publishes for the FILTER POLICIES of one account.
///
/// SOURCE: the recorded default-quota listing of `sns`, which publishes the filter policies
/// an account may assign to its subscriptions at this figure under `L-4126E74A`. It is held
/// here rather than spelled at the row so the figure and the plane it belongs to are stated
/// together.
const PUBLISHED_FILTER_POLICIES_PER_ACCOUNT: f64 = 10_000.0;

/// The name `AWS/Usage` publishes Amazon SNS's API call counts under.
///
/// It is the `Service` dimension value a `GetMetricData` query has to name for one of
/// these counts, so it is held once here rather than spelled at each row.
const SNS_USAGE_SERVICE: &str = "SNS";

/// Amazon SNS's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `sns` service code (what `aws
/// service-quotas list-aws-default-service-quotas --service-code sns` reports, which is
/// the "Amazon Simple Notification Service endpoints and quotas" page of the AWS General
/// Reference together with the "Amazon SNS quotas" page of the SNS Developer Guide), and
/// the `QuotaCode`s that catalog is keyed on.
///
/// The catalog is mostly a RATE catalog: SNS publishes the transactions per second it
/// serves each of its API actions at, which is why all but a handful of rows are built by
/// [`sns_transaction_rate`]. The ones that are not are the resource planes of the account
/// — its topics, their subscriptions, the account's pending subscriptions and the shape of
/// one message — plus the rate SNS publishes for the MESSAGES an account publishes rather
/// than for one API action.
///
/// THE BINDINGS A SOURCE STATES. The recorded listing states which quota is published
/// under `L-4738DDCE` (the `CreatePlatformApplication` rate, 900 per second), under
/// `L-FF07E5EA` (`ConfirmSubscription`, 900 per second), under `L-390AADBE`
/// (`ListSubscriptionsByTopic`, 30 per second and published as NOT adjustable), under
/// `L-B6107771` (`SetSubscriptionAttributes`, 900 per second), under `L-876E1222`
/// (`GetSubscriptionAttributes`, 900 per second), under `L-AB928142` (`CreateTopic`, 900
/// per second), under `L-154ECCA7` (`SetSMSAttributes`, ONE per second and published as
/// not adjustable), under `L-93308085` (`Unsubscribe`, 100 per second and published as not
/// adjustable), under `L-4EE37BC0` (`SetEndpointAttributes`, 900 per second), under
/// `L-B98ECD3E` (`DeleteTopic`, 900 per second), under `L-B3509C67`
/// (`VerifySMSSandboxPhoneNumber`, ONE per second and published as not adjustable), under
/// `L-E1E48E53` (`CreatePlatformEndpoint`, 900 per second), under `L-856966E8`
/// (`OptInPhoneNumber`, TWENTY per second), under `L-61103206` (the TOPIC plane of the
/// account — 100000 topics, metered by the service's `AWS/Usage` resource count under its
/// `ApproximateNumberOfTopics` series, with the sentence that states the plane is counted
/// across all regions), under `L-F35E8445` (`GetPlatformApplicationAttributes`, 900 per
/// second), under `L-BBD4D2FF` (`Subscribe`), under `L-4659BFC2`
/// (`ListEndpointsByPlatformApplication`, 30 per second and published as not adjustable),
/// under `L-038DA0E0` (`GetEndpointAttributes`, 900 per second), under `L-4126E74A` (the
/// account's FILTER POLICY plane — a counted plane rather than a call rate, metered by the
/// service's `AWS/Usage` resource count under its `ApproximateNumberOfFilterPolicies`
/// series, with the sentence that states one subscription carries at most one policy),
/// under `L-F8E2BA85` (the account's
/// published-MESSAGE rate,
/// which SNS names and describes as a count of messages per second rather than as a count
/// of `Publish` calls, at 9000 messages per second and metered by the account's
/// `NumberOfMessagesPublishedPerAccount` series) and under `L-1A43D3DB` (the account's
/// PENDING SUBSCRIPTION plane, metered by the service's `AWS/Usage` resource count under
/// its `ApproximateNumberOfPendingSubscriptions` series). It also states the rate
/// published under `L-93CEC191` (`ListTagsForResource`, TEN calls per second), under
/// `L-6A04D1EB` (`RemovePermission`, ten per second) and under `L-41B81227`
/// (`ListPlatformApplications`, a row of the RATE class — so it carries the one-second
/// window and that action's `AWS/Usage` call count rather than the counted plane this
/// catalog had served under the code). It states three further bindings: the
/// `SetTopicAttributes` rate is the quota published under `L-F514C636` (900 per second), the
/// `ListOriginationNumbers` rate the quota published under `L-6521CF3A` (ONE per second) and
/// the `ListTopics` rate the quota published under `L-039289D5`. It states three further
/// bindings again: the `SetPlatformApplicationAttributes` rate is the quota published under
/// `L-A228E0EB` (900 per second), the `AddPermission` rate the quota published under
/// `L-A05852B7` (TEN per second, the rate this service publishes its sibling
/// `RemovePermission` action at and the limit recorded under that code) and the FILTER POLICIES
/// of one TOPIC the quota published under `L-B96EDA7D` (200, a counted plane of one topic
/// rather than a call rate, so it carries no window and no account-level usage series). It
/// states four further bindings: the sentence published under `L-B96EDA7D` words the plane as
/// the filter policies ONE TOPIC assigns to its subscriptions, the
/// `ListSMSSandboxPhoneNumbers` rate is the quota published under `L-C1E19420` (ONE per
/// second), the `CreateSMSSandboxPhoneNumber` rate the quota published under `L-7B7E3FB8`
/// (ONE per second) and the `GetTopicAttributes` rate the quota published under `L-820458B0`.
/// It states three further bindings once again: the `GetSMSSandboxAccountStatus` rate is the
/// quota published under `L-2EE2434F` (TEN calls per second), the `TagResource` rate the quota
/// published under `L-BF824DE9` (ten per second, the rate this service publishes its sibling
/// tagging action `ListTagsForResource` at and the limit recorded under that code) and the
/// `DeleteEndpoint` rate the quota published under `L-2FE42A3E` (900 per second, the rate this
/// service publishes its other DELETE actions at). It states three further bindings a last
/// time: the `ListPhoneNumbersOptedOut` rate is the quota published under `L-19F66BE5` (TEN
/// calls per second, published as not adjustable), the `CheckIfPhoneNumberIsOptedOut` rate the
/// quota published under `L-01EACE54` (FIFTY per second) and the `DeleteSMSSandboxPhoneNumber`
/// rate the quota published under `L-F6A3071A` (whose own figure no source available here
/// states).
/// Those are the bindings carried here, and every member of each of those rows is that one
/// quota's.
///
/// It states four further bindings: the `DeletePlatformApplication` rate is the quota published
/// under `L-9D5EC8F7` (900 calls per second, with that action named by its usage series'
/// `Resource` dimension), the EMAIL DELIVERY rate the quota published under `L-7E62C088` (TEN
/// messages per second, with the sentence that counts the messages DELIVERED to email
/// endpoints rather than one action's calls), the account's SMS MESSAGE SPEND the quota
/// published under `L-BCD4AAF3` (ONE, in USD, with the sentence it states for it) and the
/// PROMOTIONAL SMS delivery rate the quota published under `L-6635B4C9`. The `PublishBatch`
/// rate, the account's FIFO TOPICS and the `PutDataProtectionPolicy` rate those bindings
/// displaced name no code any source available here states, and no code is left vacated for
/// them, so they are published under no row.
///
/// It states the two SMS DELIVERY rates last: the PROMOTIONAL one is published under
/// `L-6635B4C9` and the TRANSACTIONAL one under `L-CC5551AD`, each at TWENTY messages per
/// second with the sentence that counts the messages of its own class delivered per second
/// ([`sms_delivery_rate_description`]) — the promotional row over the one-second window that
/// listing states for it and the transactional row over no window at all. The message
/// ATTRIBUTES of one message, which the second of those bindings displaced, name no code any
/// source available here states, so they are published under no row.
///
/// THE SMS-SANDBOX RATES ARE PUBLISHED AT ONE CALL PER SECOND: the recorded listing states
/// that figure for every sandbox row whose code it binds (`VerifySMSSandboxPhoneNumber` under
/// `L-B3509C67`, `ListSMSSandboxPhoneNumbers` under `L-C1E19420`,
/// `CreateSMSSandboxPhoneNumber` under `L-7B7E3FB8`), beside the one call per second it
/// publishes `SetSMSAttributes` and `ListOriginationNumbers` at. The sandbox ACCOUNT-STATUS
/// READ is not one of them: that listing publishes it at TEN calls per second under
/// `L-2EE2434F`, the figure it also publishes this service's TAGGING and PERMISSION actions
/// at, so that figure is the row's rather than every row's that names the sandbox.
/// A row whose CODE that listing
/// binds therefore carries that figure. A row published under a code whose own quota no source
/// names keeps the limit recorded for THAT CODE instead, which is a fact of the code rather
/// than of the plane the row carries for it.
///
/// THE CODES NO SOURCE BINDS. The other codes of this catalog are codes no source
/// available here names the quota of. Each keeps a row, as the module header says every
/// published code does — a code AWS publishes a quota under that resolved nowhere would
/// make a quota that exists in AWS look nonexistent — and such a row carries the NAME, the
/// SENTENCE and the LIMIT of the quota it has carried, or, where a binding above took that
/// quota to its own code, of the quota that binding displaced (
/// `L-9A72FF33` carries the `GetSMSAttributes` rate, the one the `L-C1E19420`
/// binding displaced;
/// and `L-CC5551AD` carries the TRANSACTIONAL SMS delivery rate the recorded listing binds to
/// it). Such a row is not a claim that AWS
/// publishes that quota under that code, and it is replaced the moment the quota the code
/// publishes can be sourced.
///
/// A code the recording reports a CLASS for carries a plane of that class. The recorded
/// listing publishes a per-API RATE under `L-9A72FF33` — the
/// row served under it diverges on
/// the name, the sentence, the limit and the action its usage series counts, never on the
/// one-second window or the call-count class — so that code carries a displaced RATE
/// rather than one of the displaced counted planes, and the one it carries is the rate whose
/// own recorded adjustability matches the adjustability recorded for that code.
///
/// The `ListSubscriptions` rate, the per-topic SUBSCRIPTION plane and the `UntagResource`
/// rate are the quotas the recorded listing publishes under `L-21C7FFA6`, `L-A4340BCD` and
/// `L-A30AD1BE`: the subscription plane is published at 12,500,000 with the sentence that
/// counts the CONFIRMED and the PENDING subscriptions of a topic alike, and the
/// `UntagResource` rate at TEN calls per second over the one-second window and the call count
/// of the rate class, never as a bare count with neither. The `GetSMSAttributes` rate is
/// published at TWENTY calls per second under `L-9A72FF33`.
///
/// The `ListSubscriptions` rate, which this catalog used to key on `L-4126E74A`, and the
/// MESSAGE SIZE plane, which it used to key on `L-A228E0EB`, are left with no code of their
/// own — the bindings above take those codes to the quotas AWS publishes under them, and
/// vacate fewer codes than they displace planes — and are therefore published under no row.
///
/// What IS each of those codes' own published fact is its ADJUSTABILITY, which the
/// recorded listing reports per code — it publishes some of this service's quotas as fixed
/// and others as taking an increase — so every row below carries the adjustability
/// recorded for ITS code rather than one its plane or its class would imply.
pub(in crate::state) fn sns_quotas() -> Vec<QuotaRow> {
    vec![
        // The `CheckIfPhoneNumberIsOptedOut` rate, which the recorded listing publishes under
        // THIS code at FIFTY calls per second as a fixed quota. The `GetDataProtectionPolicy`
        // rate this code had carried is left with no code of its own and is therefore
        // published under no row (see the header).
        sns_transaction_rate("L-01EACE54", "CheckIfPhoneNumberIsOptedOut", 50.0).fixed(),
        // The `GetEndpointAttributes` rate, which the recorded listing publishes under
        // THIS code at 900 calls per second. The `CheckIfPhoneNumberIsOptedOut` rate this
        // code had carried is published under `L-01EACE54` above, the code the recorded
        // listing binds it to.
        sns_transaction_rate("L-038DA0E0", "GetEndpointAttributes", 900.0),
        // The `ListTopics` rate, which the recorded listing publishes under THIS code. The
        // `CreateSMSSandboxPhoneNumber` rate this code had carried is published under
        // `L-7B7E3FB8` below, the code the recorded listing binds it to.
        sns_transaction_rate("L-039289D5", "ListTopics", 30.0).fixed(),
        // The SMS attributes of the account are set at ONE call per second, which the
        // recorded listing publishes under this code as a fixed quota.
        sns_transaction_rate("L-154ECCA7", "SetSMSAttributes", 1.0).fixed(),
        // The `ListPhoneNumbersOptedOut` rate, which the recorded listing publishes under THIS
        // code at TEN calls per second as a fixed quota: a row of the RATE class, so it carries
        // the one-second window and that action's `AWS/Usage` call count. The per-topic
        // SUBSCRIPTION plane this code had carried is published under `L-A4340BCD` below, the
        // code the recorded listing binds it to.
        sns_transaction_rate("L-19F66BE5", "ListPhoneNumbersOptedOut", 10.0).fixed(),
        // The account's PENDING SUBSCRIPTION plane: a counted plane rather than a rate,
        // so CloudWatch publishes its usage as the service's `AWS/Usage` RESOURCE count,
        // under the series the recorded listing names for it.
        quota("Pending Subscriptions per Account", 5000.0)
            .code("L-1A43D3DB")
            .metric(usage_metric(
                SNS_USAGE_SERVICE,
                &[
                    ("Class", "None"),
                    ("Resource", "ApproximateNumberOfPendingSubscriptions"),
                    ("Type", "Resource"),
                ],
            ))
            .describe(
                "The maximum number of pending subscriptions per AWS account, across all \
                 regions.",
            ),
        // The `ListSubscriptions` rate, which the recorded listing publishes under THIS code:
        // a row of the RATE class, so it carries the one-second window and that action's
        // `AWS/Usage` call count, at this code's own recorded adjustability and the limit
        // recorded for THIS code. The `GetDataProtectionPolicy` rate this code had carried is
        // left with no code of its own and is therefore published under no row (see the
        // header).
        sns_transaction_rate("L-21C7FFA6", "ListSubscriptions", 30.0).fixed(),
        // The `GetSMSSandboxAccountStatus` rate, which the recorded listing publishes under
        // THIS code at TEN calls per second. The `DeleteEndpoint` rate this code had carried
        // is published under `L-2FE42A3E` below, the code the recorded listing binds it to.
        sns_transaction_rate("L-2EE2434F", "GetSMSSandboxAccountStatus", 10.0).fixed(),
        // The `DeleteEndpoint` rate, which the recorded listing publishes under THIS code at
        // 900 calls per second. The `DeletePlatformApplication` rate this code had carried is
        // published under `L-9D5EC8F7` below, the code the recorded listing binds it to.
        sns_transaction_rate("L-2FE42A3E", "DeleteEndpoint", 900.0),
        // The rates the recorded listing names, each under the code THAT listing publishes
        // it under; `ListSubscriptionsByTopic` is published as NOT adjustable.
        sns_transaction_rate("L-390AADBE", "ListSubscriptionsByTopic", 30.0).fixed(),
        // The FILTER POLICIES of the account, which the recorded listing publishes under
        // this code: a counted plane rather than one API's call rate, so CloudWatch
        // publishes its usage as the service's `AWS/Usage` RESOURCE count under the series
        // that listing names for it, and the sentence SNS words it with states that one
        // subscription carries at most one policy. Naming the metric also carries the
        // window those counts are published over, as every metered plane of this catalog
        // does. The listing also states the figure it publishes the plane at
        // ([`PUBLISHED_FILTER_POLICIES_PER_ACCOUNT`]). The `ListSubscriptions` rate this
        // code had carried is left with no code of its own and is therefore published under
        // no row (see the header).
        quota(
            "Filter Policies per Account",
            PUBLISHED_FILTER_POLICIES_PER_ACCOUNT,
        )
        .code("L-4126E74A")
        .metric(usage_metric(
            SNS_USAGE_SERVICE,
            &[
                ("Class", "None"),
                ("Resource", "ApproximateNumberOfFilterPolicies"),
                ("Type", "Resource"),
            ],
        ))
        .describe(
            "The maximum number of Amazon SNS filter policies that an AWS account can \
             assign to Amazon SNS subscriptions (one subscription can have a maximum of \
             one filter policy).",
        ),
        // The `ListPlatformApplications` rate, which the recorded listing publishes under
        // THIS code as a rate row of the class — so it carries the one-second window and
        // that action's `AWS/Usage` call count — at this code's own recorded adjustability.
        // Its published figure is not among the data available here, so the row carries the
        // one this catalog has published for the plane, marked here rather than cited. The
        // account's FIFO topics this code had carried are left with no code of their own and
        // are therefore published under no row (see the header).
        sns_transaction_rate("L-41B81227", "ListPlatformApplications", 15.0).fixed(),
        // The `ListEndpointsByPlatformApplication` rate, which the recorded listing
        // publishes under THIS code. The `GetDataProtectionPolicy` rate this code had
        // carried is left with no code of its own and is therefore published under no row.
        sns_transaction_rate("L-4659BFC2", "ListEndpointsByPlatformApplication", 30.0).fixed(),
        sns_transaction_rate("L-4738DDCE", "CreatePlatformApplication", 900.0),
        sns_transaction_rate("L-4EE37BC0", "SetEndpointAttributes", 900.0),
        // The TOPIC plane of the account, which the recorded listing publishes under this
        // code: a counted plane rather than a rate, so CloudWatch publishes its usage as
        // the service's `AWS/Usage` RESOURCE count under the series that listing names for
        // it, and the sentence SNS words it with states that the plane is counted across
        // all regions rather than per region.
        quota("Topics per Account", 100_000.0)
            .code("L-61103206")
            .metric(usage_metric(
                SNS_USAGE_SERVICE,
                &[
                    ("Class", "None"),
                    ("Resource", "ApproximateNumberOfTopics"),
                    ("Type", "Resource"),
                ],
            ))
            .describe(
                "The maximum number of Amazon SNS topics that an AWS account can create \
                 across all regions.",
            ),
        // The `ListOriginationNumbers` rate, which the recorded listing publishes under THIS
        // code at ONE call per second. The `GetSMSSandboxAccountStatus` rate this code had
        // carried is published under `L-2EE2434F` above, the code the recorded listing binds
        // it to.
        sns_transaction_rate("L-6521CF3A", "ListOriginationNumbers", 1.0).fixed(),
        // The PROMOTIONAL SMS delivery rate, which the recorded listing publishes under THIS
        // code at TWENTY messages per second, under the name that states the message class it
        // delivers and with the sentence it states for that class
        // ([`sms_delivery_rate_description`]) over the one-second window it publishes this row
        // on. The `PutDataProtectionPolicy` rate this code had carried is left with no code of
        // its own and is therefore published under no row (see the header).
        quota("Promotional SMS Message Delivery Rate per Second", 20.0)
            .code("L-6635B4C9")
            .fixed()
            .period(1, "SECOND")
            .describe(&sms_delivery_rate_description("promotional SMS")),
        // The `RemovePermission` rate, which the recorded listing publishes under THIS code
        // at ten calls per second and as a fixed quota. The `GetTopicAttributes` rate this
        // code had carried is published under `L-820458B0` below, the code the recorded
        // listing binds it to.
        sns_transaction_rate("L-6A04D1EB", "RemovePermission", 10.0).fixed(),
        // The `CreateSMSSandboxPhoneNumber` rate, which the recorded listing publishes under
        // THIS code at the ONE call per second it publishes every sandbox rate at (see the
        // header). The `GetDataProtectionPolicy` rate this code had carried is left with no
        // code of its own and is therefore published under no row (see the header).
        sns_transaction_rate("L-7B7E3FB8", "CreateSMSSandboxPhoneNumber", 1.0).fixed(),
        // The EMAIL delivery rate, which the recorded listing publishes under THIS code at TEN
        // messages per second with the sentence it states for the plane: a count of the messages
        // DELIVERED to a channel's endpoints per second rather than of one action's calls, so it
        // carries no call count ([`sns_delivery_rate`]). The `DeletePlatformApplication` rate
        // this code had carried is published under `L-9D5EC8F7` below, the code the recorded
        // listing binds it to.
        sns_delivery_rate(
            "L-7E62C088",
            "Email Delivery Rate per Second",
            "email",
            10.0,
        )
        .fixed(),
        // The `GetTopicAttributes` rate, which the recorded listing publishes under THIS code.
        // Its published figure is not among the data available here, so the row carries the
        // figure of this service's ATTRIBUTE-API rate rows — the 900 calls per second its
        // recorded `SetTopicAttributes`, `GetSubscriptionAttributes`,
        // `SetSubscriptionAttributes`, `GetEndpointAttributes` and
        // `GetPlatformApplicationAttributes` rows are published at — rather than one chosen
        // here. The `ListPhoneNumbersOptedOut` rate this code had carried is published under
        // `L-19F66BE5` above, the code the recorded listing binds it to.
        sns_transaction_rate("L-820458B0", "GetTopicAttributes", 900.0),
        sns_transaction_rate("L-856966E8", "OptInPhoneNumber", 20.0).fixed(),
        sns_transaction_rate("L-876E1222", "GetSubscriptionAttributes", 900.0),
        sns_transaction_rate("L-93308085", "Unsubscribe", 100.0).fixed(),
        // The `ListTagsForResource` rate, which the recorded listing publishes under THIS
        // code at ten calls per second and as a fixed quota. The
        // `ListSMSSandboxPhoneNumbers` rate this code had carried is published under
        // `L-9A72FF33` below, the code this binding vacated.
        sns_transaction_rate("L-93CEC191", "ListTagsForResource", 10.0).fixed(),
        // A code whose own published quota no source available here states, carrying the
        // rate the `L-C1E19420` binding displaced — the `GetSMSAttributes` rate, published as
        // fixed like this code — at this code's own recorded adjustability (see the header).
        sns_transaction_rate("L-9A72FF33", "GetSMSAttributes", 20.0).fixed(),
        // The `DeletePlatformApplication` rate, which the recorded listing publishes under THIS
        // code at 900 calls per second — the rate this service publishes its other platform
        // actions at — with that action named by the `Resource` dimension of its usage series.
        // The `PublishBatch` rate this code had carried is left with no code of its own and is
        // therefore published under no row (see the header).
        sns_transaction_rate("L-9D5EC8F7", "DeletePlatformApplication", 900.0),
        // The `AddPermission` rate, which the recorded listing publishes under THIS code: a
        // row of the rate class, so it carries the one-second window and that action's
        // `AWS/Usage` call count, at the ten calls per second recorded under this code — the
        // rate this service publishes its sibling `RemovePermission` action at. The message
        // ATTRIBUTE plane this code had carried is published under `L-CC5551AD` below, the code
        // this binding vacated.
        sns_transaction_rate("L-A05852B7", "AddPermission", 10.0).fixed(),
        // The `SetPlatformApplicationAttributes` rate, which the recorded listing publishes
        // under THIS code at 900 calls per second. The MESSAGE SIZE plane this code had carried
        // is left with no code of its own and is therefore published under no row (see the
        // header).
        sns_transaction_rate("L-A228E0EB", "SetPlatformApplicationAttributes", 900.0),
        // The `UntagResource` rate, which the recorded listing publishes under THIS code at TEN
        // calls per second: a row of the RATE class, so it carries the one-second window AWS
        // publishes such a quota over and that action's `AWS/Usage` call count, never a bare
        // count with neither. The account's FIFO topics this code had carried are left with no
        // code of their own and are therefore published under no row (see the header).
        sns_transaction_rate("L-A30AD1BE", "UntagResource", 10.0).fixed(),
        // The SUBSCRIPTIONS of one TOPIC, which the recorded listing publishes under THIS code
        // at 12,500,000 with the sentence it states for the plane — a counted plane of one
        // topic rather than one API's call rate, so it carries no window and no account-level
        // usage series, and its sentence states that the count takes in the CONFIRMED and the
        // PENDING subscriptions alike. The `PutDataProtectionPolicy` rate this code had
        // carried is left with no code of its own and is therefore published under no row (see
        // the header).
        quota("Subscriptions per Topic", 12_500_000.0)
            .code("L-A4340BCD")
            .fixed()
            .describe(
                "The maximum number of subscriptions per topic, including confirmed and \
                 pending subscriptions.",
            ),
        sns_transaction_rate("L-AB928142", "CreateTopic", 900.0),
        // The SMS-SANDBOX VERIFICATION rate, which the recorded listing publishes under
        // this code at ONE call per second as a fixed quota.
        sns_transaction_rate("L-B3509C67", "VerifySMSSandboxPhoneNumber", 1.0).fixed(),
        sns_transaction_rate("L-B6107771", "SetSubscriptionAttributes", 900.0),
        // The FILTER POLICIES of one TOPIC, which the recorded listing publishes under this
        // code at 200: a counted plane of one topic rather than one API's call rate, so — like
        // this service's other per-topic plane — it is metered by no account-level series and
        // carries no window. The sentence the listing publishes under this code words the plane
        // as the filter policies ONE TOPIC assigns to its subscriptions and states that one
        // subscription carries at most one policy, the way the sentence of the ACCOUNT's
        // filter-policy plane (`L-4126E74A`) words the same fact for the account.
        quota("Filter Policies per Topic", 200.0)
            .code("L-B96EDA7D")
            .describe(
                "The maximum number of Amazon SNS filter policies that an Amazon SNS topic can \
                 assign to Amazon SNS subscriptions (one subscription can have a maximum of \
                 one filter policy).",
            ),
        sns_transaction_rate("L-B98ECD3E", "DeleteTopic", 900.0),
        sns_transaction_rate("L-BBD4D2FF", "Subscribe", 100.0).fixed(),
        // The account's SMS MESSAGE SPEND, which the recorded listing publishes under THIS code
        // at ONE with the sentence it states for the plane: an amount in USD rather than a count
        // of resources, so it carries no usage series and no window. The account's FIFO topics
        // this code had carried are left with no code of their own and are therefore published
        // under no row (see the header).
        quota("SMS Message Spending in USD", 1.0)
            .code("L-BCD4AAF3")
            .describe(
                "The maximum amount, in USD, that an AWS account can spend on sending SMS \
                 messages.",
            ),
        // The `TagResource` rate, which the recorded listing publishes under THIS code at TEN
        // calls per second — the rate this service publishes its sibling tagging action
        // `ListTagsForResource` at and the limit recorded under this code. The `PublishBatch`
        // rate this code had carried is left with no code of its own and is therefore published
        // under no row (see the header).
        sns_transaction_rate("L-BF824DE9", "TagResource", 10.0).fixed(),
        // The `ListSMSSandboxPhoneNumbers` rate, which the recorded listing publishes under
        // THIS code at the ONE call per second it publishes every sandbox rate at (see the
        // header). The `GetSMSAttributes` rate this code had carried is published under
        // `L-9A72FF33` above, the code this binding vacated.
        sns_transaction_rate("L-C1E19420", "ListSMSSandboxPhoneNumbers", 1.0).fixed(),
        // The TRANSACTIONAL SMS delivery rate, which the recorded listing publishes under THIS
        // code at TWENTY messages per second, under the name that states the message class it
        // delivers and with the sentence it states for that class
        // ([`sms_delivery_rate_description`]). That listing publishes this row with NO window
        // of its own, unlike the promotional rate beside it, so the row states none. The
        // message ATTRIBUTES one message may carry, which this code had carried, name no code
        // any source available here states, so they are published under no row (see the
        // header).
        quota("Transactional SMS Message Delivery Rate per Second", 20.0)
            .code("L-CC5551AD")
            .fixed()
            .describe(&sms_delivery_rate_description("transactional SMS")),
        sns_transaction_rate("L-E1E48E53", "CreatePlatformEndpoint", 900.0),
        sns_transaction_rate("L-F35E8445", "GetPlatformApplicationAttributes", 900.0),
        // The `SetTopicAttributes` rate, which the recorded listing publishes under THIS
        // code at 900 calls per second. The `GetSMSAttributes` rate this code had carried is
        // published under `L-C1E19420` above, the code this binding vacated.
        sns_transaction_rate("L-F514C636", "SetTopicAttributes", 900.0),
        // The `DeleteSMSSandboxPhoneNumber` rate, which the recorded listing publishes under
        // THIS code. Its published figure is not among the data available here, so the row
        // carries the ONE call per second this service publishes every sourced SMS-SANDBOX rate
        // at (see the header) rather than one chosen here. The `PublishBatch` rate this code
        // had carried is left with no code of its own and is therefore published under no row
        // (see the header).
        sns_transaction_rate("L-F6A3071A", "DeleteSMSSandboxPhoneNumber", 1.0).fixed(),
        // The account's PUBLISHED-MESSAGE rate, the one rate of this catalog SNS publishes
        // as a count of MESSAGES over the second rather than as a count of one action's
        // calls: the recorded listing names and describes it that way, publishes it over
        // the one-second window of the rate class, and meters it with an `AWS/Usage`
        // metric that is NOT a call count of an API — a resource-usage series summed over
        // the window. The listing names the series it is read from — the account's
        // published-message count — so the metric carries that `Resource` dimension.
        quota("Messages Published per Second", 9000.0)
            .code("L-F8E2BA85")
            .period(1, "SECOND")
            .metric(aws_usage_metric(
                "ResourceCount",
                "Sum",
                SNS_USAGE_SERVICE,
                &[
                    ("Class", "None"),
                    ("Resource", "NumberOfMessagesPublishedPerAccount"),
                    ("Type", "Resource"),
                ],
            ))
            .describe("The maximum number of messages published per second."),
        sns_transaction_rate("L-FF07E5EA", "ConfirmSubscription", 900.0),
    ]
}
