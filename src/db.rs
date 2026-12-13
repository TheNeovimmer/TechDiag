//! SQLite history (bundled rusqlite, no system dependency).
//! Findings are stored as codes+params; display language is applied later.
use crate::model::{ActionRecord, AiExplanation, Finding, RawSystem, RunDetail, Severity};
use rusqlite::{params, Connection, OptionalExtension};
use std::path::Path;

pub struct Db {
    conn: Connection,
}

#[derive(Debug, Clone)]
pub struct RunSummary {
    pub id: i64,
    pub ts: String,
    pub hostname: String,
    pub os_name: String,
    pub health_score: i64,
    pub findings_count: i64,
}

/// UTC timestamp formatting without external crates (days -> civil date,
/// Howard Hinnant's algorithm). Stored values are ISO-8601 `...Z`.
pub fn utc_now_iso() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    format_iso(secs)
}

pub fn format_iso(secs_since_epoch: i64) -> String {
    let days = secs_since_epoch.div_euclid(86400);
    let tod = secs_since_epoch.rem_euclid(86400);
    let (h, m, s) = (tod / 3600, (tod % 3600) / 60, tod % 60);
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { y + 1 } else { y };
    format!("{year:04}-{month:02}-{d:02}T{h:02}:{m:02}:{s:02}Z")
}

