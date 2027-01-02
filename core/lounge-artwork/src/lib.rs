//! Index-time artwork pipeline: decode once, crop to the tile's aspect, pre-scale to the
//! exact sizes the UI draws, write PNGs to the disk cache, and extract a palette.

use image::metadata::Orientation;
use image::{ImageDecoder, ImageFormat, RgbaImage};
use lounge_graph::Palette;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum ArtworkError {
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("image: {0}")]
    Image(#[from] image::ImageError),
    #[error("resize: {0}")]
    Resize(String),
    /// The style is not drawn for a picture of this shape, so nothing was made.
    #[error("not drawn at this shape")]
    NotDrawn,
}

pub type Result<T> = std::result::Result<T, ArtworkError>;

/// Sources larger than this are not decoded at all; a picture for a TV tile never needs it.
pub const MAX_SOURCE_BYTES: u64 = 12 * 1024 * 1024;
const MAX_SOURCE_SIDE: u32 = 8192;
/// Most pixels a source may decode to: a 12 megapixel photo, about 52 MB as RGBA.
const MAX_SOURCE_PIXELS: u64 = 13_000_000;
/// Most scans a JPEG may have. A progressive picture is read scan by scan, each over the whole
/// picture, and one made to be slow repeats a scan thousands of times.
const MAX_JPEG_SCANS: u32 = 100;
/// The lowered Stage's band: full width × 200 at 1080p.
const BAND_ASPECT: f64 = 1728.0 / 200.0;
/// How many colours the lowered Stage's light is read in, left to right.
pub const GLOW_POOLS: usize = 6;

/// Pixel sizes at 1080p, the largest tile of each style (DESIGN.md §5.3) times the
/// focus scale, so a focused tile never upsamples.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Style {
    Poster,
    Landscape,
    AppBanner,
    /// App banner at its native 640×360, shown 1:1 inside the Stage frame.
    HeroBanner,
    /// Full-bleed Stage key art, its vignette baked in.
    Hero,
    /// Portrait key art at the Stage frame's full height.
    PosterLarge,
    /// Key art of any aspect fitted inside the Stage frame (no crop), for framed content.
    HeroFit,
    /// 160×90 thumbnail, Gaussian-blurred at index time, that the Stage scales up as a lit
    /// backdrop: a real blur with no render-time cost.
    Backdrop,
    /// A [`Style::Backdrop`] made only when the picture's own shape has it framed on the Stage.
    /// It shares the Backdrop's file.
    BackdropIfFramed,
    Icon,
    /// A channel or publisher logo fitted inside 160×160 with its alpha kept: never cropped.
    Logo,
    /// A screensaver picture at the full 1920×1080, nothing baked in.
    Wallpaper,
    /// A screensaver picture fitted whole inside 1920×1080, its own shape kept: a painting.
    WallpaperFit,
    /// [`Style::Wallpaper`] for a 2160p panel.
    WallpaperUhd,
    /// [`Style::WallpaperFit`] for a 2160p panel.
    WallpaperFitUhd,
}

impl Style {
    pub fn target(self) -> (u32, u32) {
        match self {
            Style::Poster => (264, 396),
            Style::Landscape => (476, 268),
            Style::AppBanner => (340, 192),
            Style::HeroBanner => (640, 360),
            Style::Hero => (1120, 630),
            Style::PosterLarge => (420, 630),
            Style::HeroFit => (1120, 630),
            Style::Backdrop | Style::BackdropIfFramed => (160, 90),
            Style::Icon => (160, 160),
            Style::Logo => (160, 160),
            Style::Wallpaper => (1920, 1080),
            Style::WallpaperFit => (1920, 1080),
            Style::WallpaperUhd => (3840, 2160),
            Style::WallpaperFitUhd => (3840, 2160),
        }
    }

    /// The wallpaper styles for a panel: 2160p ones when `uhd`.
    pub fn wallpaper(framed: bool, uhd: bool) -> Style {
        match (framed, uhd) {
            (false, false) => Style::Wallpaper,
            (true, false) => Style::WallpaperFit,
            (false, true) => Style::WallpaperUhd,
            (true, true) => Style::WallpaperFitUhd,
        }
    }

    /// Styles that fit the whole image inside the target instead of cover-cropping it.
    fn fits(self) -> bool {
        matches!(self, Style::HeroFit | Style::Logo | Style::WallpaperFit | Style::WallpaperFitUhd)
    }

    /// A screensaver picture is never made larger than it came: the panel scales it as well as
    /// the resampler would, and the file stays small.
    fn never_upsamples(self) -> bool {
        matches!(self, Style::Wallpaper | Style::WallpaperFit | Style::WallpaperUhd | Style::WallpaperFitUhd)
    }

