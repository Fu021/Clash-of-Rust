use anyhow::{Context, Result, ensure};
use resvg::{tiny_skia, usvg};
use serde::Deserialize;
use std::{
    fs::File,
    io::{self, Cursor, Read},
    path::Path,
};
use zip::{CompressionMethod, ZipArchive};

pub const MAX_BYTES: usize = 2 * 1024 * 1024;
pub const PROMPT_NAME: &str = "clash-of-rust-theme-agent.md";
pub const AGENT_PROMPT: &str =
    include_str!("../../../../resources/appearance/agent-theme-prompt.md");
pub const EXAMPLE: &[u8] =
    include_bytes!("../../../../resources/appearance/examples/north-pole.cor-theme");
const FILE_NAME: &str = "appearance.cor-theme";
const SVG_NS: &str = "http://www.w3.org/2000/svg";
const ASSETS: [(&str, u32, u32); 5] = [
    ("assets/cat.svg", 128, 128),
    ("assets/wordmark.svg", 480, 95),
    ("assets/landscape.svg", 700, 266),
    ("assets/sprig.svg", 315, 113),
    ("assets/postmark.svg", 207, 102),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct Color(pub [u8; 4]);

impl TryFrom<String> for Color {
    type Error = &'static str;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        let digits = value.strip_prefix('#').ok_or("expected a hex color")?;
        if !matches!(digits.len(), 6 | 8) || !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err("expected a hex color");
        }
        let mut rgba = [255; 4];
        for (index, channel) in rgba.iter_mut().take(digits.len() / 2).enumerate() {
            *channel = u8::from_str_radix(&digits[index * 2..][..2], 16)
                .map_err(|_| "expected a hex color")?;
        }
        Ok(Self(rgba))
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Palette {
    pub canvas: Color,
    pub canvas_bottom: Color,
    pub sidebar: Color,
    pub sidebar_bottom: Color,
    pub surface: Color,
    pub inset: Color,
    pub raised: Color,
    pub panel_top: Color,
    pub panel_bottom: Color,
    pub ink: Color,
    pub secondary: Color,
    pub muted: Color,
    pub trim: Color,
    pub line: Color,
    pub subtle_line: Color,
    pub chrome_hover: Color,
    pub accent: Color,
    pub accent_wash: Color,
    pub primary: Color,
    pub primary_bottom: Color,
    pub success: Color,
    pub success_wash: Color,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    version: u32,
    name: String,
    template: String,
    palette: Palette,
}

pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub premultiplied_rgba: Vec<u8>,
}

pub struct Pack {
    pub name: String,
    pub palette: Palette,
    pub pictures: [Picture; 5],
}

pub struct Preview {
    pub name: String,
    pub palette: Palette,
    pub landscape: Picture,
}

fn read_entry(
    archive: &mut ZipArchive<Cursor<&[u8]>>,
    name: &str,
    limit: usize,
) -> Result<Vec<u8>> {
    let entry = archive
        .by_name(name)
        .with_context(|| format!("Missing {name}"))?;
    ensure!(
        entry.is_file()
            && !entry.is_symlink()
            && !entry.encrypted()
            && entry
                .unix_mode()
                .is_none_or(|mode| matches!(mode & 0o170000, 0 | 0o100000))
            && matches!(
                entry.compression(),
                CompressionMethod::Stored | CompressionMethod::Deflated
            )
            && entry.size() > 0
            && entry.size() <= limit as u64,
        "Invalid theme entry: {name}"
    );
    let expected = entry.size() as usize;
    let mut contents = Vec::with_capacity(expected);
    entry.take((limit + 1) as u64).read_to_end(&mut contents)?;
    ensure!(
        contents.len() == expected,
        "Invalid theme entry length: {name}"
    );
    Ok(contents)
}

fn luminance(color: Color) -> f64 {
    color.0[..3]
        .iter()
        .zip([0.2126, 0.7152, 0.0722])
        .map(|(&channel, weight)| {
            let value = f64::from(channel) / 255.;
            weight
                * if value <= 0.04045 {
                    value / 12.92
                } else {
                    ((value + 0.055) / 1.055).powf(2.4)
                }
        })
        .sum()
}

