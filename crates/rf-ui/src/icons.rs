//! The paths are also GPUI's keys for cached SVGs. Keep them static across frames.

use std::borrow::Cow;

use gpui::{App, AssetSource, IntoElement, Radians, RenderOnce, SharedString, StyleRefinement, Styled, Svg, TextStyle, Transformation, Window, svg};

macro_rules! icons {
    ($($name:ident => $stem:literal,)+) => {
        #[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
        pub enum IconName { $($name,)+ }

        static ICONS: &[(&str, &[u8])] = &[
            $((concat!("icons/", $stem, ".svg"), include_bytes!(concat!("../assets/icons/", $stem, ".svg"))),)+
        ];

        #[cfg(test)]
        const NAMES: &[IconName] = &[$(IconName::$name,)+];
    };
}

// In path order for binary search. A named icon goes straight to its entry.
icons! {
    ALargeSmall => "a-large-small",
    Activity => "activity",
    AppWindow => "app-window",
    Archive => "archive",
    ArrowDownToLine => "arrow-down-to-line",
    ArrowDownUp => "arrow-down-up",
    ArrowDownWideNarrow => "arrow-down-wide-narrow",
    ArrowDown => "arrow-down",
    ArrowLeftRight => "arrow-left-right",
    ArrowLeft => "arrow-left",
    ArrowRight => "arrow-right",
    ArrowUpDown => "arrow-up-down",
    ArrowUpRight => "arrow-up-right",
    ArrowUpToLine => "arrow-up-to-line",
    ArrowUp => "arrow-up",
    AtSign => "at-sign",
    BadgeCheck => "badge-check",
    BatteryCharging => "battery-charging",
    BatteryFull => "battery-full",
    BatteryLow => "battery-low",
    BatteryMedium => "battery-medium",
    BatteryWarning => "battery-warning",
    Battery => "battery",
    BellOff => "bell-off",
    Bell => "bell",
    BluetoothConnected => "bluetooth-connected",
    BluetoothOff => "bluetooth-off",
    Bluetooth => "bluetooth",
    Bookmark => "bookmark",
    CalendarClock => "calendar-clock",
    CalendarDays => "calendar-days",
    CalendarPlus => "calendar-plus",
    Calendar => "calendar",
    Camera => "camera",
    CaseSensitive => "case-sensitive",
    Cast => "cast",
    ChartPie => "chart-pie",
    Check => "check",
    ChevronDown => "chevron-down",
    ChevronLeft => "chevron-left",
    ChevronRight => "chevron-right",
    ChevronUp => "chevron-up",
    ChevronsDownUp => "chevrons-down-up",
    ChevronsUpDown => "chevrons-up-down",
    ChevronsUp => "chevrons-up",
    CircleAlert => "circle-alert",
    CircleCheck => "circle-check",
    CirclePlus => "circle-plus",
    CircleSlash => "circle-slash",
    CircleX => "circle-x",
    ClipboardCopy => "clipboard-copy",
    ClipboardPaste => "clipboard-paste",
    Clock => "clock",
    // The clear button in text fields and the dialog close button request this path.
    Close => "close",
    CloudDownload => "cloud-download",
    CloudDrizzle => "cloud-drizzle",
    CloudFog => "cloud-fog",
    CloudHail => "cloud-hail",
    CloudLightning => "cloud-lightning",
    CloudMoon => "cloud-moon",
    CloudRain => "cloud-rain",
    CloudSnow => "cloud-snow",
    CloudSun => "cloud-sun",
    Cloud => "cloud",
    Code => "code",
    Coffee => "coffee",
    Cog => "cog",
    Columns2 => "columns-2",
    Columns3 => "columns-3",
    Command => "command",
    CopyCheck => "copy-check",
    CopyPlus => "copy-plus",
    Copy => "copy",
    Cpu => "cpu",
    Crop => "crop",
    Crosshair => "crosshair",
    Diff => "diff",
    Disc3 => "disc-3",
    Download => "download",
    Eject => "eject",
    Ellipsis => "ellipsis",
    Eraser => "eraser",
    EthernetPort => "ethernet-port",
    ExternalLink => "external-link",
    EyeOff => "eye-off",
    Eye => "eye",
    FileArchive => "file-archive",
    FileCheck => "file-check",
    FileCode => "file-code",
    FileDiff => "file-diff",
    FileDown => "file-down",
    FileImage => "file-image",
    FileMusic => "file-music",
    FilePen => "file-pen",
    FilePlus => "file-plus",
    FileSearch => "file-search",
    FileSpreadsheet => "file-spreadsheet",
    FileText => "file-text",
    FileType => "file-type",
    FileVideoCamera => "file-video-camera",
    File => "file",
    Files => "files",
    FolderCog => "folder-cog",
    FolderDown => "folder-down",
    FolderInput => "folder-input",
    FolderOpen => "folder-open",
    FolderOutput => "folder-output",
    FolderPlus => "folder-plus",
    FolderSearch => "folder-search",
    FolderSync => "folder-sync",
    FolderTree => "folder-tree",
    FolderUp => "folder-up",
    FolderX => "folder-x",
    Folder => "folder",
    Gauge => "gauge",
    GitBranchPlus => "git-branch-plus",
    GitBranch => "git-branch",
    GitCommitHorizontal => "git-commit-horizontal",
    GitCompareArrows => "git-compare-arrows",
    GitCompare => "git-compare",
    GitFork => "git-fork",
    GlobeOff => "globe-off",
    Globe => "globe",
    Grid2x2 => "grid-2x2",
    HardDrive => "hard-drive",
    Hash => "hash",
    Headphones => "headphones",
    House => "house",
    Image => "image",
    Images => "images",
    Inbox => "inbox",
    Info => "info",
    Keyboard => "keyboard",
    Languages => "languages",
    Layers => "layers",
    LayoutGrid => "layout-grid",
    LayoutList => "layout-list",
    LayoutPanelLeft => "layout-panel-left",
    Leaf => "leaf",
    Library => "library",
    Link => "link",
    ListChecks => "list-checks",
    ListFilter => "list-filter",
    ListPlus => "list-plus",
    ListTree => "list-tree",
    ListX => "list-x",
    List => "list",
    LoaderCircle => "loader-circle",
    LockOpen => "lock-open",
    Lock => "lock",
    LogOut => "log-out",
    Magnet => "magnet",
    MapPin => "map-pin",
    Maximize2 => "maximize-2",
    Maximize => "maximize",
    Menu => "menu",
    MessageCircle => "message-circle",
    MessageSquare => "message-square",
    MicOff => "mic-off",
    Mic => "mic",
    Minimize2 => "minimize-2",
    Minus => "minus",
    Monitor => "monitor",
    Moon => "moon",
    MousePointerClick => "mouse-pointer-click",
    MousePointer => "mouse-pointer",
    Mouse => "mouse",
    MoveHorizontal => "move-horizontal",
    MoveRight => "move-right",
    MoveVertical => "move-vertical",
    Move => "move",
    Music => "music",
    Network => "network",
    Package => "package",
    Paintbrush => "paintbrush",
    Palette => "palette",
    PanelBottom => "panel-bottom",
    PanelLeftClose => "panel-left-close",
    PanelLeftOpen => "panel-left-open",
    PanelLeft => "panel-left",
    PanelRightClose => "panel-right-close",
    PanelRight => "panel-right",
    PanelTop => "panel-top",
    Pause => "pause",
    PenTool => "pen-tool",
    PencilLine => "pencil-line",
    Pencil => "pencil",
    PictureInPicture2 => "picture-in-picture-2",
    PictureInPicture => "picture-in-picture",
    PinOff => "pin-off",
    Pin => "pin",
    Plane => "plane",
    Play => "play",
    Plus => "plus",
    Power => "power",
    Printer => "printer",
    Projector => "projector",
    Puzzle => "puzzle",
    Quote => "quote",
    Redo2 => "redo-2",
    RefreshCw => "refresh-cw",
    Repeat => "repeat",
    Replace => "replace",
    RotateCcwSquare => "rotate-ccw-square",
    RotateCcw => "rotate-ccw",
    RotateCwSquare => "rotate-cw-square",
    RotateCw => "rotate-cw",
    Rows2 => "rows-2",
    Rows3 => "rows-3",
    Ruler => "ruler",
    Save => "save",
    ScanEye => "scan-eye",
    Scissors => "scissors",
    ScrollText => "scroll-text",
    SearchSlash => "search-slash",
    SearchX => "search-x",
    Search => "search",
    Send => "send",
    Server => "server",
    Settings2 => "settings-2",
    Settings => "settings",
    Share2 => "share-2",
    Share => "share",
    ShieldAlert => "shield-alert",
    ShieldCheck => "shield-check",
    SkipBack => "skip-back",
    SkipForward => "skip-forward",
    SlidersHorizontal => "sliders-horizontal",
    Snowflake => "snowflake",
    Sparkles => "sparkles",
    SquareArrowOutUpRight => "square-arrow-out-up-right",
    SquareCheck => "square-check",
    SquareChevronRight => "square-chevron-right",
    SquareMenu => "square-menu",
    SquarePlus => "square-plus",
    SquareSplitHorizontal => "square-split-horizontal",
    SquareTerminal => "square-terminal",
    Square => "square",
    Star => "star",
    SunMoon => "sun-moon",
    Sun => "sun",
    Sunset => "sunset",
    Tag => "tag",
    Terminal => "terminal",
    TextAlignJustify => "text-align-justify",
    TextCursorInput => "text-cursor-input",
    Timer => "timer",
    TrashOff => "trash-off",
    Trash => "trash",
    TriangleAlert => "triangle-alert",
    Type => "type",
    Undo2 => "undo-2",
    Upload => "upload",
    Usb => "usb",
    User => "user",
    Users => "users",
    Video => "video",
    Volume1 => "volume-1",
    Volume2 => "volume-2",
    VolumeOff => "volume-off",
    VolumeX => "volume-x",
    Volume => "volume",
    WandSparkles => "wand-sparkles",
    Wand => "wand",
    WifiHigh => "wifi-high",
    WifiLow => "wifi-low",
    WifiOff => "wifi-off",
    WifiZero => "wifi-zero",
    Wifi => "wifi",
    WindowClose => "window-close",
    WindowMaximize => "window-maximize",
    WindowMinimize => "window-minimize",
    WindowRestore => "window-restore",
    Wrench => "wrench",
    X => "x",
    Zap => "zap",
    ZoomIn => "zoom-in",
    ZoomOut => "zoom-out",
}

