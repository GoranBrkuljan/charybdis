//! Every operation that Charybdis provides, next to the same operation written with the driver alone.
//!
//! Both sides run the same CQL (see the test at the bottom) on the same connections, bind the same
//! values and read rows into structs with the same derive macros of the driver. What remains is the
//! work that Charybdis itself adds.

use std::hint::black_box;

use charybdis::batch::ModelBatch;
use charybdis::errors::CharybdisError;
use charybdis::operations::{Delete, Insert, InsertWithCallbacks, Update};
use chrono::Utc;
use futures::TryStreamExt;
use scylla::response::PagingState;
use scylla::value::Counter;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::models::{Member, MemberByName, Post, User, find_recent_posts};
use crate::native::{NativeMember, NativeMemberByName, NativePost, NativeUser, logged_batch};
use crate::setup::{BATCH_SIZE, BenchError, Ctx, MEMBERS_PER_ROLE, PAGE_SIZE, POSTS_PER_COMMUNITY, RECENT_POSTS};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Native,
    Charybdis,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Category {
    Write,
    Collection,
    Read,
    Batch,
}

impl Category {
    pub fn label(self) -> &'static str {
        match self {
            Category::Write => "Writes",
            Category::Collection => "Collections and counters",
            Category::Read => "Reads",
            Category::Batch => "Batches",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scenario {
    Insert,
    InsertIfNotExists,
    InsertWithCallbacks,
    Update,
    UpdatePartial,
    Delete,
    DeletePartition,
    PushToSet,
    PullFromSet,
    IncrementCounter,
    DecrementCounter,
    FindByPrimaryKey,
    FindFirst,
    FindByGlobalIndex,
    FindByLocalIndex,
    FindInView,
    FindPage,
    CustomQuery,
    StreamPartition,
    BatchInsert,
    BatchUpdate,
    BatchDelete,
}

impl Scenario {
    pub const ALL: [Scenario; 22] = [
        Scenario::Insert,
        Scenario::InsertIfNotExists,
        Scenario::InsertWithCallbacks,
        Scenario::Update,
        Scenario::UpdatePartial,
        Scenario::Delete,
        Scenario::DeletePartition,
        Scenario::PushToSet,
        Scenario::PullFromSet,
        Scenario::IncrementCounter,
        Scenario::DecrementCounter,
        Scenario::FindByPrimaryKey,
        Scenario::FindFirst,
        Scenario::FindByGlobalIndex,
        Scenario::FindByLocalIndex,
        Scenario::FindInView,
        Scenario::FindPage,
        Scenario::CustomQuery,
        Scenario::StreamPartition,
        Scenario::BatchInsert,
        Scenario::BatchUpdate,
        Scenario::BatchDelete,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Scenario::Insert => "insert",
            Scenario::InsertIfNotExists => "insert_if_not_exists",
            Scenario::InsertWithCallbacks => "insert_with_callbacks",
            Scenario::Update => "update",
            Scenario::UpdatePartial => "update_partial",
            Scenario::Delete => "delete",
            Scenario::DeletePartition => "delete_partition",
            Scenario::PushToSet => "push_to_set",
            Scenario::PullFromSet => "pull_from_set",
            Scenario::IncrementCounter => "increment_counter",
            Scenario::DecrementCounter => "decrement_counter",
            Scenario::FindByPrimaryKey => "find_by_primary_key",
            Scenario::FindFirst => "find_first",
            Scenario::FindByGlobalIndex => "find_by_global_index",
            Scenario::FindByLocalIndex => "find_by_local_index",
            Scenario::FindInView => "find_in_view",
            Scenario::FindPage => "find_page",
            Scenario::CustomQuery => "custom_query",
            Scenario::StreamPartition => "stream_partition",
            Scenario::BatchInsert => "batch_insert",
            Scenario::BatchUpdate => "batch_update",
            Scenario::BatchDelete => "batch_delete",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Scenario::Insert => "Insert",
            Scenario::InsertIfNotExists => "Insert if not exists (LWT)",
            Scenario::InsertWithCallbacks => "Insert with callbacks",
            Scenario::Update => "Update",
            Scenario::UpdatePartial => "Update a partial model",
            Scenario::Delete => "Delete",
            Scenario::DeletePartition => "Delete a partition",
            Scenario::PushToSet => "Push to a set",
            Scenario::PullFromSet => "Pull from a set",
            Scenario::IncrementCounter => "Increment a counter",
            Scenario::DecrementCounter => "Decrement a counter",
            Scenario::FindByPrimaryKey => "Find by primary key",
            Scenario::FindFirst => "Find first in a partition",
            Scenario::FindByGlobalIndex => "Find by global secondary index",
            Scenario::FindByLocalIndex => "Find by local secondary index",
            Scenario::FindInView => "Find in a materialized view",
            Scenario::FindPage => "Find a page",
            Scenario::CustomQuery => "Custom query",
            Scenario::StreamPartition => "Stream a partition",
            Scenario::BatchInsert => "Batch insert",
            Scenario::BatchUpdate => "Batch update",
            Scenario::BatchDelete => "Batch delete",
        }
    }

    /// The Charybdis call that the scenario measures.
    pub fn api(self) -> &'static str {
        match self {
            Scenario::Insert => "user.insert()",
            Scenario::InsertIfNotExists => "user.insert_if_not_exists()",
            Scenario::InsertWithCallbacks => "user.insert_cb(&extension)",
            Scenario::Update => "user.update()",
            Scenario::UpdatePartial => "partial_user!(..).update()",
            Scenario::Delete => "user.delete()",
            Scenario::DeletePartition => "Post::delete_by_community_id(id)",
            Scenario::PushToSet => "user.push_tags(tags)",
            Scenario::PullFromSet => "user.pull_tags(tags)",
            Scenario::IncrementCounter => "counter.increment_likes(1)",
            Scenario::DecrementCounter => "counter.decrement_likes(1)",
            Scenario::FindByPrimaryKey => "User::find_by_id(id)",
            Scenario::FindFirst => "Post::find_first_by_community_id(id)",
            Scenario::FindByGlobalIndex => "Member::find_first_by_email(email)",
            Scenario::FindByLocalIndex => "Member::find_by_org_id_and_role(id, role)",
            Scenario::FindInView => "MemberByName::find_first_by_name(name)",
            Scenario::FindPage => "Post::find_by_community_id_paged(id)",
            Scenario::CustomQuery => "find_post!(query, values)",
            Scenario::StreamPartition => "Post::find_by_community_id(id)",
            Scenario::BatchInsert => "User::batch().append_inserts(users)",
            Scenario::BatchUpdate => "User::batch().append_updates(users)",
            Scenario::BatchDelete => "User::batch().append_deletes(users)",
        }
    }

