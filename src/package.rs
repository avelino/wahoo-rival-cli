//! The RIVAL update package: a folder of files, `package.bin` with a version,
//! CRC-32 and length per component, and `package.crc32` over `package.bin`.
//!
//! See `docs/watch-faces.md`.

use std::fmt;
use std::fs;
use std::path::Path;
use std::str::FromStr;

use anyhow::{Context, Result, ensure};

const HEADER: usize = 12;
const RECORD: usize = 16;
const BIN_LEN: usize = HEADER + 14 * RECORD;
const FORMAT: u32 = 3;
const HARDWARE: u32 = 6;
const PACKAGE: usize = 0;
const IMAGES: usize = 13;

/// Components that are one file, by record.
const FILES: [(usize, &str); 11] = [
    (1, "mtk/fw.rom"),
    (2, "gnss/fw.ebin1"),
    (3, "gnss/fw.ebin2"),
    (4, "gnss/fw.ebin3"),
    (5, "gnss/fw.ebin4"),
    (6, "nrf52/fw_bl_sd.bin"),
    (7, "nrf52/fw.bin"),
    (8, "epson/firmware.bin"),
    (9, "epson/fw-head.bin"),
    (10, "fonts/file_list.txt"),
    (12, "images/file_list.txt"),
];

/// Components that are every file of a `file_list.txt`, joined in list order.
const SETS: [(usize, &str); 2] = [(11, "fonts"), (IMAGES, "images")];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Version([u16; 3]);

impl Version {
    pub const fn new(major: u16, minor: u16, patch: u16) -> Self {
        Self([major, minor, patch])
    }
}

impl FromStr for Version {
    type Err = String;

    fn from_str(input: &str) -> Result<Self, String> {
        let parts: Option<Vec<u16>> = input.split('.').map(|part| part.parse().ok()).collect();
        match parts.as_deref() {
            // The installer reads this one as "never install".
            Some([999, 999, 999]) => Err("999.999.999 is reserved by the watch".to_string()),
            Some(&[major, minor, patch]) => Ok(Self::new(major, minor, patch)),
            _ => Err("use MAJOR.MINOR.PATCH, for example 1.0.24".to_string()),
        }
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [major, minor, patch] = self.0;
        write!(f, "{major}.{minor}.{patch}")
    }
}

/// A package whose checksums all match.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
    bin: Vec<u8>,
    files: Vec<(String, Vec<u8>)>,
}

impl Package {
    pub fn load(dir: &Path) -> Result<Self> {
        let bin = read(dir, "package.bin")?;
        check_header(&bin)?;
        ensure!(
            read(dir, "package.crc32")? == seal(&bin),
            "package.crc32 does not match package.bin"
        );
        let mut package = Self {
            bin,
            files: Vec::new(),
        };
        for (record, file) in FILES {
            let bytes = read(dir, file)?;
            package.check(record, file, &bytes)?;
            package.files.push((file.to_string(), bytes));
        }
        for (record, folder) in SETS {
            let start = package.files.len();
            for name in package.list(folder)? {
                let file = format!("{folder}/{name}");
                let bytes = read(dir, &file)?;
                package.files.push((file, bytes));
            }
            let joined = join(&package.files[start..]);
            package.check(record, &format!("the files of {folder}/"), &joined)?;
        }
        Ok(package)
    }

    /// CRC-32 of `package.bin`, which covers every other checksum.
    pub fn checksum(&self) -> u32 {
        crc32fast::hash(&self.bin)
    }

    pub fn version(&self) -> Version {
        self.record_version(PACKAGE)
    }

    pub fn images_version(&self) -> Version {
        self.record_version(IMAGES)
    }

    /// Replaces images that are already in the package.
    pub fn replace_images(
        &mut self,
        images: Vec<(String, Vec<u8>)>,
        version: Version,
    ) -> Result<()> {
        ensure!(
            version != self.images_version(),
            "the images are already version {version}, the watch would skip them"
        );
        let mut files = self.files.clone();
        for (name, bytes) in images {
            let path = format!("images/{name}");
            let file = files
                .iter_mut()
                .find(|(file, _)| *file == path)
                .with_context(|| format!("{path} is not in the package"))?;
            file.1 = bytes;
        }
        let names = self.list("images")?;
        let joined = join(&files[files.len() - names.len()..]);
        self.files = files;

        let mut record = Vec::with_capacity(RECORD);
        record.extend(version.0.map(u16::to_le_bytes).concat());
        record.extend([0, 0]);
        record.extend(crc32fast::hash(&joined).to_le_bytes());
        record.extend(length(&joined)?.to_le_bytes());
        let start = HEADER + IMAGES * RECORD;
        self.bin[start..start + RECORD].copy_from_slice(&record);
        Ok(())
    }

    /// Writes a new folder. `package.crc32`, which arms the package, goes last.
    pub fn write(&self, dir: &Path) -> Result<()> {
        fs::create_dir(dir).with_context(|| format!("cannot create {}", dir.display()))?;
        for (file, bytes) in &self.files {
            write(dir, file, bytes)?;
        }
        write(dir, "package.bin", &self.bin)?;
        write(dir, "package.crc32", &seal(&self.bin))
    }