impl Db {
    pub fn open(base: &Path) -> Result<Db, String> {
        let data_dir = base.join("data");
        std::fs::create_dir_all(&data_dir).map_err(|e| e.to_string())?;
        let conn = Connection::open(data_dir.join("diagnose.db")).map_err(|e| e.to_string())?;
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE IF NOT EXISTS machines(
               id INTEGER PRIMARY KEY,
               identity_key TEXT NOT NULL UNIQUE,
               hostname TEXT NOT NULL,
               machine_model TEXT,
               os_name TEXT NOT NULL,
               first_seen TEXT NOT NULL,
               last_seen TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS runs(
               id INTEGER PRIMARY KEY,
               machine_id INTEGER NOT NULL REFERENCES machines(id),
               ts TEXT NOT NULL,
               locale TEXT NOT NULL,
               health_score INTEGER NOT NULL,
               raw_json TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS findings(
               id INTEGER PRIMARY KEY,
               run_id INTEGER NOT NULL REFERENCES runs(id),
               code TEXT NOT NULL,
               severity TEXT NOT NULL,
               params_json TEXT NOT NULL
             );
             CREATE INDEX IF NOT EXISTS idx_findings_run ON findings(run_id);
             CREATE TABLE IF NOT EXISTS ai_explanations(
               id INTEGER PRIMARY KEY,
               run_id INTEGER NOT NULL REFERENCES runs(id),
               provider TEXT NOT NULL,
               model TEXT NOT NULL,
               locale TEXT NOT NULL,
               text TEXT NOT NULL,
               created_at TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS actions(
               id INTEGER PRIMARY KEY,
               run_id INTEGER REFERENCES runs(id),
               ts TEXT NOT NULL,
               fix_code TEXT NOT NULL,
               status TEXT NOT NULL,
               detail TEXT NOT NULL
             );",
        )
        .map_err(|e| e.to_string())?;
        Ok(Db { conn })
    }

    pub fn save_run(
        &self,
        raw: &RawSystem,
        findings: &[Finding],
        health: i64,
        locale: &str,
        ts: &str,
    ) -> Result<i64, String> {
        let key = raw.identity_key();
        self.conn
            .execute(
                "INSERT INTO machines(identity_key, hostname, machine_model, os_name, first_seen, last_seen)
                 VALUES(?1,?2,?3,?4,?5,?5)
                 ON CONFLICT(identity_key) DO UPDATE SET last_seen=?5, hostname=?2",
                params![key, raw.hostname, raw.machine_model, raw.os_name, ts],
            )
            .map_err(|e| e.to_string())?;
        let machine_id: i64 = self
            .conn
            .query_row(
                "SELECT id FROM machines WHERE identity_key=?1",
                params![key],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        let raw_json = serde_json::to_string(raw).map_err(|e| e.to_string())?;
        self.conn
            .execute(
                "INSERT INTO runs(machine_id, ts, locale, health_score, raw_json) VALUES(?1,?2,?3,?4,?5)",
                params![machine_id, ts, locale, health, raw_json],
            )
            .map_err(|e| e.to_string())?;
        let run_id = self.conn.last_insert_rowid();
        for f in findings {
            let pj = serde_json::to_string(&f.params).map_err(|e| e.to_string())?;
            self.conn
                .execute(
                    "INSERT INTO findings(run_id, code, severity, params_json) VALUES(?1,?2,?3,?4)",
                    params![run_id, f.code, f.severity.as_str(), pj],
                )
                .map_err(|e| e.to_string())?;
        }
        Ok(run_id)
    }

    pub fn save_ai(&self, run_id: i64, ai: &AiExplanation) -> Result<(), String> {
        self.conn
            .execute(
                "INSERT INTO ai_explanations(run_id, provider, model, locale, text, created_at) VALUES(?1,?2,?3,?4,?5,?6)",
                params![run_id, ai.provider, ai.model, ai.locale, ai.text, utc_now_iso()],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn log_action(
        &self,
        run_id: Option<i64>,
        fix_code: &str,
        status: &str,
        detail: &str,
    ) -> Result<(), String> {
        self.conn
            .execute(
                "INSERT INTO actions(run_id, ts, fix_code, status, detail) VALUES(?1,?2,?3,?4,?5)",
                params![run_id, utc_now_iso(), fix_code, status, detail],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn history(&self, limit: i64) -> Result<Vec<RunSummary>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT r.id, r.ts, m.hostname, m.os_name, r.health_score,
                        (SELECT COUNT(*) FROM findings f WHERE f.run_id=r.id)
                 FROM runs r JOIN machines m ON m.id=r.machine_id
                 ORDER BY r.id DESC LIMIT ?1",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![limit], |row| {
                Ok(RunSummary {
                    id: row.get(0)?,
                    ts: row.get(1)?,
                    hostname: row.get(2)?,
                    os_name: row.get(3)?,
                    health_score: row.get(4)?,
                    findings_count: row.get(5)?,
                })
            })
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| e.to_string())?);
        }
        Ok(out)
    }

    pub fn latest_id(&self) -> Result<Option<i64>, String> {
        let v: Option<i64> = self
            .conn
            .query_row("SELECT MAX(id) FROM runs", [], |r| r.get(0))
            .optional()
            .map_err(|e| e.to_string())?
            .flatten();
        Ok(v)
    }

    pub fn load_run(&self, id: i64) -> Result<Option<RunDetail>, String> {
        let row = self
            .conn
            .query_row(
                "SELECT id, ts, locale, health_score, raw_json FROM runs WHERE id=?1",
                params![id],
                |r| {
                    Ok::<_, rusqlite::Error>((
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, i64>(3)?,
                        r.get::<_, String>(4)?,
                    ))
                },
            )
            .optional()
            .map_err(|e| e.to_string())?;
        let Some((id, ts, locale, health_score, raw_json)) = row else {
            return Ok(None);
        };
        let raw: RawSystem = serde_json::from_str(&raw_json).unwrap_or_default();

        let mut findings = Vec::new();
        {
            let mut stmt = self
                .conn
                .prepare(
                    "SELECT code, severity, params_json FROM findings WHERE run_id=?1 ORDER BY id",
                )
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params![id], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                    ))
                })
                .map_err(|e| e.to_string())?;
            for r in rows {
                let (code, sev, pj) = r.map_err(|e| e.to_string())?;
                let severity = match sev.as_str() {
                    "critical" => Severity::Critical,
                    "high" => Severity::High,
                    "medium" => Severity::Medium,
                    "low" => Severity::Low,
                    _ => Severity::Info,
                };
                let params_map: std::collections::BTreeMap<String, String> =
                    serde_json::from_str(&pj).unwrap_or_default();
                findings.push(Finding {
                    code,
                    severity,
                    params: params_map,
                });
            }
        }

        let ai = self
            .conn
            .query_row(
                "SELECT provider, model, locale, text FROM ai_explanations WHERE run_id=?1 ORDER BY id DESC LIMIT 1",
                params![id],
                |r| {
                    Ok(AiExplanation {
                        provider: r.get(0)?,
                        model: r.get(1)?,
                        locale: r.get(2)?,
                        text: r.get(3)?,
                    })
                },
            )
            .optional()
            .map_err(|e| e.to_string())?;

        let mut actions = Vec::new();
        {
            let mut stmt = self
                .conn
                .prepare(
                    "SELECT ts, fix_code, status, detail FROM actions WHERE run_id=?1 ORDER BY id",
                )
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params![id], |r| {
                    Ok(ActionRecord {
                        ts: r.get(0)?,
                        fix_code: r.get(1)?,
                        status: r.get(2)?,
                        detail: r.get(3)?,
                    })
                })
                .map_err(|e| e.to_string())?;
            for r in rows {
                actions.push(r.map_err(|e| e.to_string())?);
            }
        }

        Ok(Some(RunDetail {
            id,
            ts,
            locale,
            health_score,
            raw,
            findings,
            ai,
            actions,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Finding, Severity};

    fn sample_raw() -> RawSystem {
        RawSystem {
            hostname: "client-pc".into(),
            os_name: "Windows 11".into(),
            machine_model: Some("TestBook 14".into()),
            ..Default::default()
        }
    }

    #[test]
    fn iso_format_known_values() {
        assert_eq!(format_iso(0), "1970-01-01T00:00:00Z");
        assert_eq!(format_iso(1_700_000_000), "2023-11-14T22:13:20Z");
    }

    #[test]
    fn save_and_reload_run_in_other_locale() {
        let dir = std::env::temp_dir().join(format!("techdiag-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let db = Db::open(&dir).unwrap();
        let raw = sample_raw();
        let findings = vec![Finding::new(
            "BATTERY_LOW_HEALTH",
            Severity::Low,
            vec![("health".into(), "62".into())],
        )];
        let id = db
            .save_run(&raw, &findings, 98, "en", "2026-12-13T10:00:00Z")
            .unwrap();
        let loaded = db.load_run(id).unwrap().unwrap();
        assert_eq!(loaded.raw.hostname, "client-pc");
        assert_eq!(loaded.findings.len(), 1);
        // Same stored codes render in French without touching the DB row.
        assert!(
            loaded.findings[0].title("fr").contains("batterie")
                || loaded.findings[0].title("fr").contains("Batterie")
        );
        assert_eq!(db.latest_id().unwrap(), Some(id));
        assert_eq!(db.history(10).unwrap().len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
