//! Logging the creates, updates, and deletes of models from their model events.

use std::any::TypeId;
use std::collections::HashSet;
use std::fmt;

use laravel::container::Registrar;
use laravel::event::Event;
use laravel::model::{Column, Created, Deleted, Field, Model, Updated};
use serde::Serialize;
use serde_json::{Map, Value};

use crate::pending::{PendingActivity, activity};
use crate::scope;

/// A model event that tracked models log.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ModelEvent {
    /// A model's row was inserted.
    Created,
    /// A model's row was updated.
    Updated,
    /// A model's row was deleted.
    Deleted,
}

impl ModelEvent {
    /// Every model event, in the order a row lives through them.
    pub const ALL: [Self; 3] = [Self::Created, Self::Updated, Self::Deleted];

    /// Returns the event's name, which tracked activities store in the `event` column and use as
    /// their default description: `created`, `updated`, or `deleted`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Created => "created",
            Self::Updated => "updated",
            Self::Deleted => "deleted",
        }
    }
}

impl fmt::Display for ModelEvent {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// A column name that [`LogOptions::only`] and [`LogOptions::except`] accept: a string, or a
/// typed column such as `Order::updated_at`.
pub trait IntoColumnName {
    /// Returns the column's name.
    fn into_column_name(self) -> String;
}

impl IntoColumnName for &str {
    fn into_column_name(self) -> String {
        self.to_owned()
    }
}

impl IntoColumnName for String {
    fn into_column_name(self) -> String {
        self
    }
}

impl<M, T> IntoColumnName for Column<M, T> {
    fn into_column_name(self) -> String {
        self.name().to_owned()
    }
}

/// How a tracked model logs its activities, which [`LogsActivity::activity_options`] returns.
///
/// ```no_run
/// use crenspire_activitylog::{LogOptions, ModelEvent};
///
/// let options = LogOptions::new()
///     .in_log("billing")
///     .except(["updated_at"])
///     .only_dirty()
///     .skip_empty()
///     .events([ModelEvent::Updated, ModelEvent::Deleted]);
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[must_use]
pub struct LogOptions {
    log_name: Option<String>,
    only: Vec<String>,
    except: Vec<String>,
    events: Option<Vec<ModelEvent>>,
    only_dirty: bool,
    skip_empty: bool,
}

impl LogOptions {
    /// Returns the defaults: every visible column, every event, in the default log.
    pub fn new() -> Self {
        Self::default()
    }

    /// Logs the model's activities in the log named `name` instead of the default log.
    pub fn in_log(mut self, name: impl Into<String>) -> Self {
        self.log_name = Some(name.into());
        self
    }

    /// Logs just these columns.
    pub fn only<C: IntoColumnName>(mut self, columns: impl IntoIterator<Item = C>) -> Self {
        self.only
            .extend(columns.into_iter().map(IntoColumnName::into_column_name));
        self
    }

    /// Never logs these columns, such as `updated_at`.
    pub fn except<C: IntoColumnName>(mut self, columns: impl IntoIterator<Item = C>) -> Self {
        self.except
            .extend(columns.into_iter().map(IntoColumnName::into_column_name));
        self
    }

    /// Logs just the columns that an update changed in an `updated` activity, rather than every
    /// logged column.
    pub fn only_dirty(mut self) -> Self {
        self.only_dirty = true;
        self
    }

    /// Logs no activity for an update that changed none of the logged columns, such as one that
    /// only touched an excluded `updated_at`.
    pub fn skip_empty(mut self) -> Self {
        self.skip_empty = true;
        self
    }

    /// Logs only these events. Every [`ModelEvent`] is logged unless set.
    pub fn events(mut self, events: impl IntoIterator<Item = ModelEvent>) -> Self {
        self.events.get_or_insert_with(Vec::new).extend(events);
        self
    }

    /// Returns the log the activities go to, or `None` for the default log.
    #[must_use]
    pub fn log_name(&self) -> Option<&str> {
        self.log_name.as_deref()
    }

    /// Returns whether the model logs `event`.
    #[must_use]
    pub fn logs(&self, event: ModelEvent) -> bool {
        self.events.as_ref().is_none_or(|events| events.contains(&event))
    }

    /// Returns whether the options log the column named `column`, leaving aside whether the
    /// model hides it.
    #[must_use]
    pub fn logs_column(&self, column: &str) -> bool {
        (self.only.is_empty() || self.only.iter().any(|only| only == column))
            && !self.except.iter().any(|except| except == column)
    }

