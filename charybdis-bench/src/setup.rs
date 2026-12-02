//! Creates the schema and the rows the scenarios work on.

use std::collections::HashSet;
use std::error::Error;
use std::time::Duration;

use charybdis::batch::ModelBatch;
use charybdis::operations::Insert;
use charybdis::types::{Counter, Timestamp, Uuid};
use chrono::{DateTime, TimeDelta, Utc};
use scylla::client::caching_session::CachingSession;
use scylla::client::session_builder::SessionBuilder;

use crate::models::{Member, MemberByName, Post, PostCounter, Profile, UpdateUsernameUser, User};
use crate::native::{NativeUser, Statements};

pub type BenchError = Box<dyn Error>;

pub const KEYSPACE: &str = "charybdis_bench";
/// Rows in the partition that the stream reads.
pub const POSTS_PER_COMMUNITY: usize = 1000;
/// Rows that the custom query reads: the newest posts of that partition.
pub const RECENT_POSTS: usize = 100;
pub const PAGE_SIZE: usize = 100;
pub const BATCH_SIZE: usize = 100;
pub const MEMBERS: usize = 100;
/// Rows that the local secondary index query reads.
pub const MEMBERS_PER_ROLE: usize = 10;

const CACHE_SIZE: usize = 1000;
const INDEX_ATTEMPTS: u32 = 600;
const INDEX_INTERVAL: Duration = Duration::from_millis(100);

const BIO: &str = "Rust developer working on distributed systems. Likes wide column stores, \
     zero-copy deserialization, and long walks through the source code of database drivers.";
const BODY: &str = "Charybdis generates the CQL of every operation at compile time and executes it as a \
     prepared statement, so an application gets the API of an ORM while the database does exactly the \
     work it would do for hand-written queries. This post is part of a partition that is read as a stream, \
     a page at a time, and with a custom query.";

const SCHEMA: [&str; 8] = [
    "CREATE TYPE profile (first_name text, last_name text, username text, email text)",
    "CREATE TABLE users (
        id uuid PRIMARY KEY,
        username text,
        email text,
        bio text,
        tags set<text>,
        created_at timestamp,
        updated_at timestamp
    )",
    "CREATE TABLE posts (
        community_id uuid,
        created_at timestamp,
        id uuid,
        title text,
        body text,
        creator profile,
        PRIMARY KEY (community_id, created_at, id)
    ) WITH CLUSTERING ORDER BY (created_at DESC, id ASC)",
    "CREATE TABLE post_counters (id uuid PRIMARY KEY, likes counter)",
    "CREATE TABLE members (
        org_id uuid,
        id uuid,
        email text,
        name text,
        role text,
        PRIMARY KEY (org_id, id)
    )",
    "CREATE INDEX members_email_idx ON members (email)",
    "CREATE INDEX members_role_idx ON members ((org_id), role)",
    "CREATE MATERIALIZED VIEW members_by_name AS
        SELECT name, org_id, id, email, role FROM members
        WHERE name IS NOT NULL AND org_id IS NOT NULL AND id IS NOT NULL
        PRIMARY KEY (name, org_id, id)",
];

/// The rows that the scenarios read and write. Both sides get the same values.
pub struct Data {
    pub user: User,
    pub native_user: NativeUser,
    pub username_update: UpdateUsernameUser,
    pub deleted_user: User,
    pub tags_user: User,
    pub tags: HashSet<String>,
    pub counter: PostCounter,
    pub community_id: Uuid,
    pub deleted_community_id: Uuid,
    pub recent_since: Timestamp,
    pub org_id: Uuid,
    pub member_email: String,
    pub member_role: String,
    pub member_name: String,
    pub batch_users: Vec<User>,
    pub native_batch_users: Vec<NativeUser>,
    pub batch_user_keys: Vec<(Uuid,)>,
}

pub struct Ctx {
    /// Charybdis executes on a `CachingSession`. The native side uses the driver's `Session` inside it,
    /// so both sides share the same connections.
    pub session: CachingSession,
    pub statements: Statements,
    pub data: Data,
    pub scylla_version: String,
}

impl Ctx {
    pub async fn setup(node: &str) -> Result<Ctx, BenchError> {
        let session = CachingSession::from(SessionBuilder::new().known_node(node).build().await?, CACHE_SIZE);

        create_schema(&session).await?;

        let data = seed(&session).await?;
        let statements = Statements::prepare(session.get_session(), PAGE_SIZE as i32).await?;
        let scylla_version = scylla_version(&session).await;

        Ok(Ctx {
            session,
            statements,
            data,
            scylla_version,
        })
    }

    pub async fn teardown(&self) -> Result<(), BenchError> {
        self.session
            .get_session()
            .query_unpaged(format!("DROP KEYSPACE IF EXISTS {KEYSPACE}"), ())
            .await?;

        Ok(())
    }
}

async fn create_schema(session: &CachingSession) -> Result<(), BenchError> {
    let driver = session.get_session();

    driver
        .query_unpaged(format!("DROP KEYSPACE IF EXISTS {KEYSPACE}"), ())
        .await?;
    // Counters, lightweight transactions, secondary indexes and materialized views all work on vnodes.
    driver
        .query_unpaged(
            format!(
                "CREATE KEYSPACE {KEYSPACE} WITH replication = \
                 {{'class': 'NetworkTopologyStrategy', 'replication_factor': 1}} AND tablets = {{'enabled': false}}"
            ),
            (),
        )
        .await?;
    driver.use_keyspace(KEYSPACE, false).await?;

    for statement in SCHEMA {
        driver.query_unpaged(statement, ()).await?;
    }

    Ok(())
}

