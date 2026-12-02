//! The Charybdis side of the benchmark: the models, as an application would declare them.

use charybdis::callbacks::Callbacks;
use charybdis::errors::CharybdisError;
use charybdis::macros::{charybdis_model, charybdis_udt_model, charybdis_view_model};
use charybdis::types::{Counter, Set, Text, Timestamp, Uuid};
use chrono::Utc;
use scylla::client::caching_session::CachingSession;

#[charybdis_model(
    table_name = users,
    partition_keys = [id],
    clustering_keys = []
)]
#[derive(Debug, Default, Clone, PartialEq)]
pub struct User {
    pub id: Uuid,
    pub username: Text,
    pub email: Text,
    pub bio: Text,
    pub tags: Set<Text>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

partial_user!(UpdateUsernameUser, id, username);

/// `insert_cb` runs `before_insert`, which sets the timestamps.
impl Callbacks for User {
    type Extension = ();
    type Error = CharybdisError;

    async fn before_insert(&mut self, _session: &CachingSession, _extension: &()) -> Result<(), CharybdisError> {
        let now = Utc::now();
        self.created_at = now;
        self.updated_at = now;

        Ok(())
    }
}

#[charybdis_udt_model(type_name = profile)]
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Profile {
    pub first_name: Text,
    pub last_name: Text,
    pub username: Text,
    pub email: Text,
}

#[charybdis_model(
    table_name = posts,
    partition_keys = [community_id],
    clustering_keys = [created_at, id],
    table_options = "CLUSTERING ORDER BY (created_at DESC)"
)]
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Post {
    pub community_id: Uuid,
    pub created_at: Timestamp,
    pub id: Uuid,
    pub title: Text,
    pub body: Text,
    pub creator: Profile,
}

#[charybdis_model(
    table_name = post_counters,
    partition_keys = [id],
    clustering_keys = [],
    exclude_partial_model = true
)]
#[derive(Debug, Default, Clone, PartialEq)]
pub struct PostCounter {
    pub id: Uuid,
    pub likes: Counter,
}

#[charybdis_model(
    table_name = members,
    partition_keys = [org_id],
    clustering_keys = [id],
    global_secondary_indexes = [email],
    local_secondary_indexes = [role],
    exclude_partial_model = true
)]
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Member {
    pub org_id: Uuid,
    pub id: Uuid,
    pub email: Text,
    pub name: Text,
    pub role: Text,
}

#[charybdis_view_model(
    table_name = members_by_name,
    base_table = members,
    partition_keys = [name],
    clustering_keys = [org_id, id]
)]
#[derive(Debug, Default, Clone, PartialEq)]
pub struct MemberByName {
    pub name: Text,
    pub org_id: Uuid,
    pub id: Uuid,
    pub email: Text,
    pub role: Text,
}

/// The CQL of a custom query, built at compile time by the `find_post!` macro.
pub fn find_recent_posts_query() -> &'static str {
    find_post_query!("community_id = ? AND created_at >= ?")
}

/// Runs a custom query with the `find_post!` macro: the posts of a community from `since` on.
pub fn find_recent_posts<'a>(
    community_id: Uuid,
    since: Timestamp,
) -> charybdis::query::CharybdisQuery<'a, (Uuid, Timestamp), Post, charybdis::query::ModelStream> {
    find_post!("community_id = ? AND created_at >= ?", (community_id, since))
}
