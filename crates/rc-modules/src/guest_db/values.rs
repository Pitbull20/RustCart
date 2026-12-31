//! Values on their way between a module and PostgreSQL.

use crate::bindings::host::db::{DbError, SqlValue};
use tokio_postgres::types::private::BytesMut;
use tokio_postgres::types::{Format, IsNull, ToSql, Type, to_sql_checked};

/// Parameters go as text and the database works out the type: a module need not know about uuid or numeric.
#[derive(Debug)]
pub(super) struct Arg(pub(super) SqlValue);
impl ToSql for Arg {
    fn to_sql(&self, _: &Type, out: &mut BytesMut) -> Result<IsNull, Box<dyn std::error::Error + Sync + Send>> {
        let text = match &self.0 {
            SqlValue::Null => return Ok(IsNull::Yes),
            SqlValue::Boolean(b) => b.to_string(),
            SqlValue::Integer(i) => i.to_string(),
            SqlValue::Decimal(s) | SqlValue::Text(s) | SqlValue::Json(s) | SqlValue::Timestamp(s) | SqlValue::Uuid(s) => s.clone(),
            SqlValue::Bytes(b) => format!("\\x{}", hex::encode(b)),
        };
        out.extend_from_slice(text.as_bytes());
        Ok(IsNull::No)
    }
    fn accepts(_: &Type) -> bool {
        true
    }
    fn encode_format(&self, _: &Type) -> Format {
        Format::Text
    }
    to_sql_checked!();
}

pub(super) fn read(row: &tokio_postgres::Row, i: usize) -> Result<SqlValue, DbError> {
    fn get<'a, T: tokio_postgres::types::FromSql<'a>>(row: &'a tokio_postgres::Row, i: usize) -> Result<Option<T>, DbError> {
        row.try_get(i).map_err(|e| DbError::Other(e.to_string()))
    }
    Ok(match *row.columns()[i].type_() {
        Type::BOOL => get(row, i)?.map(SqlValue::Boolean),
        Type::INT2 => get::<i16>(row, i)?.map(|v| SqlValue::Integer(v.into())),
        Type::INT4 => get::<i32>(row, i)?.map(|v| SqlValue::Integer(v.into())),
        Type::INT8 => get(row, i)?.map(SqlValue::Integer),
        Type::NUMERIC => get::<rust_decimal::Decimal>(row, i)?.map(|v| SqlValue::Decimal(v.to_string())),
        Type::TEXT | Type::VARCHAR | Type::NAME | Type::BPCHAR | Type::UNKNOWN => get(row, i)?.map(SqlValue::Text),
        Type::BYTEA => get(row, i)?.map(SqlValue::Bytes),
        Type::JSON | Type::JSONB => get::<serde_json::Value>(row, i)?.map(|v| SqlValue::Json(v.to_string())),
        Type::TIMESTAMPTZ => get::<jiff::Timestamp>(row, i)?.map(|v| SqlValue::Timestamp(v.to_string())),
        Type::UUID => get::<uuid::Uuid>(row, i)?.map(|v| SqlValue::Uuid(v.to_string())),
        ref other => return Err(DbError::Other(format!("type {other}: add ::text to the query"))),
    }
    .unwrap_or(SqlValue::Null))
}
