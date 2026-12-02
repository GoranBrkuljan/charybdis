use std::borrow::Cow;
use std::sync::Arc;

use crate::errors::CharybdisError;
use crate::model::Model;
use crate::options::{Consistency, ExecutionProfileHandle, RetryPolicy, SerialConsistency};
use crate::query::{CharybdisQuery, QueryExecutor, QueryValue};
use futures::future::try_join_all;
use scylla::client::caching_session::CachingSession;
use scylla::errors::ExecutionError;
use scylla::observability::history::HistoryListener;
use scylla::response::query_result::QueryResult;
use scylla::serialize::SerializationError;
use scylla::serialize::batch::BatchValues;
use scylla::serialize::row::{RowSerializationContext, SerializeRow};
use scylla::serialize::writers::RowWriter;
use scylla::statement::batch::{Batch, BatchStatement, BatchType};
use scylla::statement::unprepared::Statement;

pub struct CharybdisModelBatch<'a, Val: SerializeRow, M: Model> {
    inner: UnpreparedBatch,
    values: Vec<QueryValue<'a, Val, M>>,
}

impl<'a, Val: SerializeRow, M: Model> CharybdisModelBatch<'a, Val, M> {
    pub fn new() -> Self {
        Self {
            inner: UnpreparedBatch::new(Batch::default()),
            values: Vec::new(),
        }
    }

    pub fn unlogged() -> Self {
        Self {
            inner: UnpreparedBatch::new(Batch::new(BatchType::Unlogged)),
            values: Vec::new(),
        }
    }

    pub(crate) fn from_batch(batch: &Batch) -> Self {
        Self {
            inner: UnpreparedBatch::new(batch.clone()),
            values: Vec::new(),
        }
    }

    fn append_query_to_batch(&mut self, statement: impl Into<Cow<'static, str>>) {
        self.inner.append(statement);
    }

    fn reserve(&mut self, additional: usize) {
        self.inner.reserve(additional);
        self.values.reserve(additional);
    }

    pub fn consistency(mut self, consistency: Consistency) -> Self {
        self.inner.config.set_consistency(consistency);
        self
    }

    pub fn serial_consistency(mut self, consistency: Option<SerialConsistency>) -> Self {
        self.inner.config.set_serial_consistency(consistency);
        self
    }

    pub fn idempotent(mut self, is_idempotent: bool) -> Self {
        self.inner.config.set_is_idempotent(is_idempotent);
        self
    }

    pub fn trace(mut self, is_tracing: bool) -> Self {
        self.inner.config.set_tracing(is_tracing);
        self
    }

    pub fn timestamp(mut self, timestamp: Option<i64>) -> Self {
        self.inner.config.set_timestamp(timestamp);
        self
    }

    pub fn retry_policy(mut self, retry_policy: Option<Arc<dyn RetryPolicy>>) -> Self {
        self.inner.config.set_retry_policy(retry_policy);
        self
    }

    pub fn history_listener(mut self, history_listener: Arc<dyn HistoryListener>) -> Self {
        self.inner.config.set_history_listener(history_listener);
        self
    }

    pub fn remove_history_listener(mut self) -> Self {
        self.inner.config.remove_history_listener();
        self
    }

    pub fn profile_handle(mut self, profile_handle: Option<ExecutionProfileHandle>) -> Self {
        self.inner.config.set_execution_profile_handle(profile_handle);
        self
    }

    pub async fn chunked_insert(
        self,
        db_session: &CachingSession,
        iter: &[M],
        chunk_size: usize,
    ) -> Result<(), CharybdisError> {
        let chunks = iter.chunks(chunk_size);

        for chunk in chunks {
            let mut batch: CharybdisModelBatch<M, M> = CharybdisModelBatch::from_batch(&self.inner.config);

            batch.append_inserts(chunk);

            batch.execute(db_session).await?;
        }

        Ok(())
    }

