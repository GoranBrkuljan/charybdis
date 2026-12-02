//! The native side of the benchmark: the same tables used through the ScyllaDB driver alone, written
//! the way the driver recommends. Structs use the driver's derive macros, and every statement is
//! prepared once up front, so each operation is a single call on the driver's `Session`.

use std::collections::HashSet;

use chrono::{DateTime, Utc};
use scylla::client::session::Session;
use scylla::errors::PrepareError;
use scylla::statement::batch::{Batch, BatchStatement, BatchType};
use scylla::statement::prepared::PreparedStatement;
use scylla::{DeserializeRow, DeserializeValue, SerializeRow, SerializeValue};
use uuid::Uuid;

pub const INSERT_USER: &str =
    "INSERT INTO users (id, username, email, bio, tags, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?)";
pub const INSERT_USER_IF_NOT_EXISTS: &str = "INSERT INTO users (id, username, email, bio, tags, created_at, updated_at) \
     VALUES (?, ?, ?, ?, ?, ?, ?) IF NOT EXISTS";
pub const UPDATE_USER: &str =
    "UPDATE users SET username = ?, email = ?, bio = ?, tags = ?, created_at = ?, updated_at = ? WHERE id = ?";
pub const UPDATE_USERNAME: &str = "UPDATE users SET username = ? WHERE id = ?";
pub const DELETE_USER: &str = "DELETE FROM users WHERE id = ?";
pub const FIND_USER: &str = "SELECT id, username, email, bio, tags, created_at, updated_at FROM users WHERE id = ?";
pub const PUSH_TAGS: &str = "UPDATE users SET tags = tags + ? WHERE id = ?";
pub const PULL_TAGS: &str = "UPDATE users SET tags = tags - ? WHERE id = ?";

pub const INCREMENT_LIKES: &str = "UPDATE post_counters SET likes = likes + ? WHERE id = ?";
pub const DECREMENT_LIKES: &str = "UPDATE post_counters SET likes = likes - ? WHERE id = ?";

pub const FIND_POSTS: &str =
    "SELECT community_id, created_at, id, title, body, creator FROM posts WHERE community_id = ?";
pub const FIND_FIRST_POST: &str =
    "SELECT community_id, created_at, id, title, body, creator FROM posts WHERE community_id = ? LIMIT 1";
pub const FIND_RECENT_POSTS: &str = "SELECT community_id, created_at, id, title, body, creator FROM posts \
     WHERE community_id = ? AND created_at >= ?";
pub const DELETE_POSTS: &str = "DELETE FROM posts WHERE community_id = ?";

pub const FIND_MEMBER_BY_EMAIL: &str = "SELECT org_id, id, email, name, role FROM members WHERE email = ? LIMIT 1";
pub const FIND_MEMBERS_BY_ROLE: &str =
    "SELECT org_id, id, email, name, role FROM members WHERE org_id = ? AND role = ?";
pub const FIND_MEMBER_BY_NAME: &str =
    "SELECT name, org_id, id, email, role FROM members_by_name WHERE name = ? LIMIT 1";

#[derive(Debug, Clone, SerializeRow, DeserializeRow)]
pub struct NativeUser {
    pub id: Uuid,
    pub username: String,
    pub email: String,
    pub bio: String,
    pub tags: HashSet<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, SerializeValue, DeserializeValue)]
pub struct NativeProfile {
    pub first_name: String,
    pub last_name: String,
    pub username: String,
    pub email: String,
}

#[derive(Debug, Clone, SerializeRow, DeserializeRow)]
pub struct NativePost {
    pub community_id: Uuid,
    pub created_at: DateTime<Utc>,
    pub id: Uuid,
    pub title: String,
    pub body: String,
    pub creator: NativeProfile,
}

#[derive(Debug, Clone, DeserializeRow)]
pub struct NativeMember {
    pub org_id: Uuid,
    pub id: Uuid,
    pub email: String,
    pub name: String,
    pub role: String,
}

#[derive(Debug, Clone, DeserializeRow)]
pub struct NativeMemberByName {
    pub name: String,
    pub org_id: Uuid,
    pub id: Uuid,
    pub email: String,
    pub role: String,
}

/// Every statement of the native side, prepared once.
pub struct Statements {
    pub insert_user: PreparedStatement,
    pub insert_user_if_not_exists: PreparedStatement,
    pub update_user: PreparedStatement,
    pub update_username: PreparedStatement,
    pub delete_user: PreparedStatement,
    pub find_user: PreparedStatement,
    pub push_tags: PreparedStatement,
    pub pull_tags: PreparedStatement,
    pub increment_likes: PreparedStatement,
    pub decrement_likes: PreparedStatement,
    pub find_posts: PreparedStatement,
    pub find_posts_page: PreparedStatement,
    pub find_first_post: PreparedStatement,
    pub find_recent_posts: PreparedStatement,
    pub delete_posts: PreparedStatement,
    pub find_member_by_email: PreparedStatement,
    pub find_members_by_role: PreparedStatement,
    pub find_member_by_name: PreparedStatement,
}

impl Statements {
    pub async fn prepare(session: &Session, page_size: i32) -> Result<Self, PrepareError> {
        let mut find_posts_page = session.prepare(FIND_POSTS).await?;
        find_posts_page.set_page_size(page_size);

        Ok(Statements {
            insert_user: session.prepare(INSERT_USER).await?,
            insert_user_if_not_exists: session.prepare(INSERT_USER_IF_NOT_EXISTS).await?,
            update_user: session.prepare(UPDATE_USER).await?,
            update_username: session.prepare(UPDATE_USERNAME).await?,
            delete_user: session.prepare(DELETE_USER).await?,
            find_user: session.prepare(FIND_USER).await?,
            push_tags: session.prepare(PUSH_TAGS).await?,
            pull_tags: session.prepare(PULL_TAGS).await?,
            increment_likes: session.prepare(INCREMENT_LIKES).await?,
            decrement_likes: session.prepare(DECREMENT_LIKES).await?,
            find_posts: session.prepare(FIND_POSTS).await?,
            find_posts_page,
            find_first_post: session.prepare(FIND_FIRST_POST).await?,
            find_recent_posts: session.prepare(FIND_RECENT_POSTS).await?,
            delete_posts: session.prepare(DELETE_POSTS).await?,
            find_member_by_email: session.prepare(FIND_MEMBER_BY_EMAIL).await?,
            find_members_by_role: session.prepare(FIND_MEMBERS_BY_ROLE).await?,
            find_member_by_name: session.prepare(FIND_MEMBER_BY_NAME).await?,
        })
    }
}

/// A logged batch, the default of Charybdis' model batches, of `size` times the same prepared
/// statement. It is built for every call, as code that batches a varying number of rows does.
pub fn logged_batch(statement: &PreparedStatement, size: usize) -> Batch {
    let statements = (0..size)
        .map(|_| BatchStatement::PreparedStatement(statement.clone()))
        .collect();

    Batch::new_with_statements(BatchType::Logged, statements)
}
