// SPDX-License-Identifier: CC0-1.0

//! Account opt-in to the EC2 serial console is regional.
//! https://docs.aws.amazon.com/AWSEC2/latest/UserGuide/configure-access-to-serial-console.html

use super::*;

impl ComAmazonawsEc2Amazonec2State {
    /// An untouched Region starts disabled. A read never allocates a slot.
    pub fn serial_console_access_enabled(&self, region: &str) -> bool {
        self.serial_console_access_enabled.contains(region)
    }

    /// Bound the regional set, following the encryption-by-default store.
    pub fn serial_console_region_limit(&self, region: &str) -> bool {
        self.serial_console_access_enabled.len() >= MAX_ENCRYPTION_BY_DEFAULT_REGIONS
            && !self.serial_console_access_enabled(region)
    }

    /// A disable frees a slot, including at the regional limit.
    pub fn set_serial_console_access_enabled(&mut self, region: &str, enabled: bool) -> bool {
        if enabled {
            self.serial_console_access_enabled
                .insert(region.to_string());
        } else {
            self.serial_console_access_enabled.remove(region);
        }
        self.serial_console_access_enabled(region)
    }
}
