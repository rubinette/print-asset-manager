use std::sync::RwLock;

use pam_core::catalog::AssetSort;
use pam_core::paths::data_dir;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    English,
    Chinese,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LanguagePref {
    System,
    English,
    Chinese,
}

impl LanguagePref {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::English => "en",
            Self::Chinese => "zh",
        }
    }

    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "en" | "en-us" | "en_us" | "english" => Self::English,
            "zh" | "zh-tw" | "zh_tw" | "zh-cn" | "zh_cn" | "zh-hk" | "zh_hk" | "chinese" => {
                Self::Chinese
            }
            _ => Self::System,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    AppTitle,
    Search,
    AddFolder,
    AddFolderEllipsis,
    Folders,
    FolderFallback,
    Tags,
    AllAssets,
    Open,
    EmptyTitle,
    EmptyBody,
    Scanning,
    Triangles,
    Size,
    Format,
    TagsHint,
    DragHint,
    Loading,
    Failed,
    Offline,
    NoSelection,
    EmptyFolder,
    Language,
    LanguageSystem,
    LanguageChinese,
    LanguageEnglish,
    Quit,
    CatalogOpenFailed,
    CatalogTooNewBody,
    CatalogOpenFailedBody,
    Sort,
    SortNameAsc,
    SortNameDesc,
    SortModifiedDesc,
    SortModifiedAsc,
    SortSizeDesc,
    SortSizeAsc,
    SortTrianglesDesc,
    SortTrianglesAsc,
    SortFormat,
    ViewGrid,
    ViewList,
    ThumbSize,
    RevealInFileManager,
    OpenWith,
    SystemDefaultApp,
    DefaultApp,
    NoAppsFound,
    CopyPath,
    RegenerateThumb,
    Name,
    Modified,
    MoveToTrashEllipsis,
    MoveToTrash,
    TrashDetail,
    TrashFailed,
    RemoveFolderEllipsis,
    RemoveFolder,
    RemoveFolderDetail,
    Cancel,
    Ok,
    Duplicates,
    Filter,
    ClearFilters,
    AnySize,
    PrinterBed,
    FileSize,
    AnyFileSize,
    FileSizeUnder1Mb,
    FileSize1To10Mb,
    FileSize10To100Mb,
    FileSizeOver100Mb,
    AnyTime,
    Last7Days,
    Last30Days,
    LastYear,
    TagMatchAll,
    TagMatchAny,
    NoTagsYet,
    MoreFilters,
    Untagged,
    ThumbFailed,
    NoMatches,
    Copies,
    AddTagsHint,
    RemoveTag,
    RegenerateThumbs,
    TrashDetailMany,
    PrintStatus,
    StatusTodo,
    StatusPrinted,
    StatusFailed,
    AnyStatus,
    Unmarked,
    ClearStatus,
    NoteHint,
    SlicerInfo,
    Title,
    Designer,
    Printer,
    Materials,
    PrintTime,
    Filament,
    LayerHeight,
    Slicer,
    NoMaterialsYet,
    AnyPrintTime,
    PrintTimeUnder1h,
    PrintTime1To4h,
    PrintTime4To12h,
    PrintTimeOver12h,
    SavedSearches,
    SaveSearch,
    SaveSearchEllipsis,
    RenameSavedSearch,
    Save,
    RenameEllipsis,
    UpdateSavedSearch,
    DeleteEllipsis,
    Delete,
    RemoveSavedSearchDetail,
    NearbyFiles,
    Favorites,
    AddToFavorites,
    RemoveFromFavorites,
    TrashInArchive,
}

static PREF: RwLock<LanguagePref> = RwLock::new(LanguagePref::System);

pub fn init() {
    if let Ok(raw) = std::fs::read_to_string(pref_path()) {
        *PREF.write().expect("language pref lock") = LanguagePref::parse(&raw);
    }
    apply_kit_locale();
}

pub fn pref() -> LanguagePref {
    *PREF.read().expect("language pref lock")
}

pub fn current() -> Language {
    match pref() {
        LanguagePref::English => Language::English,
        LanguagePref::Chinese => Language::Chinese,
        LanguagePref::System => system_language(),
    }
}

pub fn set_pref(next: LanguagePref, persist: bool) {
    *PREF.write().expect("language pref lock") = next;
    if persist {
        let _ = std::fs::write(pref_path(), next.as_str());
    }
    apply_kit_locale();
}

pub fn t(key: Key) -> &'static str {
    lookup(current(), key)
}

pub fn scan_progress(done: u32, total: u32) -> String {
    scan_progress_for(current(), done, total)
}

pub fn thumb_progress(done: u32, total: u32) -> String {
    thumb_progress_for(current(), done, total)
}

pub fn asset_count(n: usize) -> String {
    asset_count_for(current(), n)
}

