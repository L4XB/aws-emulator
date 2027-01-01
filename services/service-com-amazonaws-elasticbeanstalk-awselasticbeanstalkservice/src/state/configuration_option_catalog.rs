// SPDX-License-Identifier: CC0-1.0

//! The service-owned configuration-option catalog: what a platform version
//! DEFINES, which `DescribeConfigurationOptions` reports and the environment
//! derivations resolve an option's value from.
//!
//! Split out of [`super`] so the option tables live beside the code that reads
//! them.

use super::*;

/// `ConfigurationOptionDescription$ChangeSeverity`: "There is no interruption
/// to the environment or application availability."
pub const CHANGE_SEVERITY_NO_INTERRUPTION: &str = "NoInterruption";
/// See [`CHANGE_SEVERITY_NO_INTERRUPTION`]. "The environment is entirely
/// restarted, all A resources are deleted and recreated, and the environment is
/// unavailable during the process."
pub const CHANGE_SEVERITY_RESTART_ENVIRONMENT: &str = "RestartEnvironment";
/// See [`CHANGE_SEVERITY_NO_INTERRUPTION`]. "The environment is available the
/// entire time. However, a short application outage occurs when the application
/// servers on the running Amazon EC2 instances are restarted."
pub const CHANGE_SEVERITY_RESTART_APPLICATION_SERVER: &str = "RestartApplicationServer";

/// `ConfigurationOptionValueType`: "List: Values for this option are multiple
/// selections from the possible values." Read from the modelled value set, so
/// this service cannot publish a type the model does not declare.
pub const OPTION_VALUE_TYPE_LIST: &str = CONFIGURATION_OPTION_VALUE_TYPE_VALUES[0];
/// See [`OPTION_VALUE_TYPE_LIST`]. "Scalar: Values for this option are a single
/// selection from the possible values, or an unformatted string, or numeric
/// value governed by the `MIN/MAX/Regex` constraints."
///
/// The member's documentation also mentions a `Boolean` and a `Json` type, but
/// the model's `ConfigurationOptionValueType` enum declares only `List` and
/// `Scalar` ([`CONFIGURATION_OPTION_VALUE_TYPE_VALUES`]), and the model is what
/// this service answers against: an option whose value is a boolean is a
/// `Scalar` whose [`BOOLEAN_VALUE_OPTIONS`] say which two values it takes, which
/// carries the same information inside the declared value set.
pub const OPTION_VALUE_TYPE_SCALAR: &str = CONFIGURATION_OPTION_VALUE_TYPE_VALUES[1];

/// The two values a boolean-valued configuration option takes, as its
/// `ValueOptions`. See [`OPTION_VALUE_TYPE_SCALAR`].
pub const BOOLEAN_VALUE_OPTIONS: &[&str] = &["false", "true"];

/// The `false` of that pair — the value a boolean option that is OFF carries,
/// read from the published set so the catalog and the handlers that read a
/// boolean option out of a configuration cannot spell it two ways.
pub const BOOLEAN_FALSE: &str = BOOLEAN_VALUE_OPTIONS[0];
/// The `true` of that pair. See [`BOOLEAN_FALSE`].
pub const BOOLEAN_TRUE: &str = BOOLEAN_VALUE_OPTIONS[1];

/// How long the name of a resource of the environment's Amazon CloudFormation
/// stack can be: a stack addresses each of its resources by that resource's
/// LOGICAL ID, which is alphanumeric and at most 255 characters long.
///
/// `OptionSpecification$ResourceName` is modelled `@length 1..256`, so a name of
/// 256 characters is one the API ACCEPTS and no resource of that stack can
/// carry. That is why a specification stating such a name is answered rather
/// than refused: it names no resource, and so no option set on one — see
/// [`ConfigurationOption::is_named_by`].
pub const MAX_STACK_RESOURCE_NAME: usize = 255;

/// One configuration option a platform version defines — one
/// `ConfigurationOptionDescription` before it reaches the wire.
///
/// `default_value` is the option's documented default and `""` means the option
/// HAS no default (the member is then absent rather than an empty string);
/// `value_options` empty likewise means the option draws from no fixed value
/// set. The four restriction members are each present only where the option
/// carries that restriction, which is what makes the published description
/// typed: a numeric option carries a range, a string option a length or a
/// regular expression, and a selection carries its value set.
#[derive(Debug, Clone, Copy)]
pub struct ConfigurationOption {
    pub namespace: &'static str,
    pub name: &'static str,
    pub default_value: &'static str,
    /// One of [`CHANGE_SEVERITY_NO_INTERRUPTION`],
    /// [`CHANGE_SEVERITY_RESTART_ENVIRONMENT`] and
    /// [`CHANGE_SEVERITY_RESTART_APPLICATION_SERVER`].
    pub change_severity: &'static str,
    /// Whether the SERVICE owns this option's VALUE — one it sets on the
    /// environment it provisions (the topic it created, the queue it created)
    /// rather than one the caller supplies. It is what decides whether an
    /// `OptionsToRemove` may take the option out of a configuration set; it is
    /// NOT the published `UserDefined` flag, which answers whether the USER
    /// defined the option and so is false for every option this catalog
    /// publishes (see [`ConfigurationOption::to_description`]).
    pub service_owned: bool,
    /// One of [`OPTION_VALUE_TYPE_LIST`] and [`OPTION_VALUE_TYPE_SCALAR`].
    pub value_type: &'static str,
    /// Whether the option's values are "either true or false" —
    /// `ConfigurationOptionDescription$ValueType` documents a `Boolean` type the
    /// model's own enum does not declare, so a boolean option publishes the
    /// declared `Scalar` with [`BOOLEAN_VALUE_OPTIONS`] as its value set
    /// ([`OPTION_VALUE_TYPE_SCALAR`]) and records HERE that the set is a
    /// boolean's. What reads it is the refusal a value outside the set earns:
    /// Elastic Beanstalk words a non-boolean value for a boolean option as not
    /// being a boolean rather than as being outside a list of allowed values.
    pub boolean: bool,
    /// "If specified, values for the configuration option are selected from this
    /// list" — IN THE ORDER the option reference publishes them, which is the
    /// order `ConfigurationOptionDescription$ValueOptions` reports and the order
    /// an entry here states them in (see [`Self::with_values`]).
    pub value_options: &'static [&'static str],
    pub min_value: Option<i32>,
    pub max_value: Option<i32>,
    pub max_length: Option<i32>,
    /// `(Pattern, Label)` — "the regular expression pattern that a string
    /// configuration option value with this restriction must match" and "a
    /// unique name representing this regular expression".
    pub regex: Option<(&'static str, &'static str)>,
}

impl ConfigurationOption {
    /// A scalar option with no restriction beyond its type: the four
    /// `with_*` builders below add the ones an option carries, so a table entry
    /// states only what is true of THAT option.
    pub const fn new(
        namespace: &'static str,
        name: &'static str,
        change_severity: &'static str,
        default_value: &'static str,
    ) -> Self {
        Self {
            namespace,
            name,
            default_value,
            change_severity,
            service_owned: false,
            value_type: OPTION_VALUE_TYPE_SCALAR,
            boolean: false,
            value_options: &[],
            min_value: None,
            max_value: None,
            max_length: None,
            regex: None,
        }
    }

    /// "If specified, values for the configuration option are selected from
    /// this list."
    ///
    /// The ORDER is part of the value: a description reports the list as this
    /// catalog states it, never sorted, so an entry spells the values in the
    /// order the option reference publishes them for that option.
    pub const fn with_values(mut self, value_options: &'static [&'static str]) -> Self {
        self.value_options = value_options;
        self
    }

    /// A boolean-valued option: a scalar whose value set is `true` | `false`.
    /// See [`OPTION_VALUE_TYPE_SCALAR`] and [`Self::boolean`].
    pub const fn boolean(mut self) -> Self {
        self.boolean = true;
        self.with_values(BOOLEAN_VALUE_OPTIONS)
    }

    /// An option whose value is "multiple selections from the possible values".
    pub const fn multi_valued(mut self) -> Self {
        self.value_type = OPTION_VALUE_TYPE_LIST;
        self
    }

    /// "The configuration option must be a numeric value greater than this
    /// value" and "less than this value".
    pub const fn with_range(mut self, min_value: i32, max_value: i32) -> Self {
        self.min_value = Some(min_value);
        self.max_value = Some(max_value);
        self
    }

    /// "The configuration option must be a string value no longer than this
    /// value."
    pub const fn with_max_length(mut self, max_length: i32) -> Self {
        self.max_length = Some(max_length);
        self
    }

    /// "The configuration option must be a string value that satisfies this
    /// regular expression."
    pub const fn with_regex(mut self, pattern: &'static str, label: &'static str) -> Self {
        self.regex = Some((pattern, label));
        self
    }

    /// An option whose VALUE the SERVICE sets rather than the caller — see
    /// [`Self::service_owned`].
    pub const fn service_owned(mut self) -> Self {
        self.service_owned = true;
        self
    }

    /// The identity of an option: "a unique namespace identifying the option's
    /// associated Amazon Web Services resource" and "the name of the
    /// configuration option" together, which is also what an
    /// `OptionSpecification` names one by.
    pub fn key(&self) -> (&'static str, &'static str) {
        (self.namespace, self.name)
    }

    /// Whether `specification` names this option: every member the
    /// specification STATES has to match, so a specification carrying only a
    /// namespace selects that whole namespace — "if specified, restricts the
    /// descriptions to only the specified options".
    ///
    /// `ResourceName` is "a unique resource name for a time-based scaling
    /// configuration option": it names the resource an option is SET on, not an
    /// option the catalog DEFINES, so it never restricts WHICH option is
    /// described — and a specification that states it ALONE names no option of
    /// the catalog at all, so it selects nothing rather than everything.
    ///
    /// A `ResourceName` no resource of the environment's stack could carry
    /// ([`MAX_STACK_RESOURCE_NAME`]) names no resource, and so no option set on
    /// one: such a specification selects nothing, whatever namespace and option
    /// name stand beside it. It is answered rather than refused because the
    /// modelled length of the member (`@length 1..256`) admits it.
    pub fn is_named_by(&self, specification: &OptionSpecification) -> bool {
        let namespace = specification.namespace.as_deref();
        let option_name = specification.option_name.as_deref();
        if specification
            .resource_name
            .as_deref()
            .is_some_and(|name| name.chars().count() > MAX_STACK_RESOURCE_NAME)
        {
            return false;
        }
        if namespace.is_none() && option_name.is_none() {
            return false;
        }
        namespace.is_none_or(|namespace| namespace == self.namespace)
            && option_name.is_none_or(|option_name| option_name == self.name)
    }

    /// The modelled `ConfigurationOptionDescription` for this option.
    pub fn to_description(&self) -> ConfigurationOptionDescription {
        ConfigurationOptionDescription {
            namespace: Some(self.namespace.to_string()),
            name: Some(self.name.to_string()),
            default_value: stated(self.default_value),
            change_severity: Some(self.change_severity.to_string()),
            // "true: This configuration option was defined by the user …
            // false: This configuration was not defined by the user." Every
            // option this catalog publishes is one the PLATFORM VERSION
            // defines, so none of them was defined by the user; an option the
            // caller defines (an application environment variable, which the
            // caller names) is not in the catalog at all, which is why there is
            // no `true` here to read off a catalog entry.
            user_defined: Some(false),
            value_type: Some(self.value_type.to_string()),
            value_options: (!self.value_options.is_empty()).then(|| {
                self.value_options
                    .iter()
                    .map(|value| (*value).to_string())
                    .collect()
            }),
            min_value: self.min_value,
            max_value: self.max_value,
            max_length: self.max_length,
            regex: self.regex.map(|(pattern, label)| OptionRestrictionRegex {
                pattern: Some(pattern.to_string()),
                label: Some(label.to_string()),
            }),
            // The option reference's own sentence about the option, from the
            // one table that holds them (see
            // [`super::configuration_option_descriptions`]); a unit test there
            // pins that every published option has one.
            description: option_description(self.namespace, self.name).map(str::to_string),
        }
    }
}

/// `aws:elb:healthcheck` / `Target`'s documented default: the check the classic
/// load balancer makes on an instance to decide whether it is healthy, stated as
/// the protocol and the port it is made on.
pub(super) const DEFAULT_HEALTH_CHECK_TARGET: &str = "TCP:80";

/// The value a load-balancer listener port carries when the balancer does NOT
/// listen on it — `aws:elb:loadbalancer` / `LoadBalancerHTTPSPort`'s documented
/// default, since an environment's balancer serves no HTTPS listener until a
/// certificate is configured for one.
pub(super) const LISTENER_PORT_OFF: &str = "OFF";

/// `aws:autoscaling:updatepolicy:rollingupdate` / `Timeout`'s documented default
/// — "the maximum amount of time to wait for all instances in a batch of
/// instances to pass health checks", as the ISO 8601 duration the option is
/// stated in.
pub(super) const DEFAULT_ROLLING_UPDATE_TIMEOUT: &str = "PT30M";

/// The namespace holding the options of the CloudWatch alarm an environment's
/// Auto Scaling group scales on, as the published option reference names it
/// ("General options for all environments").
pub(super) const NAMESPACE_AUTOSCALING_TRIGGER: &str = "aws:autoscaling:trigger";

/// The namespace holding the options of the UPDATE POLICY an environment's Auto
/// Scaling group is rolled through a configuration change under, as the same
/// reference names it.
///
/// The policy is an attribute OF that group rather than a resource of its own,
/// so every option in it configures the group (see
/// [`RESOURCE_BOUND_OPTION_NAMESPACES`]).
pub(super) const NAMESPACE_ROLLING_UPDATE: &str = "aws:autoscaling:updatepolicy:rollingupdate";

/// The option of [`NAMESPACE_AUTOSCALING_ASG`] that says whether the group
/// replaces an instance Amazon EC2 has marked for interruption before it is
/// taken away — "Capacity Rebalancing", which the group either does or does not.
pub(super) const OPTION_ENABLE_CAPACITY_REBALANCING: &str = "EnableCapacityRebalancing";

/// The two thresholds that trigger watches, and the two scale increments the
/// group is adjusted by when one of them is breached: "the amount by which to
/// scale" out, and in. Named here because each of the four is set on a stack
/// resource of its OWN (see [`RESOURCE_BOUND_OPTIONS`]), so the catalog and the
/// binding cannot spell one of them a second way.
pub(super) const OPTION_UPPER_THRESHOLD: &str = "UpperThreshold";
/// See [`OPTION_UPPER_THRESHOLD`].
pub(super) const OPTION_LOWER_THRESHOLD: &str = "LowerThreshold";
/// See [`OPTION_UPPER_THRESHOLD`].
pub(super) const OPTION_UPPER_BREACH_SCALE_INCREMENT: &str = "UpperBreachScaleIncrement";
/// See [`OPTION_UPPER_THRESHOLD`].
pub(super) const OPTION_LOWER_BREACH_SCALE_INCREMENT: &str = "LowerBreachScaleIncrement";

/// The namespace of the VPC an environment runs in, and the option naming that
/// VPC — the one option of the namespace that is set on the security group the
/// service creates inside it (see [`RESOURCE_BOUND_OPTIONS`]).
pub(super) const NAMESPACE_EC2_VPC: &str = "aws:ec2:vpc";
/// See [`NAMESPACE_EC2_VPC`].
pub(super) const OPTION_VPC_ID: &str = "VPCId";
/// The option of that namespace naming the subnets of the VPC an environment's
/// instances are launched into — the ones the Auto Scaling group spans, which is
/// the resource it is set on (see [`RESOURCE_BOUND_OPTIONS`]).
pub(super) const OPTION_SUBNETS: &str = "Subnets";
/// The option of that namespace that says whether the environment's instances
/// get a public IP address when they are LAUNCHED: it configures the launch
/// itself rather than the network the environment sits in, so it is set on the
/// resource the instances are launched from (see
/// [`INSTANCE_LAUNCH_RESOURCE_PROPERTIES`]).
pub(super) const OPTION_ASSOCIATE_PUBLIC_IP_ADDRESS: &str = "AssociatePublicIpAddress";

