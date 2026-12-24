//! Apps that can open a model: slicers and other 3D apps that tell the system
//! they handle STL / 3MF / OBJ. On macOS that is the document types in each
//! app bundle's `Info.plist`; on Linux, the `MimeType` of desktop entries
//! (which covers distro packages, Flatpaks, Snaps and integrated AppImages).

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::error::{Error, Result};
use crate::mesh::AssetFormat;

/// Our own bundle / desktop entry, left out of the list.
const OWN_BUNDLE_ID: &str = "dev.print-asset-manager.print-asset-manager";
const OWN_DESKTOP_ID: &str = "print-asset-manager.desktop";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenerApp {
    /// Stable across runs: the bundle path on macOS, the desktop file ID on Linux.
    pub id: String,
    pub name: String,
    formats: Formats,
    launch: Launch,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Formats {
    stl: bool,
    obj: bool,
    three_mf: bool,
}

impl Formats {
    fn any(self) -> bool {
        self.stl || self.obj || self.three_mf
    }

    fn add(&mut self, format: AssetFormat) {
        match format {
            AssetFormat::Stl => self.stl = true,
            AssetFormat::Obj => self.obj = true,
            AssetFormat::ThreeMf => self.three_mf = true,
        }
    }

    fn has(self, format: AssetFormat) -> bool {
        match format {
            AssetFormat::Stl => self.stl,
            AssetFormat::Obj => self.obj,
            AssetFormat::ThreeMf => self.three_mf,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Launch {
    /// A macOS `.app`, launched with `open -a`.
    Bundle(PathBuf),
    /// A desktop entry's `Exec` line, already split into arguments.
    Exec { args: Vec<String> },
}

impl OpenerApp {
    /// Whether the app says it opens this format.
    pub fn opens(&self, format: AssetFormat) -> bool {
        self.formats.has(format)
    }

    /// Open `path` with this app. Returns once the app is launching; the
    /// app itself keeps running on its own.
    pub fn open(&self, path: &Path) -> Result<()> {
        match &self.launch {
            Launch::Bundle(app) => {
                let status = Command::new("open").arg("-a").arg(app).arg(path).status()?;
                if status.success() {
                    Ok(())
                } else {
                    Err(Error::Message(format!(
                        "failed to open {} with {}: {status}",
                        path.display(),
                        self.name
                    )))
                }
            }
            Launch::Exec { args } => {
                let args = exec_args(args, path);
                let (program, rest) = args
                    .split_first()
                    .ok_or_else(|| Error::Message(format!("{}: empty Exec line", self.name)))?;
                let mut child = Command::new(program)
                    .args(rest)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()?;
                // Reap it when it exits, so it doesn't linger as a zombie.
                std::thread::spawn(move || child.wait());
                Ok(())
            }
        }
    }
}

/// Apps installed on this system that open at least one model format, sorted
/// by name. Reads a few hundred small files; call it off the UI thread.
pub fn installed_apps() -> Vec<OpenerApp> {
    let mut apps = if cfg!(target_os = "macos") {
        macos_apps(&macos_app_dirs())
    } else {
        desktop_apps(&desktop_entry_dirs())
    };
    apps.sort_by_cached_key(|app| app.name.to_lowercase());
    apps
}

// ---- macOS -----------------------------------------------------------------

fn macos_app_dirs() -> Vec<PathBuf> {
    let mut dirs = vec![PathBuf::from("/Applications")];
    if let Some(home) = std::env::var_os("HOME") {
        dirs.push(PathBuf::from(home).join("Applications"));
    }
    dirs.push(PathBuf::from("/System/Applications"));
    dirs
}

/// `.app` bundles directly in `dirs` and one folder down (e.g.
/// `/Applications/Utilities`, `/Applications/Original Prusa Drivers`).
fn macos_apps(dirs: &[PathBuf]) -> Vec<OpenerApp> {
    let mut apps = Vec::new();
    let mut seen = HashSet::new();
    for dir in dirs {
        for path in read_dir_paths(dir) {
            if is_app_bundle(&path) {
                push_bundle(&path, &mut apps, &mut seen);
            } else if path.is_dir() {
                for inner in read_dir_paths(&path) {
                    if is_app_bundle(&inner) {
                        push_bundle(&inner, &mut apps, &mut seen);
                    }
                }
            }
        }
    }
    apps
}

fn read_dir_paths(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .map(|entries| entries.flatten().map(|e| e.path()).collect())
        .unwrap_or_default()
}

fn is_app_bundle(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("app"))
}

fn push_bundle(path: &Path, apps: &mut Vec<OpenerApp>, seen: &mut HashSet<String>) {
    let Some(app) = bundle_app(path) else { return };
    if seen.insert(app.name.clone()) {
        apps.push(app);
    }
}

fn bundle_app(path: &Path) -> Option<OpenerApp> {
    let info = plist::Value::from_file(path.join("Contents/Info.plist")).ok()?;
    let info = info.as_dictionary()?;
    let text = |key: &str| info.get(key).and_then(|v| v.as_string());
    if text("CFBundleIdentifier") == Some(OWN_BUNDLE_ID) {
        return None;
    }
    let formats = bundle_formats(info);
    if !formats.any() {
        return None;
    }
    let name = text("CFBundleDisplayName")
        .or_else(|| text("CFBundleName"))
        .filter(|n| !n.trim().is_empty())
        .map(str::to_string)
        .or_else(|| Some(path.file_stem()?.to_string_lossy().into_owned()))?;
    Some(OpenerApp {
        id: path.to_string_lossy().into_owned(),
        name,
        formats,
        launch: Launch::Bundle(path.to_path_buf()),
    })
}

/// Formats in `CFBundleDocumentTypes`, by extension or content type.
fn bundle_formats(info: &plist::Dictionary) -> Formats {
    let mut formats = Formats::default();
    let types = info
        .get("CFBundleDocumentTypes")
        .and_then(|v| v.as_array())
        .map(Vec::as_slice)
        .unwrap_or_default();
    let strings = |doc: &plist::Dictionary, key: &str| -> Vec<String> {
        doc.get(key)
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_string())
                    .map(str::to_ascii_lowercase)
                    .collect()
            })
            .unwrap_or_default()
    };
    for doc in types.iter().filter_map(|v| v.as_dictionary()) {
        for ext in strings(doc, "CFBundleTypeExtensions") {
            if let Some(format) = AssetFormat::from_path(Path::new(&format!("x.{ext}"))) {
                formats.add(format);
            }
        }
        for uti in strings(doc, "LSItemContentTypes") {
            if let Some(format) = uti_format(&uti) {
                formats.add(format);
            }
        }
    }
    formats
}

