//! What the current task or request adds to the activities it logs: its batch, its causer, and
//! whether logging is off.

use laravel::str::Uuid;

use crate::config::ActivityLogConfig;
use crate::model_ref::{IntoModelRef, ModelRef};

tokio::task_local! {
    static BATCH: Uuid;
    static MUTED: ();
}

/// The hidden context key that holds the default causer.
const CAUSER: &str = "activitylog.causer";

/// Runs `future` so that every activity it logs, by hand or by a tracked model, gets the same
/// `batch_uuid`, and returns its output. Find the activities afterwards with
/// [`ActivityQuery::for_batch`](crate::ActivityQuery::for_batch):
///
/// ```no_run
/// # use laravel::model::{create, model};
/// # #[model] pub struct Order { pub id: i64, pub number: String }
/// # async fn example() -> laravel::Result<()> {
/// use crenspire_activitylog::{activity, batch};
///
/// batch(async {
///     let order = create!(Order { number: "A-1" }).await?;
///     activity().performed_on(&order).log("Order placed").await?;
///
///     Ok::<_, laravel::Error>(())
/// })
/// .await?;
/// # Ok(()) }
/// ```
///
/// A batch inside another batch joins the outer one. A batch doesn't start a database
/// transaction: wrap the work in `db::transaction` when its writes should succeed or fail
/// together. Work that the future spawns in another task, and queued listeners, aren't in the
/// batch.
pub async fn batch<F: Future>(future: F) -> F::Output {
    if batch_uuid().is_some() {
        future.await
    } else {
        BATCH.scope(laravel::str::uuid7(), future).await
    }
}

/// Returns the UUID of the [`batch`] the current task is in, or `None` outside a batch.
#[must_use]
pub fn batch_uuid() -> Option<Uuid> {
    BATCH.try_with(|uuid| *uuid).ok()
}

/// Runs `future` without logging any activity, neither by hand nor by tracked models, such as
/// to seed or import rows:
///
/// ```no_run
/// # use laravel::model::{create, model};
/// # #[model] pub struct Order { pub id: i64, pub number: String }
/// # async fn example() -> laravel::Result<()> {
/// crenspire_activitylog::without_logging(async {
///     create!(Order { number: "A-1" }).await?;
///     Ok::<_, laravel::Error>(())
/// })
/// .await?;
/// # Ok(()) }
/// ```
pub async fn without_logging<F: Future>(future: F) -> F::Output {
    MUTED.scope((), future).await
}

/// Returns whether activities logged now are written: logging is enabled with
/// `ACTIVITYLOG_ENABLED`, and the current task isn't inside [`without_logging`].
///
/// # Panics
///
/// Panics outside the application, as `laravel::config()` does.
#[must_use]
pub fn enabled() -> bool {
    MUTED.try_with(|()| ()).is_err() && laravel::config().section::<ActivityLogConfig>().enabled
}

/// Makes `causer` the causer of every activity that the rest of the current request, command,
/// or job logs without naming one with
/// [`PendingActivity::caused_by`](crate::PendingActivity::caused_by).
///
/// The [`RecordCauser`](crate::RecordCauser) middleware calls this with the logged-in user. Call
/// it yourself in a command or a job that acts for a user:
///
/// ```no_run
/// # use laravel::model::model;
/// # #[model] pub struct User { pub id: i64 }
/// # fn example(user: &User) {
/// crenspire_activitylog::set_causer(user);
/// # }
/// ```
///
/// The causer is kept in the context's hidden values, so queued jobs that the rest of the
/// request dispatches start with it too.
///
/// # Panics
///
/// Panics outside the application.
pub fn set_causer(causer: impl IntoModelRef) {
    laravel::context::add_hidden(CAUSER, causer.into_model_ref());
}

/// Forgets the causer that [`set_causer`] set, so later activities have no default causer.
///
/// # Panics
///
/// Panics outside the application.
pub fn forget_causer() {
    laravel::context::forget_hidden(CAUSER);
}

/// Returns the causer that [`set_causer`] set for the current context, if any.
///
/// # Panics
///
/// Panics outside the application.
#[must_use]
pub fn current_causer() -> Option<ModelRef> {
    laravel::context::get_hidden(CAUSER)
}