/// The option naming the Availability Zones an environment's Auto Scaling group
/// spans when the configuration picks them itself, and the option naming the
/// machine image its instances boot: the two options the SERVICE resolves a
/// value for without publishing a fixed default for them (see
/// [`SERVICE_RESOLVED_OPTIONS`]).
pub(super) const OPTION_CUSTOM_AVAILABILITY_ZONES: &str = "Custom Availability Zones";
/// See [`OPTION_CUSTOM_AVAILABILITY_ZONES`].
pub(super) const OPTION_IMAGE_ID: &str = "ImageId";

/// The namespaces of the classic load balancer an environment sits behind: the
/// check it makes on an instance, the balancer itself, the LISTENER it serves
/// the environment on, and the policies that listener's connections are handled
/// under. All of them configure the one load-balancer resource of the
/// environment stack (see [`RESOURCE_BOUND_OPTION_NAMESPACES`]).
pub(super) const NAMESPACE_ELB_HEALTH_CHECK: &str = "aws:elb:healthcheck";
/// See [`NAMESPACE_ELB_HEALTH_CHECK`].
pub(super) const NAMESPACE_ELB_LOAD_BALANCER: &str = "aws:elb:loadbalancer";
/// See [`NAMESPACE_ELB_HEALTH_CHECK`]. The option reference names a classic
/// balancer's listener namespace after the PORT that listener serves
/// (`aws:elb:listener:<port>`), so the namespace a configuration set carries is
/// the one of the port the balancer an environment is created with listens on —
/// [`NAMESPACE_ELB_LOAD_BALANCER`] / `LoadBalancerHTTPPort`'s documented default,
/// the only listener that balancer serves until a configuration adds another.
pub(super) const NAMESPACE_ELB_DEFAULT_LISTENER: &str = "aws:elb:listener:80";
/// See [`NAMESPACE_ELB_HEALTH_CHECK`].
pub(super) const NAMESPACE_ELB_POLICIES: &str = "aws:elb:policies";

/// The port [`NAMESPACE_ELB_DEFAULT_LISTENER`] is named after, which is also
/// `LoadBalancerHTTPPort`'s documented default and the port the balancer
/// forwards to on the instances ([`DEFAULT_INSTANCE_PORT`]): named here so the
/// listener's own `InstancePort` and the namespace it is written in cannot name
/// two different ports.
pub(super) const DEFAULT_LISTENER_PORT: &str = "80";

/// The protocol the classic balancer's default listener speaks, and forwards in,
/// as the option reference states both defaults: the plain HTTP the environment's
/// proxy serves, which is also what `LoadBalancerPortProtocol` publishes for the
/// same port.
pub(super) const LISTENER_PROTOCOL_HTTP: &str = "HTTP";

/// The option of [`NAMESPACE_ENVIRONMENT`] naming the KIND of load balancer the
/// environment sits behind, and the values it takes, in the order Elastic
/// Beanstalk's own refusal lists them: the classic balancer it creates when a
/// configuration states none, then the two Elastic Load Balancing v2 families.
pub(super) const OPTION_LOAD_BALANCER_TYPE: &str = "LoadBalancerType";
/// See [`OPTION_LOAD_BALANCER_TYPE`]: the classic balancer, which is the value's
/// documented default.
pub(super) const LOAD_BALANCER_TYPE_CLASSIC: &str = "classic";
/// See [`OPTION_LOAD_BALANCER_TYPE`]: an Application Load Balancer.
pub(super) const LOAD_BALANCER_TYPE_APPLICATION: &str = "application";
/// See [`OPTION_LOAD_BALANCER_TYPE`]: a Network Load Balancer.
pub(super) const LOAD_BALANCER_TYPE_NETWORK: &str = "network";
/// See [`OPTION_LOAD_BALANCER_TYPE`]. The ORDER is part of the refusal's fixed
/// text, so the published restriction and the message a rejected value earns read
/// the same list.
pub(super) const LOAD_BALANCER_TYPES: &[&str] = &[
    LOAD_BALANCER_TYPE_CLASSIC,
    LOAD_BALANCER_TYPE_APPLICATION,
    LOAD_BALANCER_TYPE_NETWORK,
];

/// The option of [`NAMESPACE_ENVIRONMENT`] saying whether the Application Load
/// Balancer in front of the environment is one it SHARES with other environments
/// — "specify `true` to create an environment that uses a shared load balancer"
/// — rather than one of its own. The environment then adds its routing to a
/// balancer the account already holds instead of being given a dedicated one.
pub(super) const OPTION_LOAD_BALANCER_IS_SHARED: &str = "LoadBalancerIsShared";

/// The option naming the security groups a resource is reached through, which
/// the instance-launch namespace and the load balancer's namespace each define
/// one of: the instances' groups are the caller's to name, the balancer's are
/// the service's own (see [`SERVICE_RESOLVED_OPTIONS`]). Named here so the two
/// entries and the attribution cannot spell the option three ways.
pub(super) const OPTION_SECURITY_GROUPS: &str = "SecurityGroups";
/// The option of the instance-launch namespace saying whether the environment's
/// own tags travel to the instances its launch template launches — "Launch
/// Template Tag Propagation Enabled", which the environment either does or does
/// not. Named here so the catalog entry and the provisioning that honours it
/// cannot spell it two ways.
pub(super) const OPTION_LAUNCH_TEMPLATE_TAG_PROPAGATION_ENABLED: &str =
    "LaunchTemplateTagPropagationEnabled";
/// The option of the instance-launch namespace naming the addresses SSH may
/// reach the environment's instances from — the ingress rule the service puts on
/// the security group it creates for them (see [`SERVICE_RESOLVED_OPTIONS`]).
/// Named here so the catalog entry and the attribution cannot spell it two ways.
pub(super) const OPTION_SSH_SOURCE_RESTRICTION: &str = "SSHSourceRestriction";
/// The option of the load balancer's namespace naming the certificate it
/// presents on its secure listener.
pub(super) const OPTION_SSL_CERTIFICATE_ID: &str = "SSLCertificateId";

/// The upper bound the reference states for each of the trigger's three timing
/// options ("1 to 600"): the period a metric is measured over and how long a
/// threshold must be breached before the group scales, both in minutes, and how
/// MANY of those periods are evaluated, which is a count rather than a span —
/// which is why the bound is named for neither unit.
pub(super) const MAX_PUBLISHED_TRIGGER_BOUND: i32 = 600;

/// The metrics the trigger can watch, as the reference lists them for
/// `MeasureName`.
pub(super) const TRIGGER_MEASURE_NAMES: &[&str] = &[
    "CPUUtilization",
    "DiskReadBytes",
    "DiskReadOps",
    "DiskWriteBytes",
    "DiskWriteOps",
    "HealthyHostCount",
    "Latency",
    "NetworkIn",
    TRIGGER_MEASURE_NETWORK_OUT,
    "RequestCount",
    "UnHealthyHostCount",
];

/// `MeasureName`'s documented default — the bytes an instance sends out, which
/// is also why the thresholds beside it are stated in [`TRIGGER_UNIT_BYTES`].
pub(super) const TRIGGER_MEASURE_NETWORK_OUT: &str = "NetworkOut";

/// The units a watched metric can be stated in, as the reference lists them for
/// `Unit`.
pub(super) const TRIGGER_UNITS: &[&str] = &[
    "Bits",
    "Bits/Second",
    TRIGGER_UNIT_BYTES,
    "Bytes/Second",
    "Count",
    "Count/Second",
    "None",
    "Percent",
    "Seconds",
];

/// `Unit`'s documented default. See [`TRIGGER_UNITS`].
pub(super) const TRIGGER_UNIT_BYTES: &str = "Bytes";

/// The CloudWatch Logs retention periods a log group can be kept for, in days,
/// which is the value set of every `RetentionInDays` option below.
pub(super) const LOG_RETENTION_IN_DAYS: &[&str] = &[
    "1", "3", "5", "7", "14", "30", "60", "90", "120", "150", "180", "365", "400", "545", "731",
    "1827", "3653",
];

/// The namespace holding the proxy option of the Linux platforms, and the
/// option in it: "ProxyServer: specifies which web server should be used to
/// proxy connections to the application".
pub(super) const NAMESPACE_PROXY: &str = "aws:elasticbeanstalk:environment:proxy";
/// See [`NAMESPACE_PROXY`].
pub(super) const OPTION_PROXY_SERVER: &str = "ProxyServer";

/// The namespace holding the options that say how an application version is
/// deployed to an environment's instances.
pub(super) const NAMESPACE_COMMAND: &str = "aws:elasticbeanstalk:command";

/// The namespace of the options about the APPLICATION an environment runs, as
/// the published option reference names it.
pub(super) const NAMESPACE_APPLICATION: &str = "aws:elasticbeanstalk:application";

/// Its one option: "the path to which to send health check requests" — the path
/// the load balancer this service provisions requests when it checks an
/// instance.
pub(super) const OPTION_APPLICATION_HEALTHCHECK_URL: &str = "Application Healthcheck URL";

/// The namespace of the health-reporting options — which health system an
/// environment runs and how the agent on its instances reports.
pub(super) const NAMESPACE_HEALTH_REPORTING: &str =
    "aws:elasticbeanstalk:healthreporting:system";

/// The option of that namespace saying whether the health agent the platform
/// runs on an environment's instances authorizes its reports.
pub(super) const OPTION_ENHANCED_HEALTH_AUTH_ENABLED: &str = "EnhancedHealthAuthEnabled";

/// The option of that namespace holding the document the health agent reports
/// against — "the health check rules and the metrics published to CloudWatch",
/// which the service generates for the agent it runs rather than taking from a
/// caller.
pub(super) const OPTION_HEALTH_CONFIG_DOCUMENT: &str = "ConfigDocument";

/// The option naming the role Elastic Beanstalk runs an environment's MANAGED
/// platform updates under — the service-linked role the service itself assumes
/// for them.
pub(super) const OPTION_MANAGED_UPDATES_ROLE: &str = "ServiceRoleForManagedUpdates";

/// The option of [`NAMESPACE_EC2_INSTANCES`] giving "the minimum number of
/// On-Demand Instances that your Auto Scaling group provisions before
/// considering Spot Instances": the On-Demand base of the group the SERVICE
/// provisions, which stands whether or not a configuration buys Spot capacity at
/// all.
pub(super) const OPTION_SPOT_FLEET_ON_DEMAND_BASE: &str = "SpotFleetOnDemandBase";

/// The namespace holding the options that say how an environment's instances are
/// LAUNCHED, as the published option reference names it.
pub(super) const NAMESPACE_CONTROL: &str = "aws:elasticbeanstalk:control";

/// The namespace of the DEFAULT process an environment's load balancer forwards
/// requests to. The reference names a process namespace after the process
/// (`aws:elasticbeanstalk:environment:process:<name>`), and every environment
/// defines the default one, which is the process its balancer serves until a
/// configuration adds another.
pub(super) const NAMESPACE_DEFAULT_PROCESS: &str =
    "aws:elasticbeanstalk:environment:process:default";

/// The option of that namespace naming the port the process listens on, which is
/// the port the balancer forwards to ([`DEFAULT_INSTANCE_PORT`]).
pub(super) const OPTION_PORT: &str = "Port";

/// The namespace holding the options of a traffic-splitting deployment, as the
/// reference names it.
pub(super) const NAMESPACE_TRAFFIC_SPLITTING: &str = "aws:elasticbeanstalk:trafficsplitting";
/// The option in that namespace giving the "percentage or fixed number of
/// Amazon EC2 instances in the Auto Scaling group on which to simultaneously
/// perform deployments".
pub(super) const OPTION_BATCH_SIZE: &str = "BatchSize";
/// The option in the same namespace that says which of those two
/// [`OPTION_BATCH_SIZE`] is — "whether BatchSize is a fixed number of instances
/// or a percentage of them" — so the published bound a batch size is held to is
/// the bound for the type this option puts in force.
pub(super) const OPTION_BATCH_SIZE_TYPE: &str = "BatchSizeType";

/// The option in the same namespace that chooses HOW a deployment reaches the
/// instances — whether it goes to all of them at once or a batch at a time (see
/// [`super::version_deployment`], which carries the deployment out).
pub(super) const OPTION_DEPLOYMENT_POLICY: &str = "DeploymentPolicy";

/// "Deploy the new version to all instances simultaneously" —
/// [`OPTION_DEPLOYMENT_POLICY`]'s documented default, and the one value that
/// takes every instance out of service together.
pub(super) const DEPLOYMENT_POLICY_ALL_AT_ONCE: &str = "AllAtOnce";
/// Deploy onto a FRESH set of instances and move the traffic over.
pub(super) const DEPLOYMENT_POLICY_IMMUTABLE: &str = "Immutable";
/// Deploy a batch of instances at a time, keeping the rest in service.
pub(super) const DEPLOYMENT_POLICY_ROLLING: &str = "Rolling";
/// The same, with one ADDITIONAL batch launched first, so the environment keeps
/// its full capacity throughout.
pub(super) const DEPLOYMENT_POLICY_ROLLING_WITH_ADDITIONAL_BATCH: &str =
    "RollingWithAdditionalBatch";
/// The replacement of [`DEPLOYMENT_POLICY_IMMUTABLE`], with the traffic shifted
/// onto the new set gradually.
pub(super) const DEPLOYMENT_POLICY_TRAFFIC_SPLITTING: &str = "TrafficSplitting";

/// The value set [`OPTION_DEPLOYMENT_POLICY`] publishes — the whole of what a
/// configuration may put in force, so the catalog entry and the deployment that
/// READS it ([`super::version_deployment::DeploymentBatches`]) cannot disagree
/// about which policies exist.
pub(super) const DEPLOYMENT_POLICIES: &[&str] = &[
    DEPLOYMENT_POLICY_ALL_AT_ONCE,
    DEPLOYMENT_POLICY_IMMUTABLE,
    DEPLOYMENT_POLICY_ROLLING,
    DEPLOYMENT_POLICY_ROLLING_WITH_ADDITIONAL_BATCH,
    DEPLOYMENT_POLICY_TRAFFIC_SPLITTING,
];

/// The batch size type of a batch size stated as a share of the group, and
/// [`OPTION_BATCH_SIZE_TYPE`]'s documented default.
pub(super) const BATCH_SIZE_TYPE_PERCENTAGE: &str = "Percentage";
/// The value set [`OPTION_BATCH_SIZE_TYPE`] publishes: a batch size is either a
/// count of instances or a share of them.
pub(super) const BATCH_SIZE_TYPES: &[&str] = &["Fixed", BATCH_SIZE_TYPE_PERCENTAGE];

/// The highest share of an environment's instances one deployment batch can
/// cover, which is the `MaxValue` the option reference publishes for
/// [`OPTION_BATCH_SIZE`] (a percentage, so a hundred of them), and its
/// documented default — "deploy to all of the instances at once".
pub(super) const MAX_PUBLISHED_BATCH_SIZE: i32 = 100;

/// [`OPTION_BATCH_SIZE`]'s documented default as the catalog publishes it: the
/// whole of the group in one batch, which for the default batch size type is
/// that maximum share of it — written out as the option value it is, beside the
/// bound it is the whole of.
pub(super) const DEFAULT_BATCH_SIZE_VALUE: &str = "100";

