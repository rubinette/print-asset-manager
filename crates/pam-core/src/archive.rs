//! Models inside ZIP archives, indexed without unpacking them. Model sites
//! hand out downloads as ZIPs (`files/*.stl`, `images/`, `README.txt`), so a
//! ZIP in a library acts as a folder: an entry is indexed at the virtual path
//! `<zip rel path>/<entry name>`, e.g. `downloads/benchy.zip/files/benchy.stl`.
//! Only models directly inside a ZIP on disk count, not ZIPs inside ZIPs.
//!
//! [`ModelSource`] is where a model's bytes come from, a plain file or an
//! archive entry; loaders, hashing and print info read through it.

use std::fs::File;
use std::io::{BufReader, Cursor, Read, Seek};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use sha2::{Digest, Sha256};
use zip::ZipArchive;

use crate::error::{Error, Result};
use crate::hash::{file_sha256, sha256_reader};
use crate::mesh::AssetFormat;
use crate::sidecar::{find_named_sidecars, find_sidecars, find_sidecars_in, EntryTree, Sidecars};

/// Entries bigger than this are not read into memory.
const MAX_ENTRY_BYTES: u64 = 1 << 30;
/// Sidecar images and documents bigger than this are not extracted.
const MAX_SIDECAR_BYTES: u64 = 32 << 20;
/// Extracted files are deleted once untouched for this long.
pub const EXTRACTED_KEEP: Duration = Duration::from_secs(7 * 24 * 3600);

/// Something readable and seekable, as zip and model readers need.
pub trait ReadSeek: Read + Seek + Send {}
impl<T: Read + Seek + Send> ReadSeek for T {}

pub fn is_archive(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("zip"))
}

/// Split a library-relative path at its first `.zip` folder component:
/// `a/thing.zip/files/x.stl` → `("a/thing.zip", "files/x.stl")`. The ZIP may
/// still turn out to be a real folder named `*.zip`; [`ModelSource::new`]
/// checks.
pub fn split_archive_path(rel: &str) -> Option<(&str, &str)> {
    archive_splits(rel).next()
}

/// Every way to split `rel` at a `.zip` folder component, outermost first.
fn archive_splits(rel: &str) -> impl Iterator<Item = (&str, &str)> {
    rel.match_indices('/').filter_map(move |(i, _)| {
        let component = rel[..i].rsplit('/').next().unwrap_or_default();
        let entry = &rel[i + 1..];
        // Bytes, not a `str` slice: the cut may fall inside a character.
        let bytes = component.as_bytes();
        let is_zip = bytes.len() > 4 && bytes[bytes.len() - 4..].eq_ignore_ascii_case(b".zip");
        (is_zip && !entry.is_empty()).then(|| (&rel[..i], entry))
    })
}

/// Where a model's bytes come from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModelSource {
    File(PathBuf),
    /// An entry of a ZIP file, by its `/`-separated name.
    Archived {
        archive: PathBuf,
        entry: String,
    },
}

impl ModelSource {
    /// The source of the asset at `rel` in the library at `root`.
    pub fn new(root: &Path, rel: &str) -> Self {
        for (zip, entry) in archive_splits(rel) {
            let archive = root.join(zip);
            if archive.is_file() {
                return Self::Archived {
                    archive,
                    entry: entry.to_string(),
                };
            }
        }
        Self::File(root.join(rel))
    }

    pub fn is_archived(&self) -> bool {
        matches!(self, Self::Archived { .. })
    }

    /// The file on disk: the model itself, or the ZIP holding it.
    pub fn disk_path(&self) -> &Path {
        match self {
            Self::File(path) => path,
            Self::Archived { archive, .. } => archive,
        }
    }

    /// For messages: the file, or `<zip>/<entry>`.
    pub fn display_path(&self) -> PathBuf {
        match self {
            Self::File(path) => path.clone(),
            Self::Archived { archive, entry } => archive.join(entry),
        }
    }

    pub fn format(&self) -> Option<AssetFormat> {
        AssetFormat::from_path(&self.display_path())
    }

