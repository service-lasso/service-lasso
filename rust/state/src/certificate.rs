//! Fixed public certificate inputs. A caller cannot select key filenames.
use crate::{Error, Result, io};
use cap_std::fs::{Dir, File};
use std::{io::Read, path::Path};

#[derive(Clone, Copy)]
pub enum CertificateKind {
    Leaf,
    Authority,
}

impl CertificateKind {
    fn filename(self) -> &'static str {
        match self {
            Self::Leaf => "mkcert.pem",
            Self::Authority => "rootCA.pem",
        }
    }
    /// Recheck the selected directory, file and contents after projection.
    pub fn inspect<T>(
        self,
        provider: &Path,
        project: impl FnOnce(&[u8]) -> Option<T>,
    ) -> Result<T> {
        let capture = || -> Result<(Dir, Dir, File, Vec<u8>)> {
            let root = io::root(provider)?;
            let dir = io::child(&root, "data", false)?;
            let mut file = io::open(&dir, self.filename(), false)?;
            let size = file.metadata()?.len();
            if !(1..=32768).contains(&size) {
                return Err(Error::Oversized);
            }
            let mut bytes = Vec::new();
            (&mut file).take(size + 1).read_to_end(&mut bytes)?;
            if bytes.len() as u64 != size {
                return Err(Error::UnsafePath);
            }
            Ok((root, dir, file, bytes))
        };
        let (root, dir, file, bytes) = capture()?;
        let value = project(&bytes).ok_or(Error::Corrupt)?;
        let (root2, dir2, file2, bytes2) = capture()?;
        if !io::same(&root.dir_metadata()?, &root2.dir_metadata()?)
            || !io::same(&dir.dir_metadata()?, &dir2.dir_metadata()?)
            || !io::same(&file.metadata()?, &file2.metadata()?)
            || bytes != bytes2
        {
            return Err(Error::UnsafePath);
        }
        Ok(value)
    }
}
#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::fs;
    #[test]
    fn rejects_changed_inputs_even_when_replacement_bytes_match() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join("data");
        fs::create_dir(&dir).unwrap();
        use std::os::unix::fs::PermissionsExt;
        for p in [d.path(), dir.as_path()] {
            fs::set_permissions(p, fs::Permissions::from_mode(0o700)).unwrap();
        }
        let pem = dir.join("mkcert.pem");
        fs::write(&pem, b"abc").unwrap();
        fs::set_permissions(&pem, fs::Permissions::from_mode(0o600)).unwrap();
        let kind = CertificateKind::Leaf;
        assert_eq!(kind.inspect(d.path(), |b| Some(b.len())).unwrap(), 3);
        assert!(
            kind.inspect(d.path(), |_| {
                fs::write(&pem, b"def").unwrap();
                Some(())
            })
            .is_err()
        );
        assert!(
            kind.inspect(d.path(), |_| {
                fs::rename(&pem, dir.join("prior")).unwrap();
                fs::write(&pem, b"def").unwrap();
                fs::set_permissions(&pem, fs::Permissions::from_mode(0o600)).unwrap();
                Some(())
            })
            .is_err()
        );
        fs::hard_link(&pem, dir.join("alias")).unwrap();
        assert!(
            kind.inspect(d.path(), |_| -> Option<()> { panic!("read linked input") })
                .is_err()
        );
    }
}