    pub fn slug(self) -> &'static str {
        match self {
            Style::Poster => "poster",
            Style::Landscape => "land",
            Style::AppBanner => "banner",
            Style::HeroBanner => "herobanner",
            Style::Hero => "hero",
            Style::PosterLarge => "posterlarge",
            Style::HeroFit => "herofit",
            Style::Backdrop | Style::BackdropIfFramed => "backdrop",
            Style::Icon => "icon",
            Style::Logo => "logo",
            Style::Wallpaper => "wall",
            Style::WallpaperFit => "wallfit",
            Style::WallpaperUhd => "walluhd",
            Style::WallpaperFitUhd => "wallfituhd",
        }
    }

    /// Blur sigma applied after scaling, in output pixels.
    fn blur_sigma(self) -> Option<f32> {
        match self {
            Style::Backdrop | Style::BackdropIfFramed => Some(3.5),
            _ => None,
        }
    }

    /// The Stage's key art carries the picture's focal line and the light the lowered Stage shows.
    fn wants_focal(self) -> bool {
        matches!(self, Style::Hero)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Prepared {
    pub path: String,
    pub width: u32,
    pub height: u32,
    pub palette: Palette,
    /// Dimensions of the source image, so callers know its aspect.
    #[serde(default)]
    pub src_width: u32,
    #[serde(default)]
    pub src_height: u32,
    /// Where the picture's interest sits vertically within its 16:9 frame (0 top, 1 bottom).
    #[serde(default = "half")]
    pub focal_y: f32,
    /// The lowered Stage's light, for key art: [`GLOW_POOLS`] colours across the focal line.
    #[serde(default)]
    pub glow: Vec<u32>,
}

fn half() -> f32 {
    0.5
}

/// Decode `src`, cover-crop it to `style`'s aspect, scale it to the style's target size,
/// write `<out_dir>/<hash>-<style>.jpg` (or `.png` when it has transparency) and return the output path with its palette.
pub fn prepare(src: &Path, out_dir: &Path, style: Style) -> Result<Prepared> {
    prepare_many(src, out_dir, &[style]).pop().unwrap_or_else(|| Err(ArtworkError::Resize("no style".into())))
}

/// As [`prepare`] for several styles of one source: the file is read, hashed, decoded and
/// measured once, and every style is cut from that one decode.
pub fn prepare_many(src: &Path, out_dir: &Path, styles: &[Style]) -> Vec<Result<Prepared>> {
    // Only a plugin's carried SVG is ever kept under this name. The TV draws it at any size.
    if src.extension().is_some_and(|x| x == "svg") {
        return styles.iter().map(|&style| if style == Style::Logo { vector(src) } else { Err(ArtworkError::NotDrawn) }).collect();
    }
    let shared = (|| -> Result<(String, RgbaImage, (u32, u32), bool)> {
        std::fs::create_dir_all(out_dir)?;
        let size = std::fs::metadata(src)?.len();
        if size > MAX_SOURCE_BYTES {
            return Err(ArtworkError::Resize(format!("{size} bytes is too large a picture")));
        }
        let bytes = std::fs::read(src)?;
        let hash = blake3::hash(&bytes).to_hex().to_string();
        let decoded = decode(&bytes, |sw, sh| largest_target(styles, sw, sh))?;
        drop(bytes);
        // Opaque pictures become JPEGs: smaller, quicker to decode, and drawn without blending.
        let opaque = decoded.opaque || decoded.image.pixels().all(|p| p.0[3] == 255);
        let (sw, sh) = decoded.source;
        let mid = reduce(decoded.image, styles, sw, sh)?;
        Ok((hash, mid, (sw, sh), opaque))
    })();
    let (hash, mid, (sw, sh), opaque) = match shared {
        Ok(v) => v,
        Err(e) => return styles.iter().map(|_| Err(again(&e))).collect(),
    };
    let palette = palette_of(&mid);
    let mut halves = Halves::new(&mid);
    let light = if styles.iter().any(|s| s.wants_focal()) {
        focal_line(&mut halves).and_then(|focal_y| Ok((focal_y, glow_of(&mut halves, focal_y)?)))
    } else {
        Ok((0.5, Vec::new()))
    };
    let (focal_y, glow) = match light {
        Ok(v) => v,
        Err(e) => return styles.iter().map(|_| Err(again(&e))).collect(),
    };
    let framed = lounge_graph::framed_aspect(sw as f32 / sh as f32);
    // Writes `style`, cut by `cut` at its size, unless its file is already there.
    let made = |style: Style, cut: &mut dyn FnMut(u32, u32) -> Result<RgbaImage>| -> Result<Prepared> {
        // A plain Backdrop asked of the same picture makes the shared file anyway.
        if style == Style::BackdropIfFramed && !framed && !styles.contains(&Style::Backdrop) {
            return Err(ArtworkError::NotDrawn);
        }
        let (tw, th) = target_for(style, sw, sh);
        let out_path = out_dir.join(format!("{}-{}.{}", &hash[..20], style.slug(), if opaque { "jpg" } else { "png" }));
        if !is_made(&out_path) {
            let mut scaled = cut(tw, th)?;
            if let Some(sigma) = style.blur_sigma() {
                scaled = image::imageops::blur(&scaled, sigma);
            }
            if style == Style::Hero {
                vignette(&mut scaled);
            }
            // Search and the worker can prepare the same picture at once; each writes its own file.
            static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let tmp = out_path.with_extension(format!("{}.tmp", NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
            let written = (|| -> Result<()> {
                if opaque {
                    std::fs::write(&tmp, encode_jpeg(&scaled)?)?;
                } else {
                    scaled.save_with_format(&tmp, ImageFormat::Png).map_err(writing)?;
                }
                std::fs::rename(&tmp, &out_path)?;
                Ok(())
            })();
            if let Err(e) = written {
                let _ = std::fs::remove_file(&tmp);
                return Err(e);
            }
        }
        Ok(Prepared {
            path: out_path.to_string_lossy().into_owned(),
            width: tw,
            height: th,
            palette: palette.clone(),
            src_width: sw,
            src_height: sh,
            focal_y,
            glow: if style.wants_focal() { glow.clone() } else { Vec::new() },
        })
    };
    // A style that is the whole working picture is cut last and takes it, so it is never copied.
    let (dw, dh) = mid.dimensions();
    let whole = styles.iter().position(|&s| {
        let (tw, th) = target_for(s, sw, sh);
        (tw, th) == (dw, dh) && already_sized(dw, dh, cover_rect(dw, dh, tw as f64 / th as f64), tw, th) == Some((0, 0))
    });
    let mut results: Vec<Option<Result<Prepared>>> = styles.iter().map(|_| None).collect();
    for (i, &style) in styles.iter().enumerate() {
        if Some(i) != whole {
            results[i] = Some(made(style, &mut |tw, th| cover_resize(&mut halves, tw, th)));
        }
    }
    drop(halves);
    if let Some(i) = whole {
        let mut mid = Some(mid);
        results[i] = Some(made(styles[i], &mut |_, _| mid.take().ok_or_else(|| ArtworkError::Resize("picture already taken".into()))));
    }
    results.into_iter().flatten().collect()
}

/// An SVG as its own prepared picture. It has no size and no colours read from it.
fn vector(src: &Path) -> Result<Prepared> {
    if !is_made(src) {
        return Err(ArtworkError::NotDrawn);
    }
    Ok(Prepared {
        path: src.to_string_lossy().into_owned(),
        width: 0,
        height: 0,
        palette: Palette { dominant: 0, vibrant: None, muted: None },
        src_width: 0,
        src_height: 0,
        focal_y: 0.5,
        glow: Vec::new(),
    })
}

/// The size `style` draws a `sw`×`sh` source at: its target, or the source fitted inside it, held
/// to the source's own scale where the style never upsamples.
fn target_for(style: Style, sw: u32, sh: u32) -> (u32, u32) {
    let (mut tw, mut th) = style.target();
    if style.fits() && sw > 0 && sh > 0 {
        let mut scale = (tw as f64 / sw as f64).min(th as f64 / sh as f64);
        if style.never_upsamples() {
            scale = scale.min(1.0);
        }
        tw = ((sw as f64 * scale).round() as u32).max(1);
        th = ((sh as f64 * scale).round() as u32).max(1);
    } else if style.never_upsamples() && sw > 0 && sh > 0 {
        // The target's shape at the source's own scale, when the source is smaller.
        let scale = (tw as f64 / sw as f64).max(th as f64 / sh as f64);
        if scale > 1.0 {
            tw = ((tw as f64 / scale).round() as u32).max(1);
            th = ((th as f64 / scale).round() as u32).max(1);
        }
    }
    (tw, th)
}

/// The decode brought down, once, to the least the styles need: scaled by exactly what the most
/// demanding style asks, so that style comes out as a plain crop and every other style, the focal
/// line and the glow are cut from a small picture instead of the whole decode. A decode no larger
/// than needed is kept as it is.
fn reduce(image: RgbaImage, styles: &[Style], sw: u32, sh: u32) -> Result<RgbaImage> {
    let (dw, dh) = image.dimensions();
    let s = scale_needed(styles, sw, sh, dw, dh);
    if !(s < 0.999) {
        return Ok(image);
    }
    let mw = ((dw as f64 * s).round() as u32).max(1);
    let mh = ((dh as f64 * s).round() as u32).max(1);
    crop_resize(&mut Halves::new(&image), (0.0, 0.0, dw as f64, dh as f64), mw, mh)
}

/// The least a `dw`×`dh` decode of a `sw`×`sh` source must be scaled by for every style to be cut
/// from it without upsampling.
fn scale_needed(styles: &[Style], sw: u32, sh: u32, dw: u32, dh: u32) -> f64 {
    styles
        .iter()
        .map(|&style| {
            let (tw, th) = target_for(style, sw, sh);
            let (_, _, cw, ch) = cover_rect(dw, dh, tw as f64 / th as f64);
            (tw as f64 / cw).max(th as f64 / ch)
        })
        .fold(0.0, f64::max)
}

/// The widest and tallest any of `styles` draws a `sw`×`sh` source: what a decode must cover.
fn largest_target(styles: &[Style], sw: u32, sh: u32) -> (u32, u32) {
    styles.iter().map(|&s| target_for(s, sw, sh)).fold((0, 0), |(w, h), (tw, th)| (w.max(tw), h.max(th)))
}

/// The picture as a JPEG at quality 90 with 4:2:2 chroma.
fn encode_jpeg(img: &RgbaImage) -> Result<Vec<u8>> {
    let (w, h) = img.dimensions();
    let mut compressor = turbojpeg::Compressor::new().map_err(jpeg)?;
    compressor.set_quality(90).map_err(jpeg)?;
    compressor.set_subsamp(turbojpeg::Subsamp::Sub2x1).map_err(jpeg)?;
    let image = turbojpeg::Image { pixels: img.as_raw().as_slice(), width: w as usize, pitch: w as usize * 4, height: h as usize, format: turbojpeg::PixelFormat::RGBA };
    compressor.compress_to_vec(image).map_err(jpeg)
}

fn jpeg(e: turbojpeg::Error) -> ArtworkError {
    ArtworkError::Resize(format!("jpeg: {e}"))
}

/// The shared stage's error again, for one more style. An I/O error stays one, so the caller can
/// tell a full disk or a missing folder from a picture that will not decode.
fn again(e: &ArtworkError) -> ArtworkError {
    match e {
        ArtworkError::Io(io) => ArtworkError::Io(std::io::Error::new(io.kind(), io.to_string())),
        other => ArtworkError::Resize(other.to_string()),
    }
}

/// An encoder's I/O error while writing the output is the disk's, not the picture's.
fn writing(e: image::ImageError) -> ArtworkError {
    match e {
        image::ImageError::IoError(io) => ArtworkError::Io(io),
        other => ArtworkError::Image(other),
    }
}

/// A decoded source: its pixels, possibly at a fraction of the source's size, and the source's
/// own size as oriented.
struct Decoded {
    image: RgbaImage,
    source: (u32, u32),
    /// Known opaque without a scan: a JPEG has no alpha.
    opaque: bool,
}

/// Decode with hard limits: a 4 MB file that unpacks to a 500 MB bitmap is refused before
/// anything is allocated. A JPEG decodes straight to RGBA at the smallest fraction of its size,
/// in eighths, that still covers what `want` asks of its full size, so a 12 megapixel poster never
/// becomes a 48 MB bitmap for a tile. The picture comes back turned the way its EXIF orientation
/// says.
fn decode(bytes: &[u8], want: impl FnOnce(u32, u32) -> (u32, u32)) -> Result<Decoded> {
    let too_big = |w: u64, h: u64| w > MAX_SOURCE_SIDE as u64 || h > MAX_SOURCE_SIDE as u64 || w * h > MAX_SOURCE_PIXELS;
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        let mut decoder = turbojpeg::Decompressor::new().map_err(jpeg)?;
        decoder.set_scan_limit(MAX_JPEG_SCANS).map_err(jpeg)?;
        let header = decoder.read_header(bytes).map_err(jpeg)?;
        let (w, h) = (header.width as u32, header.height as u32);
        if too_big(w as u64, h as u64) {
            return Err(ArtworkError::Resize(format!("{w}×{h} is too large a picture")));
        }
        let orientation = exif_chunk(bytes).and_then(Orientation::from_exif_chunk).unwrap_or(Orientation::NoTransforms);
        let turned = transposes(orientation);
        let source = if turned { (h, w) } else { (w, h) };
        let (ww, wh) = want(source.0, source.1);
        let factor = scaling_for((w, h), if turned { (wh, ww) } else { (ww, wh) });
        decoder.set_scaling_factor(factor).map_err(jpeg)?;
        let (dw, dh) = (factor.scale(w as usize), factor.scale(h as usize));
        let mut pixels = vec![0u8; dw * dh * 4];
        // A CMYK or YCCK picture comes out as CMYK, which libjpeg-turbo will not turn into RGB itself.
        let inks = matches!(header.colorspace, turbojpeg::Colorspace::CMYK | turbojpeg::Colorspace::YCCK);
        let format = if inks { turbojpeg::PixelFormat::CMYK } else { turbojpeg::PixelFormat::RGBA };
        let output = turbojpeg::Image { pixels: &mut pixels[..], width: dw, pitch: dw * 4, height: dh, format };
        decoder.decompress(bytes, output).map_err(jpeg)?;
        if inks {
            inks_to_rgba(&mut pixels);
        }
        let img = RgbaImage::from_raw(dw as u32, dh as u32, pixels).ok_or_else(|| ArtworkError::Resize("jpeg buffer size mismatch".into()))?;
        return Ok(Decoded { image: oriented(img, orientation), source, opaque: true });
    }
    if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return decode_webp(bytes, want, too_big);
    }
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return decode_png(bytes, too_big);
    }
    let mut probe = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format()?.into_decoder()?;
    let (w, h) = probe.dimensions();
    let orientation = probe.orientation().unwrap_or(Orientation::NoTransforms);
    drop(probe);
    if too_big(w as u64, h as u64) {
        return Err(ArtworkError::Resize(format!("{w}×{h} is too large a picture")));
    }
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_SOURCE_SIDE);
    limits.max_image_height = Some(MAX_SOURCE_SIDE);
    limits.max_alloc = Some(MAX_SOURCE_PIXELS * 4);
    reader.limits(limits);
    let decoded = reader
        .decode()
        .map_err(|e| match e {
            // Say what the bytes were, so an unsupported format is recognisable from the log.
            image::ImageError::Unsupported(_) => ArtworkError::Resize(format!(
                "{e} ({} bytes, starts {:02x?})",
                bytes.len(),
                &bytes[..bytes.len().min(8)]
            )),
            other => ArtworkError::Image(other),
        })?
        .into_rgba8();
    let image = oriented(decoded, orientation);
    let source = image.dimensions();
    Ok(Decoded { image, source, opaque: false })
}

