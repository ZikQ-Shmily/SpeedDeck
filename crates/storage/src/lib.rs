pub mod auth;

use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use speeddeck_core::{
    AppSettings, LatencyProbeMethod, LatencyResult, Node, SpeedSample, SpeedTestResult, TestMode,
};
use std::collections::HashSet;
use std::path::Path;
use std::sync::{Arc, Mutex};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("数据库错误: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("序列化错误: {0}")]
    Json(#[from] serde_json::Error),
    #[error("IO 错误: {0}")]
    Io(#[from] std::io::Error),
    #[error("认证错误: {0}")]
    Auth(String),
}

pub type Result<T> = std::result::Result<T, StorageError>;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HistoryQuery {
    pub node_id: Option<String>,
    pub keyword: Option<String>,
    pub from: Option<DateTime<Utc>>,
    pub to: Option<DateTime<Utc>>,
    pub limit: Option<usize>,
    pub offset: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserRecord {
    pub id: i64,
    pub username: String,
    pub password_hash: String,
    pub role: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionRecord {
    pub token_hash: String,
    pub user_id: i64,
    pub username: String,
    pub role: String,
    pub csrf_token: String,
    pub expires_at: DateTime<Utc>,
}

#[derive(Clone)]
pub struct Storage {
    conn: Arc<Mutex<Connection>>,
}

impl Storage {
    pub fn open(db_path: impl AsRef<Path>) -> Result<Self> {
        if let Some(parent) = db_path.as_ref().parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(db_path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.pragma_update(None, "busy_timeout", 5000)?;
        let storage = Self {
            conn: Arc::new(Mutex::new(conn)),
        };
        storage.init_schema()?;
        Ok(storage)
    }

    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        let storage = Self {
            conn: Arc::new(Mutex::new(conn)),
        };
        storage.init_schema()?;
        Ok(storage)
    }

    fn init_schema(&self) -> Result<()> {
        let conn = self.conn.lock().expect("sqlite mutex poisoned");
        conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS test_history (
                id TEXT PRIMARY KEY,
                created_at TEXT NOT NULL,
                node_id TEXT NOT NULL,
                node_name TEXT NOT NULL,
                province TEXT NOT NULL,
                city TEXT NOT NULL,
                isp TEXT NOT NULL,
                node_ip TEXT NOT NULL,
                node_port INTEGER NOT NULL,
                mode TEXT NOT NULL,
                download_avg_mbps REAL NOT NULL,
                download_peak_mbps REAL NOT NULL,
                upload_avg_mbps REAL NOT NULL,
                upload_peak_mbps REAL NOT NULL,
                latency_avg_ms REAL,
                latency_min_ms REAL,
                latency_max_ms REAL,
                jitter_ms REAL,
                latency_sent INTEGER NOT NULL DEFAULT 0,
                latency_succeeded INTEGER NOT NULL DEFAULT 0,
                latency_failed INTEGER NOT NULL DEFAULT 0,
                tcp_fail_rate_pct REAL NOT NULL DEFAULT 0.0,
                icmp_loss_pct REAL,
                probe_method TEXT NOT NULL DEFAULT 'tcp_connect',
                duration_secs REAL NOT NULL,
                bytes_downloaded INTEGER NOT NULL,
                bytes_uploaded INTEGER NOT NULL,
                total_bytes INTEGER NOT NULL,
                samples_json TEXT NOT NULL,
                executor_label TEXT NOT NULL,
                status TEXT NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_history_created_at ON test_history(created_at DESC);
            CREATE INDEX IF NOT EXISTS idx_history_node_id ON test_history(node_id);

            CREATE TABLE IF NOT EXISTS favorites (
                node_id TEXT PRIMARY KEY,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS settings (
                key TEXT PRIMARY KEY,
                value_json TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS users (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                username TEXT NOT NULL UNIQUE,
                password_hash TEXT NOT NULL,
                role TEXT NOT NULL DEFAULT 'admin',
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS sessions (
                token_hash TEXT PRIMARY KEY,
                user_id INTEGER NOT NULL,
                csrf_token TEXT NOT NULL,
                expires_at TEXT NOT NULL,
                created_at TEXT NOT NULL,
                FOREIGN KEY(user_id) REFERENCES users(id) ON DELETE CASCADE
            );

            CREATE INDEX IF NOT EXISTS idx_sessions_expires ON sessions(expires_at);
            "#,
        )?;
        Ok(())
    }

    pub fn insert_history(&self, item: &SpeedTestResult) -> Result<()> {
        let conn = self.conn.lock().expect("sqlite mutex poisoned");
        let mode_str = serde_json::to_string(&item.mode)?
            .trim_matches('"')
            .to_string();
        let probe_str = serde_json::to_string(&item.latency.probe_method)?
            .trim_matches('"')
            .to_string();
        let samples_json = serde_json::to_string(&item.samples)?;

        conn.execute(
            r#"
            INSERT OR REPLACE INTO test_history (
                id, created_at, node_id, node_name, province, city, isp, node_ip, node_port,
                mode, download_avg_mbps, download_peak_mbps, upload_avg_mbps, upload_peak_mbps,
                latency_avg_ms, latency_min_ms, latency_max_ms, jitter_ms,
                latency_sent, latency_succeeded, latency_failed, tcp_fail_rate_pct, icmp_loss_pct, probe_method,
                duration_secs, bytes_downloaded, bytes_uploaded, total_bytes,
                samples_json, executor_label, status
            ) VALUES (
                ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9,
                ?10, ?11, ?12, ?13, ?14,
                ?15, ?16, ?17, ?18,
                ?19, ?20, ?21, ?22, ?23, ?24,
                ?25, ?26, ?27, ?28,
                ?29, ?30, ?31
            )
            "#,
            params![
                item.id,
                item.created_at.to_rfc3339(),
                item.node.id,
                item.node.name,
                item.node.province,
                item.node.city,
                item.node.isp,
                item.node.ip,
                item.node.port as i64,
                mode_str,
                item.download_avg_mbps,
                item.download_peak_mbps,
                item.upload_avg_mbps,
                item.upload_peak_mbps,
                item.latency.avg_ms,
                item.latency.min_ms,
                item.latency.max_ms,
                item.latency.jitter_ms,
                item.latency.sent as i64,
                item.latency.succeeded as i64,
                item.latency.failed as i64,
                item.latency.tcp_fail_rate_pct,
                item.latency.icmp_loss_pct,
                probe_str,
                item.duration_secs,
                item.bytes_downloaded as i64,
                item.bytes_uploaded as i64,
                item.total_bytes as i64,
                samples_json,
                item.executor_label,
                item.status,
            ],
        )?;
        Ok(())
    }

    pub fn list_history(&self, query: &HistoryQuery) -> Result<Vec<SpeedTestResult>> {
        let conn = self.conn.lock().expect("sqlite mutex poisoned");
        let mut sql = String::from(
            r#"
            SELECT
                id, created_at, node_id, node_name, province, city, isp, node_ip, node_port,
                mode, download_avg_mbps, download_peak_mbps, upload_avg_mbps, upload_peak_mbps,
                latency_avg_ms, latency_min_ms, latency_max_ms, jitter_ms,
                latency_sent, latency_succeeded, latency_failed, tcp_fail_rate_pct, icmp_loss_pct, probe_method,
                duration_secs, bytes_downloaded, bytes_uploaded, total_bytes,
                samples_json, executor_label, status
            FROM test_history
            WHERE 1=1
            "#,
        );
        let mut bind_values: Vec<rusqlite::types::Value> = Vec::new();

        if let Some(ref nid) = query.node_id {
            if !nid.trim().is_empty() {
                sql.push_str(" AND node_id = ?");
                bind_values.push(rusqlite::types::Value::Text(nid.trim().to_string()));
            }
        }
        if let Some(ref kw) = query.keyword {
            let trimmed = kw.trim();
            if !trimmed.is_empty() {
                let pattern = format!("%{trimmed}%");
                sql.push_str(
                    " AND (node_name LIKE ? OR province LIKE ? OR city LIKE ? OR isp LIKE ?)",
                );
                bind_values.push(rusqlite::types::Value::Text(pattern.clone()));
                bind_values.push(rusqlite::types::Value::Text(pattern.clone()));
                bind_values.push(rusqlite::types::Value::Text(pattern.clone()));
                bind_values.push(rusqlite::types::Value::Text(pattern));
            }
        }
        if let Some(from) = query.from {
            sql.push_str(" AND created_at >= ?");
            bind_values.push(rusqlite::types::Value::Text(from.to_rfc3339()));
        }
        if let Some(to) = query.to {
            sql.push_str(" AND created_at <= ?");
            bind_values.push(rusqlite::types::Value::Text(to.to_rfc3339()));
        }

        sql.push_str(" ORDER BY created_at DESC");
        let limit = query.limit.unwrap_or(200).clamp(1, 2000) as i64;
        let offset = query.offset.unwrap_or(0) as i64;
        sql.push_str(" LIMIT ? OFFSET ?");
        bind_values.push(rusqlite::types::Value::Integer(limit));
        bind_values.push(rusqlite::types::Value::Integer(offset));

        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(
            rusqlite::params_from_iter(bind_values),
            Self::map_history_row,
        )?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn get_history(&self, id: &str) -> Result<Option<SpeedTestResult>> {
        let conn = self.conn.lock().expect("sqlite mutex poisoned");
        let mut stmt = conn.prepare(
            r#"
            SELECT
                id, created_at, node_id, node_name, province, city, isp, node_ip, node_port,
                mode, download_avg_mbps, download_peak_mbps, upload_avg_mbps, upload_peak_mbps,
                latency_avg_ms, latency_min_ms, latency_max_ms, jitter_ms,
                latency_sent, latency_succeeded, latency_failed, tcp_fail_rate_pct, icmp_loss_pct, probe_method,
                duration_secs, bytes_downloaded, bytes_uploaded, total_bytes,
                samples_json, executor_label, status
            FROM test_history WHERE id = ?1
            "#,
        )?;
        Ok(stmt
            .query_row(params![id], Self::map_history_row)
            .optional()?)
    }

    pub fn delete_history(&self, id: &str) -> Result<bool> {
        let conn = self.conn.lock().expect("sqlite mutex poisoned");
        let changed = conn.execute("DELETE FROM test_history WHERE id = ?1", params![id])?;
        Ok(changed > 0)
    }

    pub fn clear_history(&self) -> Result<usize> {
        let conn = self.conn.lock().expect("sqlite mutex poisoned");
        let changed = conn.execute("DELETE FROM test_history", [])?;
        Ok(changed)
    }

    pub fn export_history_csv(&self, query: &HistoryQuery, hide_ip: bool) -> Result<String> {
        let items = self.list_history(query)?;
        let mut out = String::from(
            "id,created_at,node_name,province,city,isp,node_endpoint,mode,download_avg_mbps,download_peak_mbps,upload_avg_mbps,upload_peak_mbps,latency_avg_ms,latency_min_ms,latency_max_ms,jitter_ms,tcp_fail_rate_pct,duration_secs,total_bytes,executor\n",
        );
        for r in items {
            let endpoint = if hide_ip {
                "[hidden]".to_string()
            } else {
                r.node.addr_string()
            };
            let mode = serde_json::to_string(&r.mode)?
                .trim_matches('"')
                .to_string();
            let row = format!(
                "{},{},{},{},{},{},{},{},{:.2},{:.2},{:.2},{:.2},{},{},{},{},{:.2},{:.2},{},{}\n",
                csv_escape(&r.id),
                csv_escape(&r.created_at.to_rfc3339()),
                csv_escape(&r.node.name),
                csv_escape(&r.node.province),
                csv_escape(&r.node.city),
                csv_escape(&r.node.isp),
                csv_escape(&endpoint),
                csv_escape(&mode),
                r.download_avg_mbps,
                r.download_peak_mbps,
                r.upload_avg_mbps,
                r.upload_peak_mbps,
                r.latency
                    .avg_ms
                    .map(|v| format!("{v:.2}"))
                    .unwrap_or_default(),
                r.latency
                    .min_ms
                    .map(|v| format!("{v:.2}"))
                    .unwrap_or_default(),
                r.latency
                    .max_ms
                    .map(|v| format!("{v:.2}"))
                    .unwrap_or_default(),
                r.latency
                    .jitter_ms
                    .map(|v| format!("{v:.2}"))
                    .unwrap_or_default(),
                r.latency.tcp_fail_rate_pct,
                r.duration_secs,
                r.total_bytes,
                csv_escape(&r.executor_label),
            );
            out.push_str(&row);
        }
        Ok(out)
    }

    fn map_history_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<SpeedTestResult> {
        let created_str: String = row.get(1)?;
        let created_at = DateTime::parse_from_rfc3339(&created_str)
            .map(|dt| dt.with_timezone(&Utc))
            .unwrap_or_else(|_| Utc::now());

        let mode_str: String = row.get(9)?;
        let mode: TestMode = serde_json::from_str(&format!("\"{mode_str}\"")).unwrap_or_default();

        let probe_str: String = row.get(23)?;
        let probe_method: LatencyProbeMethod = serde_json::from_str(&format!("\"{probe_str}\""))
            .unwrap_or(LatencyProbeMethod::TcpConnect);

        let samples_json: String = row.get(28)?;
        let samples: Vec<SpeedSample> = serde_json::from_str(&samples_json).unwrap_or_default();

        Ok(SpeedTestResult {
            id: row.get(0)?,
            created_at,
            node: Node {
                id: row.get(2)?,
                name: row.get(3)?,
                province: row.get(4)?,
                city: row.get(5)?,
                isp: row.get(6)?,
                ip: row.get(7)?,
                port: row.get::<_, i64>(8)? as u16,
            },
            mode,
            download_avg_mbps: row.get(10)?,
            download_peak_mbps: row.get(11)?,
            upload_avg_mbps: row.get(12)?,
            upload_peak_mbps: row.get(13)?,
            latency: LatencyResult {
                avg_ms: row.get(14)?,
                min_ms: row.get(15)?,
                max_ms: row.get(16)?,
                jitter_ms: row.get(17)?,
                sent: row.get::<_, i64>(18)? as u32,
                succeeded: row.get::<_, i64>(19)? as u32,
                failed: row.get::<_, i64>(20)? as u32,
                tcp_fail_rate_pct: row.get(21)?,
                icmp_loss_pct: row.get(22)?,
                probe_method,
                samples_ms: Vec::new(),
            },
            duration_secs: row.get(24)?,
            bytes_downloaded: row.get::<_, i64>(25)? as u64,
            bytes_uploaded: row.get::<_, i64>(26)? as u64,
            total_bytes: row.get::<_, i64>(27)? as u64,
            samples,
            executor_label: row.get(29)?,
            status: row.get(30)?,
        })
    }

    // ---- Favorites ----

    pub fn list_favorites(&self) -> Result<HashSet<String>> {
        let conn = self.conn.lock().expect("sqlite mutex poisoned");
        let mut stmt = conn.prepare("SELECT node_id FROM favorites")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        let mut out = HashSet::new();
        for row in rows {
            out.insert(row?);
        }
        Ok(out)
    }

    pub fn toggle_favorite(&self, node_id: &str) -> Result<bool> {
        let conn = self.conn.lock().expect("sqlite mutex poisoned");
        let exists: Option<String> = conn
            .query_row(
                "SELECT node_id FROM favorites WHERE node_id = ?1",
                params![node_id],
                |r| r.get(0),
            )
            .optional()?;
        if exists.is_some() {
            conn.execute("DELETE FROM favorites WHERE node_id = ?1", params![node_id])?;
            Ok(false)
        } else {
            conn.execute(
                "INSERT INTO favorites (node_id, created_at) VALUES (?1, ?2)",
                params![node_id, Utc::now().to_rfc3339()],
            )?;
            Ok(true)
        }
    }

    // ---- Settings ----

    pub fn load_settings(&self) -> Result<AppSettings> {
        let conn = self.conn.lock().expect("sqlite mutex poisoned");
        let raw: Option<String> = conn
            .query_row(
                "SELECT value_json FROM settings WHERE key = 'app_settings'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        match raw {
            Some(json) => {
                let mut parsed: AppSettings = serde_json::from_str(&json).unwrap_or_default();
                parsed.test_config = parsed.test_config.clamped();
                Ok(parsed)
            }
            None => {
                let default_settings = AppSettings::default();
                drop(conn);
                let _ = self.save_settings(&default_settings);
                Ok(default_settings)
            }
        }
    }

    pub fn save_settings(&self, settings: &AppSettings) -> Result<()> {
        let conn = self.conn.lock().expect("sqlite mutex poisoned");
        let json = serde_json::to_string(settings)?;
        conn.execute(
            r#"
            INSERT INTO settings (key, value_json, updated_at)
            VALUES ('app_settings', ?1, ?2)
            ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json, updated_at = excluded.updated_at
            "#,
            params![json, Utc::now().to_rfc3339()],
        )?;
        Ok(())
    }

    // ---- Web Users & Sessions ----

    pub fn has_any_user(&self) -> Result<bool> {
        let conn = self.conn.lock().expect("sqlite mutex poisoned");
        let count: i64 = conn.query_row("SELECT COUNT(*) FROM users", [], |r| r.get(0))?;
        Ok(count > 0)
    }

    pub fn create_admin_user(&self, username: &str, password: &str) -> Result<UserRecord> {
        let uname = username.trim();
        if uname.len() < 3 || uname.len() > 32 {
            return Err(StorageError::Auth("用户名长度需在 3-32 个字符之间".into()));
        }
        if !uname
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.')
        {
            return Err(StorageError::Auth(
                "用户名仅支持字母、数字、下划线、连字符或点号".into(),
            ));
        }
        auth::validate_password_strength(password).map_err(StorageError::Auth)?;
        let password_hash = auth::hash_password(password).map_err(StorageError::Auth)?;
        let now = Utc::now();

        let conn = self.conn.lock().expect("sqlite mutex poisoned");
        conn.execute(
            "INSERT INTO users (username, password_hash, role, created_at, updated_at) VALUES (?1, ?2, 'admin', ?3, ?3)",
            params![uname, password_hash, now.to_rfc3339()],
        )?;
        let id = conn.last_insert_rowid();
        Ok(UserRecord {
            id,
            username: uname.to_string(),
            password_hash,
            role: "admin".to_string(),
            created_at: now,
        })
    }

    pub fn find_user_by_username(&self, username: &str) -> Result<Option<UserRecord>> {
        let conn = self.conn.lock().expect("sqlite mutex poisoned");
        let rec = conn
            .query_row(
                "SELECT id, username, password_hash, role, created_at FROM users WHERE username = ?1",
                params![username.trim()],
                |r| {
                    let created_str: String = r.get(4)?;
                    let created_at = DateTime::parse_from_rfc3339(&created_str)
                        .map(|dt| dt.with_timezone(&Utc))
                        .unwrap_or_else(|_| Utc::now());
                    Ok(UserRecord {
                        id: r.get(0)?,
                        username: r.get(1)?,
                        password_hash: r.get(2)?,
                        role: r.get(3)?,
                        created_at,
                    })
                },
            )
            .optional()?;
        Ok(rec)
    }

    pub fn update_user_password(&self, user_id: i64, new_password: &str) -> Result<()> {
        auth::validate_password_strength(new_password).map_err(StorageError::Auth)?;
        let hash = auth::hash_password(new_password).map_err(StorageError::Auth)?;
        let conn = self.conn.lock().expect("sqlite mutex poisoned");
        conn.execute(
            "UPDATE users SET password_hash = ?1, updated_at = ?2 WHERE id = ?3",
            params![hash, Utc::now().to_rfc3339(), user_id],
        )?;
        conn.execute("DELETE FROM sessions WHERE user_id = ?1", params![user_id])?;
        Ok(())
    }

    pub fn create_session(&self, user_id: i64, ttl_hours: u64) -> Result<(String, SessionRecord)> {
        let raw_token = auth::generate_secure_token();
        let token_hash = auth::sha256_token(&raw_token);
        let csrf_token = auth::generate_secure_token();
        let now = Utc::now();
        let expires_at = now + chrono::Duration::hours(ttl_hours.clamp(1, 720) as i64);

        let conn = self.conn.lock().expect("sqlite mutex poisoned");
        conn.execute(
            "INSERT INTO sessions (token_hash, user_id, csrf_token, expires_at, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                token_hash,
                user_id,
                csrf_token,
                expires_at.to_rfc3339(),
                now.to_rfc3339()
            ],
        )?;
        let (username, role): (String, String) = conn.query_row(
            "SELECT username, role FROM users WHERE id = ?1",
            params![user_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;

        Ok((
            raw_token,
            SessionRecord {
                token_hash,
                user_id,
                username,
                role,
                csrf_token,
                expires_at,
            },
        ))
    }

    pub fn validate_session(&self, raw_token: &str) -> Result<Option<SessionRecord>> {
        let token_hash = auth::sha256_token(raw_token);
        let conn = self.conn.lock().expect("sqlite mutex poisoned");
        let rec = conn
            .query_row(
                r#"
                SELECT s.token_hash, s.user_id, u.username, u.role, s.csrf_token, s.expires_at
                FROM sessions s
                JOIN users u ON u.id = s.user_id
                WHERE s.token_hash = ?1
                "#,
                params![token_hash],
                |r| {
                    let exp_str: String = r.get(5)?;
                    let expires_at = DateTime::parse_from_rfc3339(&exp_str)
                        .map(|dt| dt.with_timezone(&Utc))
                        .unwrap_or_else(|_| Utc::now());
                    Ok(SessionRecord {
                        token_hash: r.get(0)?,
                        user_id: r.get(1)?,
                        username: r.get(2)?,
                        role: r.get(3)?,
                        csrf_token: r.get(4)?,
                        expires_at,
                    })
                },
            )
            .optional()?;

        match rec {
            Some(sess) if sess.expires_at > Utc::now() => Ok(Some(sess)),
            Some(sess) => {
                let _ = conn.execute(
                    "DELETE FROM sessions WHERE token_hash = ?1",
                    params![sess.token_hash],
                );
                Ok(None)
            }
            None => Ok(None),
        }
    }

    pub fn delete_session(&self, raw_token: &str) -> Result<()> {
        let token_hash = auth::sha256_token(raw_token);
        let conn = self.conn.lock().expect("sqlite mutex poisoned");
        conn.execute(
            "DELETE FROM sessions WHERE token_hash = ?1",
            params![token_hash],
        )?;
        Ok(())
    }

    pub fn cleanup_expired_sessions(&self) -> Result<usize> {
        let conn = self.conn.lock().expect("sqlite mutex poisoned");
        let removed = conn.execute(
            "DELETE FROM sessions WHERE expires_at <= ?1",
            params![Utc::now().to_rfc3339()],
        )?;
        Ok(removed)
    }
}

fn csv_escape(field: &str) -> String {
    if field.contains(',') || field.contains('"') || field.contains('\n') || field.contains('\r') {
        format!("\"{}\"", field.replace('"', "\"\""))
    } else {
        field.to_string()
    }
}