    fn record_version(&self, record: usize) -> Version {
        let start = HEADER + record * RECORD;
        let part = |i: usize| u16::from_le_bytes([self.bin[start + i], self.bin[start + i + 1]]);
        Version::new(part(0), part(2), part(4))
    }

    fn check(&self, record: usize, what: &str, bytes: &[u8]) -> Result<()> {
        let start = HEADER + record * RECORD + 8;
        let mut expected = crc32fast::hash(bytes).to_le_bytes().to_vec();
        expected.extend(length(bytes)?.to_le_bytes());
        ensure!(
            self.bin[start..start + 8] == expected,
            "{what} does not match package.bin"
        );
        Ok(())
    }

    /// The names in the `file_list.txt` of a folder, already loaded.
    fn list(&self, folder: &str) -> Result<Vec<String>> {
        let path = format!("{folder}/file_list.txt");
        let (_, bytes) = self
            .files
            .iter()
            .find(|(file, _)| *file == path)
            .with_context(|| format!("{path} is not in the package"))?;
        let text = std::str::from_utf8(bytes).with_context(|| format!("{path} is not text"))?;
        let names = text.lines().map(str::trim).filter(|name| !name.is_empty());
        names
            .map(|name| {
                let plain = !name.contains(['/', '\\']) && name != ".." && name != ".";
                ensure!(plain, "{path}: '{name}' is not a file name");
                Ok(name.to_string())
            })
            .collect()
    }
}

fn check_header(bin: &[u8]) -> Result<()> {
    ensure!(
        bin.len() == BIN_LEN,
        "package.bin has {} bytes, must have {BIN_LEN}",
        bin.len()
    );
    let word = |i: usize| u32::from_le_bytes([bin[i], bin[i + 1], bin[i + 2], bin[i + 3]]);
    ensure!(word(0) == FORMAT, "package format {} is unknown", word(0));
    ensure!(
        word(4) == HARDWARE,
        "package is for hardware revision {}, not {HARDWARE}",
        word(4)
    );
    Ok(())
}

/// The content of `package.crc32`.
fn seal(bin: &[u8]) -> Vec<u8> {
    [crc32fast::hash(bin), BIN_LEN as u32]
        .map(u32::to_le_bytes)
        .concat()
}

fn join(files: &[(String, Vec<u8>)]) -> Vec<u8> {
    files.iter().flat_map(|(_, bytes)| bytes).copied().collect()
}

fn length(bytes: &[u8]) -> Result<u32> {
    u32::try_from(bytes.len()).context("file too large for a package")
}

fn read(dir: &Path, file: &str) -> Result<Vec<u8>> {
    fs::read(dir.join(file)).with_context(|| format!("cannot read {file}"))
}