/// A WebP through libwebp, scaled on the way out to the smallest size, in its own proportions,
/// that still covers what `want` asks of its full size.
fn decode_webp(bytes: &[u8], want: impl FnOnce(u32, u32) -> (u32, u32), too_big: impl Fn(u64, u64) -> bool) -> Result<Decoded> {
    use libwebp_sys as webp;
    let failed = |what: &str| ArtworkError::Resize(format!("webp: {what}"));
    // SAFETY: libwebp reads the bytes it is given and writes only the structs and buffer handed to it,
    // which are sized as it requires.
    unsafe {
        let mut features: webp::WebPBitstreamFeatures = std::mem::zeroed();
        if webp::WebPGetFeatures(bytes.as_ptr(), bytes.len(), &mut features) != webp::VP8StatusCode::VP8_STATUS_OK {
            return Err(failed("unreadable header"));
        }
        let (w, h) = (features.width as u32, features.height as u32);
        if w == 0 || h == 0 || too_big(w as u64, h as u64) {
            return Err(ArtworkError::Resize(format!("{w}×{h} is too large a picture")));
        }
        let orientation = webp_exif_chunk(bytes).and_then(Orientation::from_exif_chunk).unwrap_or(Orientation::NoTransforms);
        let turned = transposes(orientation);
        let source = if turned { (h, w) } else { (w, h) };
        let (ww, wh) = want(source.0, source.1);
        let (ww, wh) = if turned { (wh, ww) } else { (ww, wh) };
        let s = (ww as f64 / w as f64).max(wh as f64 / h as f64);
        let (dw, dh) = if s < 1.0 {
            (((w as f64 * s).ceil() as u32).clamp(1, w), ((h as f64 * s).ceil() as u32).clamp(1, h))
        } else {
            (w, h)
        };
        let mut pixels = vec![0u8; dw as usize * dh as usize * 4];
        let mut config: webp::WebPDecoderConfig = std::mem::zeroed();
        if !webp::WebPInitDecoderConfig(&mut config) {
            return Err(failed("library mismatch"));
        }
        config.output.colorspace = webp::WEBP_CSP_MODE::MODE_RGBA;
        config.output.width = dw as i32;
        config.output.height = dh as i32;
        config.output.is_external_memory = 1;
        config.output.u.RGBA = webp::WebPRGBABuffer { rgba: pixels.as_mut_ptr(), stride: dw as i32 * 4, size: pixels.len() };
        if (dw, dh) != (w, h) {
            config.options.use_scaling = 1;
            config.options.scaled_width = dw as i32;
            config.options.scaled_height = dh as i32;
        }
        let status = webp::WebPDecode(bytes.as_ptr(), bytes.len(), &mut config);
        if status != webp::VP8StatusCode::VP8_STATUS_OK {
            return Err(failed(&format!("{status:?}")));
        }
        let img = RgbaImage::from_raw(dw, dh, pixels).ok_or_else(|| failed("buffer size mismatch"))?;
        Ok(Decoded { image: oriented(img, orientation), source, opaque: features.has_alpha == 0 })
    }
}

