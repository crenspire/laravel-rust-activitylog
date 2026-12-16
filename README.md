# Activity Log

<!-- crenspire:header -->
![Laravel Rust 0.3](https://img.shields.io/badge/Laravel%20Rust-0.3-ff2d20) ![Rust 1.99+](https://img.shields.io/badge/rust-1.99%2B-dea584) [![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

Also available for Laravel Go: [crenspire/laravel-go-activitylog](https://github.com/crenspire/laravel-go-activitylog).

<!-- crenspire:docs -->
**Documentation:** [crenspire.github.io/laravel-rust-activitylog](https://crenspire.github.io/laravel-rust-activitylog/)

Log what the users of your [Laravel Rust](https://laravel.com/rust) application do, in the spirit of `spatie/laravel-activitylog`: who did what to which model, by hand or from model events.

> [!NOTE]
> Laravel Rust is in beta (0.x). This crate targets `laravel-rust` 0.3 and may need changes when the framework releases breaking changes.

- [Installation](#installation)
- [Configuration](#configuration)
- [Logging activities](#logging-activities)
    - [Who caused it](#who-caused-it)
    - [Turning logging off](#turning-logging-off)
- [Logging model events](#logging-model-events)
- [Batches](#batches)
- [Retrieving activities](#retrieving-activities)
- [Cleaning up the log](#cleaning-up-the-log)
- [Testing](#testing)
- [Roadmap](#roadmap)

## Installation

```shell
cargo add crenspire-activitylog
```

Until the crate is published on crates.io, add it from GitHub instead:

```shell
cargo add crenspire-activitylog --git https://github.com/crenspire/laravel-rust-activitylog
```

Register the service provider in `src/app.rs`, and track the models whose writes you want logged:

```rust
use crenspire_activitylog::{ActivityLogServiceProvider, RecordCauser};
use laravel::Application;

use crate::models::{Order, User};

Application::configure()
    .with_providers(|providers| {
        providers.add(ActivityLogServiceProvider::new().track::<Order>());
    })
    .with_middleware(|middleware, _config| {
        middleware.web(|web| {
            web.append(RecordCauser::<User>::new());
        });
    })
```

The package adds a migration for the `activity_log` table, so run your migrations:

```shell
laravel migrate
```

## Configuration

The package reads these variables from your environment:

| Variable | Default | Purpose |
| --- | --- | --- |
| `ACTIVITYLOG_ENABLED` | `true` | Turns logging on or off |
| `ACTIVITYLOG_DEFAULT_LOG` | `default` | The `log_name` of activities that don't choose a log |
| `ACTIVITYLOG_RETENTION_DAYS` | `365` | How many days of activities `activitylog:clean` keeps |
| `ACTIVITYLOG_SCHEDULE_CLEAN` | `false` | Runs `activitylog:clean` daily on the scheduler |
| `ACTIVITYLOG_KEY_TYPE` | `int` | The column type of `subject_id` and `causer_id`: `int`, `uuid`, or `string` |

Pick `ACTIVITYLOG_KEY_TYPE` to match the keys of the models you log, before you run the migration: `int` for integer keys, `uuid` for `Uuid` keys, and `string` for ULIDs, other string keys, or a mix of key types. Changing it later needs a migration of your own.

The variables, the `activity_log` table, its columns, and its migration's name are the same as the Laravel Go package's (`github.com/crenspire/laravel-go-activitylog`), so a Go and a Rust application may share one database while you move between the stacks.

You may change any setting in code from `with_config`:

```rust
use crenspire_activitylog::ActivityLogConfig;

Application::configure()
    .with_config(|config, _env| {
        config.section_mut::<ActivityLogConfig>().default_log = "audit".to_owned();
    })
```

An invalid setting stops your application from starting with an error that names it: an unknown key type, zero retention days, an empty default log, or a tracked model whose options name a column it doesn't have.

## Logging activities

Start an activity with `activity()`, describe it, and write it with `log`:

```rust
use crenspire_activitylog::activity;

activity()
    .in_log("orders")
    .performed_on(&order)
    .caused_by(&user)
    .with_property("carrier", "UPS")
    .event("shipped")
    .log("Order shipped with :properties.carrier")
    .await?;
```

Every method is optional. Without `in_log`, the activity goes to the default log. `:properties.key` placeholders in the description (and `:properties.key.nested` for nested objects) are replaced with the property's value, so the description above is stored as `Order shipped with UPS`.

| Method | Effect |
| --- | --- |
| `in_log(name)` | Puts the activity in the named log |
| `performed_on(&model)` | Sets the subject: any model, or a `ModelRef` |
| `caused_by(&model)` | Sets the causer: any model, or a `ModelRef` |
| `caused_by_anonymous()` | Logs no causer, even when the context has one |
| `event(name)` | Names what happened in a word |
| `with_property(key, value)` | Adds a property; the value may be anything that implements `Serialize` |
| `with_properties(value)` | Adds every field of a JSON object, map, or struct |
| `created_at(timestamp)` | Records an activity that happened earlier, such as during an import |

`log` returns the written `Activity`, or `None` when logging is off. It fails when the properties don't encode as a JSON object, or when a key doesn't fit `ACTIVITYLOG_KEY_TYPE`. Activities are written on the default database connection, so inside a `db::transaction` they commit or roll back with your other writes.

<a name="who-caused-it"></a>
### Who caused it

An activity's causer is usually the logged-in user. Add the `RecordCauser::<User>` middleware to your `web` group, as shown in the installation, and every activity a request logs without `caused_by` names the logged-in user. Guests' activities have no causer.

In commands and jobs, set the causer yourself:

```rust
crenspire_activitylog::set_causer(&user);
```

The causer is stored in the request's [context](https://github.com/laravel/rust-framework/blob/0.x/docs/context.md) as a hidden value, so jobs that the request dispatches start with it too. `forget_causer()` removes it, and `current_causer()` returns it.

<a name="turning-logging-off"></a>
### Turning logging off

Set `ACTIVITYLOG_ENABLED=false` to stop logging everywhere. To stop it for some work only, such as a seeder or an import, wrap the work in `without_logging`:

```rust
crenspire_activitylog::without_logging(async {
    seed_orders().await
})
.await?;
```

## Logging model events

Implement `LogsActivity` on a model and track it with `ActivityLogServiceProvider::new().track::<Order>()`. The package then logs every create, update, and delete of the model, with the model as the activity's subject, `created`, `updated`, or `deleted` as its event and description, and the context's causer:

```rust
use crenspire_activitylog::{LogOptions, LogsActivity, ModelEvent, PendingActivity};

impl LogsActivity for Order {}

impl LogsActivity for Invoice {
    fn activity_options() -> LogOptions {
        LogOptions::new()
            .in_log("billing")
            .except([Invoice::updated_at])
            .only_dirty()
            .skip_empty()
    }

    fn activity_description(&self, event: ModelEvent) -> String {
        format!("Invoice {} was {event}", self.number)
    }

    fn tap_activity(&self, activity: PendingActivity, _event: ModelEvent) -> PendingActivity {
        activity.with_property("total", self.total)
    }
}
```

A created or deleted activity keeps the model's columns in its `attributes` property. An updated activity keeps the columns after the update in `attributes` and their previous values in `old`:

```json
{"attributes": {"status": "paid", "number": "A-1"}, "old": {"status": "new", "number": "A-1"}}
```

| Option | Effect |
| --- | --- |
| `in_log(name)` | Logs in the named log |
| `only(columns)` | Logs just these columns |
| `except(columns)` | Never logs these columns |
| `only_dirty()` | Logs just the columns an update changed |
| `skip_empty()` | Skips updates that changed none of the logged columns |
| `events(events)` | Logs only some of `ModelEvent::Created`, `Updated`, and `Deleted` |

`only` and `except` take column names as strings or typed columns, such as `Invoice::updated_at`. Columns that the model's JSON leaves out, such as fields marked `#[serde(skip)]` like a password hash, are never logged. Values are logged as the database stores them: timestamps as text, decimals as strings, and bytes as hex.

The package listens for the [model events](https://github.com/laravel/rust-framework/blob/0.x/docs/models.md#events) that `create!`, `update!`, `delete`, `destroy`, and the other single-model writes dispatch. Query updates and deletes, `insert`, `upsert`, writes with `quietly()`, and writes inside `model::without_events` dispatch no events, so they log nothing. The listeners run at dispatch (`listen_at_dispatch`), so inside a transaction the activity is written in the same transaction and disappears if it rolls back, and an error writing the activity fails the model's write. Tracking a model twice tracks it once.

## Batches

To group everything that one action logs, run it in `batch`. Each activity logged inside it, by hand or by a tracked model, gets the same `batch_uuid`:

```rust
use crenspire_activitylog::{activity, batch};

batch(async {
    let order = create!(Order { number: "A-1" }).await?;
    activity().performed_on(&order).log("Order placed").await?;

    Ok::<_, laravel::Error>(())
})
.await?;
```

A batch inside another batch joins it, and `batch_uuid()` returns the current batch's UUID. `batch` doesn't start a database transaction, so wrap the work in `db::transaction` too when it should succeed or fail together. Work spawned onto another task, and queued listeners, aren't in the batch.

## Retrieving activities

Activities are `Activity` values read from the `activity_log` table. Query them with `Activity::query()`:

```rust
use crenspire_activitylog::Activity;

let activities = Activity::query()
    .in_log(["orders"])
    .caused_by(&user)
    .latest()
    .limit(25)
    .get()
    .await?;
```

| Method | Narrows to activities |
| --- | --- |
| `for_subject(&model)` | Performed on a model |
| `caused_by(&model)` | Caused by a model |
| `in_log(names)` | In any of the logs |
| `for_event(events)` | Of any of the events |
| `for_batch(uuid)` | Logged in a batch |
| `filter(condition)` | Matching a condition of your own, such as `db::col("created_at").gt(since)` |

Run the query with `get`, `first`, `count`, or `delete`, or take the `db::Builder` with `into_builder` to paginate it. For the common cases, `activities_on(&order)` and `activities_by(&user)` return a model's activities, newest first.

On an activity, `attributes()` and `old()` return what a tracked model logged, `property(key)` returns one property, `subject_ref()` and `causer_ref()` return the references, and `subject::<M>()` and `causer::<M>()` load the models:

```rust
let order: Option<Order> = activity.subject().await?;
```

`subject_id` and `causer_id` read back as text, whatever their column type.

## Cleaning up the log

`activitylog:clean` deletes activities older than `ACTIVITYLOG_RETENTION_DAYS`. Pass `--days` to choose another period, and log names to clean only those logs:

```shell
laravel activitylog:clean
laravel activitylog:clean --days=30 orders auth
```

Set `ACTIVITYLOG_SCHEDULE_CLEAN=true` to run it every day at midnight on your [scheduler](https://github.com/laravel/rust-framework/blob/0.x/docs/scheduling.md), or schedule it yourself with other options in `with_schedule`. In code, `crenspire_activitylog::clean(days, &["orders"])` does the same.

## Testing

The package's tests use SQLite in memory:

```shell
cargo test
```

In your application's tests, the package logs as it does in production. Tracked models log inside each test's transaction, because the listeners run at dispatch. Assert on the `activity_log` table, or query `Activity`:

```rust
app.post("/orders/1/ship").acting_as(&user).await.assert_redirect();

app.assert_database_has("activity_log", json!({ "event": "shipped", "causer_id": user.id })).await;
```

## Roadmap

- `:subject.column` and `:causer.column` placeholders in descriptions
- Logging changes to related models and JSON column keys
- Logging soft deletes and restores once the framework has them
- Columns of models that rename fields with `#[serde(rename_all = ..)]` (they are treated as hidden today)
- A causer middleware for applications with several user types

## More packages

This package is one of crenspire's community packages for Laravel Rust. See them all at [github.com/crenspire](https://github.com/crenspire).

## License

MIT. See [LICENSE](LICENSE).