pub fn trash_confirm(name: &str) -> String {
    trash_confirm_for(current(), name)
}

pub fn remove_folder_confirm(name: &str) -> String {
    remove_folder_confirm_for(current(), name)
}

pub fn trash_confirm_many(n: usize) -> String {
    trash_confirm_many_for(current(), n)
}

pub fn move_n_to_trash(n: usize) -> String {
    match current() {
        Language::Chinese => format!("將 {n} 個檔案移到垃圾桶…"),
        Language::English => format!("Move {n} Files to Trash…"),
    }
}

/// The Open item when a default app is set, e.g. "用 Bambu Studio 打開".
pub fn open_with_app(name: &str) -> String {
    match current() {
        Language::Chinese => format!("用 {name} 打開"),
        Language::English => format!("Open with {name}"),
    }
}

pub fn selected_count(n: usize) -> String {
    selected_count_for(current(), n)
}

/// Estimated print time, e.g. "2 小時 5 分" / "2 h 5 min".
pub fn duration(secs: u64) -> String {
    duration_for(current(), secs)
}

fn duration_for(language: Language, secs: u64) -> String {
    let minutes = (secs + 30) / 60;
    let (h, m) = (minutes / 60, minutes % 60);
    match (language, h, m) {
        (Language::Chinese, 0, m) => format!("{m} 分"),
        (Language::Chinese, h, 0) => format!("{h} 小時"),
        (Language::Chinese, h, m) => format!("{h} 小時 {m} 分"),
        (Language::English, 0, m) => format!("{m} min"),
        (Language::English, h, 0) => format!("{h} h"),
        (Language::English, h, m) => format!("{h} h {m} min"),
    }
}

pub fn remove_saved_search_confirm(name: &str) -> String {
    match current() {
        Language::Chinese => format!("要刪除已存搜尋「{name}」嗎？"),
        Language::English => format!("Delete the saved search “{name}”?"),
    }
}

pub fn fits_bed(size: &str) -> String {
    fits_bed_for(current(), size)
}

fn trash_confirm_many_for(language: Language, n: usize) -> String {
    match language {
        Language::Chinese => format!("要將 {n} 個檔案移到垃圾桶嗎？"),
        Language::English => format!("Move {n} files to the Trash?"),
    }
}

fn selected_count_for(language: Language, n: usize) -> String {
    match language {
        Language::Chinese => format!("已選取 {n} 個素材"),
        Language::English => format!("{n} assets selected"),
    }
}

fn fits_bed_for(language: Language, size: &str) -> String {
    match language {
        Language::Chinese => format!("放得進 {size} 平台"),
        Language::English => format!("Fits {size} bed"),
    }
}

fn trash_confirm_for(language: Language, name: &str) -> String {
    match language {
        Language::Chinese => format!("要將「{name}」移到垃圾桶嗎？"),
        Language::English => format!("Move “{name}” to the Trash?"),
    }
}

fn remove_folder_confirm_for(language: Language, name: &str) -> String {
    match language {
        Language::Chinese => format!("要從素材庫移除「{name}」資料夾嗎？"),
        Language::English => format!("Remove the folder “{name}” from the library?"),
    }
}

fn scan_progress_for(language: Language, done: u32, total: u32) -> String {
    match language {
        Language::Chinese => format!("掃描 {done} / {total}"),
        Language::English => format!("Scanning {done} / {total}"),
    }
}

fn thumb_progress_for(language: Language, done: u32, total: u32) -> String {
    match language {
        Language::Chinese => format!("縮圖 {done} / {total}"),
        Language::English => format!("Thumbnails {done} / {total}"),
    }
}

fn asset_count_for(language: Language, n: usize) -> String {
    match language {
        Language::Chinese => format!("{n} 個素材"),
        Language::English if n == 1 => "1 asset".into(),
        Language::English => format!("{n} assets"),
    }
}

pub fn system_language() -> Language {
    language_from_locale(&sys_locale::get_locale().unwrap_or_default())
}

pub fn language_from_locale(raw: &str) -> Language {
    let normalized = raw.trim().replace('_', "-").to_ascii_lowercase();
    let primary = normalized.split(['-', '.']).next().unwrap_or("");
    if primary == "zh" {
        Language::Chinese
    } else {
        Language::English
    }
}

fn pref_path() -> std::path::PathBuf {
    data_dir().join("locale")
}

fn apply_kit_locale() {
    match current() {
        Language::English => gpui_kit::component::set_locale("en"),
        Language::Chinese => gpui_kit::component::set_locale("zh-TW"),
    }
}

