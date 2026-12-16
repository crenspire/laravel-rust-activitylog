//! Logging activities by hand.

use laravel::db::{self, Values};
use laravel::time::Timestamp;
use serde::Serialize;
use serde_json::{Map, Value};

use crate::activity::{Activity, TABLE};
use crate::config::ActivityLogConfig;
use crate::error::ActivityLogError;
use crate::model_ref::{IntoModelRef, ModelRef};
use crate::scope;

/// Starts an activity to log with [`PendingActivity::log`]:
///
/// ```no_run
/// # use laravel::model::model;
/// # #[model] pub struct Order { pub id: i64 }
/// # #[model] pub struct User { pub id: i64 }
/// # async fn example(order: Order, user: User) -> laravel::Result<()> {
/// use crenspire_activitylog::activity;
///
/// activity()
///     .in_log("orders")
///     .performed_on(&order)
///     .caused_by(&user)
///     .with_property("carrier", "UPS")
///     .event("shipped")
///     .log("Order shipped with :properties.carrier")
///     .await?;
/// # Ok(()) }
/// ```
#[must_use = "an activity is only written when you call `log` and await it"]
pub fn activity() -> PendingActivity {
    PendingActivity::default()
}

/// Whom an activity names as its causer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
enum Causer {
    /// The causer that [`set_causer`](crate::set_causer) set for the context, if any.
    #[default]
    Current,
    /// This model.
    Model(ModelRef),
    /// Nobody.
    Anonymous,
}

/// An activity being described, which [`log`](Self::log) writes. Start one with [`activity`].
///
/// Every method is optional. Without [`in_log`](Self::in_log), the activity goes to the default
/// log (`ACTIVITYLOG_DEFAULT_LOG`). Without [`caused_by`](Self::caused_by), its causer is the one
/// that [`set_causer`](crate::set_causer) or the [`RecordCauser`](crate::RecordCauser) middleware
/// set, if any.
#[derive(Debug, Clone, Default)]
#[must_use = "an activity is only written when you call `log` and await it"]
pub struct PendingActivity {
    log_name: Option<String>,
    subject: Option<ModelRef>,
    causer: Causer,
    event: Option<String>,
    properties: Map<String, Value>,
    invalid_properties: Option<String>,
    created_at: Option<Timestamp>,
}

impl PendingActivity {
    /// Puts the activity in the log named `name` instead of the default log.
    pub fn in_log(mut self, name: impl Into<String>) -> Self {
        self.log_name = Some(name.into());
        self
    }

    /// Sets the model the activity was performed on: a model, such as `&order`, or a
    /// [`ModelRef`].
    pub fn performed_on(mut self, subject: impl IntoModelRef) -> Self {
        self.subject = Some(subject.into_model_ref());
        self
    }

    /// Sets the model that caused the activity, in place of the context's causer.
    pub fn caused_by(mut self, causer: impl IntoModelRef) -> Self {
        self.causer = Causer::Model(causer.into_model_ref());
        self
    }

    /// Logs the activity without a causer, even when the context has one.
    pub fn caused_by_anonymous(mut self) -> Self {
        self.causer = Causer::Anonymous;
        self
    }

    /// Names what happened in a word, such as `shipped`.
    pub fn event(mut self, event: impl Into<String>) -> Self {
        self.event = Some(event.into());
        self
    }

    /// Adds the property `key`, replacing any property with the same key. A value that doesn't
    /// encode as JSON makes [`log`](Self::log) fail.
    pub fn with_property(mut self, key: impl Into<String>, value: impl Serialize) -> Self {
        match serde_json::to_value(value) {
            Ok(value) => {
                self.properties.insert(key.into(), value);
            }
            Err(error) => self.invalid_properties = Some(error.to_string()),
        }
        self
    }

    /// Adds every field of `properties`, which must encode as a JSON object, such as a
    /// `serde_json::json!({ .. })` object, a map, or a struct. Properties with the same keys are
    /// replaced. Anything else makes [`log`](Self::log) fail.
    pub fn with_properties(mut self, properties: impl Serialize) -> Self {
        match serde_json::to_value(properties) {
            Ok(Value::Object(properties)) => self.properties.extend(properties),
            Ok(Value::Null) => {}
            Ok(other) => self.invalid_properties = Some(format!("they encode as `{other}`, not an object")),
            Err(error) => self.invalid_properties = Some(error.to_string()),
        }
        self
    }

    /// Sets when the activity happened, such as for activities you import. Activities happen
    /// now, by `laravel::now()`, unless set.
    pub fn created_at(mut self, at: Timestamp) -> Self {
        self.created_at = Some(at);
        self
    }

