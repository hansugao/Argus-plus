//! Keep the directory open while handling an installed translation. A
//! directory renamed under us must not redirect reads or pending writes.
use super::{Entry, linked, plain};
use rustix::fs::{self, AtFlags, Dir, Mode, OFlags};
use rustix::io::Errno;
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::Path;

pub(crate) struct Folder(File);

fn failure(e: Errno) -> io::Error {
    match e {
        Errno::LOOP | Errno::NOTDIR => linked(),
        _ => e.into(),
    }
}

impl Folder {
    pub(crate) fn open(base: &Path, below: &[&str], create: bool) -> io::Result<Option<Self>> {
        let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::DIRECTORY;
        let mut dir = fs::open(base, flags, Mode::empty()).map_err(failure)?;
        for name in below {
            let name = plain(name)?;
            if create {
                match fs::mkdirat(&dir, name, Mode::RWXU) {
                    Ok(()) | Err(Errno::EXIST) => {}
                    Err(e) => return Err(failure(e)),
                }
            }
            dir = match fs::openat(&dir, name, flags, Mode::empty()) {
                Ok(child) => child,
                Err(Errno::NOENT) if !create => return Ok(None),
                Err(e) => return Err(failure(e)),
            };
        }
        Ok(Some(Self(dir.into())))
    }

    fn file(&self, name: &str) -> io::Result<File> {
        let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
        let file =
            File::from(fs::openat(&self.0, plain(name)?, flags, Mode::empty()).map_err(failure)?);
        if !file.metadata()?.is_file() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        Ok(file)
    }

    pub(crate) fn entries(&self) -> io::Result<Vec<Entry>> {
        let mut entries = Vec::new();
        for entry in Dir::read_from(&self.0)? {
            let entry = entry?;
            let Ok(name) = entry.file_name().to_str() else {
                continue;
            };
            if !name.ends_with(".argusplugin") && !name.ends_with(".tmp") {
                continue;
            }
            if let Ok(file) = self.file(name) {
                entries.push(Entry {
                    name: name.to_owned(),
                    modified: file.metadata()?.modified()?,
                });
            }
        }
        Ok(entries)
    }

    pub(crate) fn read(&self, name: &str, limit: u64) -> io::Result<Option<Vec<u8>>> {
        let file = match self.file(name) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            other => other?,
        };
        let mut bytes = Vec::new();
        file.take(limit).read_to_end(&mut bytes)?;
        Ok(Some(bytes))
    }

    pub(crate) fn write(&self, name: &str, partial: &str, bytes: &[u8]) -> io::Result<()> {
        let (name, partial) = (plain(name)?, plain(partial)?);
        let flags =
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::CLOEXEC | OFlags::NOFOLLOW;
        let mut file = File::from(fs::openat(
            &self.0,
            partial,
            flags,
            Mode::RUSR | Mode::WUSR,
        )?);
        let written = file
            .write_all(bytes)
            .and_then(|()| file.sync_all())
            .and_then(|()| fs::renameat(&self.0, partial, &self.0, name).map_err(failure));
        if written.is_err() {
            let _ = self.remove(partial);
        }
        written
    }

    pub(crate) fn remove(&self, name: &str) -> io::Result<()> {
        match fs::unlinkat(&self.0, plain(name)?, AtFlags::empty()) {
            Ok(()) | Err(Errno::NOENT) => Ok(()),
            Err(e) => Err(failure(e)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Folder;
    use std::{fs, os::unix::fs::symlink};

    #[test]
    fn a_replaced_directory_or_link_cannot_redirect_a_translation() {
        let root = tempfile::tempdir().unwrap();
        let base = root.path();
        let folder = Folder::open(base, &["language"], true).unwrap().unwrap();
        let moved = base.join("moved");
        let other = base.join("other");
        fs::create_dir(&other).unwrap();
        fs::write(other.join("a.argusplugin"), b"other").unwrap();
        fs::rename(base.join("language"), &moved).unwrap();
        symlink(&other, base.join("language")).unwrap();
        assert!(Folder::open(base, &["language"], true).is_err());
        symlink(other.join("a.argusplugin"), moved.join("a.argusplugin")).unwrap();
        assert!(folder.read("a.argusplugin", 64).is_err());
        assert!(folder.entries().unwrap().is_empty());
        folder.write("a.argusplugin", "x.tmp", b"local").unwrap();
        assert_eq!(folder.read("a.argusplugin", 64).unwrap().unwrap(), b"local");
        folder.remove("a.argusplugin").unwrap();
        assert_eq!(fs::read(other.join("a.argusplugin")).unwrap(), b"other");
    }
}