impl Palette {
    fn check(&self) -> Result<()> {
        let surfaces = [
            self.canvas,
            self.canvas_bottom,
            self.sidebar,
            self.sidebar_bottom,
            self.surface,
            self.inset,
            self.raised,
            self.panel_top,
            self.panel_bottom,
        ];
        let text = [self.ink, self.secondary, self.muted, self.accent];
        ensure!(
            surfaces
                .into_iter()
                .chain(text)
                .chain([
                    self.trim,
                    self.chrome_hover,
                    self.accent_wash,
                    self.primary,
                    self.primary_bottom,
                    self.success,
                    self.success_wash
                ])
                .all(|color| color.0[3] == 255),
            "Theme colors must be opaque except line and subtle-line"
        );
        for (front, back) in text
            .into_iter()
            .flat_map(|front| surfaces.map(|back| (front, back)))
            .chain([
                (self.ink, self.primary),
                (self.ink, self.primary_bottom),
                (self.ink, self.accent_wash),
                (self.ink, self.chrome_hover),
                (self.success, self.success_wash),
            ])
        {
            let (front, back) = (luminance(front), luminance(back));
            ensure!(
                (front + 0.05) / (back + 0.05) >= 4.5,
                "Theme text must be lighter than its background, with at least 4.5:1 contrast"
            );
        }
        Ok(())
    }
}

fn svg_picture(data: &[u8], width: u32, height: u32) -> Result<Picture> {
    let options = roxmltree::ParsingOptions {
        nodes_limit: 4096,
        ..Default::default()
    };
    let source = std::str::from_utf8(data)?;
    ensure!(
        !source.contains("<!DOCTYPE"),
        "SVG document types are unsupported"
    );
    let document = roxmltree::Document::parse_with_options(source, options)?;
    let root = document.root_element();
    ensure!(
        root.has_tag_name((SVG_NS, "svg")),
        "Expected a standalone SVG"
    );
    let mut path_commands = 0;
    for node in document.descendants() {
        ensure!(!node.is_pi(), "SVG processing instructions are unsupported");
        if !node.is_element() {
            ensure!(
                node.text().is_none_or(|text| text.trim().is_empty()) || node.is_comment(),
                "SVG text is unsupported"
            );
            continue;
        }
        ensure!(
            node.ancestors().take(26).count() <= 24
                && node.tag_name().namespace() == Some(SVG_NS)
                && match node.tag_name().name() {
                    "svg" => node == root,
                    "g" | "path" | "rect" | "circle" | "ellipse" | "line" | "polygon"
                    | "polyline" | "defs" | "linearGradient" | "radialGradient" | "stop" => true,
                    _ => false,
                },
            "Unsupported SVG element or nesting"
        );
        for attr in node.attributes() {
            let value = attr.value();
            let valid = match attr.name() {
                "fill" | "stroke" => {
                    value == "none"
                        || Color::try_from(value.to_owned()).is_ok()
                        || value
                            .strip_prefix("url(#")
                            .and_then(|id| id.strip_suffix(')'))
                            .is_some_and(simple_id)
                }
                "stop-color" => Color::try_from(value.to_owned()).is_ok(),
                "id" => simple_id(value),
                "d" => {
                    path_commands += value.bytes().filter(u8::is_ascii_alphabetic).count();
                    path_commands <= 500_000
                        && value.bytes().all(|byte| {
                            b"MmZzLlHhVvCcSsQqTtAa0123456789., +- \r\n\t".contains(&byte)
                        })
                }
                "transform" | "gradientTransform" => {
                    value.len() <= 128
                        && value
                            .bytes()
                            .all(|byte| b"matrixnslteckwyo0123456789., +-()\r\n\t".contains(&byte))
                }
                "fill-rule" => matches!(value, "evenodd" | "nonzero"),
                "stroke-linecap" => matches!(value, "round" | "butt" | "square"),
                "stroke-linejoin" => matches!(value, "round" | "miter" | "bevel"),
                "shape-rendering" => matches!(value, "crispEdges" | "geometricPrecision"),
                "opacity" => {
                    matches!(
                        node.tag_name().name(),
                        "path" | "rect" | "circle" | "ellipse" | "line" | "polygon" | "polyline"
                    ) && value.len() <= 32
                        && value
                            .parse::<f32>()
                            .is_ok_and(|opacity| (0. ..=1.).contains(&opacity))
                }
                "viewBox" | "width" | "height" | "x" | "y" | "x1" | "y1" | "x2" | "y2" | "cx"
                | "cy" | "r" | "rx" | "ry" | "fx" | "fy" | "fill-opacity" | "stroke-width"
                | "stroke-opacity" | "points" | "offset" | "stop-opacity" => {
                    value.len() <= 4096
                        && value
                            .bytes()
                            .all(|byte| b"0123456789., +-%\r\n\t".contains(&byte))
                }
                _ => false,
            };
            ensure!(
                attr.namespace().is_none() && valid,
                "Unsupported SVG attribute or value"
            );
        }
    }
    let view_box = root
        .attribute("viewBox")
        .context("SVG viewBox is required")?;
    let bounds: Vec<f32> = view_box
        .split_ascii_whitespace()
        .map(str::parse)
        .collect::<Result<_, _>>()?;
    ensure!(
        bounds.len() == 4
            && bounds
                .iter()
                .all(|value| value.is_finite() && value.abs() <= 4096.)
            && bounds[2] > 0.
            && bounds[3] > 0.
            && (bounds[2] / bounds[3] / (width as f32 / height as f32) - 1.).abs() <= 0.05,
        "SVG viewBox does not match its slot"
    );
    let tree = usvg::Tree::from_xmltree(&document, &usvg::Options::default())?;
    let size = tree.size();
    ensure!(
        size.width() <= 4096.
            && size.height() <= 4096.
            && (size.width() / size.height() / (width as f32 / height as f32) - 1.).abs() <= 0.05,
        "SVG dimensions do not match its slot"
    );
    let scale = (width as f32 / size.width()).min(height as f32 / size.height());
    let mut pixels =
        tiny_skia::Pixmap::new(width, height).context("Cannot allocate theme image")?;
    let placement = tiny_skia::Transform::from_scale(scale, scale).post_translate(
        (width as f32 - size.width() * scale) / 2.,
        (height as f32 - size.height() * scale) / 2.,
    );
    resvg::render(&tree, placement, &mut pixels.as_mut());
    ensure!(
        pixels.pixels().iter().any(|pixel| pixel.alpha() != 0),
        "SVG has no visible artwork"
    );
    Ok(Picture {
        width,
        height,
        premultiplied_rgba: pixels.take(),
    })
}