/// The configuration options EVERY platform version this service publishes
/// defines: the Auto Scaling group and launch configuration, the instances and
/// the VPC they run in, the deployment command, the environment itself, health
/// reporting, log streaming, managed updates, notifications and the load
/// balancer. The namespaces and the defaults are Elastic Beanstalk's published
/// configuration-option reference ("General options for all environments").
///
/// Two of the defaults are NOT written out here: `MinSize` is
/// [`DEFAULT_MIN_SIZE`] and `EnvironmentType` is
/// [`ENVIRONMENT_TYPE_LOAD_BALANCED`], the same constants the environment
/// resource derivation reads, so the catalog cannot publish a default the rest
/// of this service does not honour. The Auto Scaling sizes' `MaxValue` is
/// [`MAX_PUBLISHED_ASG_SIZE`], the bound the option reference states for them.
pub const GENERAL_CONFIGURATION_OPTIONS: &[ConfigurationOption] = &[
    // aws:autoscaling:asg — "the minimum number of instances you want in your
    // Auto Scaling group" and the maximum, plus where they may be launched.
    ConfigurationOption::new(
        NAMESPACE_AUTOSCALING_ASG,
        "Availability Zones",
        CHANGE_SEVERITY_RESTART_ENVIRONMENT,
        "Any",
    )
    .with_values(&["Any", "Any 1", "Any 2", "Any 3"]),
    ConfigurationOption::new(
        NAMESPACE_AUTOSCALING_ASG,
        "Cooldown",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "360",
    ),
    ConfigurationOption::new(
        NAMESPACE_AUTOSCALING_ASG,
        OPTION_ENABLE_CAPACITY_REBALANCING,
        CHANGE_SEVERITY_NO_INTERRUPTION,
        BOOLEAN_FALSE,
    )
    .boolean(),
    ConfigurationOption::new(
        NAMESPACE_AUTOSCALING_ASG,
        OPTION_MAX_SIZE,
        CHANGE_SEVERITY_NO_INTERRUPTION,
        DEFAULT_MAX_SIZE_VALUE,
    )
    .with_range(0, MAX_PUBLISHED_ASG_SIZE),
    ConfigurationOption::new(
        NAMESPACE_AUTOSCALING_ASG,
        OPTION_MIN_SIZE,
        CHANGE_SEVERITY_NO_INTERRUPTION,
        DEFAULT_MIN_SIZE_VALUE,
    )
    .with_range(0, MAX_PUBLISHED_ASG_SIZE),
    // aws:autoscaling:trigger — the CloudWatch alarm the group scales on:
    // which metric is watched, over what period, and the two thresholds it
    // scales out and in at. Every environment whose group can scale defines
    // them, so they are part of the configuration a read of the set reports.
    ConfigurationOption::new(
        NAMESPACE_AUTOSCALING_TRIGGER,
        "BreachDuration",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "5",
    )
    .with_range(1, MAX_PUBLISHED_TRIGGER_BOUND),
    ConfigurationOption::new(
        NAMESPACE_AUTOSCALING_TRIGGER,
        "EvaluationPeriods",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "1",
    )
    .with_range(1, MAX_PUBLISHED_TRIGGER_BOUND),
    ConfigurationOption::new(
        NAMESPACE_AUTOSCALING_TRIGGER,
        OPTION_LOWER_BREACH_SCALE_INCREMENT,
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "-1",
    ),
    ConfigurationOption::new(
        NAMESPACE_AUTOSCALING_TRIGGER,
        OPTION_LOWER_THRESHOLD,
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "2000000",
    ),
    ConfigurationOption::new(
        NAMESPACE_AUTOSCALING_TRIGGER,
        "MeasureName",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        TRIGGER_MEASURE_NETWORK_OUT,
    )
    .with_values(TRIGGER_MEASURE_NAMES),
    ConfigurationOption::new(
        NAMESPACE_AUTOSCALING_TRIGGER,
        "Period",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "5",
    )
    .with_range(1, MAX_PUBLISHED_TRIGGER_BOUND),
    ConfigurationOption::new(
        NAMESPACE_AUTOSCALING_TRIGGER,
        "Statistic",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "Average",
    )
    .with_values(&["Average", "Maximum", "Minimum", "Sum"]),
    ConfigurationOption::new(
        NAMESPACE_AUTOSCALING_TRIGGER,
        "Unit",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        TRIGGER_UNIT_BYTES,
    )
    .with_values(TRIGGER_UNITS),
    ConfigurationOption::new(
        NAMESPACE_AUTOSCALING_TRIGGER,
        OPTION_UPPER_BREACH_SCALE_INCREMENT,
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "1",
    ),
    ConfigurationOption::new(
        NAMESPACE_AUTOSCALING_TRIGGER,
        OPTION_UPPER_THRESHOLD,
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "6000000",
    ),
    // aws:autoscaling:launchconfiguration — the instances themselves.
    ConfigurationOption::new(
        "aws:autoscaling:launchconfiguration",
        "DisableIMDSv1",
        CHANGE_SEVERITY_RESTART_ENVIRONMENT,
        "false",
    )
    .boolean(),
    ConfigurationOption::new(
        "aws:autoscaling:launchconfiguration",
        "EC2KeyName",
        CHANGE_SEVERITY_RESTART_ENVIRONMENT,
        "",
    )
    .with_max_length(255),
    // The instance profile the instances are launched with. The published
    // reference states NO default for it — a configuration that names none
    // associates none, which is what the advisory
    // [`super::configuration_setting_validation`] reports is about — so no value
    // is in force for it until a caller sets one. The account role a launch
    // falls back to ([`DEFAULT_INSTANCE_PROFILE`]) is what this service passes
    // for such an environment, not a value the option carries.
    ConfigurationOption::new(
        NAMESPACE_LAUNCH_CONFIGURATION,
        OPTION_IAM_INSTANCE_PROFILE,
        CHANGE_SEVERITY_RESTART_ENVIRONMENT,
        "",
    )
    .with_max_length(500),
    // The single-valued form of the instance type an environment runs, which
    // the environment derivations read beside the Auto Scaling group's list
    // (`aws:ec2:instances` / `InstanceTypes`) — see
    // [`environment_instance_type`]. The default is the type an environment
    // that names none runs ([`DEFAULT_INSTANCE_TYPE`]), read from that one
    // constant so the published default cannot differ from what this service
    // launches.
    ConfigurationOption::new(
        NAMESPACE_LAUNCH_CONFIGURATION,
        OPTION_INSTANCE_TYPE,
        CHANGE_SEVERITY_RESTART_ENVIRONMENT,
        DEFAULT_INSTANCE_TYPE,
    ),
    ConfigurationOption::new(
        "aws:autoscaling:launchconfiguration",
        "MonitoringInterval",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "5 minute",
    )
    .with_values(&["1 minute", "5 minute"]),
    ConfigurationOption::new(
        "aws:autoscaling:launchconfiguration",
        "RootVolumeSize",
        CHANGE_SEVERITY_RESTART_ENVIRONMENT,
        "",
    )
    .with_range(8, 1024),
    ConfigurationOption::new(
        "aws:autoscaling:launchconfiguration",
        "RootVolumeType",
        CHANGE_SEVERITY_RESTART_ENVIRONMENT,
        "",
    )
    .with_values(&["gp2", "gp3", "io1", "standard"]),
    ConfigurationOption::new(
        NAMESPACE_LAUNCH_CONFIGURATION,
        OPTION_SECURITY_GROUPS,
        CHANGE_SEVERITY_RESTART_ENVIRONMENT,
        "",
    ),
    // Whether the environment's own tags travel to the instances its launch
    // template launches — the option reference's
    // `LaunchTemplateTagPropagationEnabled`. The platform version publishes NO
    // default value for it: an environment whose configuration does not state it
    // propagates nothing, which is what a value of `false` would say, so nothing
    // stands behind the option until a configuration sets it — RECORDED
    // BEHAVIOUR, the resolved sets a read of a configuration set reports carry
    // this option in force at no value and owed to no layer. Honoured by the
    // provisioning that creates the environment's Auto Scaling group
    // ([`super::environment_capacity`]): with it on, the environment's tags are
    // the group's `PropagateAtLaunch` tags, so the instance Amazon EC2 launches
    // carries them.
    ConfigurationOption::new(
        NAMESPACE_LAUNCH_CONFIGURATION,
        OPTION_LAUNCH_TEMPLATE_TAG_PROPAGATION_ENABLED,
        CHANGE_SEVERITY_RESTART_ENVIRONMENT,
        "",
    )
    .boolean(),
    // aws:autoscaling:updatepolicy:rollingupdate — how a configuration change
    // is rolled out across the group.
    ConfigurationOption::new(
        NAMESPACE_ROLLING_UPDATE,
        "RollingUpdateEnabled",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "false",
    )
    .boolean(),
    ConfigurationOption::new(
        NAMESPACE_ROLLING_UPDATE,
        "RollingUpdateType",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "Time",
    )
    .with_values(&["Health", "Immutable", "Time"]),
    // aws:ec2:instances — the instance types the group may launch, and the Spot
    // purchase it makes. A platform version puts NO value behind the Spot
    // purchase options: the capacity a group buys is the one the configuration
    // asks for, so every one of them — whether the group buys Spot capacity at
    // all included — is in force at no value until a configuration states it,
    // the same way the instance types it may launch are.
    ConfigurationOption::new(
        "aws:ec2:instances",
        "EnableSpot",
        CHANGE_SEVERITY_RESTART_ENVIRONMENT,
        "",
    )
    .boolean(),
    ConfigurationOption::new(
        "aws:ec2:instances",
        "InstanceTypes",
        CHANGE_SEVERITY_RESTART_ENVIRONMENT,
        "",
    ),
    // "The architectures of the EC2 instance types" — several selections from
    // one value set, which is what the modelled `List` value type is for.
    ConfigurationOption::new(
        "aws:ec2:instances",
        "SupportedArchitectures",
        CHANGE_SEVERITY_RESTART_ENVIRONMENT,
        "x86_64",
    )
    .multi_valued()
    .with_values(&["arm64", "x86_64"]),
    // aws:ec2:vpc — where the environment runs.
    ConfigurationOption::new(
        NAMESPACE_EC2_VPC,
        OPTION_ASSOCIATE_PUBLIC_IP_ADDRESS,
        CHANGE_SEVERITY_RESTART_ENVIRONMENT,
        "",
    )
    .boolean(),
    ConfigurationOption::new(
        NAMESPACE_EC2_VPC,
        "ELBScheme",
        CHANGE_SEVERITY_RESTART_ENVIRONMENT,
        "public",
    )
    .with_values(&["internal", "public"]),
    ConfigurationOption::new(
        NAMESPACE_EC2_VPC,
        "ELBSubnets",
        CHANGE_SEVERITY_RESTART_ENVIRONMENT,
        "",
    ),
    ConfigurationOption::new(
        NAMESPACE_EC2_VPC,
        OPTION_SUBNETS,
        CHANGE_SEVERITY_RESTART_ENVIRONMENT,
        "",
    ),
    ConfigurationOption::new(NAMESPACE_EC2_VPC, OPTION_VPC_ID, CHANGE_SEVERITY_RESTART_ENVIRONMENT, "")
        .with_max_length(255),
    // aws:elasticbeanstalk:application — the application's health check path.
    ConfigurationOption::new(
        NAMESPACE_APPLICATION,
        OPTION_APPLICATION_HEALTHCHECK_URL,
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "",
    )
    .with_max_length(255),
    // aws:elasticbeanstalk:cloudwatch:logs — instance log streaming.
    ConfigurationOption::new(
        "aws:elasticbeanstalk:cloudwatch:logs",
        "DeleteOnTerminate",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "false",
    )
    .boolean(),
    ConfigurationOption::new(
        "aws:elasticbeanstalk:cloudwatch:logs",
        "RetentionInDays",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "7",
    )
    .with_values(LOG_RETENTION_IN_DAYS),
    ConfigurationOption::new(
        "aws:elasticbeanstalk:cloudwatch:logs",
        "StreamLogs",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "false",
    )
    .boolean(),
    // aws:elasticbeanstalk:cloudwatch:logs:health — environment health
    // streaming, a second log group with its own retention.
    ConfigurationOption::new(
        "aws:elasticbeanstalk:cloudwatch:logs:health",
        "DeleteOnTerminate",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "false",
    )
    .boolean(),
    ConfigurationOption::new(
        "aws:elasticbeanstalk:cloudwatch:logs:health",
        "HealthStreamingEnabled",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "false",
    )
    .boolean(),
    ConfigurationOption::new(
        "aws:elasticbeanstalk:cloudwatch:logs:health",
        "RetentionInDays",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "7",
    )
    .with_values(LOG_RETENTION_IN_DAYS),
    // aws:elasticbeanstalk:command — how an application version is deployed.
    ConfigurationOption::new(
        NAMESPACE_COMMAND,
        OPTION_BATCH_SIZE,
        CHANGE_SEVERITY_NO_INTERRUPTION,
        DEFAULT_BATCH_SIZE_VALUE,
    )
    .with_range(1, MAX_PUBLISHED_BATCH_SIZE),
    ConfigurationOption::new(
        NAMESPACE_COMMAND,
        OPTION_BATCH_SIZE_TYPE,
        CHANGE_SEVERITY_NO_INTERRUPTION,
        BATCH_SIZE_TYPE_PERCENTAGE,
    )
    .with_values(BATCH_SIZE_TYPES),
    ConfigurationOption::new(
        NAMESPACE_COMMAND,
        OPTION_DEPLOYMENT_POLICY,
        CHANGE_SEVERITY_NO_INTERRUPTION,
        DEPLOYMENT_POLICY_ALL_AT_ONCE,
    )
    .with_values(DEPLOYMENT_POLICIES),
    ConfigurationOption::new(
        NAMESPACE_COMMAND,
        "IgnoreHealthCheck",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "false",
    )
    .boolean(),
    ConfigurationOption::new(
        NAMESPACE_COMMAND,
        "Timeout",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "600",
    )
    .with_range(1, 3600),
    // aws:elasticbeanstalk:environment — the environment itself.
    ConfigurationOption::new(
        NAMESPACE_ENVIRONMENT,
        OPTION_ENVIRONMENT_TYPE,
        CHANGE_SEVERITY_RESTART_ENVIRONMENT,
        ENVIRONMENT_TYPE_LOAD_BALANCED,
    )
    .with_values(&[ENVIRONMENT_TYPE_LOAD_BALANCED, ENVIRONMENT_TYPE_SINGLE_INSTANCE]),
    ConfigurationOption::new(
        NAMESPACE_ENVIRONMENT,
        OPTION_LOAD_BALANCER_IS_SHARED,
        CHANGE_SEVERITY_RESTART_ENVIRONMENT,
        BOOLEAN_FALSE,
    )
    .boolean(),
    ConfigurationOption::new(
        NAMESPACE_ENVIRONMENT,
        OPTION_LOAD_BALANCER_TYPE,
        CHANGE_SEVERITY_RESTART_ENVIRONMENT,
        LOAD_BALANCER_TYPE_CLASSIC,
    )
    .with_values(LOAD_BALANCER_TYPES),
    // The role Elastic Beanstalk itself assumes for the environment. The
    // published reference states NO default for it, exactly as for the instance
    // profile above: the role is one the ACCOUNT supplies, so a configuration
    // that names none puts none in force and the option is in force at no value
    // until a caller sets one. The role a request that names none is launched
    // with is what the environment provisioning passes, not a value this option
    // carries.
    ConfigurationOption::new(
        NAMESPACE_ENVIRONMENT,
        "ServiceRole",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "",
    )
    .with_max_length(500),
    // aws:elasticbeanstalk:healthreporting:system — basic or enhanced health.
    ConfigurationOption::new(
        NAMESPACE_HEALTH_REPORTING,
        "HealthCheckSuccessThreshold",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "Ok",
    )
    .with_values(&["Degraded", "Ok", "Severe", "Warning"]),
    ConfigurationOption::new(
        NAMESPACE_HEALTH_REPORTING,
        "SystemType",
        CHANGE_SEVERITY_RESTART_ENVIRONMENT,
        "basic",
    )
    .with_values(&["basic", "enhanced"]),
    // aws:elasticbeanstalk:hostmanager — instance log publication to Amazon S3.
    ConfigurationOption::new(
        "aws:elasticbeanstalk:hostmanager",
        "LogPublicationControl",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "false",
    )
    .boolean(),
    // aws:elasticbeanstalk:managedactions — managed platform updates, the
    // window they run in and the role that runs them.
    ConfigurationOption::new(
        NAMESPACE_MANAGED_ACTIONS,
        OPTION_MANAGED_ACTIONS_ENABLED,
        CHANGE_SEVERITY_NO_INTERRUPTION,
        BOOLEAN_FALSE,
    )
    .boolean(),
    // "PreferredStartTime: configure a maintenance window for managed actions
    // in UTC", stated as `day:hour:minute` (`Tue:09:00`) — a string option whose
    // form IS its restriction, so the catalog publishes it as one.
    ConfigurationOption::new(
        NAMESPACE_MANAGED_ACTIONS,
        OPTION_PREFERRED_START_TIME,
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "",
    )
    .with_regex(PREFERRED_START_TIME_PATTERN, "DayOfWeekAndTime"),
    ConfigurationOption::new(
        NAMESPACE_MANAGED_ACTIONS,
        OPTION_MANAGED_UPDATES_ROLE,
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "",
    )
    .with_max_length(500),
    ConfigurationOption::new(
        NAMESPACE_MANAGED_ACTIONS_PLATFORM_UPDATE,
        OPTION_INSTANCE_REFRESH_ENABLED,
        CHANGE_SEVERITY_NO_INTERRUPTION,
        BOOLEAN_FALSE,
    )
    .boolean(),
    ConfigurationOption::new(
        NAMESPACE_MANAGED_ACTIONS_PLATFORM_UPDATE,
        OPTION_UPDATE_LEVEL,
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "",
    )
    // The value list is reported in the order the option reference publishes it
    // ("`UpdateLevel`: the highest level of update to apply … `patch | minor`"),
    // narrowest level first — see [`super::OPTION_UPDATE_LEVEL`].
    .with_values(&[UPDATE_LEVEL_PATCH, UPDATE_LEVEL_MINOR]),
    // aws:elasticbeanstalk:monitoring — what the service does with an instance
    // enhanced health reports as failing.
    ConfigurationOption::new(
        "aws:elasticbeanstalk:monitoring",
        "Automatically Terminate Unhealthy Instances",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "true",
    )
    .boolean(),
    // aws:elasticbeanstalk:sns:topics — environment event notifications, which
    // this service really publishes (see [`super::event_notifications`]); the
    // namespace and the option names are that module's, so the catalog and the
    // delivery cannot disagree about what they are called.
    ConfigurationOption::new(
        NAMESPACE_SNS_TOPICS,
        OPTION_NOTIFICATION_ENDPOINT,
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "",
    )
    .with_max_length(255),
    ConfigurationOption::new(
        NAMESPACE_SNS_TOPICS,
        OPTION_NOTIFICATION_PROTOCOL,
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "email",
    )
    .with_values(&["email", "email-json", "http", "https", "sqs"]),
    // The topic the service creates for those notifications: it reports the ARN
    // it created, so this one is not a value a caller sets.
    ConfigurationOption::new(
        NAMESPACE_SNS_TOPICS,
        OPTION_NOTIFICATION_TOPIC_ARN,
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "",
    )
    .service_owned(),
    ConfigurationOption::new(
        NAMESPACE_SNS_TOPICS,
        OPTION_NOTIFICATION_TOPIC_NAME,
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "",
    )
    .with_max_length(255),
    // aws:elasticbeanstalk:xray — the X-Ray daemon.
    ConfigurationOption::new(
        "aws:elasticbeanstalk:xray",
        "XRayEnabled",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "false",
    )
    .boolean(),
    // aws:elb:healthcheck / aws:elb:loadbalancer — the classic load balancer,
    // which is what `LoadBalancerType`'s default above provisions.
    ConfigurationOption::new(
        NAMESPACE_ELB_HEALTH_CHECK,
        "HealthyThreshold",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "3",
    )
    .with_range(2, 10),
    ConfigurationOption::new(
        NAMESPACE_ELB_HEALTH_CHECK,
        "Interval",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "10",
    )
    .with_range(5, 300),
    ConfigurationOption::new(
        NAMESPACE_ELB_HEALTH_CHECK,
        "Timeout",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "5",
    )
    .with_range(2, 60),
    ConfigurationOption::new(
        NAMESPACE_ELB_HEALTH_CHECK,
        "UnhealthyThreshold",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "5",
    )
    .with_range(2, 10),
    ConfigurationOption::new(
        NAMESPACE_ELB_LOAD_BALANCER,
        "CrossZone",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "true",
    )
    .boolean(),
    ConfigurationOption::new(
        NAMESPACE_ELB_LOAD_BALANCER,
        OPTION_SECURITY_GROUPS,
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "",
    ),
    // The REST of what the option reference defines in the namespaces above.
    //
    // A namespace the catalog describes any option of STATES that namespace's
    // option names, so a name it leaves out is reported as naming no
    // configuration setting
    // ([`super::configuration_setting_validation::configuration_validation_messages`]).
    // These are therefore not optional entries: every option the published
    // reference lists for a described namespace has to be here, or a
    // configuration the real service accepts is refused. They are the options
    // this service honours no BEHAVIOUR for, so each publishes its name, its
    // namespace and its change severity and no default value — the option HAS no
    // value here until a caller sets one — and no restriction this service
    // cannot ground, since a restriction published without one would refuse
    // values the platform takes.
    ConfigurationOption::new(
        NAMESPACE_AUTOSCALING_ASG,
        OPTION_CUSTOM_AVAILABILITY_ZONES,
        CHANGE_SEVERITY_RESTART_ENVIRONMENT,
        "",
    ),
    ConfigurationOption::new(
        NAMESPACE_LAUNCH_CONFIGURATION,
        "BlockDeviceMappings",
        CHANGE_SEVERITY_RESTART_ENVIRONMENT,
        "",
    ),
    ConfigurationOption::new(
        NAMESPACE_LAUNCH_CONFIGURATION,
        "DisableDefaultEC2SecurityGroup",
        CHANGE_SEVERITY_RESTART_ENVIRONMENT,
        BOOLEAN_FALSE,
    )
    .boolean(),
    ConfigurationOption::new(
        NAMESPACE_LAUNCH_CONFIGURATION,
        OPTION_IMAGE_ID,
        CHANGE_SEVERITY_RESTART_ENVIRONMENT,
        "",
    ),
    ConfigurationOption::new(
        NAMESPACE_LAUNCH_CONFIGURATION,
        "RootVolumeIOPS",
        CHANGE_SEVERITY_RESTART_ENVIRONMENT,
        "",
    ),
    ConfigurationOption::new(
        NAMESPACE_LAUNCH_CONFIGURATION,
        "RootVolumeThroughput",
        CHANGE_SEVERITY_RESTART_ENVIRONMENT,
        "",
    ),
    ConfigurationOption::new(
        NAMESPACE_LAUNCH_CONFIGURATION,
        OPTION_SSH_SOURCE_RESTRICTION,
        CHANGE_SEVERITY_RESTART_ENVIRONMENT,
        "",
    ),
    ConfigurationOption::new(
        NAMESPACE_ROLLING_UPDATE,
        "MaxBatchSize",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "",
    ),
    ConfigurationOption::new(
        NAMESPACE_ROLLING_UPDATE,
        "MinInstancesInService",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "",
    ),
    ConfigurationOption::new(
        NAMESPACE_ROLLING_UPDATE,
        "PauseTime",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "",
    ),
    ConfigurationOption::new(
        NAMESPACE_ROLLING_UPDATE,
        "Timeout",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        DEFAULT_ROLLING_UPDATE_TIMEOUT,
    ),
    ConfigurationOption::new(
        "aws:ec2:instances",
        "SpotAllocationStrategy",
        CHANGE_SEVERITY_RESTART_ENVIRONMENT,
        "",
    ),
    ConfigurationOption::new(
        "aws:ec2:instances",
        OPTION_SPOT_FLEET_ON_DEMAND_BASE,
        CHANGE_SEVERITY_RESTART_ENVIRONMENT,
        "",
    ),
    ConfigurationOption::new(
        "aws:ec2:instances",
        "SpotFleetOnDemandAboveBasePercentage",
        CHANGE_SEVERITY_RESTART_ENVIRONMENT,
        "",
    ),
    ConfigurationOption::new(
        "aws:ec2:instances",
        "SpotMaxPrice",
        CHANGE_SEVERITY_RESTART_ENVIRONMENT,
        "",
    ),
    ConfigurationOption::new(
        NAMESPACE_EC2_VPC,
        "DBSubnets",
        CHANGE_SEVERITY_RESTART_ENVIRONMENT,
        "",
    ),
    ConfigurationOption::new(
        NAMESPACE_ENVIRONMENT,
        "ExternalExtensionsS3Bucket",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "",
    ),
    ConfigurationOption::new(
        NAMESPACE_ENVIRONMENT,
        "ExternalExtensionsS3Key",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "",
    ),
    ConfigurationOption::new(
        NAMESPACE_HEALTH_REPORTING,
        OPTION_HEALTH_CONFIG_DOCUMENT,
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "",
    ),
    ConfigurationOption::new(
        NAMESPACE_HEALTH_REPORTING,
        OPTION_ENHANCED_HEALTH_AUTH_ENABLED,
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "",
    ),
    // The classic load balancer's own listeners and health check, whose
    // defaults the option reference states: the check the balancer makes on an
    // instance, and the two ports it listens on with the protocol each speaks.
    ConfigurationOption::new(
        NAMESPACE_ELB_HEALTH_CHECK,
        "Target",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        DEFAULT_HEALTH_CHECK_TARGET,
    ),
    ConfigurationOption::new(
        NAMESPACE_ELB_LOAD_BALANCER,
        "LoadBalancerHTTPPort",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        DEFAULT_LISTENER_PORT,
    ),
    ConfigurationOption::new(
        NAMESPACE_ELB_LOAD_BALANCER,
        "LoadBalancerHTTPSPort",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        LISTENER_PORT_OFF,
    ),
    ConfigurationOption::new(
        NAMESPACE_ELB_LOAD_BALANCER,
        "LoadBalancerPortProtocol",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "HTTP",
    ),
    ConfigurationOption::new(
        NAMESPACE_ELB_LOAD_BALANCER,
        "LoadBalancerSSLPortProtocol",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "HTTPS",
    ),
    ConfigurationOption::new(
        NAMESPACE_ELB_LOAD_BALANCER,
        "ManagedSecurityGroup",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "",
    ),
    // The certificate the balancer presents on its secure listener, which the
    // same namespace of the reference defines beside that listener's port and
    // protocol. No default: a configuration that names no certificate puts none
    // in force.
    ConfigurationOption::new(
        NAMESPACE_ELB_LOAD_BALANCER,
        OPTION_SSL_CERTIFICATE_ID,
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "",
    ),
    // The LISTENER that balancer serves the environment on, in the namespace of
    // the port it listens on ([`NAMESPACE_ELB_DEFAULT_LISTENER`]): what it
    // speaks, which port and protocol it forwards to on the instances, whether
    // it is serving at all, the policies its connections are handled under and
    // the certificate it presents. The option names and the defaults are the
    // same published reference's `aws:elb:listener` table; the two options it
    // states no default for name a resource of the caller's own (a policy, a
    // certificate), so a configuration that names none puts none in force.
    ConfigurationOption::new(
        NAMESPACE_ELB_DEFAULT_LISTENER,
        OPTION_INSTANCE_PORT,
        CHANGE_SEVERITY_NO_INTERRUPTION,
        DEFAULT_INSTANCE_PORT,
    ),
    ConfigurationOption::new(
        NAMESPACE_ELB_DEFAULT_LISTENER,
        "InstanceProtocol",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        LISTENER_PROTOCOL_HTTP,
    ),
    ConfigurationOption::new(
        NAMESPACE_ELB_DEFAULT_LISTENER,
        "ListenerEnabled",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        BOOLEAN_TRUE,
    )
    .boolean(),
    ConfigurationOption::new(
        NAMESPACE_ELB_DEFAULT_LISTENER,
        "ListenerProtocol",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        LISTENER_PROTOCOL_HTTP,
    ),
    ConfigurationOption::new(
        NAMESPACE_ELB_DEFAULT_LISTENER,
        "PolicyNames",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "",
    ),
    ConfigurationOption::new(
        NAMESPACE_ELB_DEFAULT_LISTENER,
        OPTION_SSL_CERTIFICATE_ID,
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "",
    ),
    // The policies the balancer's connections are handled under: whether it
    // drains a connection to an instance it is taking out of service and for how
    // long, how long it holds an idle connection open, and the session affinity
    // it offers. Same source, the reference's `aws:elb:policies` table; the
    // ports a policy applies to are the caller's to name, so that one carries no
    // default.
    ConfigurationOption::new(
        NAMESPACE_ELB_POLICIES,
        "ConnectionDrainingEnabled",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        BOOLEAN_FALSE,
    )
    .boolean(),
    ConfigurationOption::new(
        NAMESPACE_ELB_POLICIES,
        "ConnectionDrainingTimeout",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "20",
    ),
    ConfigurationOption::new(
        NAMESPACE_ELB_POLICIES,
        "ConnectionSettingIdleTimeout",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "60",
    ),
    ConfigurationOption::new(
        NAMESPACE_ELB_POLICIES,
        "LoadBalancerPorts",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "",
    ),
    ConfigurationOption::new(
        NAMESPACE_ELB_POLICIES,
        "Stickiness Cookie Expiration",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "0",
    ),
    ConfigurationOption::new(
        NAMESPACE_ELB_POLICIES,
        "Stickiness Policy",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        BOOLEAN_FALSE,
    )
    .boolean(),
    // aws:elasticbeanstalk:control — how the environment's instances are
    // LAUNCHED: the port the platform opens for shell access, how long a launch
    // may take, whether a new launch migrates the old instances' work, and
    // whether a launch that fails is rolled back.
    ConfigurationOption::new(
        NAMESPACE_CONTROL,
        "DefaultSSHPort",
        CHANGE_SEVERITY_RESTART_ENVIRONMENT,
        "22",
    ),
    ConfigurationOption::new(
        NAMESPACE_CONTROL,
        "LaunchTimeout",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "0",
    ),
    ConfigurationOption::new(
        NAMESPACE_CONTROL,
        "LaunchType",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "Migration",
    )
    .with_values(&["Migration", "Scheduled"]),
    ConfigurationOption::new(
        NAMESPACE_CONTROL,
        "RollbackLaunchOnFailure",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        BOOLEAN_FALSE,
    )
    .boolean(),
    // aws:elasticbeanstalk:environment:process:default — the PROCESS the
    // environment's load balancer forwards requests to, which every environment
    // defines one of: the port and protocol it listens on, the check the
    // balancer makes on it, how long a de-registering instance keeps serving,
    // and the session affinity it offers.
    ConfigurationOption::new(
        NAMESPACE_DEFAULT_PROCESS,
        "DeregistrationDelay",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "20",
    ),
    ConfigurationOption::new(
        NAMESPACE_DEFAULT_PROCESS,
        "HealthCheckInterval",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "15",
    ),
    ConfigurationOption::new(
        NAMESPACE_DEFAULT_PROCESS,
        "HealthCheckPath",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "/",
    ),
    ConfigurationOption::new(
        NAMESPACE_DEFAULT_PROCESS,
        "HealthCheckTimeout",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "5",
    ),
    ConfigurationOption::new(
        NAMESPACE_DEFAULT_PROCESS,
        "HealthyThresholdCount",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "3",
    ),
    ConfigurationOption::new(
        NAMESPACE_DEFAULT_PROCESS,
        "MatcherHTTPCode",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "200",
    ),
    ConfigurationOption::new(
        NAMESPACE_DEFAULT_PROCESS,
        OPTION_PORT,
        CHANGE_SEVERITY_NO_INTERRUPTION,
        DEFAULT_INSTANCE_PORT,
    ),
    ConfigurationOption::new(
        NAMESPACE_DEFAULT_PROCESS,
        "Protocol",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        LISTENER_PROTOCOL_HTTP,
    ),
    ConfigurationOption::new(
        NAMESPACE_DEFAULT_PROCESS,
        "StickinessEnabled",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        BOOLEAN_FALSE,
    )
    .boolean(),
    ConfigurationOption::new(
        NAMESPACE_DEFAULT_PROCESS,
        "StickinessLBCookieDuration",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "86400",
    ),
    ConfigurationOption::new(
        NAMESPACE_DEFAULT_PROCESS,
        "StickinessType",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "lb_cookie",
    ),
    ConfigurationOption::new(
        NAMESPACE_DEFAULT_PROCESS,
        "UnhealthyThresholdCount",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "5",
    ),
    // aws:elasticbeanstalk:trafficsplitting — how a traffic-splitting deployment
    // shifts requests onto the new version: the share it starts with and how
    // long that share is watched before the rest follows.
    ConfigurationOption::new(
        NAMESPACE_TRAFFIC_SPLITTING,
        "NewVersionPercent",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "10",
    ),
    ConfigurationOption::new(
        NAMESPACE_TRAFFIC_SPLITTING,
        "EvaluationTime",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "10",
    ),
];

