// Files with the output of a command, for the editor. They live in Brisa's private data
// folder and are removed a day later, when Brisa starts or writes another.

use std::path::{Path, PathBuf};
use std::time::Duration;

const KEPT_FOR: Duration = Duration::from_secs(24 * 60 * 60);

fn directory() -> Option<PathBuf> {
    crate::session::data_directory().map(|directory| directory.join("output"))
}

pub fn write(text: &str, id: &str) -> std::io::Result<PathBuf> {
    write_in(&directory().ok_or_else(|| std::io::Error::other("no data folder"))?, text, id)
}

pub fn remove_old() {
    if let Some(directory) = directory() {
        remove_older_than(&directory, KEPT_FOR);
    }
}

fn write_in(directory: &Path, text: &str, id: &str) -> std::io::Result<PathBuf> {
    remove_older_than(directory, KEPT_FOR);
    crate::session::create_private_directory(directory)?;
    let path = directory.join(format!("output-{id}.txt"));
    crate::session::write_private_atomically(&path, format!("{text}\n").as_bytes())?;
    Ok(path)
}

fn remove_older_than(directory: &Path, age: Duration) {
    let Ok(entries) = std::fs::read_dir(directory) else { return };
    for entry in entries.flatten() {
        let modified = entry.metadata().and_then(|metadata| metadata.modified());
        if modified.is_ok_and(|modified| modified.elapsed().is_ok_and(|elapsed| elapsed >= age)) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_is_written_privately_and_removed_when_it_is_old() {
        let directory = std::env::temp_dir().join(format!("brisa-output-{}", std::process::id()));
        let first = write_in(&directory, "one\ntwo", "a1").unwrap();
        assert_eq!(std::fs::read_to_string(&first).unwrap(), "one\ntwo\n");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&first).unwrap().permissions().mode() & 0o777, 0o600);
            assert_eq!(std::fs::metadata(&directory).unwrap().permissions().mode() & 0o777, 0o700);
        }
        let second = write_in(&directory, "three", "b2").unwrap();
        assert!(first.exists() && second.exists());
        let old = std::time::SystemTime::now() - KEPT_FOR;
        std::fs::File::options().write(true).open(&first).unwrap().set_modified(old).unwrap();
        remove_older_than(&directory, KEPT_FOR);
        assert!(!first.exists() && second.exists());
        std::fs::remove_dir_all(&directory).unwrap();
    }
}