fn lookup(language: Language, key: Key) -> &'static str {
    match (language, key) {
        (Language::Chinese, Key::AppTitle) => "列印素材庫",
        (Language::English, Key::AppTitle) => "Print Asset Library",
        (Language::Chinese, Key::Search) => "搜尋素材…",
        (Language::English, Key::Search) => "Search assets…",
        (Language::Chinese, Key::AddFolder) => "加入資料夾",
        (Language::English, Key::AddFolder) => "Add Folder",
        (Language::Chinese, Key::AddFolderEllipsis) => "加入資料夾…",
        (Language::English, Key::AddFolderEllipsis) => "Add Folder…",
        (Language::Chinese, Key::Folders) => "資料夾",
        (Language::English, Key::Folders) => "Folders",
        (Language::Chinese, Key::FolderFallback) => "資料夾",
        (Language::English, Key::FolderFallback) => "Folder",
        (Language::Chinese, Key::Tags) => "標籤",
        (Language::English, Key::Tags) => "Tags",
        (Language::Chinese, Key::AllAssets) => "全部素材",
        (Language::English, Key::AllAssets) => "All Assets",
        (Language::Chinese, Key::Open) => "打開",
        (Language::English, Key::Open) => "Open",
        (Language::Chinese, Key::EmptyTitle) => "尚未加入素材資料夾",
        (Language::English, Key::EmptyTitle) => "No asset folders yet",
        (Language::Chinese, Key::EmptyBody) => {
            "掃描現有的 3MF / STL / OBJ，檔案留在原處，只建立索引與縮圖。"
        }
        (Language::English, Key::EmptyBody) => {
            "Index existing 3MF / STL / OBJ files in place. Originals stay put; only the catalog and thumbnails are created."
        }
        (Language::Chinese, Key::Scanning) => "掃描中…",
        (Language::English, Key::Scanning) => "Scanning…",
        (Language::Chinese, Key::Triangles) => "三角面",
        (Language::English, Key::Triangles) => "Triangles",
        (Language::Chinese, Key::Size) => "尺寸",
        (Language::English, Key::Size) => "Size",
        (Language::Chinese, Key::Format) => "格式",
        (Language::English, Key::Format) => "Format",
        (Language::Chinese, Key::TagsHint) => "標籤（逗號分隔，Enter 套用）",
        (Language::English, Key::TagsHint) => "Tags (comma-separated, press Enter)",
        (Language::Chinese, Key::DragHint) => "拖曳旋轉 · 滾輪縮放 · 雙擊重設",
        (Language::English, Key::DragHint) => "Drag to orbit · scroll to zoom · double-click to reset",
        (Language::Chinese, Key::Loading) => "載入中…",
        (Language::English, Key::Loading) => "Loading…",
        (Language::Chinese, Key::Failed) => "無法預覽",
        (Language::English, Key::Failed) => "Preview failed",
        (Language::Chinese, Key::Offline) => "離線",
        (Language::English, Key::Offline) => "Offline",
        (Language::Chinese, Key::NoSelection) => "選擇一個模型以預覽",
        (Language::English, Key::NoSelection) => "Select a model to preview",
        (Language::Chinese, Key::EmptyFolder) => "此資料夾沒有 3MF / STL / OBJ",
        (Language::English, Key::EmptyFolder) => "This folder has no 3MF / STL / OBJ files",
        (Language::Chinese, Key::Language) => "語言",
        (Language::English, Key::Language) => "Language",
        (Language::Chinese, Key::LanguageSystem) => "跟隨系統",
        (Language::English, Key::LanguageSystem) => "System",
        (Language::Chinese, Key::LanguageChinese) => "中文",
        (Language::English, Key::LanguageChinese) => "中文",
        (Language::Chinese, Key::LanguageEnglish) => "English",
        (Language::English, Key::LanguageEnglish) => "English",
        (Language::Chinese, Key::Quit) => "結束",
        (Language::English, Key::Quit) => "Quit",
        (Language::Chinese, Key::CatalogOpenFailed) => "無法打開素材庫",
        (Language::English, Key::CatalogOpenFailed) => "Can’t open the library",
        (Language::Chinese, Key::CatalogTooNewBody) => {
            "這個素材庫是用較新版本的 App 建立的，目前的版本讀不了。請更新 App 後再打開；你的資料沒有被更動。"
        }
        (Language::English, Key::CatalogTooNewBody) => {
            "This library was saved by a newer version of the app, which this version can’t read. Update the app to open it. Your data has not been changed."
        }
        (Language::Chinese, Key::CatalogOpenFailedBody) => {
            "讀取索引檔時發生錯誤。你的模型檔案不受影響。"
        }
        (Language::English, Key::CatalogOpenFailedBody) => {
            "The index file could not be read. Your model files are not affected."
        }
        (Language::Chinese, Key::Sort) => "排序",
        (Language::English, Key::Sort) => "Sort",
        (Language::Chinese, Key::SortNameAsc) => "名稱 A → Z",
        (Language::English, Key::SortNameAsc) => "Name A → Z",
        (Language::Chinese, Key::SortNameDesc) => "名稱 Z → A",
        (Language::English, Key::SortNameDesc) => "Name Z → A",
        (Language::Chinese, Key::SortModifiedDesc) => "修改時間（新到舊）",
        (Language::English, Key::SortModifiedDesc) => "Date modified (newest)",
        (Language::Chinese, Key::SortModifiedAsc) => "修改時間（舊到新）",
        (Language::English, Key::SortModifiedAsc) => "Date modified (oldest)",
        (Language::Chinese, Key::SortSizeDesc) => "尺寸（大到小）",
        (Language::English, Key::SortSizeDesc) => "Size (largest)",
        (Language::Chinese, Key::SortSizeAsc) => "尺寸（小到大）",
        (Language::English, Key::SortSizeAsc) => "Size (smallest)",
        (Language::Chinese, Key::SortTrianglesDesc) => "三角面（多到少）",
        (Language::English, Key::SortTrianglesDesc) => "Triangles (most)",
        (Language::Chinese, Key::SortTrianglesAsc) => "三角面（少到多）",
        (Language::English, Key::SortTrianglesAsc) => "Triangles (fewest)",
        (Language::Chinese, Key::SortFormat) => "格式",
        (Language::English, Key::SortFormat) => "Format",
        (Language::Chinese, Key::ViewGrid) => "網格",
        (Language::English, Key::ViewGrid) => "Grid",
        (Language::Chinese, Key::ViewList) => "清單",
        (Language::English, Key::ViewList) => "List",
        (Language::Chinese, Key::ThumbSize) => "縮圖大小",
        (Language::English, Key::ThumbSize) => "Thumbnail size",
        (Language::Chinese, Key::RevealInFileManager) if cfg!(target_os = "macos") => {
            "在 Finder 中顯示"
        }
        (Language::English, Key::RevealInFileManager) if cfg!(target_os = "macos") => {
            "Show in Finder"
        }
        (Language::Chinese, Key::OpenWith) => "打開方式",
        (Language::English, Key::OpenWith) => "Open With",
        (Language::Chinese, Key::SystemDefaultApp) => "系統預設程式",
        (Language::English, Key::SystemDefaultApp) => "System Default",
        (Language::Chinese, Key::DefaultApp) => "預設打開方式",
        (Language::English, Key::DefaultApp) => "Default App",
        (Language::Chinese, Key::NoAppsFound) => "找不到能打開這種格式的程式",
        (Language::English, Key::NoAppsFound) => "No Apps Found for This Format",
        (Language::Chinese, Key::RevealInFileManager) => "在檔案管理員中顯示",
        (Language::English, Key::RevealInFileManager) => "Show in File Manager",
        (Language::Chinese, Key::CopyPath) => "複製路徑",
        (Language::English, Key::CopyPath) => "Copy Path",
        (Language::Chinese, Key::RegenerateThumb) => "重新產生縮圖",
        (Language::English, Key::RegenerateThumb) => "Regenerate Thumbnail",
        (Language::Chinese, Key::Name) => "名稱",
        (Language::English, Key::Name) => "Name",
        (Language::Chinese, Key::Modified) => "修改時間",
        (Language::English, Key::Modified) => "Modified",
        (Language::Chinese, Key::MoveToTrashEllipsis) => "移到垃圾桶…",
        (Language::English, Key::MoveToTrashEllipsis) => "Move to Trash…",
        (Language::Chinese, Key::MoveToTrash) => "移到垃圾桶",
        (Language::English, Key::MoveToTrash) => "Move to Trash",
        (Language::Chinese, Key::TrashDetail) => "原始檔案會移到系統垃圾桶，可從垃圾桶復原。",
        (Language::English, Key::TrashDetail) => {
            "The original file will be moved to the system Trash, where you can restore it."
        }
        (Language::Chinese, Key::TrashFailed) => "無法移到垃圾桶",
        (Language::English, Key::TrashFailed) => "Couldn't Move to Trash",
        (Language::Chinese, Key::RemoveFolderEllipsis) => "移除資料夾…",
        (Language::English, Key::RemoveFolderEllipsis) => "Remove Folder…",
        (Language::Chinese, Key::RemoveFolder) => "移除",
        (Language::English, Key::RemoveFolder) => "Remove",
        (Language::Chinese, Key::RemoveFolderDetail) => {
            "只會從素材庫移除，磁碟上的檔案不受影響。之後可以再加回來。"
        }
        (Language::English, Key::RemoveFolderDetail) => {
            "It is only removed from the library; files on disk are not touched. You can add it again later."
        }
        (Language::Chinese, Key::Cancel) => "取消",
        (Language::English, Key::Cancel) => "Cancel",
        (Language::Chinese, Key::Ok) => "好",
        (Language::English, Key::Ok) => "OK",
        (Language::Chinese, Key::Duplicates) => "重複檔案",
        (Language::English, Key::Duplicates) => "Duplicates",
        (Language::Chinese, Key::Filter) => "篩選",
        (Language::English, Key::Filter) => "Filter",
        (Language::Chinese, Key::ClearFilters) => "清除篩選",
        (Language::English, Key::ClearFilters) => "Clear Filters",
        (Language::Chinese, Key::AnySize) => "任何尺寸",
        (Language::English, Key::AnySize) => "Any size",
        (Language::Chinese, Key::PrinterBed) => "列印平台",
        (Language::English, Key::PrinterBed) => "Printer bed",
        (Language::Chinese, Key::FileSize) => "檔案大小",
        (Language::English, Key::FileSize) => "File size",
        (Language::Chinese, Key::AnyFileSize) => "任何大小",
        (Language::English, Key::AnyFileSize) => "Any size",
        (Language::Chinese, Key::FileSizeUnder1Mb) => "小於 1 MB",
        (Language::English, Key::FileSizeUnder1Mb) => "Under 1 MB",
        (Language::Chinese, Key::FileSize1To10Mb) => "1–10 MB",
        (Language::English, Key::FileSize1To10Mb) => "1–10 MB",
        (Language::Chinese, Key::FileSize10To100Mb) => "10–100 MB",
        (Language::English, Key::FileSize10To100Mb) => "10–100 MB",
        (Language::Chinese, Key::FileSizeOver100Mb) => "大於 100 MB",
        (Language::English, Key::FileSizeOver100Mb) => "Over 100 MB",
        (Language::Chinese, Key::AnyTime) => "任何時間",
        (Language::English, Key::AnyTime) => "Any time",
        (Language::Chinese, Key::Last7Days) => "最近 7 天",
        (Language::English, Key::Last7Days) => "Last 7 days",
        (Language::Chinese, Key::Last30Days) => "最近 30 天",
        (Language::English, Key::Last30Days) => "Last 30 days",
        (Language::Chinese, Key::LastYear) => "最近一年",
        (Language::English, Key::LastYear) => "Last year",
        (Language::Chinese, Key::TagMatchAll) => "符合全部標籤",
        (Language::English, Key::TagMatchAll) => "Match all tags",
        (Language::Chinese, Key::TagMatchAny) => "符合任一標籤",
        (Language::English, Key::TagMatchAny) => "Match any tag",
        (Language::Chinese, Key::NoTagsYet) => "尚無標籤",
        (Language::English, Key::NoTagsYet) => "No tags yet",
        (Language::Chinese, Key::MoreFilters) => "其他",
        (Language::English, Key::MoreFilters) => "More",
        (Language::Chinese, Key::Untagged) => "未加標籤",
        (Language::English, Key::Untagged) => "Untagged",
        (Language::Chinese, Key::ThumbFailed) => "縮圖失敗",
        (Language::English, Key::ThumbFailed) => "Thumbnail failed",
        (Language::Chinese, Key::NoMatches) => "沒有符合條件的素材",
        (Language::English, Key::NoMatches) => "No matching assets",
        (Language::Chinese, Key::Copies) => "副本",
        (Language::English, Key::Copies) => "Copies",
        (Language::Chinese, Key::AddTagsHint) => "加入標籤（逗號分隔，Enter 套用）",
        (Language::English, Key::AddTagsHint) => "Add tags (comma-separated, press Enter)",
        (Language::Chinese, Key::RemoveTag) => "移除標籤",
        (Language::English, Key::RemoveTag) => "Remove tag",
        (Language::Chinese, Key::RegenerateThumbs) => "重新產生縮圖",
        (Language::English, Key::RegenerateThumbs) => "Regenerate Thumbnails",
        (Language::Chinese, Key::TrashDetailMany) => "原始檔案會移到系統垃圾桶，可從垃圾桶復原。",
        (Language::English, Key::TrashDetailMany) => "The original files will be moved to the system Trash, where you can restore them.",
        (Language::Chinese, Key::PrintStatus) => "列印狀態",
        (Language::English, Key::PrintStatus) => "Print Status",
        (Language::Chinese, Key::StatusTodo) => "待印",
        (Language::English, Key::StatusTodo) => "To Print",
        (Language::Chinese, Key::StatusPrinted) => "已印",
        (Language::English, Key::StatusPrinted) => "Printed",
        (Language::Chinese, Key::StatusFailed) => "失敗",
        (Language::English, Key::StatusFailed) => "Failed",
        (Language::Chinese, Key::AnyStatus) => "任何狀態",
        (Language::English, Key::AnyStatus) => "Any Status",
        (Language::Chinese, Key::Unmarked) => "未標記",
        (Language::English, Key::Unmarked) => "Not Marked",
        (Language::Chinese, Key::ClearStatus) => "清除列印狀態",
        (Language::English, Key::ClearStatus) => "Clear Print Status",
        (Language::Chinese, Key::NoteHint) => "備註：參數、心得…",
        (Language::English, Key::NoteHint) => "Notes: settings, how it went…",
        (Language::Chinese, Key::SlicerInfo) => "切片資訊",
        (Language::English, Key::SlicerInfo) => "Slicer Info",
        (Language::Chinese, Key::Title) => "標題",
        (Language::English, Key::Title) => "Title",
        (Language::Chinese, Key::Designer) => "設計者",
        (Language::English, Key::Designer) => "Designer",
        (Language::Chinese, Key::Printer) => "印表機",
        (Language::English, Key::Printer) => "Printer",
        (Language::Chinese, Key::Materials) => "材料",
        (Language::English, Key::Materials) => "Material",
        (Language::Chinese, Key::PrintTime) => "列印時間",
        (Language::English, Key::PrintTime) => "Print Time",
        (Language::Chinese, Key::Filament) => "耗材",
        (Language::English, Key::Filament) => "Filament",
        (Language::Chinese, Key::LayerHeight) => "層高",
        (Language::English, Key::LayerHeight) => "Layer Height",
        (Language::Chinese, Key::Slicer) => "切片軟體",
        (Language::English, Key::Slicer) => "Slicer",
        (Language::Chinese, Key::NoMaterialsYet) => "還沒有 3MF 材料資訊",
        (Language::English, Key::NoMaterialsYet) => "No material info from 3MF files yet",
        (Language::Chinese, Key::AnyPrintTime) => "任何時間",
        (Language::English, Key::AnyPrintTime) => "Any Time",
        (Language::Chinese, Key::PrintTimeUnder1h) => "1 小時內",
        (Language::English, Key::PrintTimeUnder1h) => "Under 1 hour",
        (Language::Chinese, Key::PrintTime1To4h) => "1–4 小時",
        (Language::English, Key::PrintTime1To4h) => "1–4 hours",
        (Language::Chinese, Key::PrintTime4To12h) => "4–12 小時",
        (Language::English, Key::PrintTime4To12h) => "4–12 hours",
        (Language::Chinese, Key::PrintTimeOver12h) => "12 小時以上",
        (Language::English, Key::PrintTimeOver12h) => "Over 12 hours",
        (Language::Chinese, Key::SavedSearches) => "已存搜尋",
        (Language::English, Key::SavedSearches) => "Saved Searches",
        (Language::Chinese, Key::SaveSearch) => "儲存搜尋",
        (Language::English, Key::SaveSearch) => "Save Search",
        (Language::Chinese, Key::SaveSearchEllipsis) => "儲存目前的搜尋…",
        (Language::English, Key::SaveSearchEllipsis) => "Save Current Search…",
        (Language::Chinese, Key::RenameSavedSearch) => "重新命名搜尋",
        (Language::English, Key::RenameSavedSearch) => "Rename Search",
        (Language::Chinese, Key::Save) => "儲存",
        (Language::English, Key::Save) => "Save",
        (Language::Chinese, Key::RenameEllipsis) => "重新命名…",
        (Language::English, Key::RenameEllipsis) => "Rename…",
        (Language::Chinese, Key::UpdateSavedSearch) => "改成目前的條件",
        (Language::English, Key::UpdateSavedSearch) => "Update to Current Search",
        (Language::Chinese, Key::DeleteEllipsis) => "刪除…",
        (Language::English, Key::DeleteEllipsis) => "Delete…",
        (Language::Chinese, Key::Delete) => "刪除",
        (Language::English, Key::Delete) => "Delete",
        (Language::Chinese, Key::RemoveSavedSearchDetail) => "只會刪除這個已存搜尋，不會動到任何檔案。",
        (Language::English, Key::RemoveSavedSearchDetail) => "Only the saved search is deleted; no files are touched.",
        (Language::Chinese, Key::NearbyFiles) => "同資料夾的圖片與說明",
        (Language::English, Key::NearbyFiles) => "Images and docs nearby",
        (Language::Chinese, Key::Favorites) => "我的最愛",
        (Language::English, Key::Favorites) => "Favorites",
        (Language::Chinese, Key::AddToFavorites) => "加入我的最愛",
        (Language::English, Key::AddToFavorites) => "Add to Favorites",
        (Language::Chinese, Key::RemoveFromFavorites) => "從我的最愛移除",
        (Language::English, Key::RemoveFromFavorites) => "Remove from Favorites",
        (Language::Chinese, Key::TrashInArchive) => "壓縮檔裡的模型無法單獨移到垃圾桶，要刪除請移除整個壓縮檔。",
        (Language::English, Key::TrashInArchive) => "Models inside a ZIP file can't be moved to the Trash on their own. Trash the ZIP file instead.",
    }
}