/// A PNG through libpng, whole, with its EXIF orientation read from the file's chunks.
fn decode_png(bytes: &[u8], too_big: impl Fn(u64, u64) -> bool) -> Result<Decoded> {
    let (mut w, mut h) = (0u32, 0u32);
    // SAFETY: the shim reads the bytes it is given and writes only the sizes and the buffer handed
    // to it, which holds w*h*4 bytes as it requires.
    if unsafe { lounge_png_size(bytes.as_ptr(), bytes.len(), &mut w, &mut h) } != 0 {
        return Err(ArtworkError::Resize("png: unreadable header".into()));
    }
    if too_big(w as u64, h as u64) {
        return Err(ArtworkError::Resize(format!("{w}×{h} is too large a picture")));
    }
    let mut pixels = vec![0u8; w as usize * h as usize * 4];
    if unsafe { lounge_png_decode(bytes.as_ptr(), bytes.len(), pixels.as_mut_ptr(), w, h) } != 0 {
        return Err(ArtworkError::Resize("png: will not decode".into()));
    }
    let orientation = png_exif_chunk(bytes).and_then(Orientation::from_exif_chunk).unwrap_or(Orientation::NoTransforms);
    let img = RgbaImage::from_raw(w, h, pixels).ok_or_else(|| ArtworkError::Resize("png buffer size mismatch".into()))?;
    let image = oriented(img, orientation);
    let source = image.dimensions();
    Ok(Decoded { image, source, opaque: false })
}

