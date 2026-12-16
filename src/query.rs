//! Querying the activity log.

use laravel::db::{self, Builder, IntoCondition, col};
use laravel::str::Uuid;

use crate::activity::{Activity, TABLE};
use crate::config::ActivityLogConfig;
use crate::model_ref::{IntoModelRef, ModelRef};

/// A query of the activity log. Start one with [`Activity::query`], narrow it, and run it with
/// [`get`](Self::get), [`first`](Self::first), [`count`](Self::count), or
/// [`delete`](Self::delete):
///
/// ```no_run
/// # use laravel::model::model;
/// # #[model] pub struct Order { pub id: i64 }
/// # #[model] pub struct User { pub id: i64 }
/// # async fn example(order: Order, user: User) -> laravel::Result<()> {
/// use crenspire_activitylog::Activity;
///
/// let history = Activity::query().for_subject(&order).latest().get().await?;
/// let done = Activity::query().caused_by(&user).in_log(["orders"]).count().await?;
/// # Ok(()) }
/// ```
#[derive(Debug, Clone)]
#[must_use = "a query does nothing until you run it"]
pub struct ActivityQuery {
    builder: Builder,
    subject: Option<ModelRef>,
    causer: Option<ModelRef>,
    limit: Option<u64>,
}

impl Default for ActivityQuery {
    fn default() -> Self {
        Self::new()
    }
}

impl ActivityQuery {
    /// Returns a query of every activity.
    pub fn new() -> Self {
        Self {
            builder: db::table(TABLE),
            subject: None,
            causer: None,
            limit: None,
        }
    }

    /// Narrows the query to activities in any of the logs named `names`.
    pub fn in_log<S: Into<String>>(mut self, names: impl IntoIterator<Item = S>) -> Self {
        let names: Vec<String> = names.into_iter().map(Into::into).collect();
        self.builder = self.builder.filter(col("log_name").is_in(names));
        self
    }

    /// Narrows the query to activities of any of the events named `events`, such as `updated`.
    pub fn for_event<S: Into<String>>(mut self, events: impl IntoIterator<Item = S>) -> Self {
        let events: Vec<String> = events.into_iter().map(Into::into).collect();
        self.builder = self.builder.filter(col("event").is_in(events));
        self
    }

    /// Narrows the query to activities performed on `subject`: a model, such as `&order`, or a
    /// [`ModelRef`].
    pub fn for_subject(mut self, subject: impl IntoModelRef) -> Self {
        self.subject = Some(subject.into_model_ref());
        self
    }

    /// Narrows the query to activities caused by `causer`: a model, such as `&user`, or a
    /// [`ModelRef`].
    pub fn caused_by(mut self, causer: impl IntoModelRef) -> Self {
        self.causer = Some(causer.into_model_ref());
        self
    }

    /// Narrows the query to activities logged in the [`batch`](crate::batch) with the UUID
    /// `uuid`.
    pub fn for_batch(mut self, uuid: Uuid) -> Self {
        self.builder = self.builder.filter(col("batch_uuid").eq(uuid));
        self
    }

    /// Narrows the query with a condition of your own, such as
    /// `db::col("created_at").gt(since)`.
    pub fn filter(mut self, condition: impl IntoCondition) -> Self {
        self.builder = self.builder.filter(condition);
        self
    }

    /// Orders the activities newest first.
    pub fn latest(mut self) -> Self {
        self.builder = self.builder.order_by(col("id").desc());
        self
    }

    /// Orders the activities oldest first.
    pub fn oldest(mut self) -> Self {
        self.builder = self.builder.order_by(col("id").asc());
        self
    }

    /// Returns at most `limit` activities.
    pub fn limit(mut self, limit: u64) -> Self {
        self.limit = Some(limit);
        self
    }

    /// Returns the query builder of the `activity_log` table, with every condition applied.
    ///
    /// # Errors
    ///
    /// Fails when a subject's or causer's key doesn't fit `ACTIVITYLOG_KEY_TYPE`.
    pub fn into_builder(self) -> laravel::Result<Builder> {
        let limit = self.limit;
        let builder = self.unlimited()?;
        Ok(match limit {
            Some(limit) => builder.limit(limit),
            None => builder,
        })
    }

    /// The query builder with every condition but the limit.
    fn unlimited(self) -> laravel::Result<Builder> {
        let key_type = laravel::config().section::<ActivityLogConfig>().key_type;
        let mut builder = self.builder;
        if let Some(subject) = self.subject {
            builder = builder.filter(
                col("subject_type").eq(subject.morph.clone()) & col("subject_id").eq(subject.bind_expr(key_type)?),
            );
        }
        if let Some(causer) = self.causer {
            builder = builder
                .filter(col("causer_type").eq(causer.morph.clone()) & col("causer_id").eq(causer.bind_expr(key_type)?));
        }
        Ok(builder)
    }

    /// Returns the matching activities.
    ///
    /// # Errors
    ///
    /// Fails when the query fails, or a key doesn't fit `ACTIVITYLOG_KEY_TYPE`.
    pub async fn get(self) -> laravel::Result<Vec<Activity>> {
        self.into_builder()?.get::<Activity>().await
    }

    /// Returns the first matching activity.
    ///
    /// # Errors
    ///
    /// Fails when the query fails, or a key doesn't fit `ACTIVITYLOG_KEY_TYPE`.
    pub async fn first(self) -> laravel::Result<Option<Activity>> {
        self.into_builder()?.first::<Activity>().await
    }

    /// Returns how many activities match.
    ///
    /// # Errors
    ///
    /// Fails when the query fails, or a key doesn't fit `ACTIVITYLOG_KEY_TYPE`.
    pub async fn count(self) -> laravel::Result<u64> {
        self.unlimited()?.unordered().count().await
    }

    /// Deletes the matching activities and returns how many it deleted. The query's order and
    /// limit don't apply.
    ///
    /// # Errors
    ///
    /// Fails when the query fails, or a key doesn't fit `ACTIVITYLOG_KEY_TYPE`.
    pub async fn delete(self) -> laravel::Result<u64> {
        self.unlimited()?.unordered().delete().await
    }
}

/// Returns the activities performed on `subject`, newest first.
///
/// # Errors
///
/// Fails when the query fails, or the key doesn't fit `ACTIVITYLOG_KEY_TYPE`.
pub async fn activities_on(subject: impl IntoModelRef) -> laravel::Result<Vec<Activity>> {
    Activity::query().for_subject(subject).latest().get().await
}

/// Returns the activities that `causer` caused, newest first.
///
/// # Errors
///
/// Fails when the query fails, or the key doesn't fit `ACTIVITYLOG_KEY_TYPE`.
pub async fn activities_by(causer: impl IntoModelRef) -> laravel::Result<Vec<Activity>> {
    Activity::query().caused_by(causer).latest().get().await
}
