mod common;

use common::{Customer, Order};
use crenspire_activitylog::{
    Activity, ModelRef, activities_by, activities_on, activity, current_causer, enabled, set_causer, without_logging,
};
use laravel::Application;
use laravel::model::create;
use laravel::testing::prelude::*;

fn disabled() -> Application {
    common::configure().with_env("ACTIVITYLOG_ENABLED", "false").create()
}

fn string_keys() -> Application {
    common::configure().with_env("ACTIVITYLOG_KEY_TYPE", "string").create()
}

#[laravel::test(app = common::create)]
async fn an_activity_is_logged_with_its_subject_causer_properties_and_event(app: Application) -> laravel::Result<()> {
    let customer = create!(Customer { name: "Taylor" }).await?;
    let order = create!(Order {
        number: "A-1",
        status: "new"
    })
    .await?;

    let logged = activity()
        .in_log("shipping")
        .performed_on(&order)
        .caused_by(&customer)
        .with_property("carrier", "UPS")
        .with_properties(json!({ "box": { "weight": 3 } }))
        .event("shipped")
        .log("Order shipped with :properties.carrier, :properties.box.weight kg")
        .await?
        .expect("logging is enabled");

    assert_eq!(logged.description, "Order shipped with UPS, 3 kg");
    assert_eq!(logged.subject_ref(), Some(ModelRef::of(&order)));
    assert_eq!(
        logged.causer_ref(),
        Some(ModelRef::new("customer", customer.id.to_string()))
    );

    app.assert_database_has(
        "activity_log",
        json!({
            "id": logged.id,
            "log_name": "shipping",
            "description": "Order shipped with UPS, 3 kg",
            "event": "shipped",
            "subject_type": "order",
            "subject_id": order.id,
            "causer_type": "customer",
            "causer_id": customer.id,
            "batch_uuid": null,
        }),
    )
    .await;

    let stored = Activity::query()
        .for_subject(&order)
        .for_event(["shipped"])
        .first()
        .await?
        .expect("the activity is stored");
    assert_eq!(stored.id, logged.id);
    assert_eq!(stored.property("carrier"), Some(&json!("UPS")));
    assert_eq!(stored.subject::<Order>().await?.map(|found| found.id), Some(order.id));
    assert_eq!(
        stored.causer::<Customer>().await?.map(|found| found.id),
        Some(customer.id)
    );
    assert_eq!(stored.subject::<Customer>().await?.map(|found| found.id), None);

    assert_eq!(activities_by(&customer).await?.len(), 1);
    // The tracked `created` activity and the `shipped` one, newest first.
    let history = activities_on(&order).await?;
    assert_eq!(history.len(), 2);
    assert_eq!(history[0].id, logged.id);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn an_activity_without_options_goes_to_the_default_log(_app: Application) -> laravel::Result<()> {
    let logged = activity().log("Hello").await?.expect("logging is enabled");

    assert_eq!(logged.log_name, "default");
    assert_eq!(logged.subject_ref(), None);
    assert_eq!(logged.causer_ref(), None);
    assert_eq!(logged.event, None);
    assert!(logged.properties.is_empty());
    assert_eq!(Activity::query().in_log(["default"]).count().await?, 1);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_context_causer_is_the_default_causer(_app: Application) -> laravel::Result<()> {
    let customer = create!(Customer { name: "Taylor" }).await?;
    set_causer(&customer);
    assert_eq!(current_causer(), Some(ModelRef::of(&customer)));

    let caused = activity().log("Caused").await?.expect("logging is enabled");
    let anonymous = activity()
        .caused_by_anonymous()
        .log("Anonymous")
        .await?
        .expect("logging is enabled");

    assert_eq!(caused.causer_ref(), Some(ModelRef::of(&customer)));
    assert_eq!(anonymous.causer_ref(), None);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn nothing_is_logged_without_logging(app: Application) -> laravel::Result<()> {
    let logged = without_logging(async {
        assert!(!enabled());
        create!(Order {
            number: "A-1",
            status: "new"
        })
        .await?;
        activity().log("Hidden").await
    })
    .await?;

    assert!(logged.is_none());
    assert!(enabled());
    app.assert_database_empty("activity_log").await;

    Ok(())
}

#[laravel::test(app = disabled)]
async fn nothing_is_logged_when_the_package_is_disabled(app: Application) -> laravel::Result<()> {
    create!(Order {
        number: "A-1",
        status: "new"
    })
    .await?;

    assert!(activity().log("Hidden").await?.is_none());
    app.assert_database_empty("activity_log").await;

    Ok(())
}

#[laravel::test(app = common::create)]
async fn properties_must_be_a_json_object(app: Application) {
    let error = activity()
        .with_properties(json!([1, 2, 3]))
        .log("Listed")
        .await
        .expect_err("a list isn't an object");

    assert!(error.to_string().contains("don't encode as a JSON object"));
    app.assert_database_empty("activity_log").await;
}

#[laravel::test(app = string_keys)]
async fn string_key_columns_store_keys_as_text(app: Application) -> laravel::Result<()> {
    let customer = create!(Customer { name: "Taylor" }).await?;

    activity().performed_on(&customer).log("Viewed").await?;

    app.assert_database_has(
        "activity_log",
        json!({ "subject_type": "customer", "subject_id": customer.id.to_string() }),
    )
    .await;
    assert_eq!(activities_on(&customer).await?.len(), 1);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn keys_must_fit_the_key_type(_app: Application) {
    let error = activity()
        .performed_on(ModelRef::new("team", "not-a-number"))
        .log("Joined")
        .await
        .expect_err("an int column can't store the key");

    assert!(error.to_string().contains("ACTIVITYLOG_KEY_TYPE"));
}