    pub fn category(self) -> Category {
        match self {
            Scenario::Insert
            | Scenario::InsertIfNotExists
            | Scenario::InsertWithCallbacks
            | Scenario::Update
            | Scenario::UpdatePartial
            | Scenario::Delete
            | Scenario::DeletePartition => Category::Write,
            Scenario::PushToSet | Scenario::PullFromSet | Scenario::IncrementCounter | Scenario::DecrementCounter => {
                Category::Collection
            }
            Scenario::FindByPrimaryKey
            | Scenario::FindFirst
            | Scenario::FindByGlobalIndex
            | Scenario::FindByLocalIndex
            | Scenario::FindInView
            | Scenario::FindPage
            | Scenario::CustomQuery
            | Scenario::StreamPartition => Category::Read,
            Scenario::BatchInsert | Scenario::BatchUpdate | Scenario::BatchDelete => Category::Batch,
        }
    }

    /// The rows that one operation writes or reads.
    pub fn rows(self) -> usize {
        match self {
            Scenario::FindByLocalIndex => MEMBERS_PER_ROLE,
            Scenario::FindPage => PAGE_SIZE,
            Scenario::CustomQuery => RECENT_POSTS,
            Scenario::StreamPartition => POSTS_PER_COMMUNITY,
            Scenario::BatchInsert | Scenario::BatchUpdate | Scenario::BatchDelete => BATCH_SIZE,
            _ => 1,
        }
    }

