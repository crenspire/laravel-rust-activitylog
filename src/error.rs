//! The package's errors.

use laravel::errors::Status;

use crate::config::KeyType;

/// An error from logging or querying activities.
///
/// Each converts into `laravel::Error` with `?`, as a `500` server error.
#[derive(Debug, thiserror::Error, Status)]
#[status(500)]
pub enum ActivityLogError {
    /// A model's key can't be stored in the `subject_id` or `causer_id` column, such as a UUID
    /// key with `ACTIVITYLOG_KEY_TYPE=int`.
    #[error(
        "activitylog: the key `{key}` of a `{morph}` isn't a valid {key_type} key: set ACTIVITYLOG_KEY_TYPE to the \
         type of your models' IDs, or to `string` for a mix of key types"
    )]
    InvalidKey {
        /// The model's morph name.
        morph: String,
        /// The key, as text.
        key: String,
        /// The configured key type.
        key_type: KeyType,
    },

    /// An activity's properties don't encode as a JSON object.
    #[error("activitylog: the properties of \"{description}\" don't encode as a JSON object: {reason}")]
    Properties {
        /// The activity's description.
        description: String,
        /// Why the properties don't encode.
        reason: String,
    },
}