/// The upper bound the option reference states for both Auto Scaling group
/// sizes: "Maximum number of instances you want running. Must be a positive
/// integer that is less than 10000", and `MinSize` "no greater than MaxSize".
/// It is the `MaxValue` the published description of each carries.
///
/// It is NOT [`MAX_ENVIRONMENT_INSTANCES`], the number of instances one
/// environment's stored inventory holds here: that bound is this emulator's own
/// (a larger `MinSize` is held down to it rather than materialised), so
/// publishing it as the option's restriction would tell a caller the service
/// refuses a group size the real one accepts.
pub const MAX_PUBLISHED_ASG_SIZE: i32 = 10000;

/// `aws:autoscaling:asg` / `MinSize`'s default as the catalog publishes it — the
/// option value [`DEFAULT_MIN_SIZE`] is the count of, checked against it below
/// so the two cannot drift apart.
pub(super) const DEFAULT_MIN_SIZE_VALUE: &str = "1";
const _: () = assert!(DEFAULT_MIN_SIZE == 1, "MinSize's published default is DEFAULT_MIN_SIZE");

/// `aws:autoscaling:asg` / `MaxSize`'s documented default — "maximum number of
/// instances you want running", the bound a load-balanced environment's group
/// carries when the configuration states none. Read by the catalog entry that
/// publishes it and by the provisioning that configures the group with it
/// ([`super::environment_capacity`]), so the published default and the group's
/// own maximum cannot drift apart.
pub const DEFAULT_MAX_SIZE: i32 = 4;
/// [`DEFAULT_MAX_SIZE`] as the catalog publishes it.
pub(super) const DEFAULT_MAX_SIZE_VALUE: &str = "4";
const _: () = assert!(DEFAULT_MAX_SIZE == 4, "MaxSize's published default is DEFAULT_MAX_SIZE");