    /// Runs one operation and returns the rows it wrote or read.
    pub async fn run(self, side: Side, ctx: &Ctx) -> Result<usize, BenchError> {
        // Charybdis executes on the caching session, the native side on the driver's session in it.
        let session = &ctx.session;
        let driver = session.get_session();
        let statements = &ctx.statements;
        let data = &ctx.data;

        let rows = match (self, side) {
            (Scenario::Insert, Side::Native) => {
                driver
                    .execute_unpaged(&statements.insert_user, &data.native_user)
                    .await?;
                1
            }
            (Scenario::Insert, Side::Charybdis) => {
                data.user.insert().execute(session).await?;
                1
            }

            (Scenario::InsertIfNotExists, Side::Native) => {
                let user = NativeUser {
                    id: Uuid::new_v4(),
                    ..data.native_user.clone()
                };
                driver
                    .execute_unpaged(&statements.insert_user_if_not_exists, &user)
                    .await?;
                1
            }
            (Scenario::InsertIfNotExists, Side::Charybdis) => {
                let user = User {
                    id: Uuid::new_v4(),
                    ..data.user.clone()
                };
                user.insert_if_not_exists().execute(session).await?;
                1
            }

            // `before_insert` of `User` sets the timestamps, which the native side does by hand
            (Scenario::InsertWithCallbacks, Side::Native) => {
                let mut user = data.native_user.clone();
                let now = Utc::now();
                user.created_at = now;
                user.updated_at = now;
                driver.execute_unpaged(&statements.insert_user, &user).await?;
                1
            }
            (Scenario::InsertWithCallbacks, Side::Charybdis) => {
                let mut user = data.user.clone();
                user.insert_cb(&()).execute(session).await?;
                1
            }

            (Scenario::Update, Side::Native) => {
                driver
                    .execute_unpaged(&statements.update_user, &data.native_user)
                    .await?;
                1
            }
            (Scenario::Update, Side::Charybdis) => {
                data.user.update().execute(session).await?;
                1
            }

            (Scenario::UpdatePartial, Side::Native) => {
                let update = &data.username_update;
                driver
                    .execute_unpaged(&statements.update_username, (&update.username, update.id))
                    .await?;
                1
            }
            (Scenario::UpdatePartial, Side::Charybdis) => {
                data.username_update.update().execute(session).await?;
                1
            }

            (Scenario::Delete, Side::Native) => {
                driver
                    .execute_unpaged(&statements.delete_user, (data.deleted_user.id,))
                    .await?;
                1
            }
            (Scenario::Delete, Side::Charybdis) => {
                data.deleted_user.delete().execute(session).await?;
                1
            }

            (Scenario::DeletePartition, Side::Native) => {
                driver
                    .execute_unpaged(&statements.delete_posts, (data.deleted_community_id,))
                    .await?;
                1
            }
            (Scenario::DeletePartition, Side::Charybdis) => {
                Post::delete_by_community_id(data.deleted_community_id)
                    .execute(session)
                    .await?;
                1
            }

            (Scenario::PushToSet, Side::Native) => {
                driver
                    .execute_unpaged(&statements.push_tags, (&data.tags, data.tags_user.id))
                    .await?;
                1
            }
            (Scenario::PushToSet, Side::Charybdis) => {
                data.tags_user.push_tags(&data.tags).execute(session).await?;
                1
            }

            (Scenario::PullFromSet, Side::Native) => {
                driver
                    .execute_unpaged(&statements.pull_tags, (&data.tags, data.tags_user.id))
                    .await?;
                1
            }
            (Scenario::PullFromSet, Side::Charybdis) => {
                data.tags_user.pull_tags(&data.tags).execute(session).await?;
                1
            }

            (Scenario::IncrementCounter, Side::Native) => {
                driver
                    .execute_unpaged(&statements.increment_likes, (Counter(1), data.counter.id))
                    .await?;
                1
            }
            (Scenario::IncrementCounter, Side::Charybdis) => {
                data.counter.increment_likes(1).execute(session).await?;
                1
            }

            (Scenario::DecrementCounter, Side::Native) => {
                driver
                    .execute_unpaged(&statements.decrement_likes, (Counter(1), data.counter.id))
                    .await?;
                1
            }
            (Scenario::DecrementCounter, Side::Charybdis) => {
                data.counter.decrement_likes(1).execute(session).await?;
                1
            }

            (Scenario::FindByPrimaryKey, Side::Native) => {
                let user = driver
                    .execute_unpaged(&statements.find_user, (data.user.id,))
                    .await?
                    .into_rows_result()?
                    .first_row::<NativeUser>()?;
                black_box(user);
                1
            }
            (Scenario::FindByPrimaryKey, Side::Charybdis) => {
                let user = User::find_by_id(data.user.id).execute(session).await?;
                black_box(user);
                1
            }

            (Scenario::FindFirst, Side::Native) => {
                let post = driver
                    .execute_unpaged(&statements.find_first_post, (data.community_id,))
                    .await?
                    .into_rows_result()?
                    .first_row::<NativePost>()?;
                black_box(post);
                1
            }
            (Scenario::FindFirst, Side::Charybdis) => {
                let post = Post::find_first_by_community_id(data.community_id)
                    .execute(session)
                    .await?;
                black_box(post);
                1
            }

            (Scenario::FindByGlobalIndex, Side::Native) => {
                let member = driver
                    .execute_unpaged(&statements.find_member_by_email, (&data.member_email,))
                    .await?
                    .into_rows_result()?
                    .first_row::<NativeMember>()?;
                black_box(member);
                1
            }
            (Scenario::FindByGlobalIndex, Side::Charybdis) => {
                let member = Member::find_first_by_email(data.member_email.clone())
                    .execute(session)
                    .await?;
                black_box(member);
                1
            }

            (Scenario::FindByLocalIndex, Side::Native) => {
                let members = driver
                    .execute_iter(
                        statements.find_members_by_role.clone(),
                        (data.org_id, &data.member_role),
                    )
                    .await?
                    .rows_stream::<NativeMember>()?
                    .try_collect::<Vec<_>>()
                    .await?;
                black_box(members).len()
            }
            (Scenario::FindByLocalIndex, Side::Charybdis) => {
                let members = Member::find_by_org_id_and_role(data.org_id, data.member_role.clone())
                    .execute(session)
                    .await?
                    .try_collect()
                    .await?;
                black_box(members).len()
            }

            (Scenario::FindInView, Side::Native) => {
                let member = driver
                    .execute_unpaged(&statements.find_member_by_name, (&data.member_name,))
                    .await?
                    .into_rows_result()?
                    .first_row::<NativeMemberByName>()?;
                black_box(member);
                1
            }
            (Scenario::FindInView, Side::Charybdis) => {
                let member = MemberByName::find_first_by_name(data.member_name.clone())
                    .execute(session)
                    .await?;
                black_box(member);
                1
            }

            (Scenario::FindPage, Side::Native) => {
                let (result, _paging_state) = driver
                    .execute_single_page(&statements.find_posts_page, (data.community_id,), PagingState::start())
                    .await?;
                let posts = result
                    .into_rows_result()?
                    .rows::<NativePost>()?
                    .collect::<Result<Vec<_>, _>>()?;
                black_box(posts).len()
            }
            (Scenario::FindPage, Side::Charybdis) => {
                let (posts, _paging_state) = Post::find_by_community_id_paged(data.community_id)
                    .page_size(PAGE_SIZE as i32)
                    .execute(session)
                    .await?;
                let posts = posts.collect::<Result<Vec<Post>, CharybdisError>>()?;
                black_box(posts).len()
            }

            (Scenario::CustomQuery, Side::Native) => {
                let posts = driver
                    .execute_iter(
                        statements.find_recent_posts.clone(),
                        (data.community_id, data.recent_since),
                    )
                    .await?
                    .rows_stream::<NativePost>()?
                    .try_collect::<Vec<_>>()
                    .await?;
                black_box(posts).len()
            }
            (Scenario::CustomQuery, Side::Charybdis) => {
                let posts = find_recent_posts(data.community_id, data.recent_since)
                    .execute(session)
                    .await?
                    .try_collect()
                    .await?;
                black_box(posts).len()
            }

            (Scenario::StreamPartition, Side::Native) => {
                let posts = driver
                    .execute_iter(statements.find_posts.clone(), (data.community_id,))
                    .await?
                    .rows_stream::<NativePost>()?
                    .try_collect::<Vec<_>>()
                    .await?;
                black_box(posts).len()
            }
            (Scenario::StreamPartition, Side::Charybdis) => {
                let posts = Post::find_by_community_id(data.community_id)
                    .execute(session)
                    .await?
                    .try_collect()
                    .await?;
                black_box(posts).len()
            }

            (Scenario::BatchInsert, Side::Native) => {
                let batch = logged_batch(&statements.insert_user, data.native_batch_users.len());
                driver.batch(&batch, &data.native_batch_users).await?;
                BATCH_SIZE
            }
            (Scenario::BatchInsert, Side::Charybdis) => {
                let mut batch = User::batch();
                batch.append_inserts(&data.batch_users);
                batch.execute(session).await?;
                BATCH_SIZE
            }

            (Scenario::BatchUpdate, Side::Native) => {
                let batch = logged_batch(&statements.update_user, data.native_batch_users.len());
                driver.batch(&batch, &data.native_batch_users).await?;
                BATCH_SIZE
            }
            (Scenario::BatchUpdate, Side::Charybdis) => {
                let mut batch = User::batch();
                batch.append_updates(&data.batch_users);
                batch.execute(session).await?;
                BATCH_SIZE
            }

            (Scenario::BatchDelete, Side::Native) => {
                let batch = logged_batch(&statements.delete_user, data.batch_user_keys.len());
                driver.batch(&batch, &data.batch_user_keys).await?;
                BATCH_SIZE
            }
            (Scenario::BatchDelete, Side::Charybdis) => {
                let mut batch = User::batch();
                batch.append_deletes(&data.batch_users);
                batch.execute(session).await?;
                BATCH_SIZE
            }
        };

        Ok(rows)
    }
}