    pub async fn chunked_insert_if_not_exist(
        self,
        db_session: &CachingSession,
        iter: &[M],
        chunk_size: usize,
    ) -> Result<(), CharybdisError> {
        let chunks = iter.chunks(chunk_size);

        for chunk in chunks {
            let mut batch: CharybdisModelBatch<M, M> = CharybdisModelBatch::from_batch(&self.inner.config);

            batch.append_inserts_if_not_exist(chunk);

            batch.execute(db_session).await?;
        }

        Ok(())
    }

    pub async fn chunked_update(
        self,
        db_session: &CachingSession,
        iter: &[M],
        chunk_size: usize,
    ) -> Result<(), CharybdisError> {
        let chunks = iter.chunks(chunk_size);

        for chunk in chunks {
            let mut batch: CharybdisModelBatch<M, M> = CharybdisModelBatch::from_batch(&self.inner.config);

            batch.append_updates(chunk);

            batch.execute(db_session).await?;
        }

        Ok(())
    }

    pub async fn chunked_delete(
        self,
        db_session: &CachingSession,
        iter: &[M],
        chunk_size: usize,
    ) -> Result<(), CharybdisError> {
        let chunks = iter.chunks(chunk_size);

        for chunk in chunks {
            let mut batch: CharybdisModelBatch<M, M> = CharybdisModelBatch::from_batch(&self.inner.config);

            batch.append_deletes(chunk);

            batch.execute(db_session).await?;
        }

        Ok(())
    }

    pub async fn chunked_delete_by_partition_key(
        self,
        db_session: &CachingSession,
        iter: &[M],
        chunk_size: usize,
    ) -> Result<(), CharybdisError> {
        let chunks = iter.chunks(chunk_size);

        for chunk in chunks {
            let mut batch: CharybdisModelBatch<M, M> = CharybdisModelBatch::from_batch(&self.inner.config);

            batch.append_deletes_by_partition_key(chunk);

            batch.execute(db_session).await?;
        }

        Ok(())
    }

    pub async fn chunked_statements(
        self,
        db_session: &CachingSession,
        statement: &str,
        mut values: Vec<Val>,
        chunk_size: usize,
    ) -> Result<(), CharybdisError> {
        while !values.is_empty() {
            let chunk: Vec<Val> = values.drain(..std::cmp::min(chunk_size, values.len())).collect();
            let mut batch: CharybdisModelBatch<Val, M> = CharybdisModelBatch::from_batch(&self.inner.config);

            batch.append_statements(statement, chunk)?;

            batch.execute(db_session).await?;
        }

        Ok(())
    }

    pub fn append_statements(&mut self, statement: &str, values: Vec<Val>) -> Result<(), CharybdisError> {
        self.reserve(values.len());

        for val in values {
            self.append_statement(statement, val);
        }

        Ok(())
    }

    pub fn append_insert(&mut self, model: &'a M) -> &mut Self {
        self.append_query_to_batch(M::INSERT_QUERY);
        self.values.push(QueryValue::Model(model));
        self
    }

    pub fn append_insert_owned(&mut self, model: M) -> &mut Self {
        self.append_query_to_batch(M::INSERT_QUERY);
        self.values.push(QueryValue::ModelOwned(model));
        self
    }

    pub fn append_inserts(&mut self, iter: &'a [M]) -> &mut Self {
        self.reserve(iter.len());

        for model in iter {
            self.append_insert(model);
        }
        self
    }

    pub fn append_insert_if_not_exist(&mut self, model: &'a M) -> &mut Self {
        self.append_query_to_batch(M::INSERT_IF_NOT_EXIST_QUERY);
        self.values.push(QueryValue::Model(model));
        self
    }

    pub fn append_inserts_if_not_exist(&mut self, iter: &'a [M]) -> &mut Self {
        self.reserve(iter.len());

        for model in iter {
            self.append_insert_if_not_exist(model);
        }
        self
    }

    pub fn append_update(&mut self, model: &'a M) -> &mut Self {
        self.append_query_to_batch(M::UPDATE_QUERY);
        self.values.push(QueryValue::Model(model));
        self
    }

    pub fn append_update_owned(&mut self, model: M) -> &mut Self {
        self.append_query_to_batch(M::UPDATE_QUERY);
        self.values.push(QueryValue::ModelOwned(model));
        self
    }