pub fn sort_key(sort: AssetSort) -> Key {
    match sort {
        AssetSort::NameAsc => Key::SortNameAsc,
        AssetSort::NameDesc => Key::SortNameDesc,
        AssetSort::ModifiedDesc => Key::SortModifiedDesc,
        AssetSort::ModifiedAsc => Key::SortModifiedAsc,
        AssetSort::SizeDesc => Key::SortSizeDesc,
        AssetSort::SizeAsc => Key::SortSizeAsc,
        AssetSort::TrianglesDesc => Key::SortTrianglesDesc,
        AssetSort::TrianglesAsc => Key::SortTrianglesAsc,
        AssetSort::Format => Key::SortFormat,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locale_codes_map_to_chinese_or_english() {
        assert_eq!(language_from_locale("zh_TW.UTF-8"), Language::Chinese);
        assert_eq!(language_from_locale("zh-Hans-CN"), Language::Chinese);
        assert_eq!(language_from_locale("zh"), Language::Chinese);
        assert_eq!(language_from_locale("en_US"), Language::English);
        assert_eq!(language_from_locale("en-GB"), Language::English);
        assert_eq!(language_from_locale("C"), Language::English);
        assert_eq!(language_from_locale(""), Language::English);
    }

    #[test]
    fn pref_roundtrip() {
        assert_eq!(LanguagePref::parse("en"), LanguagePref::English);
        assert_eq!(LanguagePref::parse("zh-TW"), LanguagePref::Chinese);
        assert_eq!(LanguagePref::parse("system"), LanguagePref::System);
        assert_eq!(LanguagePref::English.as_str(), "en");
        assert_eq!(LanguagePref::Chinese.as_str(), "zh");
    }

    #[test]
    fn translations_cover_chinese_and_english() {
        assert_eq!(lookup(Language::Chinese, Key::Open), "打開");
        assert_eq!(lookup(Language::English, Key::Open), "Open");
        assert_eq!(lookup(Language::Chinese, Key::AppTitle), "列印素材庫");
        assert_eq!(
            lookup(Language::English, Key::AppTitle),
            "Print Asset Library"
        );
        assert_eq!(asset_count_for(Language::Chinese, 3), "3 個素材");
        assert_eq!(asset_count_for(Language::English, 1), "1 asset");
        assert_eq!(asset_count_for(Language::English, 3), "3 assets");
        assert_eq!(
            scan_progress_for(Language::English, 2, 10),
            "Scanning 2 / 10"
        );
        assert_eq!(thumb_progress_for(Language::Chinese, 1, 4), "縮圖 1 / 4");
        assert_eq!(
            thumb_progress_for(Language::English, 1, 4),
            "Thumbnails 1 / 4"
        );
        assert_eq!(
            trash_confirm_for(Language::Chinese, "a.stl"),
            "要將「a.stl」移到垃圾桶嗎？"
        );
        assert_eq!(
            remove_folder_confirm_for(Language::English, "Models"),
            "Remove the folder “Models” from the library?"
        );
        assert_eq!(
            trash_confirm_many_for(Language::Chinese, 3),
            "要將 3 個檔案移到垃圾桶嗎？"
        );
        assert_eq!(
            selected_count_for(Language::English, 2),
            "2 assets selected"
        );
        assert_eq!(
            fits_bed_for(Language::Chinese, "256×256×256"),
            "放得進 256×256×256 平台"
        );
    }

    #[test]
    fn every_key_has_chinese_and_english_copy() {
        const KEYS: &[Key] = &[
            Key::AppTitle,
            Key::Search,
            Key::AddFolder,
            Key::AddFolderEllipsis,
            Key::Folders,
            Key::FolderFallback,
            Key::Tags,
            Key::AllAssets,
            Key::Open,
            Key::EmptyTitle,
            Key::EmptyBody,
            Key::Scanning,
            Key::Triangles,
            Key::Size,
            Key::Format,
            Key::TagsHint,
            Key::DragHint,
            Key::Loading,
            Key::Failed,
            Key::Offline,
            Key::NoSelection,
            Key::EmptyFolder,
            Key::Language,
            Key::LanguageSystem,
            Key::LanguageChinese,
            Key::LanguageEnglish,
            Key::Quit,
            Key::CatalogOpenFailed,
            Key::CatalogTooNewBody,
            Key::CatalogOpenFailedBody,
            Key::Sort,
            Key::SortNameAsc,
            Key::SortNameDesc,
            Key::SortModifiedDesc,
            Key::SortModifiedAsc,
            Key::SortSizeDesc,
            Key::SortSizeAsc,
            Key::SortTrianglesDesc,
            Key::SortTrianglesAsc,
            Key::SortFormat,
            Key::ViewGrid,
            Key::ViewList,
            Key::ThumbSize,
            Key::RevealInFileManager,
            Key::OpenWith,
            Key::SystemDefaultApp,
            Key::DefaultApp,
            Key::NoAppsFound,
            Key::CopyPath,
            Key::RegenerateThumb,
            Key::Name,
            Key::Modified,
            Key::MoveToTrashEllipsis,
            Key::MoveToTrash,
            Key::TrashDetail,
            Key::TrashFailed,
            Key::RemoveFolderEllipsis,
            Key::RemoveFolder,
            Key::RemoveFolderDetail,
            Key::Cancel,
            Key::Ok,
            Key::Duplicates,
            Key::Filter,
            Key::ClearFilters,
            Key::AnySize,
            Key::PrinterBed,
            Key::FileSize,
            Key::AnyFileSize,
            Key::FileSizeUnder1Mb,
            Key::FileSize1To10Mb,
            Key::FileSize10To100Mb,
            Key::FileSizeOver100Mb,
            Key::AnyTime,
            Key::Last7Days,
            Key::Last30Days,
            Key::LastYear,
            Key::TagMatchAll,
            Key::TagMatchAny,
            Key::NoTagsYet,
            Key::MoreFilters,
            Key::Untagged,
            Key::ThumbFailed,
            Key::NoMatches,
            Key::Copies,
            Key::AddTagsHint,
            Key::RemoveTag,
            Key::RegenerateThumbs,
            Key::TrashDetailMany,
            Key::PrintStatus,
            Key::StatusTodo,
            Key::StatusPrinted,
            Key::StatusFailed,
            Key::AnyStatus,
            Key::Unmarked,
            Key::ClearStatus,
            Key::NoteHint,
            Key::SlicerInfo,
            Key::Title,
            Key::Designer,
            Key::Printer,
            Key::Materials,
            Key::PrintTime,
            Key::Filament,
            Key::LayerHeight,
            Key::Slicer,
            Key::NoMaterialsYet,
            Key::AnyPrintTime,
            Key::PrintTimeUnder1h,
            Key::PrintTime1To4h,
            Key::PrintTime4To12h,
            Key::PrintTimeOver12h,
            Key::SavedSearches,
            Key::SaveSearch,
            Key::SaveSearchEllipsis,
            Key::RenameSavedSearch,
            Key::Save,
            Key::RenameEllipsis,
            Key::UpdateSavedSearch,
            Key::DeleteEllipsis,
            Key::Delete,
            Key::RemoveSavedSearchDetail,
            Key::NearbyFiles,
            Key::Favorites,
            Key::AddToFavorites,
            Key::RemoveFromFavorites,
            Key::TrashInArchive,
        ];
        for key in KEYS {
            assert!(
                !lookup(Language::Chinese, *key).is_empty(),
                "missing zh for {key:?}"
            );
            assert!(
                !lookup(Language::English, *key).is_empty(),
                "missing en for {key:?}"
            );
        }
    }

    #[test]
    fn durations_round_to_minutes() {
        assert_eq!(duration_for(Language::Chinese, 7_500), "2 小時 5 分");
        assert_eq!(duration_for(Language::Chinese, 3_599), "1 小時");
        assert_eq!(duration_for(Language::Chinese, 29), "0 分");
        assert_eq!(duration_for(Language::English, 2_700), "45 min");
        assert_eq!(duration_for(Language::English, 7_200), "2 h");
        assert_eq!(duration_for(Language::English, 5_425), "1 h 30 min");
    }

    #[test]
    fn language_pref_as_str_matches_parse() {
        for pref in [
            LanguagePref::System,
            LanguagePref::English,
            LanguagePref::Chinese,
        ] {
            assert_eq!(LanguagePref::parse(pref.as_str()), pref);
        }
        assert_eq!(LanguagePref::parse("  EN-US "), LanguagePref::English);
        assert_eq!(LanguagePref::parse("zh_HK"), LanguagePref::Chinese);
    }

    #[test]
    fn sort_keys_cover_every_mode() {
        for sort in AssetSort::ALL {
            let key = sort_key(sort);
            assert!(!lookup(Language::Chinese, key).is_empty());
            assert!(!lookup(Language::English, key).is_empty());
        }
        assert_eq!(lookup(Language::Chinese, Key::SortNameAsc), "名稱 A → Z");
        assert_eq!(
            lookup(Language::English, Key::SortModifiedDesc),
            "Date modified (newest)"
        );
    }
}
