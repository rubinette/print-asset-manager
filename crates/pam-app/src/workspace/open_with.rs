//! Which app opens a model: the installed slicers and other 3D apps, the
//! default app (used by Open, Enter and double-click), and the Open With
//! menu shared by the context menu and the inspector.

use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::component::Icon;
use gpui_kit::*;
use pam_core::apps::{installed_apps, OpenerApp};
use pam_core::catalog::Asset;
use pam_core::mesh::AssetFormat;

use crate::i18n::{self, Key};

use super::{open_model, read_pref, write_pref, Workspace};

/// Pref file holding the default app's id; empty or missing = system default.
const PREF: &str = "opener";

pub(super) fn read_opener() -> Option<String> {
    read_pref(PREF)
        .map(|raw| raw.trim().to_string())
        .filter(|id| !id.is_empty())
}

/// Everything the Open / Open With items need about one asset, captured
/// when the menu or button is built.
#[derive(Clone)]
pub(super) struct OpenTarget {
    apps: Arc<Vec<OpenerApp>>,
    /// The default app's id, only while it is installed.
    default_id: Option<String>,
    root: PathBuf,
    rel: String,
    format: AssetFormat,
}

impl Workspace {
    /// Look for installed apps off the UI thread; runs at startup and each
    /// time the window comes to the front, so a newly installed slicer shows up.
    pub(super) fn detect_apps(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let apps = cx
                .background_executor()
                .spawn(async { installed_apps() })
                .await;
            this.update(cx, |this, cx| {
                if *this.apps != apps {
                    this.apps = Arc::new(apps);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn set_opener(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        write_pref(PREF, id.as_deref().unwrap_or(""));
        self.opener = id;
        cx.notify();
    }

    pub(super) fn open_target(&self, asset: &Asset) -> OpenTarget {
        let default_id = self
            .opener
            .clone()
            .filter(|id| self.apps.iter().any(|app| &app.id == id));
        OpenTarget {
            apps: self.apps.clone(),
            default_id,
            root: asset.root_path.clone(),
            rel: asset.rel_path.clone(),
            format: asset.format,
        }
    }
}

impl OpenTarget {
    /// The default app, when one is set, installed, and opens this format.
    fn default_app(&self) -> Option<&OpenerApp> {
        let id = self.default_id.as_deref()?;
        self.apps
            .iter()
            .find(|app| app.id == id && app.opens(self.format))
    }

    /// Open with the default app, or the system's when there is none.
    pub(super) fn open(&self) {
        self.open_with(self.default_app().cloned());
    }

    fn open_with(&self, app: Option<OpenerApp>) {
        open_model(self.root.clone(), self.rel.clone(), app);
    }

    /// The model's library root and path in it.
    pub(super) fn model(&self) -> (PathBuf, String) {
        (self.root.clone(), self.rel.clone())
    }

    /// "Open with Bambu Studio" when a default app opens this file, else "Open".
    pub(super) fn open_label(&self) -> String {
        match self.default_app() {
            Some(app) => i18n::open_with_app(&app.name),
            None => i18n::t(Key::Open).to_string(),
        }
    }
}

/// The context menu's "Open With ▸" submenu.
pub(super) fn open_with_submenu(
    menu: PopupMenu,
    target: OpenTarget,
    workspace: WeakEntity<Workspace>,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    menu.submenu_with_icon(
        Some(Icon::new(Lucide::AppWindow)),
        i18n::t(Key::OpenWith),
        window,
        cx,
        move |menu, window, cx| open_with_items(menu, &target, workspace.clone(), window, cx),
    )
}

/// Apps that open the file (one click opens it once), the system default,
/// and a "Default App ▸" submenu that picks what Open / Enter / double-click use.
pub(super) fn open_with_items(
    menu: PopupMenu,
    target: &OpenTarget,
    workspace: WeakEntity<Workspace>,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    let fits: Vec<&OpenerApp> = target
        .apps
        .iter()
        .filter(|app| app.opens(target.format))
        .collect();
    let menu = if fits.is_empty() {
        menu.item(PopupMenuItem::new(i18n::t(Key::NoAppsFound)).disabled(true))
    } else {
        fits.into_iter().fold(menu, |menu, app| {
            let (target, app) = (target.clone(), app.clone());
            menu.item(
                PopupMenuItem::new(app.name.clone())
                    .on_click(move |_, _, _| target.open_with(Some(app.clone()))),
            )
        })
    };
    let system = target.clone();
    let target = target.clone();
    menu.separator()
        .item(
            PopupMenuItem::new(i18n::t(Key::SystemDefaultApp))
                .on_click(move |_, _, _| system.open_with(None)),
        )
        .separator()
        .submenu(i18n::t(Key::DefaultApp), window, cx, move |menu, _, _| {
            let set = |id: Option<String>| {
                let workspace = workspace.clone();
                move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                    let _ = workspace.update(cx, |this, cx| this.set_opener(id.clone(), cx));
                }
            };
            let current = target.default_id.as_deref();
            let menu = menu.item(
                PopupMenuItem::new(i18n::t(Key::SystemDefaultApp))
                    .checked(current.is_none())
                    .on_click(set(None)),
            );
            target.apps.iter().fold(menu, |menu, app| {
                menu.item(
                    PopupMenuItem::new(app.name.clone())
                        .checked(current == Some(app.id.as_str()))
                        .on_click(set(Some(app.id.clone()))),
                )
            })
        })
}
