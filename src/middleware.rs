//! The middleware that makes the logged-in user the causer of a request's activities.

use std::fmt;
use std::marker::PhantomData;

use laravel::auth::Authenticatable;
use laravel::http::{Middleware, Next, Request, Response};
use laravel::model::Model;

/// Makes the logged-in user of type `U` the default causer of every activity the request logs,
/// with [`set_causer`](crate::set_causer).
///
/// Add it to the `web` group, after the session has started, in your application's
/// `with_middleware`:
///
/// ```ignore
/// use crenspire_activitylog::RecordCauser;
/// use laravel::Application;
///
/// Application::configure().with_middleware(|middleware, _config| {
///     middleware.web(|web| {
///         web.append(RecordCauser::<User>::new());
///     });
/// });
/// ```
///
/// For guests, the request's activities have no default causer.
pub struct RecordCauser<U>(PhantomData<fn() -> U>);

impl<U> RecordCauser<U> {
    /// Returns the middleware.
    #[must_use]
    pub const fn new() -> Self {
        Self(PhantomData)
    }
}

impl<U> Default for RecordCauser<U> {
    fn default() -> Self {
        Self::new()
    }
}

impl<U> Clone for RecordCauser<U> {
    fn clone(&self) -> Self {
        Self::new()
    }
}

impl<U> fmt::Debug for RecordCauser<U> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("RecordCauser")
    }
}

impl<U: Authenticatable + Model> Middleware for RecordCauser<U> {
    async fn handle(&self, request: Request, next: Next) -> laravel::Result<Response> {
        if let Some(user) = request.user::<U>().await? {
            crate::set_causer(&user);
        }

        Ok(next.run(request).await)
    }
}