impl IconName {
    #[inline]
    pub fn path(self) -> &'static str {
        ICONS[self as usize].0
    }
}

/// Shared by the file manager and DirectLook.
pub struct IconAssets;

impl AssetSource for IconAssets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        let index = ICONS.binary_search_by(|(key, _)| key.cmp(&path));
        Ok(index.ok().map(|i| Cow::Borrowed(ICONS[i].1)))
    }

    fn list(&self, prefix: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(ICONS.iter().filter(|(key, _)| key.starts_with(prefix)).map(|&(key, _)| key.into()).collect())
    }
}

#[derive(IntoElement)]
pub struct Icon(Svg);

impl Icon {
    #[inline]
    pub fn new(name: IconName) -> Self {
        Self(svg().path(name.path()).flex_shrink_0())
    }

    pub fn rotate(self, angle: Radians) -> Self {
        Self(self.0.with_transformation(Transformation::rotate(angle)))
    }

    // Most rows supply both size and tint. Only walk the window's text style stack
    // when the icon needs to inherit one of them.
    fn into_svg(self, inherited: impl FnOnce() -> TextStyle) -> Svg {
        let mut image = self.0;
        let style = image.style();
        let unsized_icon = style.size.width.is_none() && style.size.height.is_none();
        if unsized_icon || style.text.color.is_none() {
            let text = inherited();
            style.text.color.get_or_insert(text.color);
            if unsized_icon {
                image = image.size(text.font_size);
            }
        }
        image
    }
}