/// The options the Amazon SQS daemon of a WORKER environment defines
/// (`aws:elasticbeanstalk:sqsd`): the queue it reads and how it hands each
/// message to the application.
///
/// A platform version defines these only where its branch supports the worker
/// tier — the same rule [`managed_supported_addons`] applies to the
/// [`ADDON_WORKER_DAEMON_SQSD`] addition, read from the branch's
/// `supported_tiers` so the two cannot disagree about which platforms run the
/// daemon.
pub const WORKER_TIER_CONFIGURATION_OPTIONS: &[ConfigurationOption] = &[
    // "ConnectTimeout: the amount of time, in seconds, to wait for successful
    // connections to an application. Valid values: 1 to 60" — the span the daemon
    // gives one attempt to REACH the application, beside the `InactivityTimeout`
    // bounding the answer it then waits for.
    ConfigurationOption::new(
        "aws:elasticbeanstalk:sqsd",
        "ConnectTimeout",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "5",
    )
    .with_range(1, 60),
    ConfigurationOption::new(
        "aws:elasticbeanstalk:sqsd",
        "ErrorVisibilityTimeout",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "2",
    )
    .with_range(0, 43200),
    ConfigurationOption::new(
        "aws:elasticbeanstalk:sqsd",
        "HttpConnections",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "50",
    )
    .with_range(1, 100),
    ConfigurationOption::new(
        "aws:elasticbeanstalk:sqsd",
        "HttpPath",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "/",
    )
    .with_max_length(255),
    ConfigurationOption::new(
        "aws:elasticbeanstalk:sqsd",
        "InactivityTimeout",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "299",
    )
    .with_range(1, 36000),
    // "MaxRetries: the number of times Elastic Beanstalk attempts to send the
    // message to the web application … Valid values: 1 to 100" — a daemon that
    // may make no attempt at all would deliver nothing, so the published
    // reference's minimum is one attempt, not none.
    ConfigurationOption::new(
        "aws:elasticbeanstalk:sqsd",
        "MaxRetries",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "10",
    )
    .with_range(1, 100),
    ConfigurationOption::new(
        "aws:elasticbeanstalk:sqsd",
        "MimeType",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "application/json",
    )
    .with_max_length(255),
    ConfigurationOption::new(
        "aws:elasticbeanstalk:sqsd",
        "RetentionPeriod",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "345600",
    )
    .with_range(60, 1209600),
    ConfigurationOption::new(
        "aws:elasticbeanstalk:sqsd",
        "VisibilityTimeout",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "300",
    )
    .with_range(0, 43200),
    // "WorkerQueueURL: the URL of the queue … If not specified, Elastic
    // Beanstalk creates the queue" — so a configuration that NAMES one is
    // served by that queue ([`super::worker_queues::worker_tier_queues`]) and
    // one that names none carries the queue this service provisioned, which is
    // why the value is not the caller's to remove.
    ConfigurationOption::new(
        "aws:elasticbeanstalk:sqsd",
        "WorkerQueueURL",
        CHANGE_SEVERITY_RESTART_ENVIRONMENT,
        "",
    )
    .service_owned(),
];

/// The namespace of the TIME-BASED scaling actions an environment's Auto
/// Scaling group runs on a schedule, as the published option reference names it.
/// Every option in it configures ONE such action, named by the `ResourceName` of
/// the setting that configures it.
pub const NAMESPACE_SCHEDULED_ACTION: &str = "aws:autoscaling:scheduledaction";

/// The options a platform version defines that a configuration sets on a NAMED
/// resource of the environment rather than on the environment as a whole: the
/// scheduled scaling actions of its Auto Scaling group, each identified by the
/// `ResourceName` the setting carries — "a unique resource name for a time-based
/// scaling configuration option".
///
/// A platform version DEFINES these exactly as it defines every other option:
/// their namespace, their names, their value types, their change severities and
/// their restrictions are the platform's own, not the caller's, so its published
/// catalog DESCRIBES them and `DescribeConfigurationOptions` reports one
/// description per option of them ([`described_configuration_options`]).
///
/// They are NOT part of the catalog a configuration SET is resolved against
/// ([`published_configuration_options`]): an option of one named action belongs
/// to a configuration only where that configuration names the action, so there
/// is no single setting of it — and no default to put in force — for a
/// configuration that names none.
///
/// Same source as [`GENERAL_CONFIGURATION_OPTIONS`], the published
/// configuration-option reference: each instance count is bounded by
/// [`MAX_PUBLISHED_ASG_SIZE`], the bound that reference states for an Auto
/// Scaling group size, and only the suspension carries a default, since an
/// action a configuration has not scheduled has no time, no recurrence and no
/// size of its own.
pub const RESOURCE_SCOPED_CONFIGURATION_OPTIONS: &[ConfigurationOption] = &[
    ConfigurationOption::new(
        NAMESPACE_SCHEDULED_ACTION,
        "DesiredCapacity",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "",
    )
    .with_range(0, MAX_PUBLISHED_ASG_SIZE),
    ConfigurationOption::new(
        NAMESPACE_SCHEDULED_ACTION,
        "EndTime",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "",
    ),
    ConfigurationOption::new(
        NAMESPACE_SCHEDULED_ACTION,
        OPTION_MAX_SIZE,
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "",
    )
    .with_range(0, MAX_PUBLISHED_ASG_SIZE),
    ConfigurationOption::new(
        NAMESPACE_SCHEDULED_ACTION,
        OPTION_MIN_SIZE,
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "",
    )
    .with_range(0, MAX_PUBLISHED_ASG_SIZE),
    ConfigurationOption::new(
        NAMESPACE_SCHEDULED_ACTION,
        "Recurrence",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "",
    ),
    ConfigurationOption::new(
        NAMESPACE_SCHEDULED_ACTION,
        "StartTime",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        "",
    ),
    ConfigurationOption::new(
        NAMESPACE_SCHEDULED_ACTION,
        "Suspend",
        CHANGE_SEVERITY_NO_INTERRUPTION,
        BOOLEAN_FALSE,
    )
    .boolean(),
];

/// Whether the option `(namespace, option_name)` is one a configuration sets on
/// a NAMED resource of the environment — see
/// [`RESOURCE_SCOPED_CONFIGURATION_OPTIONS`]. The one place that question is
/// answered, so the catalog that describes such an option and the resolution
/// that leaves it out of a configuration set cannot disagree about which options
/// they are.
#[must_use]
pub fn option_scoped_to_a_named_resource(namespace: &str, option_name: &str) -> bool {
    RESOURCE_SCOPED_CONFIGURATION_OPTIONS
        .iter()
        .any(|option| option.namespace == namespace && option.name == option_name)
}

/// The web server the Linux platforms proxy through, where the platform offers
/// a choice of two ("ProxyServer: nginx or apache").
pub(super) const PROXY_NGINX_OR_APACHE: ConfigurationOption = ConfigurationOption::new(
    NAMESPACE_PROXY,
    OPTION_PROXY_SERVER,
    CHANGE_SEVERITY_RESTART_APPLICATION_SERVER,
    "nginx",
)
.with_values(&["apache", "nginx"]);

/// The same option on a platform that proxies through nginx or not at all.
pub(super) const PROXY_NGINX_OR_NONE: ConfigurationOption = ConfigurationOption::new(
    NAMESPACE_PROXY,
    OPTION_PROXY_SERVER,
    CHANGE_SEVERITY_RESTART_APPLICATION_SERVER,
    "nginx",
)
.with_values(&["nginx", "none"]);

/// The options a Python platform version defines beyond the general catalog.
pub(super) const PYTHON_CONFIGURATION_OPTIONS: &[ConfigurationOption] = &[
    PROXY_NGINX_OR_APACHE,
    ConfigurationOption::new(
        "aws:elasticbeanstalk:container:python",
        "NumProcesses",
        CHANGE_SEVERITY_RESTART_APPLICATION_SERVER,
        "1",
    )
    .with_range(1, 1000),
    ConfigurationOption::new(
        "aws:elasticbeanstalk:container:python",
        "NumThreads",
        CHANGE_SEVERITY_RESTART_APPLICATION_SERVER,
        "15",
    )
    .with_range(1, 1000),
    ConfigurationOption::new(
        "aws:elasticbeanstalk:container:python",
        "WSGIPath",
        CHANGE_SEVERITY_RESTART_APPLICATION_SERVER,
        "application",
    )
    .with_max_length(255),
    ConfigurationOption::new(
        "aws:elasticbeanstalk:container:python:staticfiles",
        "/static",
        CHANGE_SEVERITY_RESTART_APPLICATION_SERVER,
        "static",
    )
    .with_max_length(255),
];

/// The options a PHP platform version defines beyond the general catalog: the
/// `php.ini` directives the platform sets.
pub(super) const PHP_CONFIGURATION_OPTIONS: &[ConfigurationOption] = &[
    PROXY_NGINX_OR_APACHE,
    ConfigurationOption::new(
        "aws:elasticbeanstalk:container:php:phpini",
        "allow_url_fopen",
        CHANGE_SEVERITY_RESTART_APPLICATION_SERVER,
        "On",
    )
    .with_values(&["Off", "On"]),
    ConfigurationOption::new(
        "aws:elasticbeanstalk:container:php:phpini",
        "composer_options",
        CHANGE_SEVERITY_RESTART_APPLICATION_SERVER,
        "",
    )
    .with_max_length(200),
    ConfigurationOption::new(
        "aws:elasticbeanstalk:container:php:phpini",
        "display_errors",
        CHANGE_SEVERITY_RESTART_APPLICATION_SERVER,
        "Off",
    )
    .with_values(&["Off", "On"]),
    ConfigurationOption::new(
        "aws:elasticbeanstalk:container:php:phpini",
        "document_root",
        CHANGE_SEVERITY_RESTART_APPLICATION_SERVER,
        "",
    )
    .with_max_length(255),
    // "max_execution_time" is a count of seconds; the directive's own upper
    // bound is far outside `OptionRestrictionMaxValue`'s integer range, so the
    // catalog publishes the default and no range rather than a bound the model
    // cannot carry.
    ConfigurationOption::new(
        "aws:elasticbeanstalk:container:php:phpini",
        "max_execution_time",
        CHANGE_SEVERITY_RESTART_APPLICATION_SERVER,
        "60",
    ),
    ConfigurationOption::new(
        "aws:elasticbeanstalk:container:php:phpini",
        "memory_limit",
        CHANGE_SEVERITY_RESTART_APPLICATION_SERVER,
        "256M",
    )
    .with_max_length(255),
    ConfigurationOption::new(
        "aws:elasticbeanstalk:container:php:phpini",
        "zlib.output_compression",
        CHANGE_SEVERITY_RESTART_APPLICATION_SERVER,
        "Off",
    )
    .with_values(&["Off", "On"]),
];

/// The options a Ruby platform version defines beyond the general catalog.
pub(super) const RUBY_CONFIGURATION_OPTIONS: &[ConfigurationOption] = &[
    PROXY_NGINX_OR_APACHE,
    ConfigurationOption::new(
        "aws:elasticbeanstalk:container:ruby",
        "RackEnv",
        CHANGE_SEVERITY_RESTART_APPLICATION_SERVER,
        "production",
    )
    .with_max_length(255),
    ConfigurationOption::new(
        "aws:elasticbeanstalk:container:ruby",
        "RailsEnv",
        CHANGE_SEVERITY_RESTART_APPLICATION_SERVER,
        "production",
    )
    .with_max_length(255),
];

/// The options a Node.js platform version defines beyond the general catalog.
pub(super) const NODEJS_CONFIGURATION_OPTIONS: &[ConfigurationOption] = &[
    PROXY_NGINX_OR_NONE,
    ConfigurationOption::new(
        "aws:elasticbeanstalk:container:nodejs",
        "NodeCommand",
        CHANGE_SEVERITY_RESTART_APPLICATION_SERVER,
        "",
    )
    .with_max_length(255),
];

/// The options a Tomcat platform version defines beyond the general catalog:
/// the JVM the application server runs in.
pub(super) const TOMCAT_CONFIGURATION_OPTIONS: &[ConfigurationOption] = &[
    PROXY_NGINX_OR_APACHE,
    ConfigurationOption::new(
        "aws:elasticbeanstalk:container:tomcat:jvmoptions",
        "JVM Options",
        CHANGE_SEVERITY_RESTART_APPLICATION_SERVER,
        "",
    )
    .with_max_length(255),
    ConfigurationOption::new(
        "aws:elasticbeanstalk:container:tomcat:jvmoptions",
        "Xms",
        CHANGE_SEVERITY_RESTART_APPLICATION_SERVER,
        "256m",
    )
    .with_max_length(255),
    ConfigurationOption::new(
        "aws:elasticbeanstalk:container:tomcat:jvmoptions",
        "Xmx",
        CHANGE_SEVERITY_RESTART_APPLICATION_SERVER,
        "256m",
    )
    .with_max_length(255),
];

/// The options a .NET-on-Windows platform version defines beyond the general
/// catalog: the IIS application pool the application runs in. A Windows
/// platform proxies through IIS itself, so it defines no `ProxyServer` option.
pub(super) const DOTNET_WINDOWS_CONFIGURATION_OPTIONS: &[ConfigurationOption] = &[
    ConfigurationOption::new(
        "aws:elasticbeanstalk:container:dotnet:apppool",
        "Enable 32-bit Applications",
        CHANGE_SEVERITY_RESTART_APPLICATION_SERVER,
        "false",
    )
    .boolean(),
    ConfigurationOption::new(
        "aws:elasticbeanstalk:container:dotnet:apppool",
        "Target Runtime",
        CHANGE_SEVERITY_RESTART_APPLICATION_SERVER,
        "4.0",
    )
    .with_values(&["2.0", "4.0"]),
];

/// The options a platform version defines because of the RUNTIME it runs,
/// by the [`SolutionStack::platform_category`] the catalog publishes it under.
///
/// This is the one place a platform-specific namespace is stated: the
/// `aws:elasticbeanstalk:container:<runtime>` namespaces exist only on the
/// platform whose application server they configure, and the proxy option's
/// value set follows the platform too (the Python, PHP and Ruby platforms
/// proxy through nginx or apache; the rest through nginx or nothing). A
/// category not listed here — Go and .NET on Linux run the application
/// directly behind the proxy, Docker runs whatever the image holds — defines
/// the proxy option alone.
pub(super) const PLATFORM_CATEGORY_CONFIGURATION_OPTIONS: &[(&str, &[ConfigurationOption])] = &[
    (".NET", DOTNET_WINDOWS_CONFIGURATION_OPTIONS),
    ("Node.js", NODEJS_CONFIGURATION_OPTIONS),
    ("PHP", PHP_CONFIGURATION_OPTIONS),
    ("Python", PYTHON_CONFIGURATION_OPTIONS),
    ("Ruby", RUBY_CONFIGURATION_OPTIONS),
    ("Tomcat", TOMCAT_CONFIGURATION_OPTIONS),
];

