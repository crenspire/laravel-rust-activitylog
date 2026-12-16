use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("customers", |table| {
            table.id();
            table.string("name");
            table.timestamps();
        })
        .await?;

    tx.schema()
        .create("orders", |table| {
            table.id();
            table.string("number");
            table.string("status");
            table.string("internal_note").nullable();
            table.timestamps();
        })
        .await?;

    tx.schema()
        .create("invoices", |table| {
            table.id();
            table.string("number");
            table.big_integer("total");
            table.timestamps();
        })
        .await
}
