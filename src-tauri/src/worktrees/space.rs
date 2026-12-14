//! Plattenplatz für Worktrees (ADR 093): freier Platz eines Dateisystems, Größe eines Ordners und der
//! Bedarf eines neuen Worktrees. Kein Tauri, kein Git.
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// 1 GB sind 10⁹ Byte (D1).
pub const GB: u64 = 1_000_000_000;

/// Wie viele der zuletzt gemessenen Größen in den Bedarf eingehen (D1).
pub const RECENT_SIZES: usize = 5;

/// Was die Platzmessung eines Ordners ergibt: `(frei, gesamt, Kennung des Dateisystems)`.
pub type SpaceReading = (u64, u64, String);

/// Bytes als GB mit einer Nachkommastelle und Dezimalkomma, wie die Oberfläche (`gbText` in `worktreeTexts.ts`).
pub fn gb_text(bytes: u64) -> String {
    #[allow(
        clippy::cast_precision_loss,
        reason = "Eine Nachkommastelle in GB braucht keine 64 Bit"
    )]
    let gigabytes = bytes as f64 / GB as f64;
    format!("{gigabytes:.1}").replace('.', ",")
}

/// `(frei, gesamt, Kennung des Dateisystems)` für den Ordner `path` oder, wenn es ihn nicht gibt, den
/// nächsten vorhandenen Elternordner. Frei ist, was ein Programm ohne Rechte des Systems belegen darf.
pub fn free_space(path: &Path) -> io::Result<SpaceReading> {
    let existing: PathBuf = path
        .ancestors()
        .find(|candidate: &&Path| candidate.exists())
        .map_or_else(|| path.to_path_buf(), Path::to_path_buf);
    platform::free_space(&existing)
}

/// Die Summe der Dateigrößen unter `path`. Verweise werden nicht verfolgt und zählen nicht; was sich
/// nicht lesen lässt, zählt 0.
pub fn dir_size(path: &Path) -> u64 {
    let mut total: u64 = 0;
    let mut pending: Vec<PathBuf> = vec![path.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(metadata) = fs::symlink_metadata(entry.path()) else {
                continue;
            };
            if metadata.is_dir() {
                pending.push(entry.path());
            } else if metadata.is_file() {
                total = total.saturating_add(metadata.len());
            }
        }
    }
    total
}

/// Der Bedarf eines neuen Worktrees: der größere Wert aus dem Mindestbedarf in GB und dem Mittel der
/// zuletzt gemessenen Größen (höchstens `RECENT_SIZES`).
pub fn need_bytes(min_gb: u32, recent_sizes: &[i64]) -> u64 {
    let minimum = u64::from(min_gb) * GB;
    let sizes: Vec<u64> = recent_sizes
        .iter()
        .take(RECENT_SIZES)
        .filter_map(|size: &i64| u64::try_from(*size).ok())
        .collect();
    let mean = match u64::try_from(sizes.len()) {
        Ok(count) if count > 0 => sizes.iter().sum::<u64>() / count,
        _ => 0,
    };
    minimum.max(mean)
}

#[cfg(unix)]
mod platform {
    use std::ffi::CString;
    use std::io;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::MetadataExt;
    use std::path::Path;

    pub fn free_space(path: &Path) -> io::Result<(u64, u64, String)> {
        let name = CString::new(path.as_os_str().as_bytes())
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))?;
        let mut stats: libc::statvfs = {
            // SAFETY: `statvfs` ist eine reine Zahlenstruktur, für die Null ein gültiger Wert ist.
            unsafe { std::mem::zeroed() }
        };
        // SAFETY: `name` ist eine gültige, mit NUL beendete Zeichenkette, die den Aufruf überlebt, und
        // `stats` ist eine eigene, beschreibbare Struktur der Größe, die `statvfs` erwartet.
        let result = unsafe { libc::statvfs(name.as_ptr(), &raw mut stats) };
        if result != 0 {
            return Err(io::Error::last_os_error());
        }
        #[allow(
            clippy::useless_conversion,
            reason = "Die Felder sind je nach Plattform 32 oder 64 Bit breit"
        )]
        let (block, free_blocks, all_blocks) = (
            u64::from(stats.f_frsize),
            u64::from(stats.f_bavail),
            u64::from(stats.f_blocks),
        );
        let device = std::fs::metadata(path)?.dev();
        Ok((
            free_blocks.saturating_mul(block),
            all_blocks.saturating_mul(block),
            device.to_string(),
        ))
    }
}

