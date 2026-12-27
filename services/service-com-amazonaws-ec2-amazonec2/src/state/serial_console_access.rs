// SPDX-License-Identifier: CC0-1.0

//! The account opts in separately in each Region.
//! <https://docs.aws.amazon.com/AWSEC2/latest/UserGuide/configure-access-to-serial-console.html>

use super::*;

impl ComAmazonawsEc2Amazonec2State {
    /// An untouched Region has no entry and stays disabled.
    pub fn serial_console_access_enabled(&self, region: &str) -> bool {
        self.serial_console_access_enabled.contains(region)
    }

    /// Enabling an already-enabled Region never consumes another slot.
    pub fn would_exceed_serial_console_regions(&self, region: &str) -> bool {
        self.serial_console_access_enabled.len() >= MAX_ACCOUNT_SETTING_REGIONS
            && !self.serial_console_access_enabled(region)
    }

    /// Update the requested Region after the caller has checked capacity under the same lock.
    pub fn set_serial_console_access_enabled(&mut self, region: &str, enabled: bool) -> bool {
        if enabled {
            self.serial_console_access_enabled.insert(region.to_owned());
        } else {
            self.serial_console_access_enabled.remove(region);
        }
        self.serial_console_access_enabled(region)
    }
}
