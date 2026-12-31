//! Logs of modules. One writer per process with one connection: a hundred calls that log as fast as they
//! can once took all connections of the core, and the whole shop waited for seconds.

use crate::quota::Bucket;
use serde_json::Value;
use sqlx::PgPool;
use tokio::sync::mpsc;
use uuid::Uuid;

/// What a line takes besides its text.
pub const LINE_COST: usize = 200;

pub struct Line {
    pub level: &'static str,
    pub message: String,
    pub fields: Value,
}
impl Line {
    /// PostgreSQL cannot hold a zero byte, and one such byte would lose all lines of the call.
    pub fn new(level: &'static str, message: &str, fields: Value) -> Self {
        Line { level, message: message.replace('\0', ""), fields: without_zeros(fields) }
    }
    pub fn cost(&self) -> usize {
        LINE_COST + self.message.len() + self.fields.to_string().len()
    }
}
fn without_zeros(v: Value) -> Value {
    match v {
        Value::String(s) => s.replace('\0', "").into(),
        Value::Array(a) => a.into_iter().map(without_zeros).collect(),
        Value::Object(o) => o.into_iter().map(|(k, v)| (k.replace('\0', ""), without_zeros(v))).collect(),
        v => v,
    }
}
/// Leaves as many lines as fit and returns how many did not. The last ones are worth more: they tell how it ended.
pub fn trim(quota: &Bucket, lines: &mut Vec<Line>) -> usize {
    let extra = lines.iter().rposition(|l| !quota.take(l.cost())).map_or(0, |i| i + 1);
    lines.drain(..extra);
    extra
}
struct Batch {
    module: String,
    request: String,
    lines: Vec<Line>,
}

#[derive(Clone)]
pub struct Journal(mpsc::Sender<Batch>);

impl Journal {
    pub fn start(db: PgPool) -> Self {
        let (tx, mut rx) = mpsc::channel::<Batch>(256);
        tokio::spawn(async move {
            while let Some(b) = rx.recv().await {
                if let Err(e) = save(&db, &b).await {
                    tracing::warn!(module = b.module, error = %e, "cannot save the log of a module");
                }
            }
        });
        Journal(tx)
    }
    /// Never waits: if the writer cannot keep up, lines are lost, not requests.
    pub fn write(&self, module: &str, request: &str, lines: Vec<Line>) {
        if !lines.is_empty() && self.0.try_send(Batch { module: module.into(), request: request.into(), lines }).is_err() {
            tracing::warn!(module, "log lines of a module are lost");
        }
    }
}

async fn save(db: &PgPool, b: &Batch) -> Result<(), sqlx::Error> {
    let ids: Vec<Uuid> = b.lines.iter().map(|_| Uuid::now_v7()).collect();
    let levels: Vec<&str> = b.lines.iter().map(|l| l.level).collect();
    let messages: Vec<&str> = b.lines.iter().map(|l| l.message.as_str()).collect();
    let fields: Vec<&Value> = b.lines.iter().map(|l| &l.fields).collect();
    // The module may have been erased meanwhile.
    sqlx::query(
        "insert into module_log (id, module_id, level, message, fields, request_id)
         select i, $2, l, m, f, $6 from unnest($1::uuid[], $3::text[], $4::text[], $5::jsonb[]) x(i, l, m, f)
         where exists (select from module where id = $2)",
    )
    .bind(ids)
    .bind(&b.module)
    .bind(levels)
    .bind(messages)
    .bind(fields)
    .bind(&b.request)
    .execute(db)
    .await?;
    Ok(())
}
