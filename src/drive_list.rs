// SPDX-License-Identifier: MPL-2.0

//! The drives a Windows explorer moves between: which letters are mounted,
//! the text of the read-only list that has one row per drive root, and which
//! paths are a drive root. Knows nothing about buffers, panes, or what opening
//! a row does.
//!
//! A drive root has no parent directory, so the explorer shows this list
//! above it. A network share has no drive root at all and is not part of it.

use std::path::{Component, Path, PathBuf, Prefix};

/// The letters of the mounted drives, in alphabetical order.
///
/// Read from the logical-drive bitmask alone. No drive is opened or queried,
/// so an empty card reader or a disconnected network drive costs nothing here
/// and is listed like the others; it reports its own error when it is opened.
pub(crate) fn mounted() -> Vec<char> {
    // SAFETY: the call takes no arguments and returns a bitmask by value.
    letters(unsafe { windows_sys::Win32::Storage::FileSystem::GetLogicalDrives() })
}

/// The drive letters a logical-drive bitmask names: bit 0 is `A`, bit 25 `Z`.
fn letters(mask: u32) -> Vec<char> {
    (0..26u8)
        .filter(|bit| mask & (1 << bit) != 0)
        .map(|bit| char::from(b'A' + bit))
        .collect()
}

/// The root directory of the drive `letter` names, in ordinary spelling
/// (`D:\`) or in the verbatim one a canonical path has (`\\?\D:\`).
pub(crate) fn root(letter: char, verbatim: bool) -> PathBuf {
    PathBuf::from(if verbatim {
        format!(r"\\?\{letter}:\")
    } else {
        format!(r"{letter}:\")
    })
}

/// Whether `path` is spelled verbatim, as every canonical path is.
pub(crate) fn is_verbatim(path: &Path) -> bool {
    matches!(
        path.components().next(),
        Some(Component::Prefix(prefix)) if prefix.kind().is_verbatim()
    )
}

/// The list's text: one row per drive root in ordinary spelling, in the order
/// given.
pub(crate) fn listing(letters: &[char]) -> String {
    letters
        .iter()
        .map(|letter| format!("{letter}:\\\n"))
        .collect()
}

/// The drive a row of the list names, or `None` for a row that names none,
/// such as the empty row after the last drive.
pub(crate) fn row_letter(line: &str) -> Option<char> {
    let mut characters = line.trim_end_matches(['\r', '\n']).chars();
    let letter = characters.next().filter(char::is_ascii_alphabetic)?;
    (characters.as_str() == ":\\").then(|| letter.to_ascii_uppercase())
}

/// The letter of the drive whose root directory `path` is.
///
/// Both the ordinary (`D:\`) and the verbatim (`\\?\D:\`) spelling name a
/// drive root. A path below the root does not, and neither does anything on a
/// network share, a volume named by its identifier, or a drive-relative path
/// with no root (`D:`), whose directory is wherever that drive currently is.
pub(crate) fn root_letter(path: &Path) -> Option<char> {
    let mut components = path.components();
    let Some(Component::Prefix(prefix)) = components.next() else {
        return None;
    };
    let (Prefix::Disk(letter) | Prefix::VerbatimDisk(letter)) = prefix.kind() else {
        return None;
    };
    if components.next() != Some(Component::RootDir) || components.next().is_some() {
        return None;
    }
    letter
        .is_ascii_alphabetic()
        .then(|| char::from(letter.to_ascii_uppercase()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_has_one_row_per_drive_root_in_the_order_given() {
        assert_eq!(listing(&['C', 'D', 'Z']), "C:\\\nD:\\\nZ:\\\n");
        assert_eq!(listing(&[]), "");
    }

    #[test]
    fn a_bitmask_names_its_letters_in_alphabetical_order() {
        assert_eq!(letters(0), Vec::<char>::new());
        assert_eq!(letters(0b1100), vec!['C', 'D']);
        assert_eq!(letters(1 | (1 << 25)), vec!['A', 'Z']);
        // Bits above `Z` name no drive.
        assert_eq!(letters((1 << 26) | (1 << 31)), Vec::<char>::new());
    }

    #[test]
    fn every_row_of_the_list_names_its_drive() {
        let text = listing(&['C', 'Q']);
        let rows = text.lines().map(row_letter).collect::<Vec<_>>();
        assert_eq!(rows, vec![Some('C'), Some('Q')]);
        assert_eq!(row_letter("d:\\\r\n"), Some('D'));
        for line in [
            "",
            "C:",
            "C:\\Users",
            "\\\\server\\share\\",
            "1:\\",
            "CD:\\",
        ] {
            assert_eq!(row_letter(line), None, "{line:?}");
        }
    }

    #[test]
    fn the_mounted_drives_include_the_one_the_temporary_directory_is_on() {
        let temporary = std::env::temp_dir().canonicalize().unwrap();
        let Some(Component::Prefix(prefix)) = temporary.components().next() else {
            panic!("{} has no prefix", temporary.display());
        };
        let (Prefix::Disk(letter) | Prefix::VerbatimDisk(letter)) = prefix.kind() else {
            // A temporary directory on a network share is on no drive.
            return;
        };
        let letter = char::from(letter.to_ascii_uppercase());
        let mounted = mounted();
        assert!(mounted.contains(&letter), "{mounted:?} lacks {letter}");
        assert!(mounted.is_sorted());
    }

    #[test]
    fn only_a_drive_root_is_a_drive_root() {
        assert_eq!(root_letter(Path::new(r"D:\")), Some('D'));
        assert_eq!(root_letter(Path::new(r"d:\")), Some('D'));
        assert_eq!(root_letter(Path::new(r"\\?\D:\")), Some('D'));
        assert_eq!(root_letter(&root('C', false)), Some('C'));
        assert_eq!(root_letter(&root('C', true)), Some('C'));
        for below in [r"D:\code", r"\\?\D:\code", r"D:\code\.."] {
            assert_eq!(root_letter(Path::new(below)), None, "{below}");
        }
        // No root directory: the path names the drive's current directory.
        assert_eq!(root_letter(Path::new("D:")), None);
        assert_eq!(root_letter(Path::new(r"\Users")), None);
        assert_eq!(root_letter(Path::new("relative")), None);
    }

    #[test]
    fn a_root_is_spelled_the_way_it_was_asked_for() {
        assert_eq!(root('E', false), Path::new(r"E:\"));
        assert_eq!(root('E', true), Path::new(r"\\?\E:\"));
        assert!(!is_verbatim(&root('E', false)));
        assert!(is_verbatim(&root('E', true)));
        assert!(is_verbatim(Path::new(r"\\?\UNC\server\share\directory")));
        assert!(!is_verbatim(Path::new(r"\\server\share\directory")));
        assert!(!is_verbatim(Path::new("relative")));
    }

    #[test]
    fn a_network_share_has_no_drive_root() {
        for share in [
            r"\\server\share",
            r"\\server\share\",
            r"\\server\share\directory",
            r"\\?\UNC\server\share",
            r"\\?\UNC\server\share\",
            r"\\?\UNC\server\share\directory",
            r"\\.\C:\",
            r"\\?\Volume{01234567-89ab-cdef-0123-456789abcdef}\",
        ] {
            assert_eq!(root_letter(Path::new(share)), None, "{share}");
        }
    }
}
