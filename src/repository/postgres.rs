use async_trait::async_trait;
use chrono::{DateTime, Utc};
use diesel::{
    prelude::*,
    result::{DatabaseErrorKind, Error as DieselError},
};
use diesel_async::RunQueryDsl;
use uuid::Uuid;

use super::{RepoError, RepoResult, UserRepository};
use crate::{
    db::{DbPool, schema::users},
    domain::user::User,
};

/// `UserRepository` backed by Postgres through Diesel.
pub struct PgUserRepository {
    pool: DbPool,
}

impl PgUserRepository {
    pub fn new(pool: DbPool) -> Self {
        Self { pool }
    }

    async fn conn(
        &self,
    ) -> RepoResult<
        diesel_async::pooled_connection::bb8::PooledConnection<'_, diesel_async::AsyncPgConnection>,
    > {
        self.pool
            .get()
            .await
            .map_err(|e| RepoError::Unavailable(format!("could not get a connection: {e}")))
    }
}

/// The database row. Kept separate from the domain `User` so the domain type
/// doesn't depend on Diesel and the table can evolve on its own.
#[derive(Debug, Queryable, Selectable, Insertable)]
#[diesel(table_name = users, check_for_backend(diesel::pg::Pg))]
struct UserRow {
    id: Uuid,
    name: String,
    email: String,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

impl From<User> for UserRow {
    fn from(u: User) -> Self {
        Self {
            id: u.id,
            name: u.name,
            email: u.email,
            created_at: u.created_at,
            updated_at: u.updated_at,
        }
    }
}

impl From<UserRow> for User {
    fn from(r: UserRow) -> Self {
        Self {
            id: r.id,
            name: r.name,
            email: r.email,
            created_at: r.created_at,
            updated_at: r.updated_at,
        }
    }
}

/// The fields an update may touch. `id` and `created_at` are never rewritten.
#[derive(AsChangeset)]
#[diesel(table_name = users)]
struct UserChanges<'a> {
    name: &'a str,
    email: &'a str,
    updated_at: DateTime<Utc>,
}

fn map_err(err: DieselError) -> RepoError {
    match err {
        DieselError::NotFound => RepoError::NotFound,
        DieselError::DatabaseError(DatabaseErrorKind::UniqueViolation, info)
            if info.constraint_name() == Some("users_email_key") =>
        {
            RepoError::Conflict("email already in use".into())
        }
        other => RepoError::Unavailable(other.to_string()),
    }
}

#[async_trait]
impl UserRepository for PgUserRepository {
    async fn create(&self, user: User) -> RepoResult<User> {
        let mut conn = self.conn().await?;
        diesel::insert_into(users::table)
            .values(UserRow::from(user))
            .returning(UserRow::as_returning())
            .get_result(&mut conn)
            .await
            .map(User::from)
            .map_err(map_err)
    }

    async fn get(&self, id: Uuid) -> RepoResult<User> {
        let mut conn = self.conn().await?;
        users::table
            .find(id)
            .select(UserRow::as_select())
            .first(&mut conn)
            .await
            .map(User::from)
            .map_err(map_err)
    }

    async fn list(&self, limit: usize, offset: usize) -> RepoResult<(Vec<User>, usize)> {
        let to_i64 = |n: usize| {
            i64::try_from(n)
                .map_err(|_| RepoError::Unavailable("pagination value too large".into()))
        };
        let (limit, offset) = (to_i64(limit)?, to_i64(offset)?);

        let mut conn = self.conn().await?;
        let rows = users::table
            .select(UserRow::as_select())
            .order((users::created_at.asc(), users::id.asc()))
            .limit(limit)
            .offset(offset)
            .load(&mut conn)
            .await
            .map_err(map_err)?;
        let total: i64 = users::table
            .count()
            .get_result(&mut conn)
            .await
            .map_err(map_err)?;

        let total = usize::try_from(total).unwrap_or(usize::MAX);
        Ok((rows.into_iter().map(User::from).collect(), total))
    }

    async fn update(&self, user: User) -> RepoResult<User> {
        let mut conn = self.conn().await?;
        diesel::update(users::table.find(user.id))
            .set(UserChanges {
                name: &user.name,
                email: &user.email,
                updated_at: user.updated_at,
            })
            .returning(UserRow::as_returning())
            .get_result(&mut conn)
            .await
            .map(User::from)
            .map_err(map_err)
    }

    async fn delete(&self, id: Uuid) -> RepoResult<()> {
        let mut conn = self.conn().await?;
        let deleted = diesel::delete(users::table.find(id))
            .execute(&mut conn)
            .await
            .map_err(map_err)?;
        if deleted == 0 {
            Err(RepoError::NotFound)
        } else {
            Ok(())
        }
    }
}