fn simple_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 48
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

fn read_manifest(data: &[u8]) -> Result<(ZipArchive<Cursor<&[u8]>>, Manifest)> {
    ensure!(
        data.len() <= MAX_BYTES && data.starts_with(b"PK\x03\x04"),
        "Expected a ZIP theme pack up to 2 MiB"
    );
    let mut archive = ZipArchive::new(Cursor::new(data))?;
    ensure!(
        archive.len() == ASSETS.len() + 1
            && archive.offset() == 0
            && archive
                .decompressed_size()
                .is_some_and(|size| size <= 3 * 1024 * 1024),
        "Unexpected or oversized theme entries"
    );
    archive.validate_header_consistency()?;
    let manifest: Manifest =
        serde_json::from_slice(&read_entry(&mut archive, "theme.json", 4096)?)?;
    ensure!(
        manifest.version == 1 && manifest.template == "postal",
        "Unsupported theme version or template"
    );
    ensure!(
        !manifest.name.trim().is_empty()
            && manifest.name.chars().count() <= 48
            && manifest
                .name
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_')),
        "Invalid theme name"
    );
    manifest.palette.check()?;
    Ok((archive, manifest))
}

pub fn parse(data: &[u8]) -> Result<Pack> {
    let (mut archive, manifest) = read_manifest(data)?;
    let pictures = ASSETS.map(|(name, width, height)| {
        svg_picture(&read_entry(&mut archive, name, MAX_BYTES)?, width, height)
            .with_context(|| format!("Invalid theme artwork: {name}"))
    });
    let [cat, wordmark, landscape, sprig, postmark] = pictures;
    Ok(Pack {
        name: manifest.name,
        palette: manifest.palette,
        pictures: [cat?, wordmark?, landscape?, sprig?, postmark?],
    })
}

pub fn read(path: &Path) -> Result<Vec<u8>> {
    ensure!(
        path.symlink_metadata()?.is_file(),
        "Select a regular theme file"
    );
    let file = File::open(path)?;
    ensure!(file.metadata()?.is_file(), "Select a regular theme file");
    let mut bytes = Vec::new();
    file.take((MAX_BYTES + 1) as u64).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= MAX_BYTES, "Theme pack exceeds 2 MiB");
    Ok(bytes)
}

