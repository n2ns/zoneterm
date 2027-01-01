// The product name, defined here only. Build scripts include this file, so it has no items that
// need the crate.

/// The name that people see.
#[macro_export]
macro_rules! app_name {
    () => {
        "ZoneTerm"
    };
}

/// The name in paths, process arguments and identifiers.
#[macro_export]
macro_rules! app_id {
    () => {
        "zoneterm"
    };
}

pub const APP_NAME: &str = app_name!();
pub const APP_ID: &str = app_id!();