/// A PNG's eXIf chunk, wherever it sits before the end.
fn png_exif_chunk(bytes: &[u8]) -> Option<&[u8]> {
    let mut rest = bytes.get(8..)?;
    while rest.len() >= 12 {
        let len = u32::from_be_bytes([rest[0], rest[1], rest[2], rest[3]]) as usize;
        let kind = &rest[4..8];
        if kind == b"IEND" {
            return None;
        }
        if kind == b"eXIf" {
            return rest.get(8..len.checked_add(8)?);
        }
        // A length that runs past the end stops the search.
        rest = rest.get(len.checked_add(12)?..)?;
    }
    None
}

unsafe extern "C" {
    /// The PNG shim in `csrc/png.c`.
    fn lounge_png_size(data: *const u8, len: usize, w: *mut u32, h: *mut u32) -> std::os::raw::c_int;
    fn lounge_png_decode(data: *const u8, len: usize, out: *mut u8, w: u32, h: u32) -> std::os::raw::c_int;
}

/// A WebP's EXIF chunk from its RIFF container, any "Exif\0\0" tag stripped.
fn webp_exif_chunk(bytes: &[u8]) -> Option<&[u8]> {
    let mut i = 12;
    while i + 8 <= bytes.len() {
        let size = u32::from_le_bytes([bytes[i + 4], bytes[i + 5], bytes[i + 6], bytes[i + 7]]) as usize;
        let payload = bytes.get(i + 8..i + 8 + size)?;
        if &bytes[i..i + 4] == b"EXIF" {
            return Some(payload.strip_prefix(b"Exif\0\0").unwrap_or(payload));
        }
        // Chunks are padded to an even size.
        i += 8 + size + (size & 1);
    }
    None
}

/// CMYK pixels, stored inverted as Photoshop and every JPEG CMYK writer in practice does, to RGBA
/// in place: each ink scaled by the black.
fn inks_to_rgba(pixels: &mut [u8]) {
    for p in pixels.chunks_exact_mut(4) {
        let k = p[3] as u32;
        for c in 0..3 {
            p[c] = ((p[c] as u32 * k + 127) / 255) as u8;
        }
        p[3] = 255;
    }
}

/// The smallest fraction, in eighths up to a whole, at which a `w`×`h` JPEG still covers `want`.
fn scaling_for((w, h): (u32, u32), (ww, wh): (u32, u32)) -> turbojpeg::ScalingFactor {
    (1..=8)
        .map(|n| turbojpeg::ScalingFactor::new(n, 8))
        .find(|f| f.scale(w as usize) >= ww as usize && f.scale(h as usize) >= wh as usize)
        .unwrap_or(turbojpeg::ScalingFactor::ONE)
}

/// A JPEG's EXIF block, after its "Exif\0\0" tag, from the first APP1 segment before the scan.
fn exif_chunk(bytes: &[u8]) -> Option<&[u8]> {
    let mut i = 2;
    while i + 4 <= bytes.len() && bytes[i] == 0xFF {
        let marker = bytes[i + 1];
        if marker == 0xFF {
            i += 1;
            continue;
        }
        if marker == 0xDA || marker == 0xD9 {
            return None;
        }
        let len = u16::from_be_bytes([bytes[i + 2], bytes[i + 3]]) as usize;
        let payload = bytes.get(i + 4..(i + 2 + len).max(i + 4))?;
        if marker == 0xE1 && payload.starts_with(b"Exif\0\0") {
            return Some(&payload[6..]);
        }
        i += 2 + len;
    }
    None
}

/// Whether `o` turns the picture on its side, swapping its width and height.
fn transposes(o: Orientation) -> bool {
    matches!(o, Orientation::Rotate90 | Orientation::Rotate270 | Orientation::Rotate90FlipH | Orientation::Rotate270FlipH)
}

