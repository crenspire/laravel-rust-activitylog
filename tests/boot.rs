mod common;

use crenspire_activitylog::{ActivityLogConfig, KeyType, LogOptions, LogsActivity};
use laravel::model::model;

/// A model whose options name a column it doesn't have.
#[model]
pub struct Broken {
    pub id: i64,
    pub name: String,
}

impl LogsActivity for Broken {
    fn activity_options() -> LogOptions {
        LogOptions::new().only(["title"])
    }
}

#[laravel::test]
async fn the_defaults_boot() {
    let app = common::create();

    app.boot().await.expect("the defaults are valid");

    let config = app.config().section::<ActivityLogConfig>().clone();
    assert!(config.enabled);
    assert_eq!(config.default_log, "default");
    assert_eq!(config.retention_days, 365);
    assert!(!config.schedule_clean);
    assert_eq!(config.key_type, KeyType::Int);
}

#[laravel::test]
async fn zero_retention_days_stop_the_application_from_booting() {
    let error = common::configure()
        .with_env("ACTIVITYLOG_RETENTION_DAYS", "0")
        .create()
        .boot()
        .await
        .expect_err("booting should fail")
        .to_string();

    assert!(error.contains("ACTIVITYLOG_RETENTION_DAYS"));
}

#[laravel::test]
async fn an_empty_default_log_stops_the_application_from_booting() {
    let error = common::configure()
        .with_config(|config, _| {
            config.section_mut::<ActivityLogConfig>().default_log = String::new();
        })
        .create()
        .boot()
        .await
        .expect_err("booting should fail")
        .to_string();

    assert!(error.contains("ACTIVITYLOG_DEFAULT_LOG"));
}

#[laravel::test]
fn an_unknown_key_type_stops_the_application_from_starting() {
    let error = common::configure()
        .with_env("ACTIVITYLOG_KEY_TYPE", "bigint")
        .try_create()
        .err()
        .expect("starting should fail")
        .to_string();

    assert!(error.contains("ACTIVITYLOG_KEY_TYPE"));
}

#[laravel::test]
async fn a_tracked_column_the_model_lacks_stops_the_application_from_booting() {
    let error = common::configure_with(common::provider().track::<Broken>())
        .create()
        .boot()
        .await
        .expect_err("booting should fail")
        .to_string();

    assert!(error.contains("`title`"));
    assert!(error.contains("Broken"));
}
