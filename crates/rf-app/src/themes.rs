//! Theme folders: colours and icons of the user's own (issues 93 and 94: "a theme folder that loads colors and icons" as the first
//! step towards themes and icon packs).
//!
//! A theme is a folder in `<settings folder>\themes\` (Settings > Appearance > Theme folder picks one):
//! * `theme.toml`: colours over the built-in palette, in a `[dark]` and a `[light]` table (one is enough), each key a colour of the
//!   palette (`accent`, `text`, `window_bg` ...: [`COLOR_KEYS`]) and each value `#RRGGBB` or `#RRGGBBAA`;
//! * `icons\`: pictures (`.png`, `.svg` or `.ico`) for folders (`folder`), for file types by extension (`pdf`, `zip` ...) and for
//!   every other file (`file`). A program's own icon (an .exe's, a shortcut's) stays unless the theme has a picture for exactly
//!   its extension.
//! * `[[file_colors]]` in `theme.toml`: a colour for the names of files by their extension (issue 2324), used only while Settings >
//!   Appearance > "Colour file names by type" is on.
//!
//! Read when the setting changes; a theme that cannot be read is no theme (and says why in the log). `docs/themes.md` has an
//! example.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use gpui_kit::Hsla;

use crate::theme::Palette;

/// The palette's colours a theme may set, by their names in `theme.toml`.
pub const COLOR_KEYS: &[&str] = &[
    "window_bg", "titlebar_bg", "sidebar_bg", "content_bg", "card_bg", "bar_bg", "tile_bg", "tile_hover", "border", "divider", "text",
    "text_secondary", "text_tertiary", "accent", "accent_text", "hover", "pressed", "selection", "selection_border", "tab_active",
    "danger",
];

const ICON_EXTS: &[&str] = &["png", "svg", "ico"];

#[derive(Default, Debug)]
pub struct Theme {
    pub name: String,
    dark: Vec<(String, Hsla)>,
    light: Vec<(String, Hsla)>,
    /// "folder", "file" or an extension (lower case) -> its picture.
    icons: HashMap<String, PathBuf>,
    /// The colours of file names by extension (`[[file_colors]]`).
    file_colors: FileColors,
}

/// Extension (lower case, no dot) -> the colour of a file name with it, for the dark and the light theme. Issue 2324: file types are
/// told apart at a glance in a folder of mixed files, the way Directory Opus and Total Commander colour them.
#[derive(Default, Debug, PartialEq)]
pub struct FileColors {
    dark: HashMap<String, Hsla>,
    light: HashMap<String, Hsla>,
}

impl FileColors {
    fn len(&self) -> usize {
        self.dark.len().max(self.light.len())
    }
}

static CURRENT: RwLock<Option<Arc<Theme>>> = RwLock::new(None);

/// `<settings folder>\themes`.
pub fn dir() -> Option<PathBuf> {
    crate::settings::app_dir().map(|d| d.join("themes"))
}

/// The theme folders there, by name.
pub fn list() -> Vec<String> {
    let Some(d) = dir() else { return Vec::new() };
    let mut v: Vec<String> = std::fs::read_dir(d)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    v.sort_by_key(|s| s.to_lowercase());
    v
}

/// The theme in use (`""`: none). Called when the settings change.
pub fn set(name: &str) {
    let now = CURRENT.read().ok().and_then(|c| c.as_ref().map(|t| t.name.clone())).unwrap_or_default();
    if now == name && !name.is_empty() {
        return;
    }
    // a theme is a folder IN the themes folder: one name, no way out of it or onto another drive or server (a private security report:
    // an imported settings file named "\\host\share" and the theme was read from there)
    let one_name = !name.is_empty() && !name.contains(['/', '\\', ':']) && name != "." && name != "..";
    let theme = one_name.then(|| dir().map(|d| load(&d.join(name), name))).flatten().map(Arc::new);
    if let Ok(mut c) = CURRENT.write() {
        *c = theme;
    }
}

fn current() -> Option<Arc<Theme>> {
    CURRENT.read().ok()?.clone()
}