    pub fn append_updates(&mut self, iter: &'a [M]) -> &mut Self {
        self.reserve(iter.len());

        for model in iter {
            self.append_update(model);
        }
        self
    }

    pub fn append_delete(&mut self, model: &M) -> &mut Self {
        self.append_query_to_batch(M::DELETE_QUERY);
        self.values.push(QueryValue::PrimaryKey(model.primary_key_values()));
        self
    }

    pub fn append_delete_owned(&mut self, model: M) -> &mut Self {
        self.append_query_to_batch(M::DELETE_QUERY);
        self.values.push(QueryValue::PrimaryKey(model.primary_key_values()));
        self
    }

    pub fn append_deletes(&mut self, iter: &[M]) -> &mut Self {
        self.reserve(iter.len());

        for model in iter {
            self.append_delete(model);
        }
        self
    }

    pub fn append_delete_by_partition_key(&mut self, model: &'a M) -> &mut Self {
        self.append_query_to_batch(M::DELETE_BY_PARTITION_KEY_QUERY);
        self.values.push(QueryValue::PartitionKey(model.partition_key_values()));
        self
    }

    pub fn append_deletes_by_partition_key(&mut self, iter: &'a [M]) -> &mut Self {
        self.reserve(iter.len());

        for model in iter {
            self.append_delete_by_partition_key(model);
        }
        self
    }

    pub fn append_statement(&mut self, statement: &str, val: Val) -> &mut Self {
        self.append_query_to_batch(statement.to_owned());
        self.values.push(QueryValue::Owned(val));
        self
    }

    /// Executes the batch, with its statements prepared: each distinct one is looked up once in the
    /// cache of prepared statements of `db_session`.
    pub async fn execute(&self, db_session: &CachingSession) -> Result<QueryResult, CharybdisError> {
        self.inner
            .execute(db_session, &self.values)
            .await
            .map_err(|e| CharybdisError::BatchError(M::DB_MODEL_NAME, e))
    }
}

impl<Val: SerializeRow, M: Model> Default for CharybdisModelBatch<'_, Val, M> {
    fn default() -> Self {
        Self::new()
    }
}

pub trait ModelBatch<'a>: Model {
    fn batch() -> CharybdisModelBatch<'a, Self, Self> {
        CharybdisModelBatch::new()
    }

    fn unlogged_batch() -> CharybdisModelBatch<'a, Self, Self> {
        CharybdisModelBatch::unlogged()
    }

    fn primary_key_batch() -> CharybdisModelBatch<'a, Self::PrimaryKey, Self> {
        CharybdisModelBatch::new()
    }

    fn unlogged_primary_key_batch() -> CharybdisModelBatch<'a, Self::PrimaryKey, Self> {
        CharybdisModelBatch::unlogged()
    }

    fn delete_batch() -> CharybdisModelBatch<'a, Self::PrimaryKey, Self> {
        CharybdisModelBatch::new()
    }

    fn unlogged_delete_batch() -> CharybdisModelBatch<'a, Self::PrimaryKey, Self> {
        CharybdisModelBatch::unlogged()
    }

    fn partition_key_batch() -> CharybdisModelBatch<'a, Self::PartitionKey, Self> {
        CharybdisModelBatch::new()
    }

    fn unlogged_partition_key_batch() -> CharybdisModelBatch<'a, Self::PartitionKey, Self> {
        CharybdisModelBatch::unlogged()
    }

    fn statement_batch<Val: SerializeRow>() -> CharybdisModelBatch<'a, Val, Self> {
        CharybdisModelBatch::new()
    }

    fn unlogged_statement_batch<Val: SerializeRow>() -> CharybdisModelBatch<'a, Val, Self> {
        CharybdisModelBatch::unlogged()
    }
}

impl<M: Model> ModelBatch<'_> for M {}

struct SerializeRowBox<'a> {
    inner: Box<dyn SerializeRow + Sync + Send + 'a>,
}