fn uti_format(uti: &str) -> Option<AssetFormat> {
    match uti {
        "public.standard-tesselated-geometry-format" => Some(AssetFormat::Stl),
        "public.geometry-definition-format" => Some(AssetFormat::Obj),
        _ if uti.ends_with(".3mf") || uti.ends_with("-3mf") => Some(AssetFormat::ThreeMf),
        _ if uti.ends_with(".stl") || uti.ends_with("-stl") => Some(AssetFormat::Stl),
        _ => None,
    }
}

// ---- Linux (XDG desktop entries) -------------------------------------------

/// `applications` folders in XDG precedence order, then Flatpak and Snap
/// export folders in case the session's `XDG_DATA_DIRS` leaves them out.
fn desktop_entry_dirs() -> Vec<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let data_home = std::env::var_os("XDG_DATA_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| home.as_ref().map(|h| h.join(".local/share")));
    let data_dirs = std::env::var("XDG_DATA_DIRS")
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    let mut dirs: Vec<PathBuf> = data_home.into_iter().collect();
    dirs.extend(
        data_dirs
            .split(':')
            .filter(|d| !d.is_empty())
            .map(PathBuf::from),
    );
    if let Some(home) = &home {
        dirs.push(home.join(".local/share/flatpak/exports/share"));
    }
    dirs.push("/var/lib/flatpak/exports/share".into());
    dirs.push("/var/lib/snapd/desktop".into());
    let mut seen = HashSet::new();
    dirs.into_iter()
        .map(|d| d.join("applications"))
        .filter(|d| seen.insert(d.clone()))
        .collect()
}

