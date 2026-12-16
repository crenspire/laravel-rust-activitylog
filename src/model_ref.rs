//! References to models in the polymorphic `subject_*` and `causer_*` columns.

use std::fmt;

use laravel::db::{IntoExpr, Value};
use laravel::model::Model;
use laravel::str::Uuid;
use serde::{Deserialize, Serialize};

use crate::config::KeyType;
use crate::error::ActivityLogError;

/// A reference to a model: its morph name and its key as text, as the `subject_type` and
/// `subject_id` (or `causer_type` and `causer_id`) columns store it.
///
/// Make one from a model with [`ModelRef::of`], or from parts with [`ModelRef::new`]:
///
/// ```no_run
/// # use laravel::model::model;
/// # #[model] pub struct Order { pub id: i64 }
/// # fn example(order: &Order) {
/// use crenspire_activitylog::ModelRef;
///
/// let reference = ModelRef::of(order);
/// assert_eq!(reference, ModelRef::new("order", order.id.to_string()));
/// # }
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ModelRef {
    /// The model's morph name, as `#[model(morph = "..")]` sets it, such as `order`.
    pub morph: String,
    /// The model's key, as text.
    pub key: String,
}

impl ModelRef {
    /// Returns the reference to the model with the morph name `morph` and the key `key`.
    #[must_use]
    pub fn new(morph: impl Into<String>, key: impl Into<String>) -> Self {
        Self {
            morph: morph.into(),
            key: key.into(),
        }
    }

    /// Returns the reference to `model`.
    #[must_use]
    pub fn of<M: Model>(model: &M) -> Self {
        Self {
            morph: M::META.morph.to_owned(),
            key: M::META.key.get(model).to_string(),
        }
    }

    /// Returns whether the reference is to a model of type `M`.
    #[must_use]
    pub fn is<M: Model>(&self) -> bool {
        self.morph == M::META.morph
    }

    /// Returns the key as a value to bind to a column of `key_type`.
    pub(crate) fn bind(&self, key_type: KeyType) -> Result<Value<'static>, ActivityLogError> {
        let invalid = || ActivityLogError::InvalidKey {
            morph: self.morph.clone(),
            key: self.key.clone(),
            key_type,
        };
        Ok(match key_type {
            KeyType::Int => Value::BigInteger(Some(self.key.parse::<i64>().map_err(|_| invalid())?)),
            KeyType::Uuid => Value::Uuid(Some(self.key.parse::<Uuid>().map_err(|_| invalid())?)),
            KeyType::String => Value::Text(Some(self.key.clone().into())),
        })
    }

    /// Returns the key as an expression to bind to a column of `key_type`.
    pub(crate) fn bind_expr(&self, key_type: KeyType) -> Result<laravel::db::Expr, ActivityLogError> {
        self.bind(key_type).map(IntoExpr::into_expr)
    }
}

impl fmt::Display for ModelRef {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}:{}", self.morph, self.key)
    }
}

/// A value that refers to a model, which [`PendingActivity::performed_on`] and
/// [`PendingActivity::caused_by`] accept: a model by reference, or a [`ModelRef`].
///
/// [`PendingActivity::performed_on`]: crate::PendingActivity::performed_on
/// [`PendingActivity::caused_by`]: crate::PendingActivity::caused_by
pub trait IntoModelRef {
    /// Returns the reference.
    fn into_model_ref(self) -> ModelRef;
}

impl<M: Model> IntoModelRef for &M {
    fn into_model_ref(self) -> ModelRef {
        ModelRef::of(self)
    }
}

impl IntoModelRef for ModelRef {
    fn into_model_ref(self) -> ModelRef {
        self
    }
}