impl<'a> SerializeRowBox<'a> {
    pub fn new(val: impl SerializeRow + 'a + Sync + Send) -> Self {
        Self { inner: Box::new(val) }
    }
}

impl SerializeRow for SerializeRowBox<'_> {
    fn serialize(&self, ctx: &RowSerializationContext<'_>, writer: &mut RowWriter) -> Result<(), SerializationError> {
        self.inner.as_ref().serialize(ctx, writer)
    }

    fn is_empty(&self) -> bool {
        self.inner.as_ref().is_empty()
    }
}

pub struct CharybdisBatch<'a> {
    inner: UnpreparedBatch,
    values: Vec<SerializeRowBox<'a>>,
}

impl<'a> CharybdisBatch<'a> {
    pub fn new() -> Self {
        Self {
            inner: UnpreparedBatch::new(Batch::default()),
            values: Vec::new(),
        }
    }

    pub fn unlogged() -> Self {
        Self {
            inner: UnpreparedBatch::new(Batch::new(BatchType::Unlogged)),
            values: Vec::new(),
        }
    }

    pub fn append<Val, M, RtQe>(&mut self, query: CharybdisQuery<'a, Val, M, RtQe>) -> &mut Self
    where
        Val: SerializeRow + Sync + Send,
        M: Model + Sync + Send,
        RtQe: QueryExecutor<M>,
    {
        self.inner.append(query.query_string);

        self.values.push(SerializeRowBox::new(query.values));

        self
    }

    /// Executes the batch, with its statements prepared: each distinct one is looked up once in the
    /// cache of prepared statements of `db_session`.
    pub async fn execute(&self, db_session: &CachingSession) -> Result<QueryResult, CharybdisError> {
        self.inner
            .execute(db_session, &self.values)
            .await
            .map_err(|e| CharybdisError::BatchError("QueryBatchError", e))
    }
}

impl Default for CharybdisBatch<'_> {
    fn default() -> Self {
        Self::new()
    }
}

/// The configuration and the statements of a batch, which are prepared when it is executed.
///
/// Given unprepared statements, [`CachingSession::batch`] would prepare them on every execution: it
/// clones the batch and looks up each statement in the cache. A batch mostly repeats a few
/// statements, so here each distinct one is looked up once.
struct UnpreparedBatch {
    /// The configuration of the batch, without statements.
    config: Batch,
    statements: Vec<Cow<'static, str>>,
}

impl UnpreparedBatch {
    fn new(config: Batch) -> Self {
        Self {
            config,
            statements: Vec::new(),
        }
    }

    fn append(&mut self, statement: impl Into<Cow<'static, str>>) {
        self.statements.push(statement.into());
    }

    fn reserve(&mut self, additional: usize) {
        self.statements.reserve(additional);
    }

    async fn execute(
        &self,
        db_session: &CachingSession,
        values: impl BatchValues,
    ) -> Result<QueryResult, ExecutionError> {
        let batch = self.prepare(db_session).await?;

        db_session.batch(&batch, values).await
    }

    /// Returns a batch with the configuration and the prepared statements.
    async fn prepare(&self, db_session: &CachingSession) -> Result<Batch, ExecutionError> {
        let mut distinct: Vec<&str> = Vec::new();
        // for each statement of the batch, the index of its text in `distinct`
        let mut indices = Vec::with_capacity(self.statements.len());

        for statement in &self.statements {
            let statement: &str = statement;
            // a model appends the same constants, which mostly have the same address
            let index = distinct
                .iter()
                .position(|known| std::ptr::eq(*known, statement) || *known == statement);

            match index {
                Some(index) => indices.push(index),
                None => {
                    indices.push(distinct.len());
                    distinct.push(statement);
                }
            }
        }

        let prepared = try_join_all(
            distinct
                .into_iter()
                .map(|statement| async move { db_session.add_prepared_statement(&Statement::new(statement)).await }),
        )
        .await?;

        let mut batch = self.config.clone();
        batch.statements = indices
            .into_iter()
            .map(|index| BatchStatement::PreparedStatement(prepared[index].clone()))
            .collect();

        Ok(batch)
    }
}