#[cfg(windows)]
mod platform {
    use std::io;
    use std::os::windows::ffi::OsStrExt;
    use std::path::{Component, Path};

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetDiskFreeSpaceExW(
            directory: *const u16,
            available_to_caller: *mut u64,
            total: *mut u64,
            total_free: *mut u64,
        ) -> i32;
    }

    pub fn free_space(path: &Path) -> io::Result<(u64, u64, String)> {
        let wide: Vec<u16> = path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let (mut free, mut total, mut total_free) = (0_u64, 0_u64, 0_u64);
        // SAFETY: `wide` ist mit NUL beendet und überlebt den Aufruf; die drei Zeiger zeigen auf eigene,
        // beschreibbare `u64`, wie `GetDiskFreeSpaceExW` sie verlangt.
        let result = unsafe {
            GetDiskFreeSpaceExW(
                wide.as_ptr(),
                &raw mut free,
                &raw mut total,
                &raw mut total_free,
            )
        };
        if result == 0 {
            return Err(io::Error::last_os_error());
        }
        let volume = match path.components().next() {
            Some(Component::Prefix(prefix)) => prefix.as_os_str().to_string_lossy().to_uppercase(),
            _ => String::new(),
        };
        Ok((free, total, volume))
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_support::TempDir;
    use super::*;

    #[test]
    fn the_free_space_of_the_temp_folder_is_more_than_zero() {
        let (free, total, volume) = free_space(&std::env::temp_dir()).expect("freier Platz");
        assert!(free > 0);
        assert!(total >= free);
        assert!(!volume.is_empty());
    }

    #[test]
    fn a_missing_folder_reports_the_space_of_its_nearest_existing_parent() {
        let missing = std::env::temp_dir()
            .join("verwalter-gibt-es-nicht")
            .join("x");
        let (free, _, volume) = free_space(&missing).expect("freier Platz");
        let (_, _, expected) = free_space(&std::env::temp_dir()).expect("freier Platz");
        assert!(free > 0);
        assert_eq!(volume, expected);
    }

    #[test]
    fn dir_size_sums_the_file_sizes_of_a_folder_tree() {
        let root = TempDir::new("space");
        fs::write(root.path().join("a"), vec![0_u8; 100]).expect("Datei");
        fs::create_dir(root.path().join("sub")).expect("Ordner");
        fs::write(root.path().join("sub").join("b"), vec![0_u8; 23]).expect("Datei");
        assert_eq!(dir_size(root.path()), 123);
    }

    #[cfg(unix)]
    #[test]
    fn dir_size_does_not_follow_a_symlink() {
        let outside = TempDir::new("space-outside");
        fs::write(outside.path().join("big"), vec![0_u8; 5000]).expect("Datei");
        let root = TempDir::new("space");
        fs::write(root.path().join("a"), vec![0_u8; 10]).expect("Datei");
        std::os::unix::fs::symlink(outside.path(), root.path().join("link")).expect("Verweis");
        assert_eq!(dir_size(root.path()), 10);
    }

    #[test]
    fn the_need_is_never_smaller_than_the_minimum() {
        assert_eq!(need_bytes(10, &[]), 10 * GB);
        assert_eq!(need_bytes(10, &[GB as i64, 2 * GB as i64]), 10 * GB);
        assert_eq!(need_bytes(10, &[-5]), 10 * GB);
    }

    #[test]
    fn the_need_is_the_mean_of_the_last_five_sizes_when_it_exceeds_the_minimum() {
        let sizes: Vec<i64> = [20, 30, 40, 50, 60, 1000]
            .iter()
            .map(|gigabytes: &i64| gigabytes * GB as i64)
            .collect();
        // Nur die ersten fünf (die jüngsten) zählen: Mittel 40 GB.
        assert_eq!(need_bytes(10, &sizes), 40 * GB);
    }

    #[test]
    fn gb_text_has_one_decimal() {
        assert_eq!(gb_text(12_340_000_000), "12,3");
        assert_eq!(gb_text(0), "0,0");
    }
}