fn write(dir: &Path, file: &str, bytes: &[u8]) -> Result<()> {
    let path = dir.join(file);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("cannot create {}", parent.display()))?;
    }
    fs::write(&path, bytes).with_context(|| format!("cannot write {}", path.display()))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("rival-package-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).expect("create folder");
            Self(dir)
        }

        /// A small valid package, built without the code under test.
        fn with_package(name: &str) -> Self {
            let folder = Self::new(name);
            let crc = |bytes: &[u8]| crc32fast::hash(bytes);
            let mut bin = [3u32, 6, 0].map(u32::to_le_bytes).concat();
            let mut record = |version: [u16; 3], bytes: &[u8]| {
                bin.extend(version.map(u16::to_le_bytes).concat());
                bin.extend([0, 0]);
                let crc = if bytes.is_empty() { 0 } else { crc(bytes) };
                bin.extend(crc.to_le_bytes());
                bin.extend((bytes.len() as u32).to_le_bytes());
            };
            record([1, 57, 8], &[]);
            for (_, file) in &FILES[..9] {
                folder.put(file, file.as_bytes());
                record([4, 0, 8], file.as_bytes());
            }
            folder.put("fonts/file_list.txt", b"a.ttf\n");
            folder.put("fonts/a.ttf", b"font");
            record([1, 0, 73], b"a.ttf\n");
            record([1, 0, 73], b"font");
            folder.put("images/file_list.txt", b"b.png\r\na.png\r\n");
            folder.put("images/a.png", b"AAA");
            folder.put("images/b.png", b"BB");
            record([1, 0, 22], b"b.png\r\na.png\r\n");
            record([1, 0, 22], b"BBAAA");
            folder.put("package.bin", &bin);
            folder.put(
                "package.crc32",
                &[crc(&bin), 236].map(u32::to_le_bytes).concat(),
            );
            folder
        }

        fn put(&self, file: &str, bytes: &[u8]) {
            let path = self.0.join(file);
            fs::create_dir_all(path.parent().expect("parent")).expect("create folder");
            fs::write(path, bytes).expect("write");
        }

        /// Changes `package.bin` and signs it again.
        fn patch_bin(&self, offset: usize, value: u8) {
            let mut bin = fs::read(self.0.join("package.bin")).expect("read");
            bin[offset] = value;
            self.put("package.bin", &bin);
            let crc = [crc32fast::hash(&bin), bin.len() as u32];
            self.put("package.crc32", &crc.map(u32::to_le_bytes).concat());
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn error(folder: &Folder) -> String {
        format!(
            "{:#}",
            Package::load(&folder.0).expect_err("invalid package")
        )
    }

    #[test]
    fn versions_parse_and_print() {
        let version: Version = "1.0.24".parse().expect("version");
        assert_eq!(version, Version::new(1, 0, 24));
        assert_eq!(version.to_string(), "1.0.24");
        for input in ["", "1.0", "1.0.0.0", "1.0.x", "1.0.65536", "999.999.999"] {
            assert!(input.parse::<Version>().is_err(), "{input}");
        }
    }

    #[test]
    fn loads_a_valid_package() {
        let folder = Folder::with_package("valid");
        let package = Package::load(&folder.0).expect("valid package");
        assert_eq!(package.version(), Version::new(1, 57, 8));
        assert_eq!(package.images_version(), Version::new(1, 0, 22));
        let bin = fs::read(folder.0.join("package.bin")).expect("read");
        assert_eq!(package.checksum(), crc32fast::hash(&bin));
    }

    #[test]
    fn rejects_any_changed_or_missing_file() {
        for (i, file) in [
            "mtk/fw.rom",
            "fonts/a.ttf",
            "images/a.png",
            "images/file_list.txt",
        ]
        .into_iter()
        .enumerate()
        {
            let folder = Folder::with_package(&format!("changed-{i}"));
            folder.put(file, b"changed");
            assert!(Package::load(&folder.0).is_err(), "{file} changed");
            let folder = Folder::with_package(&format!("missing-{i}"));
            fs::remove_file(folder.0.join(file)).expect("remove");
            assert!(error(&folder).contains(file), "{file} missing");
        }
        let folder = Folder::with_package("no-crc");
        fs::remove_file(folder.0.join("package.crc32")).expect("remove");
        assert!(error(&folder).contains("package.crc32"));
        let folder = Folder::with_package("bad-crc");
        folder.put("package.crc32", &[0; 8]);
        assert!(error(&folder).contains("package.crc32"));
    }

    #[test]
    fn rejects_other_formats_and_hardware() {
        let folder = Folder::with_package("format");
        folder.patch_bin(0, 2);
        assert!(error(&folder).contains("format 2"));
        let folder = Folder::with_package("hardware");
        folder.patch_bin(4, 5);
        assert!(error(&folder).contains("hardware revision 5"));
    }

    #[test]
    fn file_lists_cannot_leave_the_package() {
        for (i, name) in ["../a", "/etc/hosts", "a/b", ".."].into_iter().enumerate() {
            let folder = Folder::with_package(&format!("escape-{i}"));
            folder.put("images/file_list.txt", name.as_bytes());
            let mut bin = fs::read(folder.0.join("package.bin")).expect("read");
            let record = HEADER + 12 * RECORD;
            bin[record + 8..record + 12]
                .copy_from_slice(&crc32fast::hash(name.as_bytes()).to_le_bytes());
            bin[record + 12..record + 16].copy_from_slice(&(name.len() as u32).to_le_bytes());
            folder.put("package.bin", &bin);
            folder.patch_bin(8, 0);
            assert!(error(&folder).contains("not a file name"), "{name}");
        }
    }

    #[test]
    fn replacing_an_image_touches_only_the_images_record() {
        let folder = Folder::with_package("replace");
        let official = Package::load(&folder.0).expect("valid package");
        let mut package = official.clone();
        let images = vec![("a.png".to_string(), b"new image".to_vec())];
        package
            .replace_images(images, Version::new(1, 0, 24))
            .expect("replace");
        assert_eq!(package.images_version(), Version::new(1, 0, 24));
        let record = HEADER + IMAGES * RECORD;
        assert_eq!(package.bin[..record], official.bin[..record]);

        let out = Folder::new("replace-out");
        let dir = out.0.join("update");
        package.write(&dir).expect("write");
        assert_eq!(Package::load(&dir).expect("valid package"), package);
        assert_eq!(
            fs::read(dir.join("images/a.png")).expect("read"),
            b"new image"
        );
        assert_eq!(fs::read(dir.join("images/b.png")).expect("read"), b"BB");
        assert!(package.write(&dir).is_err(), "existing folder");
    }

    #[test]
    fn replacing_needs_a_new_version_and_known_images() {
        let folder = Folder::with_package("refuse");
        let mut package = Package::load(&folder.0).expect("valid package");
        let same = package.images_version();
        assert!(package.replace_images(Vec::new(), same).is_err());
        let unknown = vec![("c.png".to_string(), Vec::new())];
        let version = Version::new(1, 0, 24);
        assert!(package.replace_images(unknown, version).is_err());
        assert_eq!(package, Package::load(&folder.0).expect("unchanged"));
    }
}
