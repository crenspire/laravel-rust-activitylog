//! Log what the users of a [Laravel Rust](https://laravel.com/rust) application do: who did what
//! to which model, in the spirit of `spatie/laravel-activitylog`.
//!
//! This crate targets Laravel Rust 0.3, which is in beta, and may need changes when the
//! framework releases breaking changes.
//!
//! # Installation
//!
//! Register the service provider in `src/app.rs`, and track the models whose writes you want
//! logged:
//!
//! ```no_run
//! # use laravel::model::model;
//! # #[model] pub struct Order { pub id: i64 }
//! # impl crenspire_activitylog::LogsActivity for Order {}
//! use crenspire_activitylog::ActivityLogServiceProvider;
//! use laravel::Application;
//!
//! Application::configure().with_providers(|providers| {
//!     providers.add(ActivityLogServiceProvider::new().track::<Order>());
//! });
//! ```
//!
//! The provider adds a migration for the `activity_log` table, the `activitylog:clean` command,
//! and, with `ACTIVITYLOG_SCHEDULE_CLEAN=true`, a daily run of that command on the scheduler.
//!
//! # Logging activities
//!
//! ```no_run
//! # use laravel::model::model;
//! # #[model] pub struct Order { pub id: i64 }
//! # #[model] pub struct User { pub id: i64 }
//! # async fn example(order: Order, user: User) -> laravel::Result<()> {
//! use crenspire_activitylog::activity;
//!
//! activity()
//!     .in_log("orders")
//!     .performed_on(&order)
//!     .caused_by(&user)
//!     .with_property("carrier", "UPS")
//!     .event("shipped")
//!     .log("Order shipped with :properties.carrier")
//!     .await?;
//! # Ok(()) }
//! ```
//!
//! # Configuration
//!
//! [`ActivityLogConfig`] reads `ACTIVITYLOG_ENABLED`, `ACTIVITYLOG_DEFAULT_LOG`,
//! `ACTIVITYLOG_RETENTION_DAYS`, `ACTIVITYLOG_SCHEDULE_CLEAN`, and `ACTIVITYLOG_KEY_TYPE`, the
//! same variables, table, and columns as the Laravel Go package, so both can share a database.

#![deny(missing_docs)]

mod activity;
mod clean;
mod config;
mod error;
mod middleware;
mod model_ref;
mod pending;
mod query;
mod scope;
mod tracking;

use laravel::config::{Config, Env};
use laravel::container::{Container, Registrar};
use laravel::foundation::ServiceProvider;

pub use crate::activity::{Activity, TABLE};
pub use crate::clean::{CLEAN_COMMAND, clean};
pub use crate::config::{ActivityLogConfig, KeyType, UnknownKeyType};
pub use crate::error::ActivityLogError;
pub use crate::middleware::RecordCauser;
pub use crate::model_ref::{IntoModelRef, ModelRef};
pub use crate::pending::{PendingActivity, activity};
pub use crate::query::{ActivityQuery, activities_by, activities_on};
pub use crate::scope::{batch, batch_uuid, current_causer, enabled, forget_causer, set_causer, without_logging};
pub use crate::tracking::{IntoColumnName, LogOptions, LogsActivity, ModelEvent, TrackedModels};

laravel::db::migrations!(fn migrations = "database/migrations");

/// The package's service provider. Register it in `src/app.rs`, with the models it tracks:
///
/// ```no_run
/// # use laravel::model::model;
/// # #[model] pub struct Order { pub id: i64 }
/// # impl crenspire_activitylog::LogsActivity for Order {}
/// use crenspire_activitylog::ActivityLogServiceProvider;
/// use laravel::Application;
///
/// Application::configure().with_providers(|providers| {
///     providers.add(ActivityLogServiceProvider::new().track::<Order>());
/// });
/// ```
#[derive(Debug, Clone, Default)]
pub struct ActivityLogServiceProvider {
    tracked: TrackedModels,
    /// Registers each tracked model's listeners, in the order the models were tracked.
    listeners: Vec<fn(&mut Registrar)>,
}

impl ActivityLogServiceProvider {
    /// A provider that tracks no models.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Logs every create, update, and delete of `M`, as [`LogsActivity`] describes.
    ///
    /// The package listens for the model events that `create!`, `update!`, `delete`, `destroy`,
    /// and the other single-model writes dispatch. Query updates and deletes, `insert`, `upsert`,
    /// writes with `quietly()`, and writes inside `model::without_events` dispatch no events, so
    /// they log nothing. The listeners run at dispatch, so inside a transaction the activity is
    /// written in the transaction and rolls back with it, and an error writing the activity
    /// fails the model's write.
    ///
    /// Tracking a model twice tracks it once.
    #[must_use]
    pub fn track<M: LogsActivity>(mut self) -> Self {
        if self.tracked.insert::<M>() {
            self.listeners.push(tracking::listen::<M>);
        }
        self
    }
}

impl ServiceProvider for ActivityLogServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        config.discover(env!("CARGO_CRATE_NAME"), env);
    }

    fn register(&self, app: &mut Registrar) {
        app.migrations().add(migrations());
        app.discover(env!("CARGO_CRATE_NAME"));
        // Bind the tracked models even when the application tracks none, so boot can read them.
        app.instance(self.tracked.clone());
        for listen in &self.listeners {
            listen(app);
        }

        if app.config().section::<ActivityLogConfig>().schedule_clean {
            app.schedule().command(CLEAN_COMMAND).daily();
        }
    }

    async fn boot(&self, app: &Container) -> laravel::Result<()> {
        let mut problems = app.config().section::<ActivityLogConfig>().problems();
        problems.extend(app.resolve::<TrackedModels>().await?.problems().iter().cloned());

        if problems.is_empty() {
            return Ok(());
        }

        Err(laravel::abort_with(500, problems.join("\n")))
    }
}