fn oriented(img: RgbaImage, orientation: Orientation) -> RgbaImage {
    let mut img = image::DynamicImage::ImageRgba8(img);
    img.apply_orientation(orientation);
    img.into_rgba8()
}

/// The 16:9 cover crop of a `sw`×`sh` source: (left, top, width, height).
fn cover_rect(sw: u32, sh: u32, aspect: f64) -> (f64, f64, f64, f64) {
    let src_ratio = sw as f64 / sh as f64;
    let (cw, ch) = if src_ratio > aspect {
        ((sh as f64 * aspect).round().max(1.0), sh as f64)
    } else {
        (sw as f64, (sw as f64 / aspect).round().max(1.0))
    };
    (((sw as f64 - cw) / 2.0).max(0.0), ((sh as f64 - ch) / 2.0).max(0.0), cw, ch)
}

/// The lowered Stage's light: the picture read in [`GLOW_POOLS`] columns across a strip around its
/// focal line, each column's colour weighted toward its most saturated pixels so a yellow coat
/// survives instead of averaging into grey, then toned as light (DESIGN.md §5.2).
fn glow_of(img: &mut Halves, focal_y: f32) -> Result<Vec<u32>> {
    let (sw, sh) = img.top.dimensions();
    let (left, top, cw, ch) = cover_rect(sw, sh, 16.0 / 9.0);
    let strip_h = (ch * 0.55).max(1.0);
    let strip_top = top + (focal_y as f64 * ch - strip_h / 2.0).clamp(0.0, ch - strip_h);
    let (tw, th) = (96u32, 24u32);
    let small = crop_resize(img, (left, strip_top, cw, strip_h), tw, th)?;
    let per = (tw as usize / GLOW_POOLS).max(1);
    let pools = (0..GLOW_POOLS)
        .map(|i| {
            let mut sum = [0f32; 3];
            let mut total = 0f32;
            for y in 0..th {
                for x in (i * per) as u32..((i + 1) * per) as u32 {
                    let p = small.get_pixel(x, y);
                    let (r, g, b) = (p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0);
                    let [_, a, bb] = lounge_graph::color::oklab(r, g, b);
                    let w = 0.02 + (a * a + bb * bb) * 40.0;
                    sum[0] += r * w;
                    sum[1] += g * w;
                    sum[2] += b * w;
                    total += w;
                }
            }
            let to = |v: f32| ((v / total * 255.0).round().clamp(0.0, 255.0) as u32) & 0xFF;
            lounge_graph::color::glow_tone(0xFF00_0000 | (to(sum[0]) << 16) | (to(sum[1]) << 8) | to(sum[2]))
        })
        .collect();
    Ok(pools)
}

/// Where the interest is: the horizontal band of the 16:9 frame with the most edge energy, weighted
/// toward the upper third. Measured on a 160-wide thumbnail.
fn focal_line(img: &mut Halves) -> Result<f32> {
    let (sw, sh) = img.top.dimensions();
    let (left, top, cw, ch) = cover_rect(sw, sh, 16.0 / 9.0);
    let tw = 160u32;
    let th = 90u32;
    let small = crop_resize(img, (left, top, cw, ch), tw, th)?;
    let grey: Vec<f32> = small.pixels().map(|p| 0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32).collect();
    let w = tw as usize;
    let h = th as usize;
    let mut energy = vec![0f32; h];
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let i = y * w + x;
            energy[y] += (grey[i + 1] - grey[i - 1]).abs() + (grey[i + w] - grey[i - w]).abs();
        }
    }
    let win = ((tw as f64 / BAND_ASPECT).round() as usize).clamp(1, h);
    let mut best = 0usize;
    let mut best_score = f32::MIN;
    for top in 0..=(h - win) {
        let centre = (top as f32 + win as f32 / 2.0) / h as f32;
        let sum: f32 = energy[top..top + win].iter().sum();
        let bias = 1.0 + 0.6 * (1.0 - ((centre - 0.33) / 0.67).abs().min(1.0));
        let score = sum * bias;
        if score > best_score {
            best_score = score;
            best = top;
        }
    }
    Ok(((best as f32 + win as f32 / 2.0) / h as f32).clamp(0.0, 1.0))
}

/// The Stage's vignette, baked: velvet creeping in from 60 % of the half-diagonal to the corners.
fn vignette(img: &mut RgbaImage) {
    let (w, h) = img.dimensions();
    let cx = w as f32 / 2.0;
    let cy = h as f32 / 2.0;
    let half_diag2 = (cx * cx + cy * cy).max(1.0);
    // Inside six tenths of the half diagonal nothing changes, so no root is taken there.
    let inner2 = 0.36 * half_diag2;
    let per_half_diag = 1.0 / half_diag2.sqrt();
    // The velvet's share is held in fixed point so each channel blends and rounds in integers,
    // not through roundf, a library call on 32-bit ARM.
    const SHIFT: u32 = 23;
    const ONE: u32 = 1 << SHIFT;
    const VELVET: [u32; 3] = [0x1A, 0x10, 0x16];
    for (x, y, p) in img.enumerate_pixels_mut() {
        let dx = x as f32 - cx;
        let dy = y as f32 - cy;
        let r2 = dx * dx + dy * dy;
        if r2 <= inner2 {
            continue;
        }
        let t = ((r2.sqrt() * per_half_diag - 0.6) * 2.5).clamp(0.0, 1.0);
        let a = (t * t * (3.0 - 2.0 * t) * (0.45 * ONE as f32) + 0.5) as u32;
        for c in 0..3 {
            p[c] = ((p[c] as u32 * (ONE - a) + VELVET[c] * a + ONE / 2) >> SHIFT) as u8;
        }
    }
}

fn cover_resize(img: &mut Halves, tw: u32, th: u32) -> Result<RgbaImage> {
    let (sw, sh) = img.top.dimensions();
    crop_resize(img, cover_rect(sw, sh, tw as f64 / th as f64), tw, th)
}