    /// The model's bytes as a seekable reader. An archive entry is
    /// decompressed into memory.
    pub fn reader(&self) -> Result<Box<dyn ReadSeek>> {
        match self {
            Self::File(path) => Ok(Box::new(BufReader::new(File::open(path)?))),
            Self::Archived { archive, entry } => Ok(Box::new(Cursor::new(read_entry(
                archive,
                entry,
                MAX_ENTRY_BYTES,
            )?))),
        }
    }

    pub fn sha256(&self) -> Result<[u8; 32]> {
        match self {
            Self::File(path) => file_sha256(path),
            Self::Archived { archive, entry } => {
                let mut zip = open_zip(archive)?;
                let index = entry_index(&mut zip, entry)?;
                let sha = sha256_reader(zip.by_index(index)?)?;
                Ok(sha)
            }
        }
    }

    /// Size and mtime as a scan records them: an entry's uncompressed size
    /// and its ZIP's mtime.
    pub fn stat(&self) -> Option<(u64, i64)> {
        match self {
            Self::File(path) => {
                let meta = std::fs::metadata(path).ok()?;
                Some((meta.len(), mtime_ns(&meta)))
            }
            Self::Archived { archive, entry } => {
                let mtime = mtime_ns(&std::fs::metadata(archive).ok()?);
                let mut zip = open_zip(archive).ok()?;
                let index = entry_index(&mut zip, entry).ok()?;
                let size = zip.by_index_raw(index).ok()?.size();
                Some((size, mtime))
            }
        }
    }

    /// A path to hand to other apps: the file itself, or a copy of the
    /// entry extracted to the cache (the ZIP is left as it is).
    pub fn local_path(&self) -> Result<PathBuf> {
        match self {
            Self::File(path) => Ok(path.clone()),
            Self::Archived { archive, entry } => extract_entry(archive, entry, MAX_ENTRY_BYTES),
        }
    }

    /// Images and documents that go with the model (see [`find_sidecars`]).
    /// For an archive entry: those in the archive, extracted to the cache,
    /// then those beside the ZIP on disk.
    pub fn sidecars(&self) -> Sidecars {
        match self {
            Self::File(path) => find_sidecars(path),
            Self::Archived { archive, entry } => archive_sidecars(archive, entry),
        }
    }
}

/// A model entry found in an archive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArchivedModel {
    /// `/`-separated entry name.
    pub entry: String,
    pub format: AssetFormat,
    /// Uncompressed size.
    pub size: u64,
}

/// The model files in a ZIP, reading only its directory. Skips folders,
/// encrypted entries, macOS `__MACOSX` resource forks, hidden files and
/// names that would leave the archive (`../x.stl`).
pub fn list_models(archive: &Path) -> Result<Vec<ArchivedModel>> {
    let mut zip = open_zip(archive)?;
    let mut models = Vec::new();
    for i in 0..zip.len() {
        let Ok(file) = zip.by_index_raw(i) else {
            continue;
        };
        if file.is_dir() || file.encrypted() {
            continue;
        }
        let Some(entry) = clean_name(file.name()) else {
            continue;
        };
        let Some(format) = AssetFormat::from_path(Path::new(&entry)) else {
            continue;
        };
        models.push(ArchivedModel {
            entry,
            format,
            size: file.size(),
        });
    }
    Ok(models)
}

/// `name` with `/` separators, or `None` for entries that aren't worth
/// indexing or would escape a folder they are extracted into.
fn clean_name(name: &str) -> Option<String> {
    let name = name.replace('\\', "/");
    let path = Path::new(&name);
    let ok = path.components().all(|c| match c {
        Component::Normal(part) => part
            .to_str()
            .is_some_and(|s| !s.starts_with('.') && s != "__MACOSX"),
        _ => false,
    });
    (ok && !name.ends_with('/')).then_some(name)
}

fn open_zip(archive: &Path) -> Result<ZipArchive<BufReader<File>>> {
    Ok(ZipArchive::new(BufReader::new(File::open(archive)?))?)
}

/// Index of the entry whose cleaned name is `entry`.
fn entry_index<R: Read + Seek>(zip: &mut ZipArchive<R>, entry: &str) -> Result<usize> {
    if let Some(i) = zip.index_for_name(entry) {
        return Ok(i);
    }
    (0..zip.len())
        .find(|&i| {
            zip.name_for_index(i)
                .is_some_and(|n| clean_name(n).as_deref() == Some(entry))
        })
        .ok_or_else(|| Error::Message(format!("{entry} is no longer in the archive")))
}