/// The options every OTHER Linux platform category defines: the proxy choice
/// its web tier offers. See [`PLATFORM_CATEGORY_CONFIGURATION_OPTIONS`].
pub(super) const LINUX_CONFIGURATION_OPTIONS: &[ConfigurationOption] = &[PROXY_NGINX_OR_NONE];

/// The namespace holding the parameters Elastic Beanstalk fills into the
/// CloudFormation template it builds for an environment. It is not a namespace a
/// platform version publishes a configurable option description of (it is listed
/// in
/// [`super::configuration_option_namespaces::UNDESCRIBED_CONFIGURATION_NAMESPACES`]),
/// and it carries options a configuration SET reports — see
/// [`PLATFORM_SUPPLIED_OPTIONS`]. The environment properties an application
/// reads ([`NAMESPACE_APPLICATION_ENVIRONMENT`]) are the other such namespace.
pub(super) const NAMESPACE_TEMPLATE_PARAMETER: &str = "aws:cloudformation:template:parameter";

/// The template parameter whose value is the FAMILY of the instance type the
/// configuration runs on, derived from the type itself (see
/// [`supplied_option_values`]).
pub(super) const OPTION_INSTANCE_TYPE_FAMILY: &str = "InstanceTypeFamily";

/// The template parameter whose value is the port the environment's instances
/// serve the requests its load balancer forwards to them on (see
/// [`DEFAULT_INSTANCE_PORT`]).
pub(super) const OPTION_INSTANCE_PORT: &str = "InstancePort";

/// The template parameter holding the static-file mappings the environment's
/// proxy serves straight off disk — the one parameter below whose content is the
/// CONFIGURATION's own (the static-files namespace of the platform's container),
/// which is why it is listed in [`CONFIGURATION_FILLED_SUPPLIED_OPTIONS`].
pub(super) const OPTION_STATIC_FILES: &str = "StaticFiles";

/// The template parameter naming the environment properties the service passes
/// to the application it runs.
pub(super) const OPTION_ENVIRONMENT_VARIABLES: &str = "EnvironmentVariables";

/// The template parameter naming the package of platform hooks an environment's
/// instances run.
pub(super) const OPTION_HOOKS_PACKAGE_URL: &str = "HooksPkgUrl";

/// The options EVERY platform version SUPPLIES to the environment it provisions
/// rather than publishes for configuration: the parameters of the
/// CloudFormation template Elastic Beanstalk builds for that environment.
///
/// RECORDED BEHAVIOUR, not modelled and not in the published option reference:
/// the awsQuery `DescribeConfigurationSettings` answers in this project's
/// recorded corpus carry these entries in the resolved set of a
/// configuration nobody wrote them into, so they belong to the set the platform
/// version puts in force rather than to what a caller configured. They are
/// listed as (namespace, option name) pairs and not as
/// [`ConfigurationOption`]s because a platform publishes no
/// `ConfigurationOptionDescription` for them: there is no default, no change
/// severity and no value set to publish, which is exactly why
/// `DescribeConfigurationOptions` describes none of them.
///
/// They are the parameters of the environment stack every platform version
/// builds: the instance type's family, the proxy's static-file mappings, the
/// environment properties passed to the application, the source of the
/// application version deployed in it, the package of platform hooks its
/// instances run and the port those instances serve on — plus the flag saying
/// whether that environment has a database COUPLED to it, which the service
/// answers for the environment it provisions rather than taking from a caller
/// ([`OPTION_HAS_COUPLED_DATABASE`]).
pub const PLATFORM_SUPPLIED_OPTIONS: &[(&str, &str)] = &[
    (NAMESPACE_TEMPLATE_PARAMETER, OPTION_INSTANCE_TYPE_FAMILY),
    (NAMESPACE_TEMPLATE_PARAMETER, OPTION_STATIC_FILES),
    (NAMESPACE_TEMPLATE_PARAMETER, OPTION_ENVIRONMENT_VARIABLES),
    (
        NAMESPACE_TEMPLATE_PARAMETER,
        crate::ops::types::RUNTIME_SOURCE_PARAMETER_APP_SOURCE,
    ),
    (NAMESPACE_TEMPLATE_PARAMETER, OPTION_HOOKS_PACKAGE_URL),
    (NAMESPACE_TEMPLATE_PARAMETER, OPTION_INSTANCE_PORT),
    (NAMESPACE_RDS_DB_INSTANCE, OPTION_HAS_COUPLED_DATABASE),
];

/// The namespace of the database instance an environment can have COUPLED to
/// it, as the published configuration-option reference names it. The options
/// inside it describe a database this emulator provisions none of, so the
/// catalog publishes no description of them
/// ([`super::configuration_option_namespaces::UNDESCRIBED_CONFIGURATION_NAMESPACES`]).
pub const NAMESPACE_RDS_DB_INSTANCE: &str = "aws:rds:dbinstance";

/// Whether the environment has a database coupled to it — the one option of
/// that namespace the platform SUPPLIES rather than takes from a configuration:
/// a caller couples a database by asking for one, and the service is what
/// answers whether the environment ended up with one.
pub const OPTION_HAS_COUPLED_DATABASE: &str = "HasCoupledDatabase";

/// The parameters above the service fills from the CONFIGURATION's own input
/// rather than deriving for the stack it builds: the proxy's static-file
/// mappings are the ones the configuration asks for, so the parameter stands
/// unfilled — and owed to no layer — until the configuration asks for a mapping.
///
/// Every OTHER supplied parameter is one the service derives itself for the
/// environment it provisions, which is why the service is the layer those are
/// owed to whatever value stands behind them (see
/// [`resolved_option_setting_details`]).
const CONFIGURATION_FILLED_SUPPLIED_OPTIONS: &[(&str, &str)] =
    &[(NAMESPACE_TEMPLATE_PARAMETER, OPTION_STATIC_FILES)];

/// Whether the SERVICE itself is what fills the option `(namespace,
/// option_name)` of a configuration set whose platform version supplies
/// `supplied` ([`platform_supplied_options`]) — true for every parameter that
/// version supplies except the ones whose content the configuration provides
/// ([`CONFIGURATION_FILLED_SUPPLIED_OPTIONS`]).
///
/// The one place that question is answered, so the attribution a read reports
/// and the parameters a platform version supplies cannot disagree about which
/// layer a parameter is owed to.
pub fn service_filled_option(
    supplied: &[(&'static str, &'static str)],
    namespace: &str,
    option_name: &str,
) -> bool {
    let named = |pairs: &[(&str, &str)]| {
        pairs.iter().any(|(listed_namespace, listed_name)| {
            (*listed_namespace, *listed_name) == (namespace, option_name)
        })
    };
    named(supplied) && !named(CONFIGURATION_FILLED_SUPPLIED_OPTIONS)
}

/// The environment properties a PYTHON platform version supplies on top of
/// those: the module search path its application server reads. Same source as
/// [`PLATFORM_SUPPLIED_OPTIONS`] — a recorded resolved set of a Python
/// configuration carries it.
const PYTHON_SUPPLIED_OPTIONS: &[(&str, &str)] =
    &[(NAMESPACE_APPLICATION_ENVIRONMENT, PYTHON_MODULE_SEARCH_PATH)];

/// The environment property a Python platform version points at the deployed
/// application's directory. See [`SUPPLIED_OPTION_VALUES`].
pub const PYTHON_MODULE_SEARCH_PATH: &str = "PYTHONPATH";

/// The properties a platform version supplies because of the RUNTIME it runs,
/// by the [`SolutionStack::platform_category`] the catalog publishes it under —
/// the same keying [`PLATFORM_CATEGORY_CONFIGURATION_OPTIONS`] uses. A category
/// not listed here supplies none: this emulator has no recorded resolved set
/// for it, and a property guessed from nothing would be reported as the
/// platform's.
const PLATFORM_CATEGORY_SUPPLIED_OPTIONS: &[(&str, &[(&str, &str)])] =
    &[("Python", PYTHON_SUPPLIED_OPTIONS)];

/// The options the platform version `stack` SUPPLIES to a configuration set for
/// it: the template parameters every version supplies, then the properties its
/// runtime adds. See [`PLATFORM_SUPPLIED_OPTIONS`].
pub fn platform_supplied_options(
    stack: Option<&SolutionStack>,
) -> Vec<(&'static str, &'static str)> {
    let runtime = stack
        .and_then(|stack| {
            PLATFORM_CATEGORY_SUPPLIED_OPTIONS
                .iter()
                .find(|(category, _)| *category == stack.platform_category)
                .map(|(_, supplied)| *supplied)
        })
        .unwrap_or_default();
    PLATFORM_SUPPLIED_OPTIONS
        .iter()
        .chain(runtime)
        .copied()
        .collect()
}

/// The configuration options the platform version `stack` defines, in a stable
/// order (by namespace, then by option name) so two reads of one platform
/// report the same catalog in the same sequence.
///
/// The three sources are the general catalog every platform defines, the
/// options the platform's RUNTIME adds, and the worker daemon's options, which
/// a platform defines only where it supports that tier (`supports_worker_tier`,
/// read from the branch catalog). A platform version this service cannot place
/// in its catalog — a CUSTOM one, whose runtime is inside a platform definition
/// archive this emulator does not read — defines the general catalog alone,
/// rather than a runtime's options guessed from nothing.
pub fn published_configuration_options(
    stack: Option<&SolutionStack>,
    supports_worker_tier: bool,
) -> Vec<&'static ConfigurationOption> {
    let runtime = stack
        .map(|stack| {
            PLATFORM_CATEGORY_CONFIGURATION_OPTIONS
                .iter()
                .find(|(category, _)| *category == stack.platform_category)
                .map_or(LINUX_CONFIGURATION_OPTIONS, |(_, options)| *options)
        })
        .unwrap_or_default();
    let worker = if supports_worker_tier {
        WORKER_TIER_CONFIGURATION_OPTIONS
    } else {
        &[]
    };
    let mut options: Vec<&'static ConfigurationOption> = GENERAL_CONFIGURATION_OPTIONS
        .iter()
        .chain(runtime)
        .chain(worker)
        .collect();
    options.sort_by_key(|option| option.key());
    options
}

/// The configuration options the platform version `stack` DESCRIBES — what
/// `DescribeConfigurationOptions` reports for it — in the same stable order
/// (by namespace, then by option name).
///
/// Every option that version defines is described: the catalog a configuration
/// set for it resolves against ([`published_configuration_options`]) plus the
/// options a configuration sets on a NAMED resource of the environment
/// ([`RESOURCE_SCOPED_CONFIGURATION_OPTIONS`]), which the platform defines just
/// the same — a client reads an option's value type, its bounds and its change
/// severity out of this catalog before it writes the option, whether or not the
/// option is addressed to a resource of its own.
pub fn described_configuration_options(
    stack: Option<&SolutionStack>,
    supports_worker_tier: bool,
) -> Vec<&'static ConfigurationOption> {
    let mut options = published_configuration_options(stack, supports_worker_tier);
    options.extend(RESOURCE_SCOPED_CONFIGURATION_OPTIONS.iter());
    options.sort_by_key(|option| option.key());
    options
}

/// The platform version a configuration set is FOR, from the two forms it is
/// named by: a platform version is named BOTH by its solution stack name and by
/// its ARN, and this service's catalog publishes both, so either form resolves
/// the one published version. A version the catalog does not publish — a CUSTOM
/// one — resolves to none, which is what leaves its catalog the general one.
///
/// The ONE place that resolution is written: every operation that has to know
/// which platform version a stored configuration set belongs to (the option
/// catalog it publishes, the defaults its settings resolve against) reads the
/// same answer.
pub fn configuration_platform(
    region: &str,
    solution_stack_name: Option<&str>,
    platform_arn: Option<&str>,
) -> Option<&'static SolutionStack> {
    // The option catalog is the BRANCH's: every version of a branch publishes
    // the same configuration options, so the branch's catalog row answers for
    // whichever of its versions the request named.
    named_platform_version(region, solution_stack_name, platform_arn).map(|version| version.stack)
}

/// The managed platform version a request names, by either of the two names a
/// platform version has: its `SolutionStackName` or its `PlatformArn`.
///
/// The ONE place that resolution is written, so every operation that reports
/// BOTH names for the version an environment or a configuration runs reports two
/// names of the SAME version — a request naming the release a branch's current
/// version superseded gets that release's solution stack name back, not the
/// newer one's. A `SolutionStackName` names the version
/// `ListAvailableSolutionStacks` offers under it; an ARN names whichever of the
/// branch's published versions it belongs to.
pub fn named_platform_version(
    region: &str,
    solution_stack_name: Option<&str>,
    platform_arn: Option<&str>,
) -> Option<ManagedPlatformVersion> {
    solution_stack_name
        .and_then(solution_stack_named)
        .map(|stack| ManagedPlatformVersion {
            stack,
            platform_version: stack.platform_version.to_string(),
        })
        .or_else(|| platform_arn.and_then(|arn| managed_platform_version(region, arn)))
}

/// The platform version a resource RUNS, reported BOTH ways: the solution stack
/// name and the `PlatformArn`, with the form the source did not carry resolved
/// from the catalog this service publishes, so a client can pass the returned
/// ARN to a later call.
///
/// A name or an ARN the catalog does not publish resolves to nothing and the
/// member stays absent rather than carrying a made-up value — a CUSTOM platform
/// version, in particular, has no solution stack name this service can derive.
/// Written ONCE here beside [`named_platform_version`], so no operation that
/// reports a platform version both ways derives one of the two differently:
/// `CreateEnvironment`, `UpdateEnvironment` and `ComposeEnvironments` each hand
/// over whichever form their own source carried and report the pair this
/// answers.
pub fn resolved_platform_version(
    region: &str,
    requested_stack: Option<String>,
    requested_platform_arn: Option<String>,
) -> (Option<String>, Option<String>) {
    let resolved = named_platform_version(
        region,
        requested_stack.as_deref(),
        requested_platform_arn.as_deref(),
    );
    let platform_arn = requested_platform_arn
        .or_else(|| resolved.as_ref().map(|stack| stack.platform_arn(region)));
    let solution_stack_name =
        requested_stack.or_else(|| resolved.as_ref().map(|stack| stack.name()));
    (solution_stack_name, platform_arn)
}

