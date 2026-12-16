use laravel::db::Transaction;
use laravel::db::schema::Blueprint;

use crate::config::{ActivityLogConfig, KeyType};

/// Creates the `activity_log` table, with `subject_id` and `causer_id` columns of the type
/// `ACTIVITYLOG_KEY_TYPE` names. The table and its migration name match the Laravel Go package's,
/// so both can share a database.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    let key_type = laravel::config().section::<ActivityLogConfig>().key_type;

    tx.schema()
        .create("activity_log", |table| {
            table.id();
            table.string("log_name").index();
            table.text("description");
            table.string("subject_type").nullable();
            key(table, key_type, "subject_id");
            table.string("causer_type").nullable();
            key(table, key_type, "causer_id");
            table.string("event").nullable();
            table.json("properties");
            table.uuid("batch_uuid").nullable().index();
            table.timestamps();

            table.index(["subject_type", "subject_id"]);
            table.index(["causer_type", "causer_id"]);
            table.index("created_at");
        })
        .await
}

/// Adds a nullable column of `key_type` for a model's key.
fn key(table: &mut Blueprint, key_type: KeyType, column: &str) {
    match key_type {
        KeyType::Int => table.big_integer(column).nullable(),
        KeyType::Uuid => table.uuid(column).nullable(),
        KeyType::String => table.string(column).nullable(),
    };
}
