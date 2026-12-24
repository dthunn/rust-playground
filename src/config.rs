use std::{env, fmt, net::SocketAddr};

use thiserror::Error;

/// Runtime configuration, read from environment variables.
#[derive(Debug, Clone)]
pub struct Config {
    pub host: [u8; 4],
    pub port: u16,
    pub request_timeout_secs: u64,
}

/// Postgres settings. Kept apart from `Config` because tests and the
/// in-memory store don't need a database at all.
#[derive(Clone)]
pub struct DatabaseConfig {
    /// May contain a password, so it is left out of `Debug` output.
    pub url: String,
    pub max_connections: u32,
    /// How long a request waits for a free pooled connection before failing.
    pub acquire_timeout_secs: u64,
    /// Apply pending migrations at startup. Turn off if a separate deploy
    /// step runs them.
    pub run_migrations: bool,
}

impl fmt::Debug for DatabaseConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DatabaseConfig")
            .field("url", &"<redacted>")
            .field("max_connections", &self.max_connections)
            .field("acquire_timeout_secs", &self.acquire_timeout_secs)
            .field("run_migrations", &self.run_migrations)
            .finish()
    }
}

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("environment variable {name} has an invalid value: {value:?}")]
    Invalid { name: &'static str, value: String },

    #[error("environment variable {0} must be set")]
    Missing(&'static str),
}

impl Default for Config {
    fn default() -> Self {
        Self {
            host: [0, 0, 0, 0],
            port: 3000,
            request_timeout_secs: 10,
        }
    }
}

impl Config {
    /// Reads `APP_PORT` and `APP_REQUEST_TIMEOUT_SECS`, falling back to defaults.
    pub fn from_env() -> Result<Self, ConfigError> {
        let defaults = Self::default();
        Ok(Self {
            host: defaults.host,
            port: parse_env("APP_PORT", defaults.port)?,
            request_timeout_secs: parse_env(
                "APP_REQUEST_TIMEOUT_SECS",
                defaults.request_timeout_secs,
            )?,
        })
    }

    pub fn addr(&self) -> SocketAddr {
        SocketAddr::from((self.host, self.port))
    }
}

impl DatabaseConfig {
    /// Reads `DATABASE_URL` (required), plus `DATABASE_MAX_CONNECTIONS`,
    /// `DATABASE_ACQUIRE_TIMEOUT_SECS` and `DATABASE_RUN_MIGRATIONS`.
    pub fn from_env() -> Result<Self, ConfigError> {
        let url = env::var("DATABASE_URL").map_err(|_| ConfigError::Missing("DATABASE_URL"))?;
        let max_connections = parse_env("DATABASE_MAX_CONNECTIONS", 10)?;
        if max_connections == 0 {
            return Err(ConfigError::Invalid {
                name: "DATABASE_MAX_CONNECTIONS",
                value: "0".into(),
            });
        }
        Ok(Self {
            url,
            max_connections,
            acquire_timeout_secs: parse_env("DATABASE_ACQUIRE_TIMEOUT_SECS", 5)?,
            run_migrations: parse_env("DATABASE_RUN_MIGRATIONS", true)?,
        })
    }
}

fn parse_env<T: std::str::FromStr>(name: &'static str, default: T) -> Result<T, ConfigError> {
    match env::var(name) {
        Ok(value) => value
            .parse()
            .map_err(|_| ConfigError::Invalid { name, value }),
        Err(_) => Ok(default),
    }
}