    /// Returns a description of each column that the options name and `M` doesn't have.
    fn problems<M: Model>(&self) -> Vec<String> {
        self.only
            .iter()
            .chain(&self.except)
            .filter(|column| !M::META.columns.iter().any(|field| field.name == column.as_str()))
            .map(|column| {
                format!(
                    "activitylog: the activity options of `{}` name the column `{column}`, which `{}` doesn't have",
                    M::META.name,
                    M::META.name
                )
            })
            .collect()
    }
}

/// A model whose creates, updates, and deletes are logged, once the application tracks it with
/// [`ActivityLogServiceProvider::track`](crate::ActivityLogServiceProvider::track).
///
/// Every method has a default, so implementing the trait can be one line:
///
/// ```no_run
/// use crenspire_activitylog::{LogOptions, LogsActivity, ModelEvent, PendingActivity};
/// use laravel::model::model;
///
/// #[model]
/// pub struct Order {
///     pub id: i64,
///     pub number: String,
///     pub status: String,
/// }
///
/// impl LogsActivity for Order {
///     fn activity_options() -> LogOptions {
///         LogOptions::new().in_log("orders").only_dirty()
///     }
///
///     fn activity_description(&self, event: ModelEvent) -> String {
///         format!("Order {} was {event}", self.number)
///     }
///
///     fn tap_activity(&self, activity: PendingActivity, _event: ModelEvent) -> PendingActivity {
///         activity.with_property("status", &self.status)
///     }
/// }
/// ```
///
/// A `created` or `deleted` activity keeps the model's logged columns in its `attributes`
/// property. An `updated` activity keeps the columns after the update in `attributes` and their
/// values before it in `old`. Columns that the model's JSON leaves out, such as fields marked
/// `#[serde(skip)]` like a password hash, are never logged. Values are logged as the database
/// stores them: timestamps as text, decimals as strings, and bytes as hex.
pub trait LogsActivity: Model + Serialize {
    /// Returns how the model's activities are logged. Logs every visible column of every event
    /// in the default log unless overridden.
    fn activity_options() -> LogOptions {
        LogOptions::new()
    }

    /// Returns the description of an activity. The event's name, such as `updated`, unless
    /// overridden.
    fn activity_description(&self, event: ModelEvent) -> String {
        event.as_str().to_owned()
    }

    /// Changes each activity before it's written, such as to add a property or name a causer.
    fn tap_activity(&self, activity: PendingActivity, event: ModelEvent) -> PendingActivity {
        let _ = event;
        activity
    }
}

/// The models the application tracks, and the problems their options have. The package checks
/// the problems when the application boots.
///
/// [`ActivityLogServiceProvider::track`](crate::ActivityLogServiceProvider::track) fills it, and
/// the provider binds it as a service, so `Inject<TrackedModels>` lists the tracked models.
#[derive(Debug, Default, Clone)]
pub struct TrackedModels {
    ids: HashSet<TypeId>,
    names: Vec<&'static str>,
    problems: Vec<String>,
}

impl TrackedModels {
    /// Returns the names of the tracked models, in the order they were tracked.
    #[must_use]
    pub fn names(&self) -> &[&'static str] {
        &self.names
    }

    /// Returns the problems of the tracked models' options, such as a column a model doesn't
    /// have.
    #[must_use]
    pub fn problems(&self) -> &[String] {
        &self.problems
    }

