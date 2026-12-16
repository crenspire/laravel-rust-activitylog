#![allow(dead_code)]

use crenspire_activitylog::{ActivityLogServiceProvider, LogOptions, LogsActivity, ModelEvent, PendingActivity};
use laravel::Application;
use laravel::foundation::ApplicationBuilder;
use laravel::model::model;
use laravel::time::Timestamp;

laravel::db::migrations!(fn test_tables = "tests/migrations");

/// A user-like model that causes activities.
#[model]
pub struct Customer {
    pub id: i64,
    pub name: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// A tracked model with a hidden column.
#[model]
pub struct Order {
    pub id: i64,
    pub number: String,
    pub status: String,
    #[serde(skip)]
    pub internal_note: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl LogsActivity for Order {
    fn activity_options() -> LogOptions {
        LogOptions::new().in_log("orders").except([Order::updated_at])
    }

    fn activity_description(&self, event: ModelEvent) -> String {
        format!("Order {} was {event}", self.number)
    }
}

/// A tracked model that logs only the updates of its total.
#[model]
pub struct Invoice {
    pub id: i64,
    pub number: String,
    pub total: i64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl LogsActivity for Invoice {
    fn activity_options() -> LogOptions {
        LogOptions::new()
            .in_log("billing")
            .only(["total"])
            .only_dirty()
            .skip_empty()
            .events([ModelEvent::Updated])
    }

    fn tap_activity(&self, activity: PendingActivity, _event: ModelEvent) -> PendingActivity {
        activity.with_property("number", &self.number)
    }
}

/// The provider, tracking the test models.
pub fn provider() -> ActivityLogServiceProvider {
    ActivityLogServiceProvider::new().track::<Order>().track::<Invoice>()
}

pub fn configure() -> ApplicationBuilder {
    configure_with(provider())
}

/// The test application, installing the package with `provider`.
pub fn configure_with(provider: ActivityLogServiceProvider) -> ApplicationBuilder {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_env("DATABASE_URL", "sqlite::memory:")
        .with_providers(|providers| {
            providers.add(provider);
        })
        .with_migrations(test_tables())
        .refresh_database()
}

pub fn create() -> Application {
    configure().create()
}
