//! The package's settings.

use std::fmt;
use std::str::FromStr;

use laravel::config::Section;

/// The package's settings, read from the environment.
///
/// | Variable | Field | Default |
/// | --- | --- | --- |
/// | `ACTIVITYLOG_ENABLED` | [`enabled`](Self::enabled) | `true` |
/// | `ACTIVITYLOG_DEFAULT_LOG` | [`default_log`](Self::default_log) | `default` |
/// | `ACTIVITYLOG_RETENTION_DAYS` | [`retention_days`](Self::retention_days) | `365` |
/// | `ACTIVITYLOG_SCHEDULE_CLEAN` | [`schedule_clean`](Self::schedule_clean) | `false` |
/// | `ACTIVITYLOG_KEY_TYPE` | [`key_type`](Self::key_type) | `int` |
///
/// Change a setting in code from your application's `with_config`:
///
/// ```no_run
/// use crenspire_activitylog::ActivityLogConfig;
/// use laravel::Application;
///
/// Application::configure().with_config(|config, _env| {
///     config.section_mut::<ActivityLogConfig>().default_log = "audit".to_owned();
/// });
/// ```
#[derive(Debug, Clone, Section)]
pub struct ActivityLogConfig {
    /// Whether activities are logged at all. When it's off, [`PendingActivity::log`] and tracked
    /// models write nothing.
    ///
    /// [`PendingActivity::log`]: crate::PendingActivity::log
    #[env("ACTIVITYLOG_ENABLED", default = true)]
    pub enabled: bool,

    /// The `log_name` of activities that don't choose a log.
    #[env("ACTIVITYLOG_DEFAULT_LOG", default = "default")]
    pub default_log: String,

    /// How many days of activities `activitylog:clean` keeps when it runs without `--days`.
    #[env("ACTIVITYLOG_RETENTION_DAYS", default = 365)]
    pub retention_days: u32,

    /// Whether `activitylog:clean` runs every day on the application's scheduler.
    #[env("ACTIVITYLOG_SCHEDULE_CLEAN", default = false)]
    pub schedule_clean: bool,

    /// The column type of `subject_id` and `causer_id`. Choose it before the migration runs:
    /// changing it later needs a migration of your own.
    #[env("ACTIVITYLOG_KEY_TYPE", default = KeyType::Int)]
    pub key_type: KeyType,
}

impl ActivityLogConfig {
    /// Returns a description of each setting that can't work, such as an empty default log.
    #[must_use]
    pub fn problems(&self) -> Vec<String> {
        let mut problems = Vec::new();
        if self.default_log.trim().is_empty() {
            problems.push(
                "the default log has no name: set ACTIVITYLOG_DEFAULT_LOG, or leave it unset for \"default\""
                    .to_owned(),
            );
        }
        if self.retention_days == 0 {
            problems
                .push("activities can't be kept for 0 days: set ACTIVITYLOG_RETENTION_DAYS to 1 or more".to_owned());
        }
        problems
    }
}

/// The column type of the `subject_id` and `causer_id` columns. Pick the one that matches the
/// primary keys of the models you log.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum KeyType {
    /// A big integer column, for `i64` and other integer keys. `ACTIVITYLOG_KEY_TYPE=int`.
    #[default]
    Int,
    /// A UUID column, for `Uuid` keys. `ACTIVITYLOG_KEY_TYPE=uuid`.
    Uuid,
    /// A string column, for ULIDs, other string keys, or a mix of key types.
    /// `ACTIVITYLOG_KEY_TYPE=string`.
    String,
}

impl KeyType {
    /// Returns the name the environment uses: `int`, `uuid`, or `string`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Int => "int",
            Self::Uuid => "uuid",
            Self::String => "string",
        }
    }
}

impl fmt::Display for KeyType {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// The error for an `ACTIVITYLOG_KEY_TYPE` that isn't `int`, `uuid`, or `string`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{0}` isn't one of int, uuid, or string: set ACTIVITYLOG_KEY_TYPE to the type of your models' IDs")]
pub struct UnknownKeyType(
    /// The value that isn't a key type.
    pub String,
);

impl FromStr for KeyType {
    type Err = UnknownKeyType;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "int" => Ok(Self::Int),
            "uuid" => Ok(Self::Uuid),
            "string" => Ok(Self::String),
            _ => Err(UnknownKeyType(value.to_owned())),
        }
    }
}