/// A picture and its halvings, each box filtered from the one before and made once, on first use,
/// so that every cut needing one shares it.
struct Halves<'a> {
    top: &'a RgbaImage,
    below: Vec<RgbaImage>,
}

impl<'a> Halves<'a> {
    fn new(top: &'a RgbaImage) -> Halves<'a> {
        Halves { top, below: Vec::new() }
    }

    /// The picture halved `k` times.
    fn level(&mut self, k: usize) -> &RgbaImage {
        while self.below.len() < k {
            let next = halve(self.below.last().unwrap_or(self.top));
            self.below.push(next);
        }
        if k == 0 { self.top } else { &self.below[k - 1] }
    }
}

/// Where the `(left, top, cw, ch)` region of a `sw`×`sh` picture starts when it is already `tw`×`th`,
/// so it can be copied as it is.
fn already_sized(sw: u32, sh: u32, (left, top, cw, ch): (f64, f64, f64, f64), tw: u32, th: u32) -> Option<(u32, u32)> {
    let (x, y) = (left.round() as u32, top.round() as u32);
    ((cw - tw as f64).abs() < 1.0 && (ch - th as f64).abs() < 1.0 && x + tw <= sw && y + th <= sh).then_some((x, y))
}

/// The `(left, top, cw, ch)` region of `img` at `tw`×`th`. A region already that size is copied.
/// A region at least twice the size is halved, box filtered, until it is within twice of it: a pass
/// over the pixels each time, so the resampler, whose cost goes with its source, never runs over
/// more than four times the output.
fn crop_resize(img: &mut Halves, (left, top, cw, ch): (f64, f64, f64, f64), tw: u32, th: u32) -> Result<RgbaImage> {
    let src = img.top;
    let (sw, sh) = src.dimensions();
    if let Some((x, y)) = already_sized(sw, sh, (left, top, cw, ch), tw, th) {
        return Ok(image::imageops::crop_imm(src, x, y, tw, th).to_image());
    }
    if !(cw >= 2.0 * tw as f64 && ch >= 2.0 * th as f64) {
        return resample_rgba(src, (left, top, cw, ch), tw, th);
    }
    let (x, y) = (left.floor() as u32, top.floor() as u32);
    let (w, h) = ((cw.ceil() as u32).min(sw - x), (ch.ceil() as u32).min(sh - y));
    // A region of at least half the picture is cut from the shared halvings when it lines up with
    // their blocks, which gives the same pixels as halving the region alone.
    let shared = aligned_halvings((x, y, w, h), tw, th).filter(|_| 2 * w as u64 * h as u64 >= sw as u64 * sh as u64);
    let region = match shared {
        Some((k, (x, y, w, h))) => {
            let level = img.level(k);
            if (x, y, w, h) == (0, 0, level.width(), level.height()) {
                return resample_rgba(level, (0.0, 0.0, w as f64, h as f64), tw, th);
            }
            image::imageops::crop_imm(level, x, y, w, h).to_image()
        }
        None => {
            let mut region = image::imageops::crop_imm(src, x, y, w, h).to_image();
            while region.width() >= 2 * tw && region.height() >= 2 * th {
                region = halve(&region);
            }
            region
        }
    };
    let (w, h) = region.dimensions();
    resample_rgba(&region, (0.0, 0.0, w as f64, h as f64), tw, th)
}

/// How many halvings take the `(x, y, w, h)` region to within twice of `tw`×`th`, and where it is in
/// the last of them; `None` when a halving would pair its pixels differently from the whole picture's.
fn aligned_halvings((mut x, mut y, mut w, mut h): (u32, u32, u32, u32), tw: u32, th: u32) -> Option<(usize, (u32, u32, u32, u32))> {
    let mut k = 0;
    while w >= 2 * tw && h >= 2 * th {
        if x % 2 != 0 || y % 2 != 0 {
            return None;
        }
        (x, y, w, h) = (x / 2, y / 2, w / 2, h / 2);
        k += 1;
    }
    Some((k, (x, y, w, h)))
}

/// The `(left, top, cw, ch)` region of `src` resampled to `tw`×`th`: Lanczos3 going down, Mitchell going up.
fn resample_rgba(src: &RgbaImage, rect: (f64, f64, f64, f64), tw: u32, th: u32) -> Result<RgbaImage> {
    let (sw, sh) = src.dimensions();
    let kernel = if tw < sw || th < sh { 0 } else { 1 };
    let mut out = vec![0u8; tw as usize * th as usize * 4];
    // SAFETY: the source buffer holds sw*sh*4 bytes and the output tw*th*4, as the C side expects.
    let rc = unsafe { lounge_resize_rgba(src.as_raw().as_ptr(), sw, sh, rect.0, rect.1, rect.2, rect.3, out.as_mut_ptr(), tw, th, kernel) };
    if rc != 0 {
        return Err(ArtworkError::Resize("out of memory resampling".into()));
    }
    RgbaImage::from_raw(tw, th, out).ok_or_else(|| ArtworkError::Resize("buffer size mismatch".into()))
}

/// A picture decoded whole, for checking the decoders across platforms.
#[doc(hidden)]
pub fn decode_whole(bytes: &[u8]) -> Result<RgbaImage> {
    decode(bytes, |w, h| (w, h)).map(|d| d.image)
}

/// The resampler on its own, for checking it across platforms.
#[doc(hidden)]
pub fn resample(src: &RgbaImage, rect: (f64, f64, f64, f64), tw: u32, th: u32) -> Result<RgbaImage> {
    crop_resize(&mut Halves::new(src), rect, tw, th)
}

unsafe extern "C" {
    /// The resampler in `csrc/resize.c`.
    fn lounge_resize_rgba(src: *const u8, sw: u32, sh: u32, left: f64, top: f64, cw: f64, ch: f64, dst: *mut u8, tw: u32, th: u32, kernel: std::os::raw::c_int) -> std::os::raw::c_int;
}

/// Half the size, each pixel the mean of its 2×2 block.
fn halve(img: &RgbaImage) -> RgbaImage {
    let (w, h) = (img.width() / 2, img.height() / 2);
    let stride = img.width() as usize * 4;
    let src = img.as_raw();
    let mut out = vec![0u8; w as usize * h as usize * 4];
    for (y, row) in out.chunks_exact_mut((w as usize * 4).max(1)).enumerate() {
        let a = &src[2 * y * stride..2 * y * stride + w as usize * 8];
        let b = &src[(2 * y + 1) * stride..(2 * y + 1) * stride + w as usize * 8];
        for ((o, pa), pb) in row.chunks_exact_mut(4).zip(a.chunks_exact(8)).zip(b.chunks_exact(8)) {
            for c in 0..4 {
                o[c] = ((pa[c] as u16 + pa[c + 4] as u16 + pb[c] as u16 + pb[c + 4] as u16 + 2) >> 2) as u8;
            }
        }
    }
    RgbaImage::from_raw(w, h, out).expect("halved buffer fits")
}

/// Whether a prepared picture is at `path` with something in it. A power cut can leave the file
/// in place and empty, which is one to make again.
pub fn is_made(path: &Path) -> bool {
    path.metadata().is_ok_and(|file| file.len() > 0)
}

/// k-means over a 48×48 thumbnail: dominant = largest cluster, vibrant = most saturated
/// mid-lightness cluster with real weight, muted = the largest low-saturation cluster.
pub fn palette_of(img: &RgbaImage) -> Palette {
    let (w, h) = img.dimensions();
    let step_x = (w / 48).max(1);
    let step_y = (h / 48).max(1);
    let mut samples: Vec<[f32; 3]> = Vec::with_capacity(48 * 48);
    for y in (0..h).step_by(step_y as usize) {
        for x in (0..w).step_by(step_x as usize) {
            let p = img.get_pixel(x, y);
            if p[3] < 128 {
                continue;
            }
            samples.push([p[0] as f32, p[1] as f32, p[2] as f32]);
        }
    }
    if samples.is_empty() {
        return Palette {
            dominant: lounge_graph::color::VELVET,
            vibrant: None,
            muted: None,
        };
    }

    const K: usize = 6;
    let mut centers: Vec<[f32; 3]> = (0..K)
        .map(|i| samples[(i * samples.len()) / K])
        .collect();
    let mut assign = vec![0usize; samples.len()];
    for _ in 0..10 {
        for (i, s) in samples.iter().enumerate() {
            let mut best = 0;
            let mut best_d = f32::MAX;
            for (c, center) in centers.iter().enumerate() {
                let d = dist2(s, center);
                if d < best_d {
                    best_d = d;
                    best = c;
                }
            }
            assign[i] = best;
        }
        let mut sums = vec![[0f32; 3]; K];
        let mut counts = vec![0usize; K];
        for (i, s) in samples.iter().enumerate() {
            let c = assign[i];
            sums[c][0] += s[0];
            sums[c][1] += s[1];
            sums[c][2] += s[2];
            counts[c] += 1;
        }
        for c in 0..K {
            if counts[c] > 0 {
                centers[c] = [
                    sums[c][0] / counts[c] as f32,
                    sums[c][1] / counts[c] as f32,
                    sums[c][2] / counts[c] as f32,
                ];
            }
        }
    }
    let mut counts = vec![0usize; K];
    for &a in &assign {
        counts[a] += 1;
    }
    let total = samples.len() as f32;
    let clusters: Vec<(u32, f32)> = centers
        .iter()
        .zip(counts.iter())
        .filter(|&(_, &n)| n > 0)
        .map(|(c, &n)| (to_argb(c), n as f32 / total))
        .collect();

    let dominant = clusters
        .iter()
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|c| c.0)
        .unwrap_or(lounge_graph::color::VELVET);

