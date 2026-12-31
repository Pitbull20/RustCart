use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};
use sqlx::encode::IsNull;
use sqlx::error::BoxDynError;
use sqlx::postgres::{PgArgumentBuffer, PgHasArrayType, PgTypeInfo, PgValueRef, Postgres};
use sqlx::{Decode, Encode, Type};
use std::fmt;
use std::ops::{Add, Sub};

/// A moment, stored as `timestamptz`. In JSON it is RFC 3339 in UTC.
///
/// Our own type, because neither side of the pair `jiff` and `sqlx` knows about the other.
/// `sqlx.toml` makes `query!` use it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Time(pub Timestamp);

/// PostgreSQL counts microseconds from the beginning of 2000.
const EPOCH: i64 = 946_684_800_000_000;

impl Time {
    pub fn now() -> Self {
        Timestamp::now().into()
    }
    /// Seconds since 1970.
    pub fn unix(self) -> i64 {
        self.0.as_second()
    }
}
impl From<Timestamp> for Time {
    /// PostgreSQL keeps microseconds; dropping the rest here makes "what was saved" equal "what is read".
    fn from(t: Timestamp) -> Self {
        Time(Timestamp::from_microsecond(t.as_microsecond()).unwrap_or(t))
    }
}
impl Add<SignedDuration> for Time {
    type Output = Time;
    fn add(self, d: SignedDuration) -> Time {
        Time(self.0 + d)
    }
}
impl Sub<SignedDuration> for Time {
    type Output = Time;
    fn sub(self, d: SignedDuration) -> Time {
        Time(self.0 - d)
    }
}
impl Sub for Time {
    type Output = SignedDuration;
    fn sub(self, other: Time) -> SignedDuration {
        self.0.duration_since(other.0)
    }
}
impl fmt::Display for Time {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}
impl std::str::FromStr for Time {
    type Err = jiff::Error;
    fn from_str(s: &str) -> Result<Self, jiff::Error> {
        s.parse::<Timestamp>().map(Into::into)
    }
}

impl Type<Postgres> for Time {
    fn type_info() -> PgTypeInfo {
        PgTypeInfo::with_name("TIMESTAMPTZ")
    }
}
impl PgHasArrayType for Time {
    fn array_type_info() -> PgTypeInfo {
        PgTypeInfo::with_name("_TIMESTAMPTZ")
    }
}
impl Encode<'_, Postgres> for Time {
    fn encode_by_ref(&self, buf: &mut PgArgumentBuffer) -> Result<IsNull, BoxDynError> {
        <i64 as Encode<Postgres>>::encode(self.0.as_microsecond() - EPOCH, buf)
    }
}
impl Decode<'_, Postgres> for Time {
    fn decode(value: PgValueRef<'_>) -> Result<Self, BoxDynError> {
        // `infinity` does not fit and becomes an error, which is right: we never store it.
        let micros = <i64 as Decode<Postgres>>::decode(value)?.checked_add(EPOCH).ok_or("the moment is out of range")?;
        Ok(Time(Timestamp::from_microsecond(micros)?))
    }
}

impl utoipa::PartialSchema for Time {
    fn schema() -> utoipa::openapi::RefOr<utoipa::openapi::schema::Schema> {
        use utoipa::openapi::schema::{KnownFormat, ObjectBuilder, SchemaFormat, Type};
        ObjectBuilder::new()
            .schema_type(Type::String)
            .format(Some(SchemaFormat::KnownFormat(KnownFormat::DateTime)))
            .description(Some("RFC 3339, UTC"))
            .into()
    }
}
impl utoipa::ToSchema for Time {}