/// Reads a theme folder. Colours that cannot be read are left out and logged.
pub fn load(folder: &Path, name: &str) -> Theme {
    let mut t = Theme { name: name.to_string(), ..Default::default() };
    let file = folder.join("theme.toml");
    match std::fs::read(&file) {
        Ok(bytes) => match toml_text(&bytes) {
            Some(text) => match parse_colors(&text) {
                Ok((dark, light)) => {
                    (t.dark, t.light) = (dark, light);
                    t.file_colors = parse_file_colors(&text);
                }
                Err(e) => log::warn!("theme {name}: theme.toml: {e}"),
            },
            None => log::warn!("theme {name}: theme.toml is not UTF-8 or UTF-16 text; its colours are not used"),
        },
        // (a theme of icons only has no theme.toml)
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => log::warn!("theme {name}: theme.toml: {e}"),
    }
    for e in std::fs::read_dir(folder.join("icons")).into_iter().flatten().flatten() {
        let p = e.path();
        let ext = p.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
        let Some(stem) = p.file_stem().map(|s| s.to_string_lossy().to_lowercase()) else { continue };
        if ICON_EXTS.contains(&ext.as_str()) {
            // (one picture per name: an .svg is preferred, then a .png)
            let better = |old: &PathBuf| rank(&ext) < rank(&old.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default());
            if t.icons.get(&stem).is_none_or(better) {
                t.icons.insert(stem, p);
            }
        }
    }
    // what was found, in the log, so that a theme that "does nothing" says why (issue 997: "Nothing is written to rustyfiles.log")
    log::info!(target: "rustyfiles::start", "theme {name}: {} dark and {} light colours, {} icons, {} file name colours", t.dark.len(), t.light.len(), t.icons.len(), t.file_colors.len());
    t
}

/// The text of a theme file: UTF-8, or UTF-16 with its byte order mark, which Windows PowerShell's `>` writes. A byte order mark
/// is dropped. Issue 997: a theme.toml written that way was read as no file at all, without a word in the log. Pure.
pub(crate) fn toml_text(bytes: &[u8]) -> Option<String> {
    let units = |be: bool| bytes[2..].chunks_exact(2).map(|c| if be { u16::from_be_bytes([c[0], c[1]]) } else { u16::from_le_bytes([c[0], c[1]]) }).collect::<Vec<u16>>();
    match bytes {
        [0xFF, 0xFE, ..] => String::from_utf16(&units(false)).ok(),
        [0xFE, 0xFF, ..] => String::from_utf16(&units(true)).ok(),
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8(rest.to_vec()).ok(),
        _ => String::from_utf8(bytes.to_vec()).ok(),
    }
}

fn rank(ext: &str) -> usize {
    ICON_EXTS.iter().position(|e| *e == ext).map_or(usize::MAX, |i| [1, 0, 2][i])
}

/// `[dark]` and `[light]` of a `theme.toml`. Pure.
pub fn parse_colors(text: &str) -> Result<(Vec<(String, Hsla)>, Vec<(String, Hsla)>), String> {
    let table: toml::Table = text.parse().map_err(|e: toml::de::Error| e.to_string())?;
    let part = |key: &str| -> Vec<(String, Hsla)> {
        let Some(toml::Value::Table(t)) = table.get(key) else { return Vec::new() };
        t.iter()
            .filter(|(k, _)| {
                let known = COLOR_KEYS.contains(&k.as_str());
                if !known {
                    log::warn!("theme: {key}.{k} is no colour key of the palette (docs/themes.md lists them)");
                }
                known
            })
            .filter_map(|(k, v)| match v.as_str().and_then(parse_hex) {
                Some(c) => Some((k.clone(), c)),
                None => {
                    log::warn!("theme: {key}.{k} is no #RRGGBB colour");
                    None
                }
            })
            .collect()
    };
    Ok((part("dark"), part("light")))
}

/// The `[[file_colors]]` of a `theme.toml`: each entry a list of `extensions` and its colour, `dark` and `light` for each theme or
/// `color` for both (`dark` / `light` win over it). The first entry that names an extension gives its colour. An entry that cannot
/// be read is left out and logged. Pure.
pub fn parse_file_colors(text: &str) -> FileColors {
    let mut out = FileColors::default();
    let Ok(table) = text.parse::<toml::Table>() else { return out };
    let Some(entries) = table.get("file_colors") else { return out };
    let Some(entries) = entries.as_array() else {
        log::warn!("theme: file_colors is a list of [[file_colors]] entries (docs/themes.md)");
        return out;
    };
    for (i, entry) in entries.iter().enumerate() {
        let Some(entry) = entry.as_table() else { continue };
        let colour = |key: &str| -> Option<Hsla> {
            let v = entry.get(key)?;
            let c = v.as_str().and_then(parse_hex);
            if c.is_none() {
                log::warn!("theme: file_colors[{i}].{key} is no #RRGGBB colour");
            }
            c
        };
        let both = colour("color");
        let (dark, light) = (colour("dark").or(both), colour("light").or(both));
        let exts: Vec<String> = entry
            .get("extensions")
            .and_then(|v| v.as_array())
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_str())
            .map(|s| s.trim().trim_start_matches('.').to_lowercase())
            .filter(|s| !s.is_empty())
            .collect();
        if exts.is_empty() || (dark.is_none() && light.is_none()) {
            log::warn!("theme: file_colors[{i}] needs extensions and a colour (color, dark or light)");
            continue;
        }
        for ext in exts {
            if let Some(c) = dark {
                out.dark.entry(ext.clone()).or_insert(c);
            }
            if let Some(c) = light {
                out.light.entry(ext).or_insert(c);
            }
        }
    }
    out
}