fn read_entry(archive: &Path, entry: &str, limit: u64) -> Result<Vec<u8>> {
    let mut zip = open_zip(archive)?;
    let index = entry_index(&mut zip, entry)?;
    let file = zip.by_index(index)?;
    if file.size() > limit {
        return Err(Error::Message(format!("{entry} is too large to read")));
    }
    let mut bytes = Vec::with_capacity(file.size() as usize);
    file.take(limit).read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// The cache folder an archive's entries are extracted into: one per ZIP
/// path and mtime, so a changed ZIP never hands out stale copies.
fn extract_dir(archive: &Path) -> PathBuf {
    let mtime = std::fs::metadata(archive)
        .map(|m| mtime_ns(&m))
        .unwrap_or(0);
    let mut hasher = Sha256::new();
    hasher.update(archive.to_string_lossy().as_bytes());
    hasher.update(mtime.to_le_bytes());
    let key = crate::paths::hex_sha256(&hasher.finalize()[..8]);
    crate::paths::extracted_dir().join(key)
}

/// Copy `entry` out of `archive` into the cache, keeping its folders and
/// name, and return where. A copy already there is reused.
fn extract_entry(archive: &Path, entry: &str, limit: u64) -> Result<PathBuf> {
    extract_entry_to(&extract_dir(archive), archive, entry, limit)
}

fn extract_entry_to(dir: &Path, archive: &Path, entry: &str, limit: u64) -> Result<PathBuf> {
    let clean = clean_name(entry).ok_or_else(|| Error::Message(format!("bad entry {entry}")))?;
    let dest = dir.join(&clean);
    if dest.is_file() {
        // Touch the folder so pruning keeps copies still in use.
        let _ = File::open(dir).and_then(|d| d.set_modified(SystemTime::now()));
        return Ok(dest);
    }
    let bytes = read_entry(archive, entry, limit)?;
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = dest.with_extension(format!("part{}", std::process::id()));
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, &dest)?;
    Ok(dest)
}

fn archive_sidecars(archive: &Path, entry: &str) -> Sidecars {
    archive_sidecars_to(&extract_dir(archive), archive, entry)
}

fn archive_sidecars_to(dir: &Path, archive: &Path, entry: &str) -> Sidecars {
    let names = open_zip(archive)
        .map(|zip| zip.file_names().filter_map(clean_name).collect::<Vec<_>>())
        .unwrap_or_default();
    let found = find_sidecars_in(
        &EntryTree::new(names.iter().map(String::as_str)),
        Path::new(entry),
    );
    let extract = |paths: Vec<PathBuf>| -> Vec<PathBuf> {
        paths
            .iter()
            .filter_map(|p| {
                let name = p.to_str()?.replace('\\', "/");
                extract_entry_to(dir, archive, &name, MAX_SIDECAR_BYTES).ok()
            })
            .collect()
    };
    let readme_name = found.readme.clone();
    let mut out = Sidecars {
        images: extract(found.images),
        docs: extract(found.docs),
        readme: None,
    };
    out.readme = readme_name
        .map(|p| dir.join(p))
        .filter(|p| out.docs.contains(p));
    // Photos or a README kept beside the ZIP and named after it.
    let beside = find_named_sidecars(archive);
    for image in beside.images {
        if out.images.len() < crate::sidecar::MAX_IMAGES {
            out.images.push(image);
        }
    }
    for doc in beside.docs {
        if out.docs.len() < crate::sidecar::MAX_DOCS {
            out.docs.push(doc);
        }
    }
    if out.readme.is_none() {
        out.readme = beside.readme.filter(|p| out.docs.contains(p));
    }
    out
}