pub fn installed(root: &Path) -> bool {
    root.join(FILE_NAME)
        .symlink_metadata()
        .is_ok_and(|meta| meta.is_file())
}

pub fn revision(root: &Path) -> i32 {
    i32::from(installed(root))
}

pub fn load(root: &Path) -> Result<Pack> {
    parse(&read(&root.join(FILE_NAME))?)
}

pub fn load_preview(root: &Path) -> Result<Preview> {
    let data = read(&root.join(FILE_NAME))?;
    let (mut archive, manifest) = read_manifest(&data)?;
    let (name, width, height) = ASSETS[2];
    let landscape = svg_picture(
        &read_entry(&mut archive, name, MAX_BYTES)?,
        width.div_ceil(4),
        height.div_ceil(4),
    )?;
    Ok(Preview {
        name: manifest.name,
        palette: manifest.palette,
        landscape,
    })
}

pub fn install(root: &Path, data: &[u8]) -> Result<String> {
    let pack = parse(data)?;
    super::atomic_write(&root.join(FILE_NAME), data)?;
    Ok(pack.name)
}

pub fn remove(root: &Path) -> Result<()> {
    match super::remove_file(&root.join(FILE_NAME)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error.into()),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_example_through_the_regular_install_path() {
        let root = tempfile::tempdir().unwrap();
        assert!(!installed(root.path()));
        let installed_pack = install(root.path(), EXAMPLE).unwrap();
        let reopened = load(root.path()).unwrap();
        assert!(!reopened.name.is_empty());
        assert_eq!(reopened.name, installed_pack);
        let thumbnail = load_preview(root.path()).unwrap();
        assert_eq!(thumbnail.name, reopened.name);
        assert_eq!(thumbnail.palette.canvas, reopened.palette.canvas);
        assert_eq!(
            (thumbnail.landscape.width, thumbnail.landscape.height),
            (175, 67)
        );
        assert!(
            thumbnail
                .landscape
                .premultiplied_rgba
                .iter()
                .any(|&byte| byte != 0)
        );
        assert_eq!(revision(root.path()), 1);
        assert!(
            reopened
                .pictures
                .iter()
                .all(|image| image.premultiplied_rgba.iter().any(|&byte| byte != 0))
        );
        assert!(install(root.path(), b"invalid archive").is_err());
        assert_eq!(read(&root.path().join(FILE_NAME)).unwrap(), EXAMPLE);
        remove(root.path()).unwrap();
        assert!(!installed(root.path()));
    }

    #[test]
    fn artwork_only_accepts_bounded_local_shapes() {
        for content in [
            "<script/>",
            "<image href='https://example.test/image.svg'/>",
            "<path d='M0 0L10 10' style='fill:red'/>",
            "<path d='M0 0L10 10' fill='url(/local.svg)'/>",
            "<use href='#recursive'/>",
            "<g opacity='.5'><rect width='12' height='12'/></g>",
        ] {
            let svg = format!("<svg xmlns='{SVG_NS}' viewBox='0 0 100 100'>{content}</svg>");
            assert!(svg_picture(svg.as_bytes(), 128, 128).is_err(), "{content}");
        }
        let svg = format!(
            "<!DOCTYPE svg><svg xmlns='{SVG_NS}' viewBox='0 0 100 100'><rect width='50' height='50'/></svg>"
        );
        assert!(svg_picture(svg.as_bytes(), 128, 128).is_err());
    }

    #[test]
    fn archive_requires_exact_file_names_and_valid_headers() {
        let mut archive = ZipArchive::new(Cursor::new(EXAMPLE)).unwrap();
        let options = zip::write::SimpleFileOptions::default();
        for unexpected in ["../theme.json", "assets/extra.svg"] {
            let mut modified = zip::ZipWriter::new(Cursor::new(Vec::new()));
            for name in std::iter::once("theme.json").chain(ASSETS.map(|asset| asset.0)) {
                let target = if name == "theme.json" {
                    unexpected
                } else {
                    name
                };
                modified.start_file(target, options).unwrap();
                io::copy(&mut archive.by_name(name).unwrap(), &mut modified).unwrap();
            }
            assert!(parse(&modified.finish().unwrap().into_inner()).is_err());
        }
        assert!(parse(&EXAMPLE[..EXAMPLE.len() - 1]).is_err());
        assert!(parse(&vec![0; MAX_BYTES + 1]).is_err());
    }
}
