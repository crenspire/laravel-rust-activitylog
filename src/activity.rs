//! Rows of the `activity_log` table.

use laravel::db::{self, FromRow, Row, col};
use laravel::model::Model;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

use crate::model_ref::ModelRef;
use crate::query::ActivityQuery;

/// The table activities are stored in, shared with the Laravel Go package.
pub const TABLE: &str = "activity_log";

/// An entry of the activity log, stored in the `activity_log` table.
///
/// Query activities with [`Activity::query`]:
///
/// ```no_run
/// # async fn example() -> laravel::Result<()> {
/// use crenspire_activitylog::Activity;
///
/// let shipped = Activity::query().in_log(["orders"]).for_event(["shipped"]).latest().get().await?;
/// # Ok(()) }
/// ```
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Activity {
    /// The activity's key.
    pub id: i64,
    /// The log the activity belongs to, such as `orders` or `auth`.
    pub log_name: String,
    /// What happened, such as `Order shipped`.
    pub description: String,
    /// The morph name of the model the activity was performed on.
    pub subject_type: Option<String>,
    /// The key of the model the activity was performed on, as text.
    pub subject_id: Option<String>,
    /// The morph name of the model that caused the activity, usually a user.
    pub causer_type: Option<String>,
    /// The key of the model that caused the activity, as text.
    pub causer_id: Option<String>,
    /// What happened in a word, such as `created`, `updated`, `deleted`, or `shipped`.
    pub event: Option<String>,
    /// The activity's extra data. Tracked models keep the logged columns under `attributes`, and
    /// an update keeps their previous values under `old`.
    pub properties: Map<String, Value>,
    /// The UUID of the [`batch`](crate::batch) the activity was logged in.
    pub batch_uuid: Option<Uuid>,
    /// When the activity happened.
    pub created_at: Option<Timestamp>,
    /// When the row was last written.
    pub updated_at: Option<Timestamp>,
}

impl Activity {
    /// Starts a query of the activity log.
    #[must_use]
    pub fn query() -> ActivityQuery {
        ActivityQuery::new()
    }

    /// Returns the reference to the model the activity was performed on, if it has one.
    #[must_use]
    pub fn subject_ref(&self) -> Option<ModelRef> {
        pair(self.subject_type.as_ref(), self.subject_id.as_ref())
    }

    /// Returns the reference to the model that caused the activity, if it has one.
    #[must_use]
    pub fn causer_ref(&self) -> Option<ModelRef> {
        pair(self.causer_type.as_ref(), self.causer_id.as_ref())
    }

    /// Returns the property named `key`, if the activity has it.
    #[must_use]
    pub fn property(&self, key: &str) -> Option<&Value> {
        self.properties.get(key)
    }

    /// Returns the columns that a tracked model logged, under the `attributes` property.
    #[must_use]
    pub fn attributes(&self) -> Option<&Map<String, Value>> {
        self.properties.get("attributes").and_then(Value::as_object)
    }

    /// Returns the values that the columns of a tracked model had before an update, under the
    /// `old` property.
    #[must_use]
    pub fn old(&self) -> Option<&Map<String, Value>> {
        self.properties.get("old").and_then(Value::as_object)
    }

    /// Loads the model of type `M` that the activity was performed on. Returns `None` when the
    /// activity has no subject, its subject isn't an `M`, or the row is gone:
    ///
    /// ```no_run
    /// # use laravel::model::model;
    /// # #[model] pub struct Order { pub id: i64 }
    /// # async fn example(activity: crenspire_activitylog::Activity) -> laravel::Result<()> {
    /// let order: Option<Order> = activity.subject().await?;
    /// # Ok(()) }
    /// ```
    ///
    /// # Errors
    ///
    /// Fails when the query fails.
    pub async fn subject<M: Model>(&self) -> laravel::Result<Option<M>> {
        load(self.subject_ref()).await
    }

    /// Loads the model of type `M` that caused the activity, as [`subject`](Self::subject) does
    /// for the activity's subject.
    ///
    /// # Errors
    ///
    /// Fails when the query fails.
    pub async fn causer<M: Model>(&self) -> laravel::Result<Option<M>> {
        load(self.causer_ref()).await
    }
}

impl FromRow for Activity {
    fn from_row(row: &Row) -> laravel::Result<Self> {
        let properties = match row.try_get::<Option<Value>>("properties")? {
            Some(Value::Object(properties)) => properties,
            _ => Map::new(),
        };

        Ok(Self {
            id: row.try_get("id")?,
            log_name: row.try_get("log_name")?,
            description: row.try_get("description")?,
            subject_type: row.try_get("subject_type")?,
            subject_id: key(row, "subject_id")?,
            causer_type: row.try_get("causer_type")?,
            causer_id: key(row, "causer_id")?,
            event: row.try_get("event")?,
            properties,
            batch_uuid: row.try_get("batch_uuid")?,
            created_at: row.try_get("created_at")?,
            updated_at: row.try_get("updated_at")?,
        })
    }
}

/// Reads a `subject_id` or `causer_id` column as text, whichever type `ACTIVITYLOG_KEY_TYPE`
/// created it with.
fn key(row: &Row, column: &str) -> laravel::Result<Option<String>> {
    if let Ok(key) = row.try_get::<Option<i64>>(column) {
        return Ok(key.map(|key| key.to_string()));
    }
    if let Ok(key) = row.try_get::<Option<Uuid>>(column) {
        return Ok(key.map(|key| key.to_string()));
    }

    row.try_get(column)
}

fn pair(morph: Option<&String>, key: Option<&String>) -> Option<ModelRef> {
    Some(ModelRef::new(morph?.clone(), key?.clone()))
}

/// Loads the model of type `M` that `reference` refers to.
async fn load<M: Model>(reference: Option<ModelRef>) -> laravel::Result<Option<M>> {
    let Some(reference) = reference.filter(ModelRef::is::<M>) else {
        return Ok(None);
    };
    let Some(key) = parse_key::<M::Key>(&reference.key) else {
        return Ok(None);
    };

    let mut query = db::table(M::META.table).filter(col(M::META.key.name()).eq(key));
    if let Some(connection) = M::META.connection {
        query = query.connection(connection);
    }

    query.first::<M>().await
}

/// Parses a key stored as text into the model's key type, which deserializes from a JSON string
/// (UUIDs, ULIDs, strings) or a JSON number (integers).
fn parse_key<K: DeserializeOwned>(key: &str) -> Option<K> {
    if let Ok(parsed) = serde_json::from_value(Value::String(key.to_owned())) {
        return Some(parsed);
    }
    if let Ok(number) = key.parse::<i64>() {
        return serde_json::from_value(Value::from(number)).ok();
    }

    key.parse::<u64>()
        .ok()
        .and_then(|number| serde_json::from_value(Value::from(number)).ok())
}