    /// Records `M`, and returns whether it wasn't tracked already.
    pub(crate) fn insert<M: LogsActivity>(&mut self) -> bool {
        if !self.ids.insert(TypeId::of::<M>()) {
            return false;
        }
        self.names.push(M::META.name);
        self.problems.extend(M::activity_options().problems::<M>());
        true
    }
}

/// Registers the listeners that log `M`'s model events, for the events its options log.
pub(crate) fn listen<M: LogsActivity>(app: &mut Registrar) {
    let options = M::activity_options();
    let events = app.events();
    if options.logs(ModelEvent::Created) {
        events.listen_at_dispatch(created::<M>);
    }
    if options.logs(ModelEvent::Updated) {
        events.listen_at_dispatch(updated::<M>);
    }
    if options.logs(ModelEvent::Deleted) {
        events.listen_at_dispatch(deleted::<M>);
    }
}

/// Logs a model's insert.
async fn created<M: LogsActivity>(event: Event<Created<M>>) -> laravel::Result<()> {
    let model = &event.model;
    let options = M::activity_options();
    let attributes = attributes(model, &columns(model, &options));

    write(
        model,
        ModelEvent::Created,
        &options,
        properties([("attributes", attributes)]),
    )
    .await
}

/// Logs a model's update, with the changed columns' old and new values.
async fn updated<M: LogsActivity>(event: Event<Updated<M>>) -> laravel::Result<()> {
    let model = &event.model;
    let options = M::activity_options();
    let columns = columns(model, &options);

    let changes: Vec<(&'static str, Value, Value)> = event
        .changes
        .iter()
        .filter(|change| columns.iter().any(|field| field.name == change.column))
        .filter_map(|change| Some((change.column, to_json(&change.old)?, to_json(&change.new)?)))
        .collect();
    if changes.is_empty() && options.skip_empty {
        return Ok(());
    }

    let (mut attributes, mut old) = if options.only_dirty {
        (Map::new(), Map::new())
    } else {
        let attributes = attributes(model, &columns);
        (attributes.clone(), attributes)
    };
    for (column, before, after) in changes {
        attributes.insert(column.to_owned(), after);
        old.insert(column.to_owned(), before);
    }

    write(
        model,
        ModelEvent::Updated,
        &options,
        properties([("attributes", attributes), ("old", old)]),
    )
    .await
}

/// Logs a model's delete.
async fn deleted<M: LogsActivity>(event: Event<Deleted<M>>) -> laravel::Result<()> {
    let model = &event.model;
    let options = M::activity_options();
    let attributes = attributes(model, &columns(model, &options));

    write(
        model,
        ModelEvent::Deleted,
        &options,
        properties([("attributes", attributes)]),
    )
    .await
}

/// Logs `event` on `model` with `properties`.
async fn write<M: LogsActivity>(
    model: &M,
    event: ModelEvent,
    options: &LogOptions,
    properties: Map<String, Value>,
) -> laravel::Result<()> {
    if !scope::enabled() {
        return Ok(());
    }

    let mut pending = activity()
        .performed_on(model)
        .event(event.as_str())
        .with_properties(properties);
    if let Some(log_name) = options.log_name() {
        pending = pending.in_log(log_name);
    }
    model
        .tap_activity(pending, event)
        .log(model.activity_description(event))
        .await?;

    Ok(())
}

fn properties<const N: usize>(entries: [(&str, Map<String, Value>); N]) -> Map<String, Value> {
    entries
        .into_iter()
        .map(|(key, value)| (key.to_owned(), Value::Object(value)))
        .collect()
}

/// Returns the columns of `model` that `options` log and the model's JSON shows.
fn columns<M: LogsActivity>(model: &M, options: &LogOptions) -> Vec<&'static Field<M>> {
    let shown = match serde_json::to_value(model) {
        Ok(Value::Object(shown)) => shown,
        _ => Map::new(),
    };

    M::META
        .columns
        .iter()
        .filter(|field| options.logs_column(field.name))
        .filter(|field| shown.contains_key(field.field) || shown.contains_key(field.name))
        .collect()
}

/// Returns the values of `columns` in `model`, leaving out values that don't encode as JSON.
fn attributes<M>(model: &M, columns: &[&'static Field<M>]) -> Map<String, Value> {
    columns
        .iter()
        .filter_map(|field| Some((field.name.to_owned(), to_json(&(field.value)(model))?)))
        .collect()
}

/// Returns a column's value as JSON, or `None` when it doesn't encode, such as a JSON column
/// whose value failed to serialize.
pub(crate) fn to_json(value: &laravel::db::Value<'_>) -> Option<Value> {
    use laravel::db::Value as Db;

    let json = match value {
        Db::Boolean(value) => serde_json::to_value(value),
        Db::SmallInteger(value) => serde_json::to_value(value),
        Db::Integer(value) => serde_json::to_value(value),
        Db::BigInteger(value) => serde_json::to_value(value),
        Db::UnsignedInteger(value) => serde_json::to_value(value),
        Db::Real(value) => serde_json::to_value(value),
        Db::Double(value) => serde_json::to_value(value),
        Db::Text(value) => serde_json::to_value(value),
        Db::Binary(value) => return Some(value.as_ref().map_or(Value::Null, |bytes| Value::String(hex(bytes)))),
        Db::Date(value) => serde_json::to_value(value),
        Db::Time(value) => serde_json::to_value(value),
        Db::DateTime(value) => serde_json::to_value(value),
        Db::Timestamp(value) => serde_json::to_value(value),
        Db::Decimal(value) => {
            return Some(
                value
                    .as_ref()
                    .map_or(Value::Null, |decimal| Value::String(decimal.to_string())),
            );
        }
        Db::Json(value) => serde_json::to_value(value),
        Db::Uuid(value) => serde_json::to_value(value),
        Db::Ulid(value) => serde_json::to_value(value),
        Db::Vector(value) => serde_json::to_value(value),
        _ => return None,
    };

    json.ok()
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;

    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut hex, byte| {
            let _ = write!(hex, "{byte:02x}");
            hex
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_choose_columns_and_events() {
        let options = LogOptions::new()
            .only(["status", "total", "updated_at"])
            .except(["updated_at"])
            .events([ModelEvent::Updated]);

        assert!(options.logs_column("status"));
        assert!(!options.logs_column("updated_at"));
        assert!(!options.logs_column("notes"));
        assert!(options.logs(ModelEvent::Updated));
        assert!(!options.logs(ModelEvent::Created));
        assert!(LogOptions::new().logs(ModelEvent::Deleted));
    }

    #[test]
    fn values_become_json() {
        use laravel::db::Value as Db;

        assert_eq!(to_json(&Db::BigInteger(Some(42))), Some(Value::from(42)));
        assert_eq!(to_json(&Db::Text(Some("paid".into()))), Some(Value::from("paid")));
        assert_eq!(to_json(&Db::BigInteger(None)), Some(Value::Null));
        assert_eq!(
            to_json(&Db::Binary(Some(vec![0xde_u8, 0xad].into()))),
            Some(Value::from("dead"))
        );
    }
}
