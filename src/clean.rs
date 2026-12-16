//! Deleting old activities: [`clean`] and the `activitylog:clean` command.

use laravel::config::Section;
use laravel::console::{Console, command};
use laravel::db::col;
use laravel::time::Span;

use crate::activity::Activity;
use crate::config::ActivityLogConfig;

/// The name of the command that deletes old activities.
pub const CLEAN_COMMAND: &str = "activitylog:clean";

/// Deletes the activities logged more than `days` days ago, in the logs named `logs` or, when
/// `logs` is empty, in every log, and returns how many it deleted:
///
/// ```no_run
/// # async fn example() -> laravel::Result<()> {
/// let deleted = crenspire_activitylog::clean(30, &["orders"]).await?;
/// # Ok(()) }
/// ```
///
/// # Errors
///
/// Fails when `days` is too large to subtract from now, or when the delete fails.
pub async fn clean<S: AsRef<str>>(days: u32, logs: &[S]) -> laravel::Result<u64> {
    let cutoff = laravel::now()
        .checked_sub(Span::new().try_days(i64::from(days))?)?
        .timestamp();
    let logs: Vec<String> = logs.iter().map(|log| log.as_ref().to_owned()).collect();

    let mut query = Activity::query().filter(col("created_at").lt(cutoff));
    if !logs.is_empty() {
        query = query.in_log(logs);
    }

    query.delete().await
}

/// Delete activities older than the retention period.
#[command("activitylog:clean")]
pub async fn clean_command(
    /// Only clean these logs (every log unless given).
    logs: Vec<String>,
    /// Delete activities older than this many days (ACTIVITYLOG_RETENTION_DAYS unless given).
    #[arg(long)]
    days: Option<u32>,
    config: Section<ActivityLogConfig>,
    console: &mut Console,
) -> laravel::Result<u8> {
    let days = days.unwrap_or(config.retention_days);
    if days == 0 {
        console.error("`--days` must be 1 or more.");

        return Ok(2);
    }

    let deleted = clean(days, logs.as_slice()).await?;
    console.success(format!("Deleted {deleted} activities older than {days} days."));

    Ok(0)
}