impl Styled for Icon {
    fn style(&mut self) -> &mut StyleRefinement {
        self.0.style()
    }
}

impl RenderOnce for Icon {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        self.into_svg(|| window.text_style())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{px, red, rems};

    #[test]
    fn each_name_loads_its_own_embedded_svg() {
        assert!(ICONS.windows(2).all(|pair| pair[0].0 < pair[1].0));
        assert_eq!(IconAssets.list("icons/").unwrap().len(), NAMES.len());
        for &name in NAMES {
            let path = name.path();
            let Some(Cow::Borrowed(bytes)) = IconAssets.load(path).unwrap() else {
                panic!("missing embedded icon {path}");
            };
            assert!(std::str::from_utf8(bytes).unwrap().contains("<svg"), "{path}");
        }
        assert_eq!(IconName::FileVideoCamera.path(), "icons/file-video-camera.svg");
        assert_eq!(IconName::Grid2x2.path(), "icons/grid-2x2.svg");
        assert!(IconAssets.load("icons/missing.svg").unwrap().is_none());
        assert!(IconAssets.list("fonts/").unwrap().is_empty());
    }

    #[test]
    fn explicit_size_and_tint_skip_text_style_lookup() {
        let mut image = Icon::new(IconName::Pin).size(px(13.)).text_color(red())
            .rotate(gpui::radians(-0.35)).into_svg(|| panic!("unexpected lookup"));
        assert_eq!(image.style().size.width, Some(px(13.).into()));
        assert_eq!(image.style().size.height, Some(px(13.).into()));
        assert_eq!(image.text_style().color, Some(red()));
        assert_eq!(image.style().flex_shrink, Some(0.));
    }

    #[test]
    fn missing_size_and_tint_follow_the_surrounding_text() {
        let text = || TextStyle { font_size: rems(0.875).into(), color: red(), ..Default::default() };
        let mut image = Icon::new(IconName::Check).into_svg(text);
        assert_eq!(image.style().size.width, Some(rems(0.875).into()));
        assert_eq!(image.style().size.height, Some(rems(0.875).into()));
        assert_eq!(image.text_style().color, Some(red()));

        let mut fixed = Icon::new(IconName::X).size(px(12.)).into_svg(text);
        assert_eq!(fixed.style().size.width, Some(px(12.).into()));
        assert_eq!(fixed.text_style().color, Some(red()));
    }
}
