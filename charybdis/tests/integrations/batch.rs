use crate::common::db_session;
use crate::model::User;

use charybdis::batch::ModelBatch;
use charybdis::errors::CharybdisError;
use charybdis::operations::{Find, Insert};
use charybdis::types::Uuid;
use std::error::Error;

const TIMESTAMP: i64 = 1_700_000_000_000_000;

#[tokio::test]
async fn batch_of_interleaved_statements() -> Result<(), CharybdisError> {
    let db_session = &db_session().await;
    let [first, second, third] = [Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4()].map(User::homer);

    second.insert().execute(db_session).await?;

    // two distinct statements, each value with its own
    let mut batch = User::batch();
    batch.append_insert(&first).append_delete(&second).append_insert(&third);
    batch.execute(db_session).await?;

    assert_eq!(first.find_by_primary_key().execute(db_session).await?, first);
    assert_eq!(second.maybe_find_by_primary_key().execute(db_session).await?, None);
    assert_eq!(third.find_by_primary_key().execute(db_session).await?, third);

    Ok(())
}

#[tokio::test]
async fn batch_keeps_its_configuration() -> Result<(), Box<dyn Error>> {
    let db_session = &db_session().await;
    let users = (0..3).map(|_| User::homer(Uuid::new_v4())).collect::<Vec<User>>();

    // two batches, of 2 users and 1
    User::batch()
        .timestamp(Some(TIMESTAMP))
        .chunked_insert(db_session, &users, 2)
        .await?;

    for user in &users {
        let (write_time,) = db_session
            .execute_unpaged("SELECT WRITETIME(username) FROM users WHERE id = ?", (user.id,))
            .await?
            .into_rows_result()?
            .single_row::<(i64,)>()?;

        assert_eq!(write_time, TIMESTAMP);
    }

    User::delete_batch().chunked_delete(db_session, &users, 2).await?;

    Ok(())
}
