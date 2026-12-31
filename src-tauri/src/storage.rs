use serde::{de::DeserializeOwned, Serialize};
use std::{
    fs::{self, DirBuilder, File},
    io::{BufReader, ErrorKind, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

pub type Result<T> = std::result::Result<T, String>;

pub struct Storage(PathBuf);

impl Storage {
    pub fn open(root: PathBuf) -> Result<Self> {
        if !root.is_absolute() {
            return Err("Use an absolute path for app data.".into());
        }
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&root)
            .map_err(|_| "Cannot create the local settings folder.")?;
        let info = fs::symlink_metadata(&root).map_err(|_| "Cannot read the settings folder.")?;
        if !info.is_dir() || info.mode() & 0o022 != 0 {
            return Err("Use a private settings directory.".into());
        }
        Ok(Self(root))
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.0.join(Path::new(name))
    }

    pub fn read<T: DeserializeOwned + Default>(&self, name: &str) -> Result<T> {
        match File::open(self.path(name)) {
            Ok(file) => serde_json::from_reader(BufReader::new(file))
                .map_err(|_| format!("Invalid {name}. Restore the file before making changes.")),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(T::default()),
            Err(_) => Err(format!("Cannot read {name}.")),
        }
    }

    pub fn write<T: Serialize>(&self, name: &str, data: &T) -> Result<()> {
        let mut file = NamedTempFile::new_in(&self.0).map_err(|_| "Cannot create local data.")?;
        serde_json::to_writer(&mut file, data).map_err(|_| "Cannot write local data.")?;
        file.flush()
            .and_then(|_| file.as_file().sync_all())
            .map_err(|_| "Cannot sync local data.")?;
        file.persist(self.path(name))
            .map_err(|_| format!("Cannot save {name}."))?;
        Ok(())
    }

    pub fn change<T: DeserializeOwned + Default + Serialize, U>(
        &self,
        name: &str,
        apply: impl FnOnce(&mut T) -> Result<U>,
    ) -> Result<U> {
        let guard = File::options()
            .create(true)
            .append(true)
            .open(self.path("write.lock"))
            .map_err(|_| "Cannot open the settings lock.")?;
        guard
            .try_lock()
            .map_err(|_| "Settings are in use. Try again.")?;
        let result = self.read(name).and_then(|mut data| {
            let result = apply(&mut data)?;
            self.write(name, &data)?;
            Ok(result)
        });
        // A child process can briefly inherit the open file during spawn. Release
        // the lock explicitly before another write, even when validation failed.
        guard
            .unlock()
            .map_err(|_| "Cannot release the settings lock.")?;
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_settings_lock_after_success_or_error_and_refuse_a_second_writer() {
        let home = tempfile::tempdir().unwrap();
        let store = Storage::open(home.path().to_owned()).unwrap();
        let increment = || {
            store.change("counter.json", |count: &mut u32| {
                *count += 1;
                Ok(*count)
            })
        };
        assert_eq!(increment().unwrap(), 1);
        let failed = store.change("counter.json", |count: &mut u32| {
            *count += 1;
            assert!(increment().unwrap_err().contains("in use"));
            Err::<(), _>("Rejected".into())
        });
        assert_eq!(failed.unwrap_err(), "Rejected");
        assert_eq!(increment().unwrap(), 2);
        assert_eq!(store.read::<u32>("counter.json").unwrap(), 2);
    }
}