    let vibrant = clusters
        .iter()
        .filter(|(c, weight)| {
            let (_, s, l) = lounge_graph::color::rgb_to_hsl(*c);
            s > 0.3 && (0.2..=0.85).contains(&l) && *weight > 0.04
        })
        .max_by(|a, b| score_vibrant(a).total_cmp(&score_vibrant(b)))
        .map(|c| c.0);

    let muted = clusters
        .iter()
        .filter(|(c, _)| {
            let (_, s, l) = lounge_graph::color::rgb_to_hsl(*c);
            s <= 0.3 && (0.15..=0.85).contains(&l)
        })
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|c| c.0);

    Palette {
        dominant,
        vibrant,
        muted,
    }
}

fn score_vibrant(c: &(u32, f32)) -> f32 {
    let (_, s, l) = lounge_graph::color::rgb_to_hsl(c.0);
    let mid = 1.0 - (l - 0.5).abs() * 1.6;
    s * mid.max(0.1) * c.1.sqrt()
}

fn dist2(a: &[f32; 3], b: &[f32; 3]) -> f32 {
    let dr = a[0] - b[0];
    let dg = a[1] - b[1];
    let db = a[2] - b[2];
    dr * dr + dg * dg + db * db
}

fn to_argb(c: &[f32; 3]) -> u32 {
    let r = c[0].round().clamp(0.0, 255.0) as u32;
    let g = c[1].round().clamp(0.0, 255.0) as u32;
    let b = c[2].round().clamp(0.0, 255.0) as u32;
    0xFF00_0000 | (r << 16) | (g << 8) | b
}

pub fn file_signature(path: &Path) -> std::io::Result<(u64, i64)> {
    let m = std::fs::metadata(path)?;
    let mtime = m
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    Ok((m.len(), mtime))
}

pub fn out_dir_for(cache_dir: &Path) -> PathBuf {
    cache_dir.join("art")
}

#[cfg(test)]
mod tests;