#[cfg(test)]
mod tests {
    use charybdis::model::Model;
    use charybdis::types::Uuid;
    use chrono::Utc;

    use crate::models::{
        Member, MemberByName, Post, PostCounter, UpdateUsernameUser, User, find_recent_posts, find_recent_posts_query,
    };
    use crate::native;

    /// The CQL with the bind markers written as `?` and identifiers without quotes, as the database
    /// reads them.
    fn normalized(cql: &str) -> String {
        let mut normalized = String::with_capacity(cql.len());
        let mut chars = cql.chars().peekable();

        while let Some(c) = chars.next() {
            match c {
                '"' => {}
                ':' => {
                    while chars.next_if(|c| c.is_alphanumeric() || *c == '_').is_some() {}
                    normalized.push('?');
                }
                _ => normalized.push(c),
            }
        }

        normalized
    }

    fn assert_same_cql(native: &str, charybdis: &str) {
        assert_eq!(normalized(native), normalized(charybdis));
    }

    #[test]
    fn both_sides_run_the_same_cql() {
        let id = Uuid::new_v4();
        let counter = PostCounter::default();

        assert_same_cql(native::INSERT_USER, User::INSERT_QUERY);
        assert_same_cql(native::INSERT_USER_IF_NOT_EXISTS, User::INSERT_IF_NOT_EXIST_QUERY);
        assert_same_cql(native::UPDATE_USER, User::UPDATE_QUERY);
        assert_same_cql(native::UPDATE_USERNAME, UpdateUsernameUser::UPDATE_QUERY);
        assert_same_cql(native::DELETE_USER, User::DELETE_QUERY);
        assert_same_cql(native::FIND_USER, User::find_by_id(id).query_string());
        assert_same_cql(native::PUSH_TAGS, User::PUSH_TAGS_QUERY);
        assert_same_cql(native::PULL_TAGS, User::PULL_TAGS_QUERY);
        assert_same_cql(native::INCREMENT_LIKES, counter.increment_likes(1).query_string());
        assert_same_cql(native::DECREMENT_LIKES, counter.decrement_likes(1).query_string());
        assert_same_cql(native::FIND_POSTS, Post::find_by_community_id(id).query_string());
        assert_same_cql(native::FIND_POSTS, Post::find_by_community_id_paged(id).query_string());
        assert_same_cql(
            native::FIND_FIRST_POST,
            Post::find_first_by_community_id(id).query_string(),
        );
        assert_same_cql(native::FIND_RECENT_POSTS, find_recent_posts_query());
        assert_same_cql(native::DELETE_POSTS, Post::delete_by_community_id(id).query_string());
        assert_same_cql(
            native::FIND_MEMBER_BY_EMAIL,
            Member::find_first_by_email(String::new()).query_string(),
        );
        assert_same_cql(
            native::FIND_MEMBERS_BY_ROLE,
            Member::find_by_org_id_and_role(id, String::new()).query_string(),
        );
        assert_same_cql(
            native::FIND_MEMBER_BY_NAME,
            MemberByName::find_first_by_name(String::new()).query_string(),
        );

        // the custom query of the benchmark is the one checked above
        assert_eq!(
            find_recent_posts(id, Utc::now()).query_string(),
            find_recent_posts_query()
        );
    }

    #[test]
    fn normalization_only_touches_markers_and_quotes() {
        assert_eq!(
            normalized(r#"UPDATE "users" SET username = :username WHERE id = :id"#),
            "UPDATE users SET username = ? WHERE id = ?"
        );
        assert_eq!(normalized("SELECT a FROM t WHERE b = ?"), "SELECT a FROM t WHERE b = ?");
    }
}
