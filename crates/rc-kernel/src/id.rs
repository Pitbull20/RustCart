use serde::{Deserialize, Serialize};
use std::marker::PhantomData;
use std::{fmt, hash, str};
use uuid::Uuid;

/// Identifier of a specific entity. An `Id<Store>` cannot be passed where an `Id<Vendor>` is expected.
/// A UUIDv7 inside: it grows with time, so indexes do not fragment.
#[derive(Serialize, Deserialize)]
#[serde(transparent, bound = "")]
pub struct Id<T>(Uuid, #[serde(skip)] PhantomData<fn() -> T>);

#[derive(Debug, thiserror::Error)]
#[error("not an identifier")]
pub struct IdError;

impl<T> Id<T> {
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        Uuid::now_v7().into()
    }
    pub fn uuid(self) -> Uuid {
        self.0
    }
}
impl<T> From<Uuid> for Id<T> {
    fn from(u: Uuid) -> Self {
        Id(u, PhantomData)
    }
}
impl<T> str::FromStr for Id<T> {
    type Err = IdError;
    fn from_str(s: &str) -> Result<Self, IdError> {
        s.parse::<Uuid>().map(Into::into).map_err(|_| IdError)
    }
}
// Derived implementations would require the same of T, but T is only a marker.
impl<T> Clone for Id<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for Id<T> {}
impl<T> PartialEq for Id<T> {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}
impl<T> Eq for Id<T> {}
impl<T> hash::Hash for Id<T> {
    fn hash<H: hash::Hasher>(&self, h: &mut H) {
        self.0.hash(h)
    }
}
impl<T> fmt::Display for Id<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}
impl<T> fmt::Debug for Id<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}
