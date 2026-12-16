//! Installed TrueType faces shared by the on-page editor and PDF writer.
use std::{path::PathBuf, sync::OnceLock};
#[derive(Clone, Debug)]
pub struct FontFace {
    pub family: String,
    pub bold: bool,
    pub italic: bool,
    pub path: PathBuf,
}
impl FontFace {
    pub fn style(&self) -> &'static str {
        match (self.bold, self.italic) {
            (true, true) => "Bold Italic",
            (true, false) => "Bold",
            (false, true) => "Italic",
            _ => "Regular",
        }
    }
    pub fn ui_name(&self) -> String {
        format!("text:{}:{}", self.family, self.style())
    }
}
pub fn fonts() -> &'static [FontFace] {
    static FONTS: OnceLock<Vec<FontFace>> = OnceLock::new();
    FONTS.get_or_init(|| {
        let mut out = vec![];
        for (family, win, linux) in [
            ("Arial", "arial", "DejaVuSans"),
            ("Times New Roman", "times", "DejaVuSerif"),
            ("Courier New", "cour", "DejaVuSansMono"),
            ("Georgia", "georgia", ""),
            ("Verdana", "verdana", ""),
        ] {
            for (bold, italic, suffix, win_suffix) in [
                (false, false, "", ""),
                (true, false, " Bold", "bd"),
                (false, true, " Italic", "i"),
                (true, true, " Bold Italic", "bi"),
            ] {
                let linux_suffix = match (bold, italic) {
                    (true, true) if linux == "DejaVuSerif" => "-BoldItalic",
                    (true, true) => "-BoldOblique",
                    (true, false) => "-Bold",
                    (false, true) if linux == "DejaVuSerif" => "-Italic",
                    (false, true) => "-Oblique",
                    _ => "",
                };
                let candidates = [
                    PathBuf::from(format!(
                        "/System/Library/Fonts/Supplemental/{family}{suffix}.ttf"
                    )),
                    PathBuf::from(
                        std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into()),
                    )
                    .join(format!("Fonts/{win}{win_suffix}.ttf")),
                    PathBuf::from(format!(
                        "/usr/share/fonts/truetype/dejavu/{linux}{linux_suffix}.ttf"
                    )),
                ];
                if let Some(path) = candidates.into_iter().find(|p| p.is_file()) {
                    // Keep the displayed family honest on Linux.
                    let family = if path.starts_with("/usr/") {
                        linux.to_owned()
                    } else {
                        family.to_owned()
                    };
                    out.push(FontFace {
                        family,
                        bold,
                        italic,
                        path,
                    });
                }
            }
        }
        out
    })
}
/// Pick a catalogue face for PDF text, including subset and PostScript names.
/// The eyedropper and existing-text editor must agree on substitutions.
pub fn pdf_face_index(base: &str) -> Option<usize> {
    let name = base
        .rsplit('+')
        .next()?
        .to_ascii_lowercase()
        .replace([' ', '-', '_', ','], "");
    let bold = ["bold", "demi", "black", "heavy"]
        .iter()
        .any(|w| name.contains(w));
    let italic = name.contains("italic") || name.contains("oblique") || name.ends_with("it");
    // Match canonical family prefixes before falling back to similar faces.
    let family = if name.starts_with("georgia") && fonts().iter().any(|f| f.family == "Georgia") {
        "Georgia"
    } else if name.starts_with("verdana") && fonts().iter().any(|f| f.family == "Verdana") {
        "Verdana"
    } else if [
        "courier",
        "consolas",
        "menlo",
        "monaco",
        "lucidaconsole",
        "mono",
    ]
    .iter()
    .any(|w| name.contains(w))
    {
        "Courier New"
    } else if [
        "times",
        "cambria",
        "garamond",
        "palatino",
        "baskerville",
        "bookantiqua",
        "georgia",
    ]
    .iter()
    .any(|w| name.contains(w))
        || name.contains("serif") && !name.contains("sans")
    {
        "Times New Roman"
    } else {
        "Arial"
    };
    fonts()
        .iter()
        .enumerate()
        .min_by_key(|(_, f)| {
            let equivalent = match f.family.as_str() {
                "DejaVuSans" => "Arial",
                "DejaVuSerif" => "Times New Roman",
                "DejaVuSansMono" => "Courier New",
                family => family,
            };
            (equivalent != family, f.bold != bold, f.italic != italic)
        })
        .map(|(index, _)| index)
}

/// Portable annotation font identity; never trusts a filesystem path from a PDF.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AnnotationFont {
    pub family: String,
    pub bold: bool,
    pub italic: bool,
}
impl AnnotationFont {
    pub fn from_face(face: &FontFace) -> Self {
        Self {
            family: face.family.clone(),
            bold: face.bold,
            italic: face.italic,
        }
    }
    pub fn resolve(&self) -> Option<&'static FontFace> {
        let fonts = fonts();
        fonts
            .iter()
            .find(|f| f.family == self.family && f.bold == self.bold && f.italic == self.italic)
            .or_else(|| {
                fonts
                    .iter()
                    .find(|f| f.bold == self.bold && f.italic == self.italic)
            })
            .or_else(|| fonts.first())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Alignment {
    #[default]
    Left,
    Center,
    Right,
    Justified,
}
#[derive(Clone, Debug, Default)]
pub struct TextFormat {
    pub font: Option<PathBuf>,
    pub alignment: Alignment,
}
