//! Files: on disk or in S3. The core creates the keys, so user-supplied names never get here.

use crate::config::{Config, Storage};
use bytes::Bytes;
use futures::TryStreamExt;
use futures::stream::BoxStream;
use object_store::aws::AmazonS3Builder;
use object_store::local::LocalFileSystem;
use object_store::path::Path;
use object_store::{ObjectStore, ObjectStoreExt};
use std::sync::Arc;

#[derive(Clone)]
pub struct Files(Arc<dyn ObjectStore>);

#[derive(Debug, thiserror::Error)]
pub enum FileError {
    #[error("file not found")]
    NotFound,
    #[error("file storage: {0}")]
    Storage(object_store::Error),
    #[error("file storage: {0}")]
    Io(#[from] std::io::Error),
}
impl From<object_store::Error> for FileError {
    fn from(e: object_store::Error) -> Self {
        match e {
            object_store::Error::NotFound { .. } => FileError::NotFound,
            e => FileError::Storage(e),
        }
    }
}

impl Files {
    pub fn open(config: &Config) -> Result<Self, FileError> {
        Ok(match &config.storage {
            Storage::Local => Self::local(&config.data_dir.join("files"))?,
            Storage::S3 { bucket, region, endpoint, access_key, secret_key } => {
                let mut b = AmazonS3Builder::from_env().with_bucket_name(bucket);
                if let Some(r) = region {
                    b = b.with_region(r);
                }
                if let Some(e) = endpoint {
                    b = b.with_endpoint(e).with_allow_http(e.starts_with("http://"));
                }
                if let (Some(k), Some(s)) = (access_key, secret_key) {
                    b = b.with_access_key_id(k).with_secret_access_key(s);
                }
                Files(Arc::new(b.build()?))
            }
        })
    }
    pub fn local(dir: &std::path::Path) -> Result<Self, FileError> {
        std::fs::create_dir_all(dir)?;
        Ok(Files(Arc::new(LocalFileSystem::new_with_prefix(dir)?.with_automatic_cleanup(true))))
    }

    pub async fn put(&self, key: &str, data: Bytes) -> Result<(), FileError> {
        self.0.put(&Path::from(key), data.into()).await?;
        Ok(())
    }
    pub async fn get(&self, key: &str) -> Result<Bytes, FileError> {
        Ok(self.0.get(&Path::from(key)).await?.bytes().await?)
    }
    pub async fn exists(&self, key: &str) -> Result<bool, FileError> {
        match self.0.head(&Path::from(key)).await.map_err(Into::into) {
            Ok(_) => Ok(true),
            Err(FileError::NotFound) => Ok(false),
            Err(e) => Err(e),
        }
    }
    /// Streamed: a half-gigabyte file must not end up in memory as a whole.
    pub async fn stream(&self, key: &str) -> Result<(u64, BoxStream<'static, Result<Bytes, FileError>>), FileError> {
        let r = self.0.get(&Path::from(key)).await?;
        Ok((r.meta.size, Box::pin(r.into_stream().map_err(Into::into))))
    }
    /// Deleting something that is already gone is not an error.
    pub async fn delete(&self, key: &str) -> Result<(), FileError> {
        match self.0.delete(&Path::from(key)).await.map_err(Into::into) {
            Err(FileError::NotFound) => Ok(()),
            r => r,
        }
    }
    /// All files with their sizes: for backups.
    pub async fn list(&self) -> Result<Vec<(String, u64)>, FileError> {
        let mut all: Vec<_> = self.0.list(None).map_ok(|m| (m.location.to_string(), m.size)).try_collect().await?;
        all.sort();
        Ok(all)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn stores_and_deletes() {
        let dir = tempfile::tempdir().unwrap();
        let f = Files::local(dir.path()).unwrap();
        f.put("media/ab/x.png", Bytes::from_static(b"123")).await.unwrap();
        assert_eq!(f.get("media/ab/x.png").await.unwrap(), "123");
        assert_eq!(f.list().await.unwrap(), [("media/ab/x.png".to_string(), 3)]);
        assert!(f.exists("media/ab/x.png").await.unwrap());
        f.delete("media/ab/x.png").await.unwrap();
        assert!(!f.exists("media/ab/x.png").await.unwrap());
        f.delete("media/ab/x.png").await.unwrap();
        assert!(matches!(f.get("media/ab/x.png").await, Err(FileError::NotFound)));
        // Escaping the directory is impossible: `..` gets encoded, not followed.
        f.put("../../evil", Bytes::from_static(b"x")).await.unwrap();
        assert!(!dir.path().parent().unwrap().join("evil").exists());
    }
}
