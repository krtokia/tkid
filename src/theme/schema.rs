use super::*;
use serde::{Deserialize, Serialize};
use std::{fs, io::Cursor, path::Path};

pub(super) const MIB: usize = 1024 * 1024;
pub const DEFAULT: &str = include_str!("default.toml");

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Theme {
    pub schema_version: u8,
    pub name: String,
    pub background: Background,
    pub colors: Colors,
    pub typography: Typography,
    pub layout: Layout,
    pub copy: Copy,
    pub motion: Motion,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Motion {
    pub background: String,
    pub speed: u16,
    pub intensity: u8,
    pub entrance: String,
    pub stagger: bool,
    pub interaction: String,
    pub waiting: String,
    pub success: String,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Background {
    pub kind: String,
    pub image: Option<String>,
    pub align: String,
    pub fit: String,
    pub overlay: u8,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Colors {
    pub light: Palette,
    pub dark: Palette,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Palette {
    pub background: String,
    pub surface: String,
    pub text: String,
    pub accent: String,
    pub error: String,
    pub focus: String,
    /// 로고와 작은 장식에 쓰는 두 번째 강조색. 없으면 accent 를 쓴다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mark: Option<String>,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Typography {
    pub font: String,
    pub size: u8,
    pub weight: u16,
    pub leading: f32,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Layout {
    pub placement: String,
    pub width: u16,
    pub padding: u8,
    pub radius: u8,
    pub mobile: String,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Copy {
    ko: Words,
    en: Words,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Words {
    title: Option<String>,
    welcome: Option<String>,
    help: Option<String>,
}

fn plain(s: &str, max: usize) -> bool {
    !s.trim().is_empty()
        && s.chars().count() <= max
        && !s.chars().any(char::is_control)
        && !s.contains(['<', '>', '{', '}', '\\'])
        && !s.contains("//")
        && !["url(", "javascript:", "data:", "@import", "http:", "https:"]
            .iter()
            .any(|x| s.to_ascii_lowercase().contains(x))
}
fn asset_id(s: &str) -> bool {
    (1..=48).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

fn luminance(color: &str) -> Result<f64> {
    ensure!(
        color.len() == 7
            && color.starts_with('#')
            && color[1..].bytes().all(|b| b.is_ascii_hexdigit()),
        "expected #RRGGBB"
    );
    let rgb = u32::from_str_radix(&color[1..], 16)?;
    let channel = |n: u32| {
        let s = f64::from(n & 255) / 255.;
        if s <= 0.04045 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    Ok(0.2126 * channel(rgb >> 16) + 0.7152 * channel(rgb >> 8) + 0.0722 * channel(rgb))
}
impl Palette {
    pub fn foreground(&self) -> Result<&'static str> {
        Ok(if luminance(&self.accent)? > 0.179 {
            "#000000"
        } else {
            "#ffffff"
        })
    }
    fn validate(&self) -> Result<()> {
        luminance(&self.background)?;
        let surface = luminance(&self.surface)? + 0.05;
        for (color, minimum) in [
            (&self.text, 4.5),
            (&self.accent, 4.5),
            (&self.error, 4.5),
            (&self.focus, 3.),
            (self.mark.as_ref().unwrap_or(&self.accent), 3.),
        ] {
            let v = luminance(color)? + 0.05;
            ensure!(
                v.max(surface) / v.min(surface) >= minimum,
                "insufficient contrast"
            );
        }
        Ok(())
    }
}

// Fill omitted settings from the embedded schema. Typed decoding
// after merging rejects unknown keys at every depth, including locale tables.
fn defaults(target: &mut toml::Value, base: toml::Value) {
    if let (Some(t), toml::Value::Table(b)) = (target.as_table_mut(), base) {
        for (k, v) in b {
            if let Some(old) = t.get_mut(&k) {
                defaults(old, v)
            } else {
                t.insert(k, v);
            }
        }
    }
}
pub fn parse(raw: &str) -> Result<Theme> {
    let mut v = toml::from_str::<toml::Value>(raw).context("invalid theme.toml")?;
    ensure!(
        v.get("schema_version").is_some() && v.get("name").is_some(),
        "schema_version and name required"
    );
    match v.get("schema_version").and_then(toml::Value::as_integer) {
        Some(1) => ensure!(v.get("motion").is_none(), "motion requires v2"),
        Some(2) => ensure!(
            v.get("motion").is_some_and(toml::Value::is_table),
            "motion table required"
        ),
        _ => anyhow::bail!("unsupported theme version"),
    }
    defaults(&mut v, toml::from_str(DEFAULT)?);
    let t: Theme = v.try_into()?;
    ensure!(plain(&t.name, 64), "invalid theme version or name");
    let b = &t.background;
    ensure!(
        matches!(b.kind.as_str(), "solid" | "gradient" | "image")
            && (b.kind == "image") == b.image.is_some()
            && b.image.as_deref().is_none_or(asset_id)
            && matches!(
                b.align.as_str(),
                "center" | "left" | "right" | "top" | "bottom"
            )
            && matches!(b.fit.as_str(), "contain" | "cover")
            && b.overlay <= 80,
        "invalid background"
    );
    let m = &t.motion;
    ensure!(
        matches!(
            m.background.as_str(),
            "none" | "drift" | "aurora" | "kenburns" | "particles" | "waves"
        ) && (m.background != "kenburns" || b.kind == "image")
            && (50..=200).contains(&m.speed)
            && (1..=100).contains(&m.intensity)
            && matches!(
                m.entrance.as_str(),
                "none" | "fade" | "rise" | "scale" | "blur"
            )
            && matches!(m.interaction.as_str(), "calm" | "lively")
            && matches!(m.waiting.as_str(), "none" | "pulse" | "ring")
            && matches!(m.success.as_str(), "none" | "check" | "burst"),
        "invalid motion"
    );
    t.colors.light.validate()?;
    t.colors.dark.validate()?;
    let f = &t.typography;
    ensure!(
        asset_id(&f.font)
            && (14..=20).contains(&f.size)
            && matches!(f.weight, 400 | 500 | 600)
            && (1.35..=1.9).contains(&f.leading),
        "invalid typography"
    );
    let l = &t.layout;
    ensure!(
        matches!(l.placement.as_str(), "center" | "split")
            && (340..=560).contains(&l.width)
            && (16..=48).contains(&l.padding)
            && l.radius <= 36
            && matches!(l.mobile.as_str(), "center" | "top"),
        "invalid layout"
    );
    for w in [&t.copy.ko, &t.copy.en] {
        for (s, n) in [(&w.title, 48), (&w.welcome, 160), (&w.help, 120)] {
            ensure!(s.as_deref().is_none_or(|x| plain(x, n)), "invalid copy");
        }
    }
    Ok(t)
}

fn read(p: &Path, max: usize) -> Result<Vec<u8>> {
    use std::io::Read;
    let metadata = p.symlink_metadata()?;
    ensure!(
        metadata.is_file() && metadata.len() <= max as u64,
        "bad file or too large"
    );
    let mut bytes = vec![];
    fs::File::open(p)?
        .take(max as u64 + 1)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= max);
    Ok(bytes)
}

pub(super) fn picture(bytes: &[u8]) -> Result<Vec<u8>> {
    ensure!(bytes.len() <= 6 * MIB);
    use image::{ImageFormat, ImageReader, Limits};
    let mut reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    ensure!(matches!(
        reader.format(),
        Some(ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP)
    ));
    let mut limits = Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(96 * MIB as u64);
    reader.limits(limits);
    let decoder = reader.into_decoder()?;
    use image::ImageDecoder;
    let (w, h) = decoder.dimensions();
    ensure!(w * h <= 8_000_000 && decoder.total_bytes() <= 64 * MIB as u64);
    let image = image::DynamicImage::from_decoder(decoder)?;
    let mut out = Cursor::new(vec![]);
    image.write_to(&mut out, ImageFormat::Png)?;
    ensure!(out.position() <= 12 * MIB as u64);
    Ok(out.into_inner())
}

pub(super) fn font(bytes: &[u8]) -> Result<()> {
    ensure!(bytes.len() <= 2 * MIB);
    let sfnt = woff2_rs::decode_with_limits(
        bytes,
        &woff2_rs::Limits {
            input: 2 * MIB,
            decoded: 12 * MIB,
            intermediate: 12 * MIB,
            ..Default::default()
        },
    )?;
    let face = ttf_parser::Face::parse(&sfnt, 0).map_err(|_| anyhow::anyhow!("invalid font"))?;
    ensure!(
        face.tables().svg.is_none() && face.tables().cmap.is_some() && face.number_of_glyphs() > 1,
        "invalid font tables"
    );
    Ok(())
}

pub fn import(dir: &Path) -> Result<Bundle> {
    ensure!(dir.symlink_metadata()?.is_dir());
    let raw = String::from_utf8(read(&dir.join("theme.toml"), 65536)?)?;
    let theme = parse(&raw)?;
    let assets = dir.join("assets");
    let mut ids = vec![];
    if let Some(id) = &theme.background.image {
        ids.push(id.as_str())
    }
    if theme.typography.font != "system" {
        ids.push(&theme.typography.font)
    }
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        ensure!(
            entry.file_name() == "theme.toml"
                || (entry.file_name() == "assets" && entry.file_type()?.is_dir()),
            "unexpected theme file"
        );
    }
    if !ids.is_empty() || assets.exists() {
        ensure!(assets.symlink_metadata()?.is_dir());
        for entry in fs::read_dir(&assets)? {
            let entry = entry?;
            ensure!(
                entry.file_type()?.is_file()
                    && entry.file_name().to_str().is_some_and(|s| ids.contains(&s)),
                "unexpected asset"
            );
        }
    }
    let mut image = vec![];
    let mut data = vec![];
    if let Some(id) = &theme.background.image {
        image = picture(&read(&assets.join(id), 6 * MIB)?)?;
    }
    if theme.typography.font != "system" {
        data = read(&assets.join(&theme.typography.font), 2 * MIB)?;
        font(&data)?;
    }
    Ok(Bundle {
        raw,
        theme,
        image,
        font: data,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ui/dev/themes.json(개발용 화면 미리보기의 테마 목록)이 기본 테마·예제 테마와 같은지 본다.
    /// 다르면 `TKID_UPDATE_DEV=1 cargo test dev_preview_themes` 로 다시 만든다.
    #[test]
    fn dev_preview_themes_are_current() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut out = serde_json::Map::new();
        out.insert(
            "default".into(),
            serde_json::to_value(parse(DEFAULT).unwrap()).unwrap(),
        );
        let mut dirs: Vec<_> = fs::read_dir(root.join("examples/themes"))
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        dirs.sort();
        for d in dirs {
            let raw = fs::read_to_string(d.join("theme.toml")).unwrap();
            let id = d.file_name().unwrap().to_string_lossy().into_owned();
            out.insert(id, serde_json::to_value(parse(&raw).unwrap()).unwrap());
        }
        let text = serde_json::to_string_pretty(&out).unwrap() + "\n";
        let file = root.join("ui/dev/themes.json");
        if std::env::var_os("TKID_UPDATE_DEV").is_some() {
            fs::write(&file, &text).unwrap();
        }
        assert!(
            fs::read_to_string(&file).unwrap_or_default() == text,
            "ui/dev/themes.json is stale: TKID_UPDATE_DEV=1 cargo test dev_preview_themes"
        );
    }

    #[test]
    fn theme_schema_rejects_unsafe_values() {
        assert!(parse(DEFAULT).is_ok());
        assert!(parse("schema_version=2\nname='bad'").is_err());
        for field in [
            "extra=1",
            "[layout]\ncss='display:none'",
            "[colors.light]\ntext='red'",
            "[colors.dark]\naccent='#182339'",
            "[colors.dark]\nmark='#182339'",
            "[colors.light]\nmark='red'",
            "[copy.ko]\ntitle='<script>'",
            "[copy.en]\nhelp='https://example.test'",
            "[copy.fr]\ntitle='bonjour'",
            "[background]\nkind='image'\nimage='../a'",
            "[background]\nkind='image'\nimage='https://example.test/bg.png'",
            "[typography]\nfont='a.woff2'",
            "[typography]\nsize=0",
        ] {
            assert!(
                parse(&format!("schema_version=1\nname='test'\n{field}")).is_err(),
                "{field}"
            );
        }
    }

    #[test]
    fn motion_limits_and_legacy_defaults() {
        let v1 = "schema_version=1\nname='legacy'";
        assert_eq!(parse(v1).unwrap().motion.background, "none");
        assert!(parse(&format!("{v1}\n[motion]")).is_err());
        let v2 = "schema_version=2\nname='test'\n[motion]";
        assert!(parse(v2).is_ok());
        for field in [
            "speed=49",
            "speed=201",
            "speed=100.5",
            "intensity=0",
            "intensity=101",
            "background='kenburns'",
            "background='url(https://example.test)'",
            "interaction='other'",
            "waiting='other'",
            "success='other'",
            "entrance='other'",
            "stagger=1",
            "css='x'",
        ] {
            assert!(parse(&format!("{v2}\n{field}")).is_err(), "{field}");
        }
    }

    #[test]
    fn theme_assets_are_limited_and_reencoded() {
        use image::{DynamicImage, ImageFormat};
        for format in [ImageFormat::Png, ImageFormat::WebP, ImageFormat::Jpeg] {
            let mut data = Cursor::new(vec![]);
            DynamicImage::new_rgb8(4, 4)
                .write_to(&mut data, format)
                .unwrap();
            let converted = picture(data.get_ref()).unwrap();
            assert_eq!(image::guess_format(&converted).unwrap(), ImageFormat::Png);
        }
        let mut data = Cursor::new(vec![]);
        DynamicImage::new_rgb8(4097, 1)
            .write_to(&mut data, ImageFormat::Png)
            .unwrap();
        assert!(picture(data.get_ref()).is_err());
        assert!(picture(b"<svg/>").is_err());
        assert!(font(b"wOF2bad").is_err());
        let dir = tempfile::tempdir_in("target").unwrap();
        fs::write(
            dir.path().join("theme.toml"),
            "schema_version=1\nname='x'\n[background]\nkind='image'\nimage='x'",
        )
        .unwrap();
        let file = dir.path().join("assets/x");
        fs::create_dir(file.parent().unwrap()).unwrap();
        fs::File::create(&file)
            .unwrap()
            .set_len(6 * 1024 * 1024 + 1)
            .unwrap();
        assert!(import(dir.path()).is_err());
        fs::remove_file(&file).unwrap();
        std::os::unix::fs::symlink("../theme.toml", &file).unwrap();
        assert!(import(dir.path()).is_err());
    }
}