/// Desktop entries that open a model format. An ID found in an earlier
/// folder shadows later ones, even when that entry is hidden.
fn desktop_apps(dirs: &[PathBuf]) -> Vec<OpenerApp> {
    let mut seen_ids = HashSet::new();
    let mut seen_names = HashSet::new();
    let mut apps = Vec::new();
    for dir in dirs {
        for entry in walkdir::WalkDir::new(dir)
            .follow_links(true)
            .max_depth(4)
            .into_iter()
            .flatten()
        {
            let path = entry.path();
            if !entry.file_type().is_file()
                || path.extension().and_then(|e| e.to_str()) != Some("desktop")
            {
                continue;
            }
            let Ok(rel) = path.strip_prefix(dir) else {
                continue;
            };
            let id = rel.to_string_lossy().replace('/', "-");
            if !seen_ids.insert(id.clone()) || id == OWN_DESKTOP_ID {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(path) else {
                continue;
            };
            if let Some(app) = parse_desktop_entry(&id, path, &text) {
                if seen_names.insert(app.name.clone()) {
                    apps.push(app);
                }
            }
        }
    }
    apps
}

fn parse_desktop_entry(id: &str, file: &Path, text: &str) -> Option<OpenerApp> {
    let mut in_entry = false;
    let (mut name, mut exec, mut mime, mut try_exec) = (None, None, None, None);
    let (mut is_app, mut hidden) = (false, false);
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim();
        match key.trim() {
            "Type" => is_app = value == "Application",
            "Name" => name = Some(unescape(value)),
            "Exec" => exec = Some(unescape(value)),
            "TryExec" => try_exec = Some(unescape(value)),
            "MimeType" => mime = Some(value.to_string()),
            // Not `NoDisplay`: that only keeps a MIME handler out of app menus.
            "Hidden" => hidden = value == "true",
            _ => {}
        }
    }
    if !is_app || hidden {
        return None;
    }
    let mut formats = Formats::default();
    for mime_type in mime?.split(';').map(str::trim) {
        if let Some(format) = mime_format(mime_type) {
            formats.add(format);
        }
    }
    if !formats.any() {
        return None;
    }
    if try_exec.is_some_and(|t| !program_exists(&t)) {
        return None;
    }
    let name = name.filter(|n| !n.is_empty())?;
    let args = split_exec(&exec?)?
        .into_iter()
        .map(|arg| {
            // %c and %k are known now; the file codes are filled in at launch.
            arg.replace("%c", &name)
                .replace("%k", &file.to_string_lossy())
        })
        .collect();
    Some(OpenerApp {
        id: id.to_string(),
        name,
        formats,
        launch: Launch::Exec { args },
    })
}

fn mime_format(mime: &str) -> Option<AssetFormat> {
    match mime.to_ascii_lowercase().as_str() {
        "model/stl"
        | "model/x.stl-binary"
        | "model/x.stl-ascii"
        | "application/sla"
        | "application/vnd.ms-pki.stl" => Some(AssetFormat::Stl),
        "model/3mf"
        | "application/vnd.ms-3mfdocument"
        | "application/vnd.ms-package.3dmanufacturing-3dmodel+xml" => Some(AssetFormat::ThreeMf),
        "model/obj"
        | "application/prs.wavefront-obj"
        | "text/x-wavefront-obj"
        | "model/x-wavefront-obj" => Some(AssetFormat::Obj),
        _ => None,
    }
}

/// Desktop entry string escapes (`\s`, `\n`, `\t`, `\r`, `\\`).
fn unescape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('s') => out.push(' '),
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}

/// Split an `Exec` value into arguments: whitespace separates them, double
/// quotes group them, and inside quotes a backslash escapes the next char.
/// `None` for an unterminated quote.
fn split_exec(exec: &str) -> Option<Vec<String>> {
    let mut args = Vec::new();
    let mut current = String::new();
    let (mut quoted, mut started) = (false, false);
    let mut chars = exec.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                quoted = !quoted;
                started = true;
            }
            '\\' if quoted => current.push(chars.next()?),
            c if c.is_whitespace() && !quoted => {
                if started {
                    args.push(std::mem::take(&mut current));
                    started = false;
                }
            }
            c => {
                current.push(c);
                started = true;
            }
        }
    }
    if quoted {
        return None;
    }
    if started {
        args.push(current);
    }
    Some(args)
}