/// The option settings a configuration SET holds, RESOLVED and REPORTED: the
/// options `supplied` by the platform version and every option the option
/// catalog `catalog` publishes, with the settings `written` on the configuration
/// itself applied over them, in ONE order — the option each entry names.
///
/// Elastic Beanstalk resolves a configuration through a layered chain — what the
/// platform version supplies and defaults, then the saved configuration, then
/// the settings set on the environment — so the configuration set a read reports
/// is the EFFECTIVE set of that platform version: it carries every option that
/// version defines or supplies, whoever wrote it, each at the value in force —
/// the setting the configuration itself holds, else the `DefaultValue`
/// `DescribeConfigurationOptions` publishes for the same (`Namespace`,
/// `OptionName`) on that version, else no value at all. WHICH layer put an entry
/// in the set decides the value in force, not the place the entry is reported
/// at: the reported list is ordered by the option alone (see the sort below).
///
/// The `supplied` options are the ones that platform version SUPPLIES to the
/// environment it provisions rather than publishes for configuration (see
/// [`platform_supplied_options`]): they are in the set whether or not a value is
/// in force for them, because the platform puts them there — an option in force
/// at no value is reported with no `Value`, which is also what makes it
/// attributable to no layer (see [`resolved_option_setting_details`]).
///
/// An option the catalog defines no default for is in the set the same way, in
/// force at no value until the configuration sets one: what puts an option in
/// the set is the platform version DEFINING it, not a value standing behind it.
/// An option the catalog does not define at all — an application environment
/// variable, which the caller names — is reported because the configuration sets
/// it.
///
/// This is why the WRITTEN settings are what the store keeps: the override an
/// `OptionsToRemove` takes out stops replacing the default, so that option
/// resolves to the inherited default again rather than disappearing from the
/// set.
pub fn resolved_option_settings(
    catalog: &[&'static ConfigurationOption],
    supplied: &[(&'static str, &'static str)],
    written: &[ConfigurationOptionSetting],
    set: ConfigurationSetStack,
) -> Vec<ConfigurationOptionSetting> {
    let mut resolved = in_force_option_settings(catalog, supplied, written);
    // An option that configures one named resource of the environment stack is
    // reported bound to it, which is what makes a resource-scoped option
    // addressable — see [`bound_stack_resource`].
    for setting in resolved.iter_mut() {
        if setting.resource_name.is_none() {
            setting.resource_name = setting_stack_resource(setting, set).map(str::to_string);
        }
    }
    // ONE order for the whole reported set, by the option each entry names:
    // namespace, then option name, then the resource the configuration scoped
    // the setting to. Which LAYER put an entry in the set — the platform's own
    // parameters, the catalog's defaults, the settings the configuration holds
    // — does not move it, so the position an option is reported at follows from
    // the option alone: a client diffing two configurations of one platform
    // version, or one configuration against the platform's defaults, lines the
    // same option up at the same place in both.
    resolved.sort_by_key(option_setting_key);
    resolved
}

/// The same set before the resource binding is stamped on it: the values in
/// force, keyed by what the CONFIGURATION wrote, so the attribution
/// [`resolved_option_setting_details`] reports can still tell a setting the
/// configuration holds from a default — a stamped `ResourceName` would no longer
/// compare equal to the written setting's key.
fn in_force_option_settings(
    catalog: &[&'static ConfigurationOption],
    supplied: &[(&'static str, &'static str)],
    written: &[ConfigurationOptionSetting],
) -> Vec<ConfigurationOptionSetting> {
    // The options the platform SUPPLIES come first in the set as the service
    // resolved it: they are the parameters of the environment the service
    // provisions, not values a caller chose. The projection that reports the
    // set a client reads orders it by the option each entry names instead — see
    // [`resolved_option_settings`].
    let supplied: Vec<ConfigurationOptionSetting> = supplied
        .iter()
        .map(|(namespace, option_name)| ConfigurationOptionSetting {
            resource_name: None,
            namespace: Some((*namespace).to_string()),
            option_name: Some((*option_name).to_string()),
            // In force at no value until the service puts one in force
            // ([`supplied_option_values`]) or the configuration sets it.
            value: None,
        })
        .collect();
    let defaults: Vec<ConfigurationOptionSetting> = catalog
        .iter()
        .map(|option| ConfigurationOptionSetting {
            // "A unique resource name for the configuration option setting" —
            // the resource of the environment stack the option configures is
            // stamped on the resolved set by [`resolved_option_settings`], so a
            // catalog default names none of its own here.
            resource_name: None,
            namespace: Some(option.namespace.to_string()),
            option_name: Some(option.name.to_string()),
            // "DefaultValue: the default value for this configuration option" —
            // the value in force for an option nobody set. An option the
            // version publishes NO default for has none in force, so it is
            // reported with no `Value` rather than with an empty one.
            value: stated(option.default_value),
        })
        .collect();
    let named_resources = named_resource_option_settings(written);
    let mut resolved = merge_option_settings(
        &merge_option_settings(&merge_option_settings(&supplied, &defaults), &named_resources),
        written,
    );
    supplied_option_values(&mut resolved);
    resolved
}

/// The options the configuration holds for the NAMED RESOURCES it configures:
/// for every resource a setting of a resource-scoped namespace names, every
/// option the platform defines for such a resource
/// ([`RESOURCE_SCOPED_CONFIGURATION_OPTIONS`]), scoped to that name.
///
/// A resource-scoped option belongs to a configuration only where that
/// configuration NAMES the resource — there is no single setting of it, and no
/// default to put in force, for a configuration that names none, which is why
/// the catalog a set resolves against carries none of them
/// ([`published_configuration_options`]). Once a configuration names one, that
/// resource is part of the configuration and the platform defines the whole
/// option set FOR it: the configuration's own settings are in force for the
/// options it wrote, and the published default stands behind the rest, exactly
/// as for the options of the environment as a whole.
///
/// So a scheduled scaling action a configuration schedules is reported as the
/// whole action — the recurrence and the sizes it was given beside the options
/// of it nobody set — rather than as the two or three settings the request
/// happened to carry.
fn named_resource_option_settings(
    written: &[ConfigurationOptionSetting],
) -> Vec<ConfigurationOptionSetting> {
    // The resources named, in the order the configuration names them, so the
    // set a read reports does not depend on a map's iteration order. Each name
    // is remembered ONCE, in a set, so a caller-chosen list of settings cannot
    // turn into quadratic work inside the store's critical section.
    let mut seen: BTreeSet<(&str, &str)> = BTreeSet::new();
    let mut named: Vec<(&str, &str)> = Vec::new();
    for setting in written {
        let namespace = setting.namespace.as_deref().unwrap_or_default();
        let option_name = setting.option_name.as_deref().unwrap_or_default();
        let resource = setting.resource_name.as_deref().unwrap_or_default();
        if !resource.is_empty()
            && option_scoped_to_a_named_resource(namespace, option_name)
            && seen.insert((namespace, resource))
        {
            named.push((namespace, resource));
        }
    }
    named
        .iter()
        .flat_map(|(namespace, resource)| {
            RESOURCE_SCOPED_CONFIGURATION_OPTIONS
                .iter()
                .filter(move |option| option.namespace == *namespace)
                .map(move |option| ConfigurationOptionSetting {
                    resource_name: Some((*resource).to_string()),
                    namespace: Some(option.namespace.to_string()),
                    option_name: Some(option.name.to_string()),
                    value: stated(option.default_value),
                })
        })
        .collect()
}

/// Put the values the SERVICE itself derives for the options it supplies in
/// force on the resolved set `resolved`.
///
/// The template parameter [`OPTION_INSTANCE_TYPE_FAMILY`] is the family of the
/// instance type the configuration runs on ([`environment_instance_type`], the
/// same derivation the environment's resources are reported from), so it tracks
/// the type the configuration puts in force rather than being written out. The
/// environment property a runtime supplies is in force at the FIXED value that
/// platform puts there ([`SUPPLIED_OPTION_VALUES`]). A parameter the
/// configuration ITSELF sets keeps the value it was set to: the derivation fills
/// only a parameter in force at no value.
fn supplied_option_values(resolved: &mut [ConfigurationOptionSetting]) {
    let instance_type = environment_instance_type(resolved);
    let family = instance_type_family(&instance_type).to_string();
    for setting in resolved.iter_mut() {
        if setting.value.is_some() {
            continue;
        }
        let named = (
            setting.namespace.as_deref().unwrap_or_default(),
            setting.option_name.as_deref().unwrap_or_default(),
        );
        if named == (NAMESPACE_TEMPLATE_PARAMETER, OPTION_INSTANCE_TYPE_FAMILY) {
            setting.value = Some(family.clone());
            continue;
        }
        if let Some((_, _, value)) = SUPPLIED_OPTION_VALUES
            .iter()
            .find(|(namespace, option_name, _)| (*namespace, *option_name) == named)
        {
            setting.value = Some((*value).to_string());
        }
    }
}

/// The deployed application's own directory on an environment's instances: the
/// directory the platform runs the application version from — the same one this
/// emulator's own application runtime runs it from (see
/// [`super::application_runtime`]) — which is what a runtime that supplies a
/// module search path points it at.
pub const DEPLOYED_APPLICATION_DIRECTORY: &str = "/var/app/current";

/// The port an environment's instances serve the requests its load balancer
/// forwards to them on, which is what the service fills
/// [`OPTION_INSTANCE_PORT`] with. It is the documented default instance port of
/// the published option reference's load-balancer listener
/// (`aws:elb:listener` / `InstancePort`), the port every platform version this
/// service publishes proxies to.
pub const DEFAULT_INSTANCE_PORT: &str = "80";

/// The values the SERVICE puts in force for the options a platform version
/// SUPPLIES, beside the derived instance-type family: `(Namespace, OptionName,
/// Value)`.
///
/// That a value IS in force for the property a Python runtime supplies is
/// RECORDED BEHAVIOUR (same source as [`PYTHON_SUPPLIED_OPTIONS`]): the recorded
/// resolved set reports the module search path with `OptionSource` `Service`,
/// which is the service having put a value there rather than the property
/// sitting unset. WHICH value is the platform's documented one for that property
/// — the directory it runs the deployed application from
/// ([`DEPLOYED_APPLICATION_DIRECTORY`]), not a value read off the recording. The
/// instance port is the same: that the service fills the parameter is recorded,
/// and the value is the documented one ([`DEFAULT_INSTANCE_PORT`]).
const SUPPLIED_OPTION_VALUES: &[(&str, &str, &str)] = &[
    (
        NAMESPACE_APPLICATION_ENVIRONMENT,
        PYTHON_MODULE_SEARCH_PATH,
        DEPLOYED_APPLICATION_DIRECTORY,
    ),
    (
        NAMESPACE_TEMPLATE_PARAMETER,
        OPTION_INSTANCE_PORT,
        DEFAULT_INSTANCE_PORT,
    ),
];

/// The FAMILY of the Amazon EC2 instance type `instance_type`: the part before
/// the size, which is how an instance type is named (`<family>.<size>`). A name
/// carrying no size is its own family.
fn instance_type_family(instance_type: &str) -> &str {
    instance_type
        .split_once('.')
        .map_or(instance_type, |(family, _)| family)
}

/// `OptionSource$Origin` (and `$Identifier`) for a value in force because the
/// PLATFORM VERSION defines that default — nobody set it.
///
/// RECORDED BEHAVIOUR, not modelled: the awsQuery
/// `ConfigurationSettingsDescription` carries one `OptionSettingDetails` entry
/// per described option, naming where its effective value came from, and the
/// recorded entries carry `Service` for a platform default and `API` for a
/// value a request set.
pub const OPTION_SOURCE_SERVICE: &str = "Service";
/// `OptionSource$Origin` (and `$Identifier`) for a value the configuration set
/// itself holds — one a request wrote through the API. See
/// [`OPTION_SOURCE_SERVICE`].
pub const OPTION_SOURCE_API: &str = "API";
/// `OptionSource$Origin` for a value the SAVED CONFIGURATION being read holds
/// itself — the layer a configuration template is, whose `$Identifier` is that
/// template's own name rather than the origin repeated. See
/// [`OPTION_SOURCE_SERVICE`]; same source.
pub const OPTION_SOURCE_SAVED_CONFIG: &str = "SavedConfig";

/// Which LAYER of Elastic Beanstalk's configuration precedence chain the
/// settings a configuration set HOLDS were contributed by, as the `OptionSource`
/// of each reports it: the `Origin` and the `Identifier` that says WHICH layer of
/// that kind.
///
/// A saved configuration is identified by its own name, so a client reading a
/// template back can tell which settings that template pins from the platform
/// defaults around them; the other two layers have one instance each, so they
/// identify themselves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigurationSettingSource {
    pub origin: String,
    pub identifier: String,
}

impl ConfigurationSettingSource {
    /// The layer a request writing settings onto a RUNNING environment is —
    /// `CreateEnvironment`'s and `UpdateEnvironment`'s `OptionSettings`, which
    /// the environment then holds.
    pub fn api() -> Self {
        Self {
            origin: OPTION_SOURCE_API.to_string(),
            identifier: OPTION_SOURCE_API.to_string(),
        }
    }

    /// The layer the SAVED CONFIGURATION `template_name` is: a value the saved
    /// configuration itself supplies came from that template, which its name
    /// identifies.
    pub fn saved_configuration(template_name: &str) -> Self {
        Self {
            origin: OPTION_SOURCE_SAVED_CONFIG.to_string(),
            identifier: template_name.to_string(),
        }
    }

    /// The layer the PLATFORM VERSION is: a default its catalog defines, or a
    /// parameter the service fills for the stack it builds.
    pub fn service() -> Self {
        Self {
            origin: OPTION_SOURCE_SERVICE.to_string(),
            identifier: OPTION_SOURCE_SERVICE.to_string(),
        }
    }

    /// This layer as the wire `OptionSource` names it.
    fn to_option_source(&self) -> OptionSource {
        OptionSource {
            identifier: Some(self.identifier.clone()),
            origin: Some(self.origin.clone()),
        }
    }
}

/// The logical id the security group Elastic Beanstalk creates for an
/// environment's instances carries in the Amazon CloudFormation stack it builds
/// for that environment — the resource created in the VPC the configuration
/// names.
pub const STACK_RESOURCE_SECURITY_GROUP: &str = "AWSEBSecurityGroup";
/// The logical id the instance-launch resource carries in a SAVED
/// configuration's settings: a saved configuration provisions nothing, so the
/// options of the instance-launch namespace name the Auto Scaling launch
/// configuration that namespace is named for rather than a resource of a stack
/// that exists. See [`ConfigurationSetStack`].
pub const STACK_RESOURCE_LAUNCH_CONFIGURATION: &str = "AWSEBAutoScalingLaunchConfiguration";
/// The logical ids of the two Auto Scaling policies that stack drives the group
/// with: the one that adds instances when the metric breaches the upper
/// threshold, and the one that takes them away below the lower one.
pub const STACK_RESOURCE_SCALE_UP_POLICY: &str = "AWSEBAutoScalingScaleUpPolicy";
/// See [`STACK_RESOURCE_SCALE_UP_POLICY`].
pub const STACK_RESOURCE_SCALE_DOWN_POLICY: &str = "AWSEBAutoScalingScaleDownPolicy";

/// Which stack a configuration set's options are set on the resources OF: the
/// Amazon CloudFormation stack of an environment this service has provisioned,
/// or none at all for a saved configuration.
///
/// `Namespace` is "a unique namespace that identifies the option's associated
/// Amazon Web Services resource" and `ResourceName` "a unique resource name for
/// the configuration option setting", so a read of a configuration set names the
/// resource each option is set on — and for the instance-launch namespace WHICH
/// resource that is follows from what the set is for: an environment launches
/// its instances from the Amazon EC2 launch template of its stack (the resource
/// `DescribeEnvironmentResources` reports it in use of), while a saved
/// configuration provisions nothing and names the launch configuration of the
/// namespace itself ([`STACK_RESOURCE_LAUNCH_CONFIGURATION`]).
///
/// RECORDED BEHAVIOUR for both names: the `DescribeConfigurationSettings`
/// answers in this project's recorded corpus report the instance-launch options
/// of a saved configuration on the launch configuration and those of a
/// provisioned environment on its launch template.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigurationSetStack {
    /// A saved configuration — a configuration template, which no stack backs.
    SavedConfiguration,
    /// The configuration of an environment this service has provisioned, whose
    /// stack holds the resources its options are set on. Its DRAFT configuration
    /// is a configuration of that same environment.
    Environment,
}

impl ConfigurationSetStack {
    /// Both kinds, for the questions that have to hold whichever kind of set a
    /// setting was read out of (see [`names_the_bound_stack_resource`]).
    pub const EVERY_KIND: &'static [Self] = &[Self::SavedConfiguration, Self::Environment];

    /// The logical id of the resource this set's instances are launched from —
    /// what the options of [`NAMESPACE_LAUNCH_CONFIGURATION`] are set on.
    pub fn instance_launch_resource(self) -> &'static str {
        match self {
            Self::SavedConfiguration => STACK_RESOURCE_LAUNCH_CONFIGURATION,
            Self::Environment => STACK_RESOURCE_LAUNCH_TEMPLATE,
        }
    }
}

