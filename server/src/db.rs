//! The database pool. Every query of a request runs in a transaction opened by `begin`, which
//! tells Postgres who is asking: the row level security policies of db/020_security.sql read it.

use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::{PgPool, Postgres, Transaction};

use crate::config::Config;
use crate::context::Context;
use crate::error::{ApiError, Error};

pub type Tx = Transaction<'static, Postgres>;

#[derive(Clone)]
pub struct Db {
    pool: PgPool,
}

impl Db {
    /// Connects on first use, so the server starts (and /api/health answers) without the database.
    pub fn connect(config: &Config) -> Result<Self, Error> {
        let options: PgConnectOptions = config
            .database_url
            .parse()
            .map_err(|_| Error::Config("DATABASE_URL is not a Postgres address".into()))?;
        let pool = PgPoolOptions::new()
            .max_connections(config.database_connections)
            .acquire_timeout(std::time::Duration::from_secs(5))
            .idle_timeout(std::time::Duration::from_secs(300))
            .connect_lazy_with(options.application_name("kmerhosting-forum"));
        Ok(Self { pool })
    }

    /// A transaction as this visitor. Commit it after a write; dropping it rolls back.
    pub async fn begin(&self, context: &Context) -> Result<Tx, ApiError> {
        self.begin_as(
            context.member_id(),
            context.session.as_ref().is_some_and(|s| s.aal2),
        )
        .await
    }

    /// A transaction as a member, or as an anonymous visitor (`None`).
    pub async fn begin_as(&self, member_id: Option<i64>, aal2: bool) -> Result<Tx, ApiError> {
        let mut tx = self.pool.begin().await?;
        sqlx::query(
            "select set_config('forum.member_id', $1, true), set_config('forum.aal2', $2, true)",
        )
        .bind(member_id.map(|id| id.to_string()).unwrap_or_default())
        .bind(if aal2 { "1" } else { "" })
        .execute(&mut *tx)
        .await?;
        Ok(tx)
    }

    /// For the server's own work: sign-in, limits, background jobs. Calls only the
    /// `forum.server_*` functions; row level security sees an anonymous visitor.
    pub async fn begin_server(&self) -> Result<Tx, ApiError> {
        self.begin_as(None, false).await
    }

    pub fn pool(&self) -> &PgPool {
        &self.pool
    }
}