/// Delete extracted copies not used for [`EXTRACTED_KEEP`]. Run it off the
/// UI thread; errors are ignored.
pub fn prune_extracted() {
    let Ok(entries) = std::fs::read_dir(crate::paths::extracted_dir()) else {
        return;
    };
    let now = SystemTime::now();
    for entry in entries.flatten() {
        let stale = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| now.duration_since(t).ok())
            .is_some_and(|age| age > EXTRACTED_KEEP);
        if stale {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

pub(crate) fn mtime_ns(meta: &std::fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos() as i64)
        .unwrap_or(0)
}

/// Write a ZIP of `(name, bytes)` entries (used by tests).
#[cfg(test)]
pub(crate) fn write_test_zip(dest: &Path, entries: &[(&str, &[u8])]) {
    use std::io::Write as _;
    let mut zip = zip::ZipWriter::new(File::create(dest).unwrap());
    let opts = zip::write::SimpleFileOptions::default();
    for (name, bytes) in entries {
        if name.ends_with('/') {
            zip.add_directory(*name, opts).unwrap();
        } else {
            zip.start_file(*name, opts).unwrap();
            zip.write_all(bytes).unwrap();
        }
    }
    zip.finish().unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::load::{extract_3mf_thumbnail_from, load_mesh_from};
    use crate::print_info::read_3mf_print_info_from;

    const STL: &[u8] = b"solid t\nfacet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 1 0 0\nvertex 0 1 0\nendloop\nendfacet\nendsolid t\n";

    fn cube_3mf(dir: &Path) -> Vec<u8> {
        let path = dir.join("cube.3mf");
        crate::load::write_3mf_cube(&path, true).unwrap();
        std::fs::read(path).unwrap()
    }

    #[test]
    fn split_archive_path_finds_the_first_zip_folder() {
        assert_eq!(
            split_archive_path("a/Thing.ZIP/files/x.stl"),
            Some(("a/Thing.ZIP", "files/x.stl"))
        );
        assert_eq!(
            split_archive_path("thing.zip/x.stl"),
            Some(("thing.zip", "x.stl"))
        );
        assert_eq!(split_archive_path("a/b/x.stl"), None);
        assert_eq!(split_archive_path("a/thing.zip"), None);
        assert_eq!(split_archive_path("a/.zip/x.stl"), None);
        assert_eq!(split_archive_path("a/thing.zip/"), None);
        assert_eq!(split_archive_path("中文/model.stl"), None);
        assert_eq!(
            split_archive_path("中文/下載.zip/檔案/模型.stl"),
            Some(("中文/下載.zip", "檔案/模型.stl"))
        );
    }

    #[test]
    fn list_models_skips_folders_resource_forks_hidden_and_escaping_names() {
        let tmp = tempfile::tempdir().unwrap();
        let zip = tmp.path().join("thing.zip");
        write_test_zip(
            &zip,
            &[
                ("files/", b""),
                ("files/part.stl", STL),
                ("files\\win.STL", STL),
                ("__MACOSX/files/._part.stl", b"junk"),
                ("files/.hidden.stl", STL),
                ("../escape.stl", STL),
                ("images/photo.jpg", b"jpg"),
                ("nested.zip", b"zip"),
            ],
        );
        let models = list_models(&zip).unwrap();
        let names: Vec<_> = models.iter().map(|m| m.entry.as_str()).collect();
        assert_eq!(names, ["files/part.stl", "files/win.STL"]);
        assert_eq!(models[0].size, STL.len() as u64);
        assert_eq!(models[0].format, AssetFormat::Stl);
        assert!(list_models(&tmp.path().join("missing.zip")).is_err());
    }

    #[test]
    fn archived_models_load_hash_and_stat_like_files() {
        let tmp = tempfile::tempdir().unwrap();
        let cube = cube_3mf(tmp.path());
        let zip = tmp.path().join("thing.zip");
        write_test_zip(&zip, &[("a/tri.stl", STL), ("b\\cube.3mf", &cube)]);

        let stl = ModelSource::new(tmp.path(), "thing.zip/a/tri.stl");
        assert!(stl.is_archived());
        assert_eq!(stl.disk_path(), zip);
        assert_eq!(load_mesh_from(&stl).unwrap().triangle_count(), 1);
        let loose = tmp.path().join("tri.stl");
        std::fs::write(&loose, STL).unwrap();
        assert_eq!(stl.sha256().unwrap(), file_sha256(&loose).unwrap());
        let zip_mtime = mtime_ns(&std::fs::metadata(&zip).unwrap());
        assert_eq!(stl.stat(), Some((STL.len() as u64, zip_mtime)));

        // Found by its cleaned name though stored with a backslash.
        let threemf = ModelSource::new(tmp.path(), "thing.zip/b/cube.3mf");
        assert_eq!(load_mesh_from(&threemf).unwrap().triangle_count(), 12);
        assert!(extract_3mf_thumbnail_from(&threemf).unwrap().is_some());
        assert!(read_3mf_print_info_from(&threemf).unwrap().is_empty());

        let gone = ModelSource::new(tmp.path(), "thing.zip/a/missing.stl");
        assert!(load_mesh_from(&gone).is_err());
        assert!(gone.sha256().is_err());
        assert_eq!(gone.stat(), None);
    }

    #[test]
    fn a_folder_named_like_a_zip_is_a_folder() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::create_dir(tmp.path().join("odd.zip")).unwrap();
        std::fs::write(tmp.path().join("odd.zip/x.stl"), STL).unwrap();
        let source = ModelSource::new(tmp.path(), "odd.zip/x.stl");
        assert_eq!(source, ModelSource::File(tmp.path().join("odd.zip/x.stl")));
        assert_eq!(load_mesh_from(&source).unwrap().triangle_count(), 1);
        write_test_zip(&tmp.path().join("odd.zip/real.zip"), &[("y.stl", STL)]);
        let inner = ModelSource::new(tmp.path(), "odd.zip/real.zip/y.stl");
        assert_eq!(inner.disk_path(), tmp.path().join("odd.zip/real.zip"));
        assert_eq!(load_mesh_from(&inner).unwrap().triangle_count(), 1);
    }

    #[test]
    fn entries_extract_once_into_their_own_folders() {
        let tmp = tempfile::tempdir().unwrap();
        let zip = tmp.path().join("thing.zip");
        write_test_zip(&zip, &[("files/tri.stl", STL)]);
        let out = tmp.path().join("out");
        let path = extract_entry_to(&out, &zip, "files/tri.stl", MAX_ENTRY_BYTES).unwrap();
        assert_eq!(path, out.join("files/tri.stl"));
        assert_eq!(std::fs::read(&path).unwrap(), STL);
        // Reused, not read again.
        std::fs::write(&path, b"kept").unwrap();
        let again = extract_entry_to(&out, &zip, "files/tri.stl", MAX_ENTRY_BYTES).unwrap();
        assert_eq!(std::fs::read(again).unwrap(), b"kept");
        assert!(extract_entry_to(&out, &zip, "../x.stl", MAX_ENTRY_BYTES).is_err());
        assert!(extract_entry_to(&out, &zip, "files/tri.stl", 4).is_ok());
        assert!(extract_entry_to(&out, &zip, "files/none.stl", 4).is_err());
    }

    #[test]
    fn sidecars_come_from_inside_the_zip_then_beside_it() {
        let tmp = tempfile::tempdir().unwrap();
        let zip = tmp.path().join("benchy.zip");
        write_test_zip(
            &zip,
            &[
                ("benchy/files/benchy.stl", STL),
                ("benchy/images/side.jpg", b"jpg"),
                ("benchy/README.txt", b"Print at 0.2"),
                ("benchy/LICENSE.txt", b"CC-BY"),
                ("benchy/other/notes.png", b"png"),
            ],
        );
        std::fs::write(tmp.path().join("benchy-mine.jpg"), b"jpg").unwrap();
        std::fs::write(tmp.path().join("unrelated.pdf"), b"pdf").unwrap();
        let out = tmp.path().join("out");
        let found = archive_sidecars_to(&out, &zip, "benchy/files/benchy.stl");
        assert_eq!(
            found.images,
            [
                out.join("benchy/images/side.jpg"),
                tmp.path().join("benchy-mine.jpg")
            ]
        );
        assert_eq!(
            found.docs,
            [
                out.join("benchy/README.txt"),
                out.join("benchy/LICENSE.txt")
            ]
        );
        assert_eq!(found.readme, Some(out.join("benchy/README.txt")));
        assert_eq!(
            std::fs::read(out.join("benchy/README.txt")).unwrap(),
            b"Print at 0.2"
        );
    }
}
