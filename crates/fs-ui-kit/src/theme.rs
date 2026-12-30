use gpui::{rgb, Rgba, SharedString};
pub const UI_FONT: &str = "Microsoft YaHei UI";
pub const DEFAULT_MONO: &str = "DejaVu Sans Mono";

pub struct Palette;
impl Palette {
    pub fn window() -> Rgba {
        rgb(0xf2f2f2)
    }
    pub fn panel() -> Rgba {
        rgb(0xf7f7f7)
    }
    pub fn content() -> Rgba {
        rgb(0xffffff)
    }
    pub fn border() -> Rgba {
        rgb(0xd4d4d4)
    }
    pub fn text() -> Rgba {
        rgb(0x2b2b2b)
    }
    pub fn muted() -> Rgba {
        rgb(0x777777)
    }
    pub fn accent() -> Rgba {
        rgb(0x2675bf)
    }
    pub fn accent_light() -> Rgba {
        rgb(0xe7f1fb)
    }
    pub fn error() -> Rgba {
        rgb(0xc0392b)
    }
    pub fn success() -> Rgba {
        rgb(0x2e8b57)
    }
    pub fn warning() -> Rgba {
        rgb(0xb7791f)
    }
    pub fn hover() -> Rgba {
        rgb(0xe8f1fa)
    }
    pub fn selection() -> Rgba {
        rgb(0xcce8ff)
    }
}

/// Translate stored FinalShell filenames into DirectWrite family names.
pub fn mono_font(family: &str) -> SharedString {
    match family
        .trim()
        .trim_end_matches(".ttf")
        .trim_end_matches("-Regular")
        .trim_end_matches("-Medium")
        .trim_end_matches("-Bold")
    {
        "" | "DejaVuSansMono" => DEFAULT_MONO,
        "Consola" => "Consolas",
        "IBMPlexMono" => "IBM Plex Mono",
        "Inconsolatat" => "Inconsolata",
        "JetBrainsMono" => "JetBrains Mono",
        "NanumGothicCoding" => "NanumGothicCoding",
        "NotoSansMono" => "Noto Sans Mono",
        "NovaMono" => "Nova Mono",
        "PTMono" => "PT Mono",
        "RobotoMono" => "Roboto Mono",
        "ShareTechMono" => "Share Tech Mono",
        "SourceCodePro" => "Source Code Pro",
        "SpaceMono" => "Space Mono",
        "UbuntuMono" => "Ubuntu Mono",
        other => return other.to_string().into(),
    }
    .into()
}
