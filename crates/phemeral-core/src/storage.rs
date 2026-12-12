//! Single writer, Linux headless adapter. Never use for real secrets.
use crate::{Error, Result, conversation::State};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, DirBuilder, File},
    io::{Read, Write},
    os::unix::fs::DirBuilderExt,
    path::{Path, PathBuf},
};
impl From<std::io::Error> for Error {
    fn from(_: std::io::Error) -> Self {
        Self::Storage
    }
}
pub(crate) struct Store {
    dir: PathBuf,
    _lock: File,
    #[cfg(test)]
    pub fault: Option<Fault>,
}
#[cfg(test)]
pub enum Fault {
    Before,
    After,
}
impl Store {
    pub fn create(dir: &Path) -> Result<Self> {
        DirBuilder::new().mode(0o700).create(dir)?;
        let lock = File::create_new(dir.join("lock"))?;
        let mut s = Self::locked(dir, lock)?;
        s.commit(&State::default())?;
        File::open(s.dir.parent().ok_or(Error::Storage)?)?.sync_all()?;
        Ok(s)
    }
    fn locked(dir: &Path, lock: File) -> Result<Self> {
        lock.try_lock().map_err(|_| Error::Storage)?;
        Ok(Self {
            dir: dir.canonicalize()?,
            _lock: lock,
            #[cfg(test)]
            fault: None,
        })
    }
    pub fn resume(dir: &Path) -> Result<Self> {
        let s = Self::locked(dir, File::open(dir.join("lock"))?)?;
        s.read()?;
        Ok(s)
    }
    pub fn read(&self) -> Result<State> {
        let mut bytes = Vec::new();
        File::open(self.dir.join("state"))?
            .take(12_000_001)
            .read_to_end(&mut bytes)?;
        if !(32..=12_000_000).contains(&bytes.len())
            || Sha256::digest(&bytes[32..])[..] != bytes[..32]
        {
            return Err(Error::Storage);
        }
        let s: State = serde_json::from_slice(&bytes[32..]).map_err(|_| Error::Storage)?;
        if !s.valid() {
            return Err(Error::Storage);
        }
        Ok(s)
    }
    pub fn change<T>(&mut self, f: impl FnOnce(&mut State) -> Result<T>) -> Result<T> {
        let mut s = self.read()?;
        let result = f(&mut s)?;
        self.commit(&s)?;
        Ok(result)
    }
    fn commit(&mut self, s: &State) -> Result<()> {
        if !s.valid() {
            return Err(Error::Storage);
        }
        let bytes = serde_json::to_vec(s).map_err(|_| Error::Storage)?;
        let tmp = self.dir.join("next");
        let mut file = File::create(&tmp)?;
        file.write_all(&Sha256::digest(&bytes))?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        #[cfg(test)]
        if matches!(self.fault, Some(Fault::Before)) {
            return Err(Error::Storage);
        }
        fs::rename(tmp, self.dir.join("state"))?;
        File::open(&self.dir)?.sync_all()?;
        #[cfg(test)]
        if matches!(self.fault, Some(Fault::After)) {
            return Err(Error::Storage);
        }
        Ok(())
    }
}
