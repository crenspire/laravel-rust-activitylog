mod common;

use common::{Invoice, Order};
use crenspire_activitylog::{Activity, ModelRef, TrackedModels, activity, batch, batch_uuid};
use laravel::Application;
use laravel::model::{create, update};
use laravel::testing::prelude::*;

fn tracked_twice() -> Application {
    common::configure_with(common::provider().track::<Order>()).create()
}

#[laravel::test(app = common::create)]
async fn creating_a_model_logs_its_visible_columns(_app: Application) -> laravel::Result<()> {
    let order = create!(Order {
        number: "A-1",
        status: "new"
    })
    .await?;

    let logged = Activity::query()
        .for_subject(&order)
        .first()
        .await?
        .expect("the create is logged");
    let attributes = logged.attributes().expect("the columns are logged");

    assert_eq!(logged.log_name, "orders");
    assert_eq!(logged.event.as_deref(), Some("created"));
    assert_eq!(logged.description, "Order A-1 was created");
    assert_eq!(logged.subject_ref(), Some(ModelRef::of(&order)));
    assert_eq!(attributes.get("id"), Some(&json!(order.id)));
    assert_eq!(attributes.get("number"), Some(&json!("A-1")));
    assert_eq!(attributes.get("status"), Some(&json!("new")));
    assert!(attributes.contains_key("created_at"));
    assert!(!attributes.contains_key("updated_at"), "`except` leaves the column out");
    assert!(
        !attributes.contains_key("internal_note"),
        "a `#[serde(skip)]` column is never logged"
    );
    assert_eq!(logged.old(), None);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn updating_a_model_logs_the_old_and_new_values(_app: Application) -> laravel::Result<()> {
    let mut order = create!(Order {
        number: "A-1",
        status: "new"
    })
    .await?;
    update!(order { status: "paid" }).await?;

    let logged = Activity::query()
        .for_subject(&order)
        .for_event(["updated"])
        .first()
        .await?
        .expect("the update is logged");
    let attributes = logged.attributes().expect("the new values are logged");
    let old = logged.old().expect("the old values are logged");

    assert_eq!(logged.description, "Order A-1 was updated");
    assert_eq!(attributes.get("status"), Some(&json!("paid")));
    assert_eq!(old.get("status"), Some(&json!("new")));
    assert_eq!(attributes.get("number"), Some(&json!("A-1")));
    assert_eq!(old.get("number"), Some(&json!("A-1")));
    assert!(!attributes.contains_key("updated_at"));

    Ok(())
}

#[laravel::test(app = common::create)]
async fn deleting_a_model_logs_its_columns(_app: Application) -> laravel::Result<()> {
    let order = create!(Order {
        number: "A-1",
        status: "new"
    })
    .await?;
    let reference = ModelRef::of(&order);
    order.delete().await?;

    let logged = Activity::query()
        .for_subject(reference)
        .for_event(["deleted"])
        .first()
        .await?
        .expect("the delete is logged");

    assert_eq!(
        logged.attributes().and_then(|attributes| attributes.get("number")),
        Some(&json!("A-1"))
    );
    assert_eq!(
        logged.subject::<Order>().await?.map(|order| order.id),
        None,
        "the row is gone"
    );

    Ok(())
}

#[laravel::test(app = common::create)]
async fn options_choose_the_events_and_columns_logged(app: Application) -> laravel::Result<()> {
    let mut invoice = create!(Invoice {
        number: "INV-1",
        total: 100
    })
    .await?;
    app.assert_database_empty("activity_log").await;

    update!(invoice { number: "INV-2" }).await?;
    app.assert_database_empty("activity_log").await;

    update!(invoice { total: 250 }).await?;

    let logged = Activity::query()
        .in_log(["billing"])
        .first()
        .await?
        .expect("the change of the total is logged");
    assert_eq!(Activity::query().count().await?, 1);
    assert_eq!(logged.attributes(), json!({ "total": 250 }).as_object());
    assert_eq!(logged.old(), json!({ "total": 100 }).as_object());
    assert_eq!(
        logged.property("number"),
        Some(&json!("INV-2")),
        "`tap_activity` adds properties"
    );

    Ok(())
}

#[laravel::test(app = common::create)]
async fn quiet_writes_log_nothing(app: Application) -> laravel::Result<()> {
    create!(Order {
        number: "A-1",
        status: "new"
    })
    .quietly()
    .await?;

    app.assert_database_empty("activity_log").await;

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_batch_gives_its_activities_one_uuid(_app: Application) -> laravel::Result<()> {
    assert_eq!(batch_uuid(), None);

    let uuid = batch(async {
        let order = create!(Order {
            number: "A-1",
            status: "new"
        })
        .await?;
        activity().performed_on(&order).log("Order placed").await?;
        let outer = batch_uuid();
        let inner = batch(async { batch_uuid() }).await;
        assert_eq!(inner, outer, "a nested batch joins the outer one");

        Ok::<_, laravel::Error>(outer.expect("the batch has a UUID"))
    })
    .await?;

    activity().log("Outside the batch").await?;

    let batched = Activity::query().for_batch(uuid).get().await?;
    assert_eq!(batched.len(), 2);
    assert!(batched.iter().all(|activity| activity.batch_uuid == Some(uuid)));
    assert_eq!(Activity::query().count().await?, 3);

    Ok(())
}

#[laravel::test(app = tracked_twice)]
async fn tracking_a_model_twice_logs_each_write_once(app: Application) -> laravel::Result<()> {
    let tracked = app.resolve::<TrackedModels>().await;
    assert_eq!(tracked.names(), ["Order", "Invoice"]);

    create!(Order {
        number: "A-1",
        status: "new"
    })
    .await?;

    assert_eq!(Activity::query().count().await?, 1);

    Ok(())
}