    /// Writes the activity with `description` and returns it.
    ///
    /// Placeholders such as `:properties.carrier` in the description are replaced by the
    /// property's value. Inside a [`batch`](crate::batch), the activity gets the batch's UUID.
    /// When logging is off (see [`enabled`](crate::enabled)), `log` writes nothing and returns
    /// `None`.
    ///
    /// The activity is written on the default database connection, so inside a transaction on
    /// that connection it commits or rolls back with the transaction.
    ///
    /// # Errors
    ///
    /// Fails when the properties don't encode as a JSON object, when a key doesn't fit
    /// `ACTIVITYLOG_KEY_TYPE`, or when the insert fails.
    pub async fn log(self, description: impl Into<String>) -> laravel::Result<Option<Activity>> {
        if !scope::enabled() {
            return Ok(None);
        }
        let (default_log, key_type) = {
            let config = laravel::config();
            let section = config.section::<ActivityLogConfig>();
            (section.default_log.clone(), section.key_type)
        };

        let description: String = description.into();
        let description = interpolate(&description, &self.properties);
        if let Some(reason) = self.invalid_properties {
            return Err(ActivityLogError::Properties { description, reason }.into());
        }

        let log_name = self.log_name.unwrap_or(default_log);
        let causer = match self.causer {
            Causer::Current => scope::current_causer(),
            Causer::Model(causer) => Some(causer),
            Causer::Anonymous => None,
        };
        let created_at = self.created_at.unwrap_or_else(|| laravel::now().timestamp());
        let batch_uuid = scope::batch_uuid();

        let mut values = Values::new()
            .set("log_name", log_name.clone())
            .set("description", description.clone())
            .set("properties", Value::Object(self.properties.clone()))
            .set("created_at", created_at)
            .set("updated_at", created_at);
        if let Some(subject) = &self.subject {
            values = values
                .set("subject_type", subject.morph.clone())
                .set("subject_id", subject.bind_expr(key_type)?);
        }
        if let Some(causer) = &causer {
            values = values
                .set("causer_type", causer.morph.clone())
                .set("causer_id", causer.bind_expr(key_type)?);
        }
        if let Some(event) = &self.event {
            values = values.set("event", event.clone());
        }
        if let Some(batch_uuid) = batch_uuid {
            values = values.set("batch_uuid", batch_uuid);
        }

        let id = db::table(TABLE).insert_get_id(values, "id").await?;

        Ok(Some(Activity {
            id,
            log_name,
            description,
            subject_type: self.subject.as_ref().map(|subject| subject.morph.clone()),
            subject_id: self.subject.map(|subject| subject.key),
            causer_type: causer.as_ref().map(|causer| causer.morph.clone()),
            causer_id: causer.map(|causer| causer.key),
            event: self.event,
            properties: self.properties,
            batch_uuid,
            created_at: Some(created_at),
            updated_at: Some(created_at),
        }))
    }
}

/// The marker that starts a placeholder in a description.
const PLACEHOLDER: &str = ":properties.";

/// Replaces each `:properties.key` (or `:properties.key.nested`) in `description` with the
/// property's value. Placeholders without a property stay as written.
fn interpolate(description: &str, properties: &Map<String, Value>) -> String {
    let mut output = String::with_capacity(description.len());
    let mut rest = description;

    while let Some(start) = rest.find(PLACEHOLDER) {
        output.push_str(&rest[..start]);
        let after = &rest[start + PLACEHOLDER.len()..];
        let length = after
            .find(|character: char| !(character.is_ascii_alphanumeric() || matches!(character, '_' | '-' | '.')))
            .unwrap_or(after.len());
        // A sentence's full stop isn't part of the path.
        let path = after[..length].trim_end_matches('.');

        match lookup(properties, path) {
            Some(value) if !path.is_empty() => {
                output.push_str(&display(value));
                rest = &after[path.len()..];
            }
            _ => {
                output.push_str(PLACEHOLDER);
                rest = after;
            }
        }
    }
    output.push_str(rest);

    output
}

/// Returns the value at the dotted `path` in `properties`, following nested objects.
fn lookup<'a>(properties: &'a Map<String, Value>, path: &str) -> Option<&'a Value> {
    let mut segments = path.split('.');
    let mut value = properties.get(segments.next()?)?;
    for segment in segments {
        value = value.as_object()?.get(segment)?;
    }
    Some(value)
}

/// Returns a property as a description shows it: strings without quotes, and other values as
/// JSON.
fn display(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn properties(value: Value) -> Map<String, Value> {
        match value {
            Value::Object(map) => map,
            _ => Map::new(),
        }
    }

    #[test]
    fn placeholders_are_replaced_by_properties() {
        let properties = properties(json!({ "carrier": "UPS", "box": { "weight": 3 } }));

        assert_eq!(
            interpolate("Shipped with :properties.carrier.", &properties),
            "Shipped with UPS."
        );
        assert_eq!(
            interpolate(":properties.box.weight kg via :properties.carrier", &properties),
            "3 kg via UPS"
        );
    }

    #[test]
    fn unknown_placeholders_stay_as_written() {
        let properties = properties(json!({ "carrier": "UPS" }));

        assert_eq!(
            interpolate("Shipped with :properties.missing", &properties),
            "Shipped with :properties.missing"
        );
        assert_eq!(interpolate("Odd :properties.", &properties), "Odd :properties.");
    }
}