/// The resource a whole NAMESPACE of options configures: "a unique namespace
/// identifying the option's associated Amazon Web Services resource" is the
/// model's own account of `Namespace`, so where every option of a namespace
/// configures the same named resource of the environment stack, the namespace
/// decides the binding.
///
/// RECORDED BEHAVIOUR for the fact that a read reports the binding at all
/// (`ConfigurationOptionSetting$ResourceName` is "a unique resource name for the
/// configuration option setting", and the recorded sets bind the Auto Scaling
/// group's options to it): the logical ids are the ones this service's own stack
/// provisions ([`STACK_RESOURCE_AUTO_SCALING_GROUP`],
/// [`STACK_RESOURCE_LOAD_BALANCER`], [`STACK_RESOURCE_TRIGGERS`]) plus the two
/// the recorded sets name.
///
/// A namespace absent here configures no single resource of that stack — it
/// configures the environment as a whole, the deployment, the platform's own
/// software, or more than one resource at once — and `ResourceName` names ONE
/// resource, so those options carry none.
const RESOURCE_BOUND_OPTION_NAMESPACES: &[(&str, &str)] = &[
    (NAMESPACE_AUTOSCALING_ASG, STACK_RESOURCE_AUTO_SCALING_GROUP),
    // The update policy is an attribute of the group it rolls, not a resource of
    // its own, so its options configure that same group.
    (NAMESPACE_ROLLING_UPDATE, STACK_RESOURCE_AUTO_SCALING_GROUP),
    // The Auto Scaling trigger IS the pair of CloudWatch alarms that watch the
    // group's metric: which metric is watched, the statistic taken of it, the
    // unit it is read in, the period it is sampled over, how many periods are
    // evaluated and how long it may stay beyond its limit are all properties of
    // those alarms, so every option of the namespace that is not one alarm's own
    // threshold or one scaling policy's own increment
    // ([`RESOURCE_BOUND_OPTIONS`]) configures the alarm the trigger scales in at.
    // RECORDED BEHAVIOUR, same source as the rest of this binding: the recorded
    // sets report those options on [`STACK_RESOURCE_TRIGGER_LOW`].
    (NAMESPACE_AUTOSCALING_TRIGGER, STACK_RESOURCE_TRIGGER_LOW),
    (NAMESPACE_ELB_HEALTH_CHECK, STACK_RESOURCE_LOAD_BALANCER),
    (NAMESPACE_ELB_LOAD_BALANCER, STACK_RESOURCE_LOAD_BALANCER),
    // The listener the balancer serves on and the policies its connections are
    // handled under are attributes OF that balancer rather than resources of
    // their own, so their options configure the balancer too.
    (NAMESPACE_ELB_DEFAULT_LISTENER, STACK_RESOURCE_LOAD_BALANCER),
    (NAMESPACE_ELB_POLICIES, STACK_RESOURCE_LOAD_BALANCER),
];

/// The resource ONE option configures, where its namespace's options are spread
/// across several of the stack's resources: the Auto Scaling trigger's two scale
/// increments are the two scaling policies' own adjustments and its two
/// thresholds the two alarms' own, and the VPC the environment runs in is named
/// on the security group that stack creates in it. Takes precedence over
/// [`RESOURCE_BOUND_OPTION_NAMESPACES`].
const RESOURCE_BOUND_OPTIONS: &[(&str, &str, &str)] = &[
    // The subnets an environment's instances are launched into are the ones the
    // Auto Scaling group spans, so that option is set on the GROUP; the rest of
    // the VPC namespace configures other resources of the stack or the
    // environment as a whole.
    (
        NAMESPACE_EC2_VPC,
        OPTION_SUBNETS,
        STACK_RESOURCE_AUTO_SCALING_GROUP,
    ),
    (
        NAMESPACE_AUTOSCALING_TRIGGER,
        OPTION_UPPER_BREACH_SCALE_INCREMENT,
        STACK_RESOURCE_SCALE_UP_POLICY,
    ),
    (
        NAMESPACE_AUTOSCALING_TRIGGER,
        OPTION_LOWER_BREACH_SCALE_INCREMENT,
        STACK_RESOURCE_SCALE_DOWN_POLICY,
    ),
    (
        NAMESPACE_AUTOSCALING_TRIGGER,
        OPTION_UPPER_THRESHOLD,
        STACK_RESOURCE_TRIGGER_HIGH,
    ),
    (
        NAMESPACE_AUTOSCALING_TRIGGER,
        OPTION_LOWER_THRESHOLD,
        STACK_RESOURCE_TRIGGER_LOW,
    ),
    (NAMESPACE_EC2_VPC, OPTION_VPC_ID, STACK_RESOURCE_SECURITY_GROUP),
];

/// The options that are PROPERTIES of the resource an environment's instances
/// are launched from, and so are reported set on it: the machine image they boot
/// from, the key pair and instance profile they are launched with, their type,
/// the monitoring they are launched under, their root volume and block devices,
/// the security groups they join, and whether the launch gives them a public IP
/// address — the last a property of the launch rather than of the VPC the
/// environment sits in, which is why it is here beside the instance-launch
/// namespace's own options.
///
/// `Namespace` identifies "the option's associated Amazon Web Services resource"
/// and `ResourceName` is "a unique resource name for the configuration option
/// setting", so an option names a resource of the stack only where it sets that
/// resource's own property. The REST of the instance-launch namespace is
/// implemented beside that resource — the metadata service version the instances
/// answer on, the SSH ingress the environment's security group allows, whether
/// the default security group is created at all, and whether the environment's
/// tags propagate to what the launch creates — so each of those configures no
/// single resource of the stack and names none.
///
/// Which resource the properties are set on follows from the kind of
/// configuration set — see [`ConfigurationSetStack::instance_launch_resource`].
const INSTANCE_LAUNCH_RESOURCE_PROPERTIES: &[(&str, &str)] = &[
    (NAMESPACE_LAUNCH_CONFIGURATION, "BlockDeviceMappings"),
    (NAMESPACE_LAUNCH_CONFIGURATION, OPTION_EC2_KEY_NAME),
    (NAMESPACE_LAUNCH_CONFIGURATION, OPTION_IAM_INSTANCE_PROFILE),
    (NAMESPACE_LAUNCH_CONFIGURATION, OPTION_IMAGE_ID),
    (NAMESPACE_LAUNCH_CONFIGURATION, OPTION_INSTANCE_TYPE),
    (NAMESPACE_LAUNCH_CONFIGURATION, "MonitoringInterval"),
    (NAMESPACE_LAUNCH_CONFIGURATION, "RootVolumeIOPS"),
    (NAMESPACE_LAUNCH_CONFIGURATION, "RootVolumeSize"),
    (NAMESPACE_LAUNCH_CONFIGURATION, "RootVolumeThroughput"),
    (NAMESPACE_LAUNCH_CONFIGURATION, "RootVolumeType"),
    (NAMESPACE_LAUNCH_CONFIGURATION, OPTION_SECURITY_GROUPS),
    (NAMESPACE_EC2_VPC, OPTION_ASSOCIATE_PUBLIC_IP_ADDRESS),
];

/// The resource of the environment stack the option `(namespace, option_name)`
/// configures, or `None` where it configures no single one of them. The ONE place
/// that question is answered, so the settings list and the per-option detail
/// cannot bind one option to two resources.
pub fn bound_stack_resource(
    namespace: &str,
    option_name: &str,
    set: ConfigurationSetStack,
) -> Option<&'static str> {
    RESOURCE_BOUND_OPTIONS
        .iter()
        .find(|(bound_namespace, bound_name, _)| {
            (*bound_namespace, *bound_name) == (namespace, option_name)
        })
        .map(|(_, _, resource)| *resource)
        .or_else(|| {
            // An option that sets a property of the resource the environment's
            // instances are launched from is reported on that resource, which is
            // not the same resource in both kinds of configuration set.
            let launch_property = INSTANCE_LAUNCH_RESOURCE_PROPERTIES
                .iter()
                .any(|(bound_namespace, bound_name)| {
                    (*bound_namespace, *bound_name) == (namespace, option_name)
                });
            launch_property.then(|| set.instance_launch_resource())
        })
        .or_else(|| {
            RESOURCE_BOUND_OPTION_NAMESPACES
                .iter()
                .find(|(bound_namespace, _)| *bound_namespace == namespace)
                .map(|(_, resource)| *resource)
        })
}

/// Whether `named` is a resource the option `namespace`/`option_name` is bound
/// to ANYWAY — the one a read of a configuration set reports for it, in either
/// kind of set. See [`super::option_setting_key`]: a setting that names it names
/// the option itself rather than a second setting of it, so a client can write
/// back what a read of EITHER kind of set reported without doubling the setting.
pub fn names_the_bound_stack_resource(namespace: &str, option_name: &str, named: &str) -> bool {
    ConfigurationSetStack::EVERY_KIND
        .iter()
        .any(|set| bound_stack_resource(namespace, option_name, *set) == Some(named))
}

/// [`bound_stack_resource`] for the option one SETTING names.
fn setting_stack_resource(
    setting: &ConfigurationOptionSetting,
    set: ConfigurationSetStack,
) -> Option<&'static str> {
    bound_stack_resource(
        setting.namespace.as_deref().unwrap_or_default(),
        setting.option_name.as_deref().unwrap_or_default(),
        set,
    )
}

/// Where each option of a resolved configuration set got its effective value:
/// one entry per setting the resolved set carries, in the order the service
/// resolved that set in (see [`in_force_option_settings`]).
///
/// An entry names a source only where the value in force came from somewhere
/// OTHER than the platform version's published default, and names the layer it
/// did come from:
///
/// * the layer the configuration set's OWN settings were contributed by, which
///   is `held_by` — the saved configuration where the set being read IS one
///   ([`ConfigurationSettingSource::saved_configuration`]), the API where a
///   request wrote the setting onto a running environment
///   ([`ConfigurationSettingSource::api`]);
/// * the SERVICE, for a value the service itself resolves for the environment it
///   provisions rather than reading out of the catalog — a parameter of the
///   stack it builds ([`service_filled_option`]), an option it resolves per
///   environment, region or account ([`SERVICE_RESOLVED_OPTIONS`]), or an option
///   of a resource the configuration named, which is a resource the service
///   creates.
///
/// An option standing at the default its platform version publishes, and one
/// nothing has put a value behind at all, is owed to no layer and names none:
/// its `OptionSource` is still there, as the empty structure, because every
/// entry of the recorded `OptionSettingDetails` list carries one. That is what
/// tells a value a caller set, or one the service resolved, apart from an
/// inherited default — which is what a client reads to confirm a setting it
/// applied took effect, and what it filters on to compute the subset of a
/// configuration it owns itself.
///
/// RECORDED BEHAVIOUR for the attribution (same source as
/// [`OPTION_SOURCE_SERVICE`]): the recorded answers name the API for the options
/// a request supplied, the service for the parameters of the environment stack
/// and the options it resolves itself, and no source at all for the platform
/// defaults around them.
pub fn resolved_option_setting_details(
    catalog: &[&'static ConfigurationOption],
    supplied: &[(&'static str, &'static str)],
    written: &[ConfigurationOptionSetting],
    held_by: &ConfigurationSettingSource,
    set: ConfigurationSetStack,
) -> Vec<OptionSettingDetail> {
    let held_by_the_set: BTreeSet<(String, String, String)> =
        written.iter().map(option_setting_key).collect();
    // The set BEFORE the resource binding is stamped on it, so a setting the
    // configuration wrote without naming a resource still compares equal to its
    // own key here.
    in_force_option_settings(catalog, supplied, written)
        .iter()
        .map(|setting| {
            let namespace = setting.namespace.as_deref().unwrap_or_default();
            let option_name = setting.option_name.as_deref().unwrap_or_default();
            let service_filled = service_filled_option(supplied, namespace, option_name)
                || service_resolved_option(namespace, option_name);
            // An option set on a resource the configuration NAMES configures a
            // resource the SERVICE creates for the environment — a scheduled
            // scaling action of its Auto Scaling group — so whatever value
            // stands behind it, the service is the layer that put it there, and
            // an option of that resource nothing has put a value behind is owed
            // to no layer at all.
            //
            // RECORDED BEHAVIOUR, same source as [`OPTION_SOURCE_SERVICE`]: the
            // recorded answers report the options of a named scheduled action as
            // the service's, the ones the request that named the action supplied
            // included.
            let on_a_named_resource = setting
                .resource_name
                .as_deref()
                .is_some_and(|resource| !resource.is_empty())
                && option_scoped_to_a_named_resource(namespace, option_name);
            let source = if held_by_the_set.contains(&option_setting_key(setting))
                && !on_a_named_resource
            {
                Some(held_by.clone())
            } else if setting.value.is_some() || service_filled {
                Some(ConfigurationSettingSource::service())
            } else {
                // Owed to no layer: nothing has put a value behind the option
                // yet. Both members are left unstated, which is what serializes
                // as the empty element.
                None
            };
            OptionSettingDetail {
                // The three members that NAME the option, the triple an
                // `OptionSpecification` names one by, so a detail about an
                // option set on a resource of its own says which resource —
                // the one the configuration named, else the stack resource the
                // option configures.
                resource_name: setting
                    .resource_name
                    .clone()
                    .or_else(|| setting_stack_resource(setting, set).map(str::to_string)),
                namespace: setting.namespace.clone(),
                option_name: setting.option_name.clone(),
                option_source: Some(
                    source
                        .as_ref()
                        .map(ConfigurationSettingSource::to_option_source)
                        .unwrap_or_default(),
                ),
            }
        })
        .collect()
}

/// The options the SERVICE itself resolves a value for when it provisions an
/// environment, beyond the ones a platform version publishes a `DefaultValue`
/// for and the parameters it fills ([`service_filled_option`]): the machine
/// image the platform version boots its instances from, the Availability
/// Zones its Auto Scaling group spans, the security groups the load balancer
/// it provisions is reached through, the check that balancer makes on an
/// instance, the authorization of the health agent the platform runs on those
/// instances and the document that agent reports against, the role the service
/// runs an environment's managed platform updates under, the ingress the
/// security group it creates for those instances allows SSH from, and the
/// On-Demand base
/// of the Auto Scaling group it provisions are the service's to resolve, so the
/// layer behind their value is the service even where the published catalogue
/// states no fixed default for them — the image is a different one per platform
/// version and region, the zones are the ones the account has, the role is the
/// service-linked one the service itself assumes, the SSH ingress is a rule on a
/// security group this service creates rather than a value a catalogue can
/// publish, the base is the capacity that
/// group runs On-Demand whatever Spot capacity a configuration asks for beyond
/// it, and the balancer, its group, its health check and the health agent are
/// resources this service creates and runs for the environment.
///
/// Every OTHER option the catalogue publishes no default for stays owed to no
/// layer until a caller sets it: it names a resource of the caller's own (a
/// subnet, a security group OF THE INSTANCES, an SSH key, a block device
/// mapping, a certificate, the role the service assumes) or a value the service
/// computes per deployment rather than putting one in force.
///
/// RECORDED BEHAVIOUR, same source as [`OPTION_SOURCE_SERVICE`]: the recorded
/// answers attribute these to the service and the sibling options of their
/// namespaces that the catalogue gives no default for to no layer.
const SERVICE_RESOLVED_OPTIONS: &[(&str, &str)] = &[
    (NAMESPACE_AUTOSCALING_ASG, OPTION_CUSTOM_AVAILABILITY_ZONES),
    (NAMESPACE_LAUNCH_CONFIGURATION, OPTION_IMAGE_ID),
    (
        NAMESPACE_LAUNCH_CONFIGURATION,
        OPTION_SSH_SOURCE_RESTRICTION,
    ),
    (NAMESPACE_ELB_LOAD_BALANCER, OPTION_SECURITY_GROUPS),
    (NAMESPACE_APPLICATION, OPTION_APPLICATION_HEALTHCHECK_URL),
    (
        NAMESPACE_HEALTH_REPORTING,
        OPTION_ENHANCED_HEALTH_AUTH_ENABLED,
    ),
    (NAMESPACE_HEALTH_REPORTING, OPTION_HEALTH_CONFIG_DOCUMENT),
    (NAMESPACE_MANAGED_ACTIONS, OPTION_MANAGED_UPDATES_ROLE),
    (NAMESPACE_EC2_INSTANCES, OPTION_SPOT_FLEET_ON_DEMAND_BASE),
];

/// Whether the option `(namespace, option_name)` is one of those — see
/// [`SERVICE_RESOLVED_OPTIONS`].
pub fn service_resolved_option(namespace: &str, option_name: &str) -> bool {
    SERVICE_RESOLVED_OPTIONS
        .iter()
        .any(|(resolved_namespace, resolved_name)| {
            (*resolved_namespace, *resolved_name) == (namespace, option_name)
        })
}