/// The theme's colours for file names, taken once for a list's drawing: `None` while Settings > "Colour file names by type" is off
/// (`on`) or the theme has none, so the list keeps its own text colour.
pub fn name_colors(on: bool, dark: bool) -> Option<NameColors> {
    let theme = current().filter(|_| on)?;
    let has = if dark { !theme.file_colors.dark.is_empty() } else { !theme.file_colors.light.is_empty() };
    has.then_some(NameColors { theme, dark })
}

/// See [`name_colors`].
pub struct NameColors {
    theme: Arc<Theme>,
    dark: bool,
}

impl NameColors {
    /// The colour of `e`'s name; folders keep the list's own. A part of a split archive (`x.zip.004`) is coloured as its archive,
    /// as its icon is.
    pub fn of(&self, e: &rf_core::Entry) -> Option<Hsla> {
        if e.is_dir() {
            return None;
        }
        let set = if self.dark { &self.theme.file_colors.dark } else { &self.theme.file_colors.light };
        set.get(crate::icons::icon_ext(e)).copied()
    }
}

/// `#RRGGBB` or `#RRGGBBAA`. Pure.
pub fn parse_hex(s: &str) -> Option<Hsla> {
    let h = s.trim().strip_prefix('#')?;
    let v = u32::from_str_radix(h, 16).ok()?;
    match h.len() {
        6 => Some(gpui_kit::rgb(v).into()),
        8 => Some(gpui_kit::rgba(v).into()),
        _ => None,
    }
}

/// Puts the theme's colours over a palette (its dark or light set, as the palette is).
pub fn apply(p: &mut Palette) {
    let Some(t) = current() else { return };
    let set = if p.dark { &t.dark } else { &t.light };
    for (k, c) in set {
        if let Some(slot) = field(p, k) {
            *slot = *c;
        }
    }
}

fn field<'a>(p: &'a mut Palette, key: &str) -> Option<&'a mut Hsla> {
    Some(match key {
        "window_bg" => &mut p.window_bg,
        "titlebar_bg" => &mut p.titlebar_bg,
        "sidebar_bg" => &mut p.sidebar_bg,
        "content_bg" => &mut p.content_bg,
        "card_bg" => &mut p.card_bg,
        "bar_bg" => &mut p.bar_bg,
        "tile_bg" => &mut p.tile_bg,
        "tile_hover" => &mut p.tile_hover,
        "border" => &mut p.border,
        "divider" => &mut p.divider,
        "text" => &mut p.text,
        "text_secondary" => &mut p.text_secondary,
        "text_tertiary" => &mut p.text_tertiary,
        "accent" => &mut p.accent,
        "accent_text" => &mut p.accent_text,
        "hover" => &mut p.hover,
        "pressed" => &mut p.pressed,
        "selection" => &mut p.selection,
        "selection_border" => &mut p.selection_border,
        "tab_active" => &mut p.tab_active,
        "danger" => &mut p.danger,
        _ => return None,
    })
}

/// The theme's picture for an item: a folder's, its extension's, or (for a file without a picture of its own, such as a
/// program's) the theme's picture for every file.
pub fn icon_file(is_dir: bool, ext: &str, own_picture: bool) -> Option<PathBuf> {
    let t = current()?;
    pick_icon(&t.icons, is_dir, ext, own_picture)
}