/// Fill in the file field codes (`%f %F %u %U`) with `path`, drop the other
/// codes, and append `path` when the line has no file code at all.
fn exec_args(args: &[String], path: &Path) -> Vec<String> {
    let file = path.to_string_lossy();
    let mut used_file = false;
    let mut out = Vec::with_capacity(args.len() + 1);
    for arg in args {
        let mut rendered = String::with_capacity(arg.len());
        let mut dropped_code = false;
        let mut chars = arg.chars();
        while let Some(c) = chars.next() {
            if c != '%' {
                rendered.push(c);
                continue;
            }
            match chars.next() {
                Some('%') => rendered.push('%'),
                Some('f' | 'F' | 'u' | 'U') => {
                    rendered.push_str(&file);
                    used_file = true;
                }
                _ => dropped_code = true,
            }
        }
        // A lone `%i` / `%d` etc. disappears instead of leaving an empty arg.
        if !(rendered.is_empty() && dropped_code) {
            out.push(rendered);
        }
    }
    if !used_file {
        out.push(file.into_owned());
    }
    out
}

fn program_exists(program: &str) -> bool {
    let program = Path::new(program);
    if program.is_absolute() {
        return program.is_file();
    }
    std::env::var_os("PATH")
        .is_some_and(|paths| std::env::split_paths(&paths).any(|dir| dir.join(program).is_file()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ORCA: &str = "\
[Desktop Entry]
Name=OrcaSlicer
GenericName=3D Printing Software
Exec=/usr/bin/flatpak run --branch=stable --command=entrypoint --file-forwarding io.github.softfever.OrcaSlicer @@ %U @@
Icon=io.github.softfever.OrcaSlicer
Type=Application
MimeType=model/stl;model/3mf;application/vnd.ms-3mfdocument;application/prs.wavefront-obj;x-scheme-handler/orcaslicer;

[Desktop Action Gcodeviewer]
Name=G-code Viewer
Exec=orca-slicer --gcodeviewer %F
";

    #[test]
    fn parses_a_slicer_desktop_entry() {
        let app = parse_desktop_entry(
            "io.github.softfever.OrcaSlicer.desktop",
            Path::new("/x/orca.desktop"),
            ORCA,
        )
        .unwrap();
        assert_eq!(app.name, "OrcaSlicer");
        assert!(app.opens(AssetFormat::Stl));
        assert!(app.opens(AssetFormat::ThreeMf));
        assert!(app.opens(AssetFormat::Obj));
        let Launch::Exec { args } = &app.launch else {
            panic!("expected Exec")
        };
        assert_eq!(
            exec_args(args, Path::new("/m/a b.3mf")),
            [
                "/usr/bin/flatpak",
                "run",
                "--branch=stable",
                "--command=entrypoint",
                "--file-forwarding",
                "io.github.softfever.OrcaSlicer",
                "@@",
                "/m/a b.3mf",
                "@@"
            ]
        );
    }

    #[test]
    fn skips_entries_that_open_no_model_or_are_hidden() {
        let text =
            "[Desktop Entry]\nType=Application\nName=Text\nExec=ed %f\nMimeType=text/plain;\n";
        assert!(parse_desktop_entry("t.desktop", Path::new("t"), text).is_none());
        let hidden = "[Desktop Entry]\nType=Application\nName=S\nExec=s %f\nMimeType=model/stl;\nHidden=true\n";
        assert!(parse_desktop_entry("s.desktop", Path::new("s"), hidden).is_none());
        let no_display = "[Desktop Entry]\nType=Application\nName=S\nExec=s %f\nMimeType=model/stl;\nNoDisplay=true\n";
        assert!(parse_desktop_entry("s.desktop", Path::new("s"), no_display).is_some());
        let missing = "[Desktop Entry]\nType=Application\nName=S\nExec=s %f\nTryExec=/no/such/slicer\nMimeType=model/stl;\n";
        assert!(parse_desktop_entry("s.desktop", Path::new("s"), missing).is_none());
        let stl_only =
            "[Desktop Entry]\nType=Application\nName=S\nExec=s %f\nMimeType=model/stl;\n";
        let app = parse_desktop_entry("s.desktop", Path::new("s"), stl_only).unwrap();
        assert!(app.opens(AssetFormat::Stl));
        assert!(!app.opens(AssetFormat::ThreeMf));
    }

    #[test]
    fn exec_lines_split_and_expand() {
        assert_eq!(
            split_exec(r#""/opt/My Slicer/slicer" --x "a \"q\"" %f"#).unwrap(),
            ["/opt/My Slicer/slicer", "--x", "a \"q\"", "%f"]
        );
        assert!(split_exec("\"open").is_none());
        let args: Vec<String> = ["slicer", "%i", "--pct=100%%", "--file=%f"]
            .map(String::from)
            .into();
        assert_eq!(
            exec_args(&args, Path::new("/m.stl")),
            ["slicer", "--pct=100%", "--file=/m.stl"]
        );
        let no_code = vec!["slicer".to_string()];
        assert_eq!(
            exec_args(&no_code, Path::new("/m.stl")),
            ["slicer", "/m.stl"]
        );
        assert_eq!(unescape(r"a\sb\\c"), r"a b\c");
    }

    #[test]
    fn earlier_folders_shadow_later_ones() {
        let tmp = tempfile::tempdir().unwrap();
        let (home, system) = (tmp.path().join("home"), tmp.path().join("sys"));
        std::fs::create_dir_all(home.join("vendor")).unwrap();
        std::fs::create_dir_all(system.join("vendor")).unwrap();
        let entry = |name: &str, extra: &str| {
            format!("[Desktop Entry]\nType=Application\nName={name}\nExec=s %f\nMimeType=model/stl;\n{extra}")
        };
        // The user hid the system copy by putting a Hidden one first.
        std::fs::write(
            home.join("vendor/hidden.desktop"),
            entry("Gone", "Hidden=true\n"),
        )
        .unwrap();
        std::fs::write(system.join("vendor-hidden.desktop"), entry("Gone", "")).unwrap();
        std::fs::write(home.join("slicer.desktop"), entry("Mine", "")).unwrap();
        std::fs::write(system.join("slicer.desktop"), entry("System", "")).unwrap();
        std::fs::write(system.join(OWN_DESKTOP_ID), entry("Us", "")).unwrap();
        let apps = desktop_apps(&[home, system]);
        let names: Vec<_> = apps.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["Mine"]);
        assert_eq!(apps[0].id, "slicer.desktop");
    }

    #[test]
    fn reads_bundle_document_types() {
        let tmp = tempfile::tempdir().unwrap();
        let plist = |id: &str, name: &str, docs: &str| {
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>{id}</string>
<key>CFBundleName</key><string>{name}</string>
<key>CFBundleDocumentTypes</key><array>{docs}</array>
</dict></plist>"#
            )
        };
        let write = |rel: &str, body: String| {
            let dir = tmp.path().join(rel).join("Contents");
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("Info.plist"), body).unwrap();
        };
        write(
            "BambuStudio.app",
            plist(
                "com.bambulab.bambu-studio",
                "BambuStudio",
                "<dict><key>CFBundleTypeExtensions</key><array><string>STL</string><string>3mf</string></array></dict>",
            ),
        );
        write(
            "Original Prusa Drivers/PrusaSlicer.app",
            plist(
                "com.prusa3d.slic3r",
                "PrusaSlicer",
                "<dict><key>LSItemContentTypes</key><array><string>public.geometry-definition-format</string></array></dict>",
            ),
        );
        write(
            "Notes.app",
            plist(
                "com.apple.notes",
                "Notes",
                "<dict><key>CFBundleTypeExtensions</key><array><string>txt</string></array></dict>",
            ),
        );
        write(
            "Print Asset Library.app",
            plist(
                OWN_BUNDLE_ID,
                "Print Asset Library",
                "<dict><key>CFBundleTypeExtensions</key><array><string>stl</string></array></dict>",
            ),
        );
        let mut apps = macos_apps(&[tmp.path().to_path_buf()]);
        apps.sort_by(|a, b| a.name.cmp(&b.name));
        let names: Vec<_> = apps.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["BambuStudio", "PrusaSlicer"]);
        assert!(apps[0].opens(AssetFormat::Stl) && apps[0].opens(AssetFormat::ThreeMf));
        assert!(!apps[0].opens(AssetFormat::Obj));
        assert!(apps[1].opens(AssetFormat::Obj));
        assert!(apps[0].id.ends_with("BambuStudio.app"));
    }

    #[test]
    fn launches_an_exec_app() {
        let app = OpenerApp {
            id: "t.desktop".into(),
            name: "T".into(),
            formats: Formats::default(),
            launch: Launch::Exec {
                args: vec!["true".into(), "%f".into()],
            },
        };
        app.open(Path::new("/tmp/model.stl")).unwrap();
        let missing = OpenerApp {
            launch: Launch::Exec {
                args: vec!["/no/such/slicer".into()],
            },
            ..app
        };
        assert!(missing.open(Path::new("/tmp/model.stl")).is_err());
    }
}
