mod common;

use crenspire_activitylog::{Activity, activity, clean};
use laravel::Application;
use laravel::testing::prelude::*;
use laravel::time::{Dates, ToSpan};

fn scheduled() -> Application {
    common::configure()
        .with_env("ACTIVITYLOG_SCHEDULE_CLEAN", "true")
        .create()
}

/// Logs an activity in `log` that happened `days` days ago.
async fn log_days_ago(log: &str, days: i64, description: &str) -> laravel::Result<()> {
    activity()
        .in_log(log)
        .created_at(laravel::now().minus(days.days()).timestamp())
        .log(description)
        .await?;

    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_command_deletes_activities_older_than_the_retention_period(app: Application) -> laravel::Result<()> {
    log_days_ago("default", 400, "Old").await?;
    log_days_ago("default", 10, "Recent").await?;

    app.command("activitylog:clean")
        .await
        .assert_successful()
        .assert_error_output_contains("Deleted 1 activities older than 365 days.");

    let left = Activity::query().get().await?;
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].description, "Recent");

    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_command_cleans_only_the_named_logs(app: Application) -> laravel::Result<()> {
    log_days_ago("orders", 40, "Old order").await?;
    log_days_ago("auth", 40, "Old login").await?;
    log_days_ago("orders", 5, "Recent order").await?;

    app.command("activitylog:clean --days=30 orders")
        .await
        .assert_successful()
        .assert_error_output_contains("Deleted 1 activities older than 30 days.");

    assert_eq!(Activity::query().in_log(["auth"]).count().await?, 1);
    assert_eq!(Activity::query().in_log(["orders"]).count().await?, 1);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_command_refuses_zero_days(app: Application) -> laravel::Result<()> {
    log_days_ago("default", 400, "Old").await?;

    app.command("activitylog:clean --days=0").await.assert_exit_code(2);

    assert_eq!(Activity::query().count().await?, 1);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn clean_can_be_called_from_code(_app: Application) -> laravel::Result<()> {
    log_days_ago("orders", 3, "Order").await?;
    log_days_ago("auth", 3, "Login").await?;

    assert_eq!(clean(1, &["orders"]).await?, 1);
    assert_eq!(clean(1, &[] as &[&str]).await?, 1);
    assert_eq!(Activity::query().count().await?, 0);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_cleanup_isnt_scheduled_by_default(app: Application) {
    app.command("schedule:list --json")
        .await
        .assert_successful()
        .assert_output_missing("activitylog:clean");
}

#[laravel::test(app = scheduled)]
async fn the_cleanup_can_run_daily_on_the_scheduler(app: Application) {
    app.command("schedule:list --json")
        .await
        .assert_successful()
        .assert_output_contains("activitylog:clean");
}