/// [`icon_file`] for a given set of pictures. Pure.
fn pick_icon(icons: &HashMap<String, PathBuf>, is_dir: bool, ext: &str, own_picture: bool) -> Option<PathBuf> {
    if is_dir {
        return icons.get("folder").cloned();
    }
    let ext = ext.to_lowercase();
    if let Some(p) = icons.get(&ext).filter(|_| !ext.is_empty()) {
        return Some(p.clone());
    }
    (!own_picture).then(|| icons.get("file").cloned()).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Issue 997: a theme.toml saved as UTF-16 (Windows PowerShell's `>`) or with a UTF-8 byte order mark is read like a plain one.
    #[test]
    fn a_theme_file_in_utf16_or_with_a_byte_order_mark_is_read() {
        let text = "[dark]
accent = \"#4CC3FF\"
";
        let mut le = vec![0xFF, 0xFE];
        le.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
        let mut be = vec![0xFE, 0xFF];
        be.extend(text.encode_utf16().flat_map(u16::to_be_bytes));
        let mut bom = vec![0xEF, 0xBB, 0xBF];
        bom.extend(text.as_bytes());
        for bytes in [le, be, bom, text.as_bytes().to_vec()] {
            let read = toml_text(&bytes).expect("read");
            assert_eq!(read, text);
            let (dark, _) = parse_colors(&read).unwrap();
            assert_eq!(dark.len(), 1);
        }
        assert!(toml_text(&[0xC3, 0x28]).is_none(), "bytes that are no text are refused, not read as an empty file");
    }

    #[test]
    fn colours_are_read_by_the_palettes_names() {
        let (dark, light) = parse_colors("[dark]\naccent = \"#88C0D0\"\nwindow_bg = \"#2E3440CC\"\nnot_a_colour = \"#FFFFFF\"\ntext = \"blue\"\n[light]\naccent = \"#5E81AC\"\n").unwrap();
        let keys: Vec<&str> = dark.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(keys, ["accent", "window_bg"], "unknown keys and colours that are no #RRGGBB are left out");
        assert_eq!(light.len(), 1);
        assert!((dark[1].1.a - 0.8).abs() < 0.01, "#RRGGBBAA keeps its alpha");
        assert!(parse_colors("[dark\n").is_err());
    }

    /// Issue 2324: `[[file_colors]]` gives a colour to file names by extension.
    #[test]
    fn file_colours_are_read_by_extension_for_each_theme() {
        let text = "[dark]\naccent = \"#88C0D0\"\n\n\
            [[file_colors]]\nextensions = [\"png\", \".JPG\"]\ndark = \"#C792EA\"\nlight = \"#8E44AD\"\n\n\
            [[file_colors]]\nextensions = [\"rs\", \"png\"]\ncolor = \"#30B0C7\"\n\n\
            [[file_colors]]\nextensions = [\"md\"]\ncolor = \"#7D8FB3\"\nlight = \"#506080\"\n\n\
            [[file_colors]]\nextensions = [\"txt\"]\ncolor = \"blue\"\n\n\
            [[file_colors]]\ncolor = \"#FFFFFF\"\n";
        let f = parse_file_colors(text);
        let hex = |s: &str| parse_hex(s).unwrap();
        assert_eq!(f.dark.get("png"), Some(&hex("#C792EA")), "the first entry that names an extension wins");
        assert_eq!(f.light.get("jpg"), Some(&hex("#8E44AD")), "extensions are read without their dot, in lower case");
        assert_eq!(f.dark.get("rs"), Some(&hex("#30B0C7")), "color is for both themes");
        assert_eq!(f.light.get("rs"), Some(&hex("#30B0C7")));
        assert_eq!(f.dark.get("md"), Some(&hex("#7D8FB3")));
        assert_eq!(f.light.get("md"), Some(&hex("#506080")), "light wins over color");
        assert!(!f.dark.contains_key("txt"), "a colour that is no #RRGGBB is left out");
        assert_eq!(f.len(), 4);
        // the palette's colours are read as before beside it
        assert_eq!(parse_colors(text).unwrap().0.len(), 1);
        assert_eq!(parse_file_colors("[dark]\naccent = \"#88C0D0\"\n"), FileColors::default(), "a theme without file_colors has none");
        assert_eq!(parse_file_colors("file_colors = 3\n"), FileColors::default());
    }

    #[test]
    fn a_program_keeps_its_own_icon_unless_its_extension_has_a_picture() {
        let icons: HashMap<String, PathBuf> =
            [("folder", "f.svg"), ("file", "x.svg"), ("pdf", "pdf.png"), ("lnk", "lnk.svg")].into_iter().map(|(k, v)| (k.to_string(), PathBuf::from(v))).collect();
        assert_eq!(pick_icon(&icons, true, "", true), Some(PathBuf::from("f.svg")));
        assert_eq!(pick_icon(&icons, false, "PDF", false), Some(PathBuf::from("pdf.png")));
        assert_eq!(pick_icon(&icons, false, "txt", false), Some(PathBuf::from("x.svg")), "any other file");
        assert_eq!(pick_icon(&icons, false, "exe", true), None, "a program's own icon stays");
        assert_eq!(pick_icon(&icons, false, "lnk", true), Some(PathBuf::from("lnk.svg")), "unless its extension has a picture");
    }
}