async fn seed(session: &CachingSession) -> Result<Data, BenchError> {
    // Whole seconds, since the database keeps milliseconds: the custom query compares timestamps.
    let now = DateTime::from_timestamp(Utc::now().timestamp(), 0).ok_or("the current time is out of range")?;

    let user = sample_user(Uuid::new_v4(), now);
    let tags_user = sample_user(Uuid::new_v4(), now);
    user.insert().execute(session).await?;
    tags_user.insert().execute(session).await?;

    let community_id = Uuid::new_v4();
    let posts = (0..POSTS_PER_COMMUNITY)
        .map(|i| sample_post(community_id, now - TimeDelta::seconds(i as i64), i))
        .collect::<Vec<Post>>();
    Post::batch().chunked_insert(session, &posts, BATCH_SIZE).await?;
    // the partition is sorted from the newest post, which is the first one
    let recent_since = posts[RECENT_POSTS - 1].created_at;

    let org_id = Uuid::new_v4();
    let roles = MEMBERS / MEMBERS_PER_ROLE;
    let members = (0..MEMBERS)
        .map(|i| Member {
            org_id,
            id: Uuid::new_v4(),
            email: format!("member{i}@example.com"),
            name: format!("Member {i}"),
            role: format!("role-{}", i % roles),
        })
        .collect::<Vec<Member>>();
    Member::batch().chunked_insert(session, &members, BATCH_SIZE).await?;

    let member = &members[MEMBERS / 2];
    wait_for_indexes(session, member).await?;

    let batch_users = (0..BATCH_SIZE)
        .map(|_| sample_user(Uuid::new_v4(), now))
        .collect::<Vec<User>>();

    Ok(Data {
        native_user: NativeUser::from(&user),
        username_update: UpdateUsernameUser {
            id: user.id,
            username: "charybdis-renamed".to_string(),
        },
        deleted_user: sample_user(Uuid::new_v4(), now),
        tags: HashSet::from(["benchmark".to_string()]),
        tags_user,
        counter: PostCounter {
            id: Uuid::new_v4(),
            likes: Counter(0),
        },
        community_id,
        deleted_community_id: Uuid::new_v4(),
        recent_since,
        org_id,
        member_email: member.email.clone(),
        member_role: member.role.clone(),
        member_name: member.name.clone(),
        native_batch_users: batch_users.iter().map(NativeUser::from).collect(),
        batch_user_keys: batch_users.iter().map(|user| (user.id,)).collect(),
        batch_users,
        user,
    })
}

/// Secondary indexes and materialized views are built asynchronously.
async fn wait_for_indexes(session: &CachingSession, member: &Member) -> Result<(), BenchError> {
    for _ in 0..INDEX_ATTEMPTS {
        let by_email = Member::maybe_find_first_by_email(member.email.clone())
            .execute(session)
            .await?;
        let by_role = Member::find_by_org_id_and_role(member.org_id, member.role.clone())
            .execute(session)
            .await?
            .try_collect()
            .await?;
        let by_name = MemberByName::maybe_find_first_by_name(member.name.clone())
            .execute(session)
            .await?;

        if by_email.is_some() && by_role.len() == MEMBERS_PER_ROLE && by_name.is_some() {
            return Ok(());
        }

        tokio::time::sleep(INDEX_INTERVAL).await;
    }

    Err("the secondary indexes and the materialized view were not built in time".into())
}

/// ScyllaDB reports its own version in `system.versions`; `release_version` of `system.local` is the
/// version of Cassandra it is compatible with.
async fn scylla_version(session: &CachingSession) -> String {
    let result = session
        .get_session()
        .query_unpaged("SELECT version FROM system.versions WHERE key = 'local'", ())
        .await;

    if let Ok(result) = result
        && let Ok(rows) = result.into_rows_result()
        && let Ok(Some((version,))) = rows.maybe_first_row::<(String,)>()
    {
        return version;
    }

    "unknown".to_string()
}

fn sample_user(id: Uuid, at: Timestamp) -> User {
    User {
        id,
        username: "charybdis".to_string(),
        email: "charybdis@example.com".to_string(),
        bio: BIO.to_string(),
        tags: HashSet::from(["rust".to_string(), "scylla".to_string(), "orm".to_string()]),
        created_at: at,
        updated_at: at,
    }
}

fn sample_post(community_id: Uuid, created_at: Timestamp, number: usize) -> Post {
    Post {
        community_id,
        created_at,
        id: Uuid::new_v4(),
        title: format!("Post number {number}"),
        body: BODY.to_string(),
        creator: Profile {
            first_name: "Homer".to_string(),
            last_name: "Simpson".to_string(),
            username: "homer".to_string(),
            email: "homer@example.com".to_string(),
        },
    }
}

impl From<&User> for NativeUser {
    fn from(user: &User) -> Self {
        NativeUser {
            id: user.id,
            username: user.username.clone(),
            email: user.email.clone(),
            bio: user.bio.clone(),
            tags: user.tags.clone(),
            created_at: user.created_at,
            updated_at: user.updated_at,
        }
    }
}
