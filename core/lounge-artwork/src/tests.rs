use super::*;
use image::Rgba;

fn synthetic(w: u32, h: u32) -> RgbaImage {
    let mut img = RgbaImage::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let px = if x < w / 2 { Rgba([230, 120, 60, 255]) } else { Rgba([20, 20, 20, 255]) };
            img.put_pixel(x, y, px);
        }
    }
    img
}

#[test]
fn palette_finds_the_orange() {
    let img = synthetic(200, 120);
    let p = palette_of(&img);
    let v = p.vibrant.expect("vibrant");
    let (h, s, _) = lounge_graph::color::rgb_to_hsl(v);
    assert!(s > 0.5, "saturation {s}");
    assert!(h < 0.12, "hue {h}");
}

#[test]
fn prepare_writes_exact_size_and_is_idempotent() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("banner.png");
    synthetic(640, 360).save(&src).unwrap();
    let out = dir.path().join("art");
    let a = prepare(&src, &out, Style::AppBanner).unwrap();
    let b = prepare(&src, &out, Style::AppBanner).unwrap();
    assert_eq!(a, b);
    let (tw, th) = Style::AppBanner.target();
    let img = image::open(&a.path).unwrap();
    assert_eq!((img.width(), img.height()), (tw, th));
    assert_eq!(std::fs::read_dir(&out).unwrap().count(), 1);
}

#[test]
fn a_picture_left_empty_by_a_power_cut_is_made_again() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("src.png");
    synthetic(640, 360).save(&src).unwrap();
    let out = dir.path().join("art");
    let made = prepare(&src, &out, Style::AppBanner).unwrap();
    std::fs::write(&made.path, b"").unwrap();
    let again = prepare(&src, &out, Style::AppBanner).unwrap();
    assert_eq!(again.path, made.path);
    assert!(image::open(&again.path).is_ok());
}

#[test]
fn backdrop_is_blurred() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("banner.png");
    synthetic(640, 360).save(&src).unwrap();
    let p = prepare(&src, &dir.path().join("art"), Style::Backdrop).unwrap();
    let img = image::open(&p.path).unwrap().to_rgba8();
    let (w, h) = img.dimensions();
    assert_eq!((w, h), Style::Backdrop.target());
    // The hard edge in the middle of the source must have become a gradient.
    let mid = img.get_pixel(w / 2, h / 2)[0];
    let left = img.get_pixel(w / 2 - 6, h / 2)[0];
    let right = img.get_pixel(w / 2 + 6, h / 2)[0];
    assert!(left > mid && mid > right, "left {left} mid {mid} right {right}");
}

#[test]
fn a_backdrop_if_framed_is_made_only_for_art_the_stage_frames() {
    let dir = tempfile::tempdir().unwrap();
    let made = |w: u32, h: u32, styles: &[Style]| {
        let src = dir.path().join(format!("{w}x{h}.png"));
        synthetic(w, h).save(&src).unwrap();
        prepare_many(&src, &dir.path().join(format!("art{w}x{h}")), styles)
    };
    let backdrops = |w: u32, h: u32| std::fs::read_dir(dir.path().join(format!("art{w}x{h}"))).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().contains("-backdrop.")).count();
    for (w, h) in [(400, 400), (400, 600), (479, 400)] {
        let r = made(w, h, &[Style::Landscape, Style::BackdropIfFramed]);
        assert!(r[0].is_ok() && r[1].is_ok(), "{w}x{h}");
        assert_eq!(backdrops(w, h), 1, "{w}x{h}");
    }
    for (w, h) in [(480, 400), (640, 360)] {
        let r = made(w, h, &[Style::Landscape, Style::BackdropIfFramed]);
        assert!(r[0].is_ok() && matches!(r[1], Err(ArtworkError::NotDrawn)), "{w}x{h}");
        assert_eq!(backdrops(w, h), 0, "{w}x{h}");
    }
    // Asked for both ways, the one file serves both.
    let r = made(640, 360, &[Style::BackdropIfFramed, Style::Backdrop]);
    assert_eq!(r[0].as_ref().unwrap(), r[1].as_ref().unwrap());
    assert_eq!(backdrops(640, 360), 1);
}

#[test]
fn hero_fit_keeps_the_whole_image() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("poster.png");
    synthetic(400, 600).save(&src).unwrap();
    let p = prepare(&src, &dir.path().join("art"), Style::HeroFit).unwrap();
    assert_eq!((p.width, p.height), (420, 630));
    assert_eq!((p.src_width, p.src_height), (400, 600));
}

#[test]
fn a_wallpaper_is_never_made_larger_than_it_came() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("small.png");
    RgbaImage::from_pixel(1280, 960, Rgba([120, 90, 60, 255])).save(&src).unwrap();
    let p = prepare(&src, dir.path(), Style::WallpaperUhd).unwrap();
    assert_eq!((p.width, p.height), (1280, 720));
    let p = prepare(&src, dir.path(), Style::WallpaperFitUhd).unwrap();
    assert_eq!((p.width, p.height), (1280, 960));
    assert_eq!(Style::wallpaper(true, true), Style::WallpaperFitUhd);
    assert_eq!(Style::wallpaper(false, false), Style::Wallpaper);
}

#[test]
fn a_fitted_wallpaper_keeps_its_shape() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("portrait.png");
    synthetic(600, 800).save(&src).unwrap();
    let p = prepare(&src, &dir.path().join("art"), Style::WallpaperFit).unwrap();
    assert_eq!((p.width, p.height), (600, 800));
    let src = dir.path().join("tall.png");
    synthetic(1500, 2000).save(&src).unwrap();
    let p = prepare(&src, &dir.path().join("art"), Style::WallpaperFit).unwrap();
    assert_eq!((p.width, p.height), (810, 1080));
}

#[test]
fn cover_crop_keeps_aspect_from_odd_sources() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("tall.png");
    synthetic(100, 400).save(&src).unwrap();
    let p = prepare(&src, &dir.path().join("art"), Style::Landscape).unwrap();
    assert_eq!((p.width, p.height), Style::Landscape.target());
}

#[test]
fn the_focal_line_finds_the_detail() {
    // A frame that is dark except for a bright detailed stripe near the top.
    let mut img = RgbaImage::from_pixel(1920, 1080, Rgba([10, 10, 10, 255]));
    for y in 180..300 {
        for x in 0..1920 {
            let v = if (x / 7 + y / 5) % 2 == 0 { 240 } else { 30 };
            img.put_pixel(x, y, Rgba([v, v, v, 255]));
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("frame.png");
    img.save(&src).unwrap();
    let p = prepare(&src, &dir.path().join("art"), Style::Hero).unwrap();
    assert!((0.15..0.32).contains(&p.focal_y), "focal {}", p.focal_y);
}

#[test]
fn glow_reads_the_picture_left_to_right() {
    // Grey on the left, a yellow coat on the right: the pools follow, and the yellow survives
    // its grey surroundings.
    let mut img = RgbaImage::from_pixel(1920, 1080, Rgba([120, 120, 120, 255]));
    for y in 300..800 {
        for x in 1400..1700 {
            img.put_pixel(x, y, Rgba([212, 165, 32, 255]));
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("coat.png");
    img.save(&src).unwrap();
    let hero = prepare(&src, &dir.path().join("art"), Style::Hero).unwrap();
    assert_eq!(hero.glow.len(), GLOW_POOLS);
    let (r0, g0, b0) = lounge_graph::color::rgb_f(hero.glow[0]);
    assert!((r0 - g0).abs() < 0.02 && (g0 - b0).abs() < 0.02, "the grey side took a colour");
    let (r, g, b) = lounge_graph::color::rgb_f(hero.glow[4]);
    assert!(r > b + 0.15 && g > b + 0.1, "the coat's pool lost its yellow: {r} {g} {b}");
    // Only key art carries the light.
    let land = prepare(&src, &dir.path().join("art"), Style::Landscape).unwrap();
    assert!(land.glow.is_empty());
}

#[test]
fn hero_has_its_vignette() {
    let img = RgbaImage::from_pixel(1920, 1080, Rgba([200, 200, 200, 255]));
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("flat.png");
    img.save(&src).unwrap();
    let p = prepare(&src, &dir.path().join("art"), Style::Hero).unwrap();
    let out = image::open(&p.path).unwrap().to_rgba8();
    let centre = out.get_pixel(560, 315)[0];
    let corner = out.get_pixel(4, 4)[0];
    assert!(centre > 190 && corner < 150, "centre {centre} corner {corner}");
}

#[test]
fn jpegs_decode_to_the_same_picture() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("photo.jpg");
    let img = image::DynamicImage::ImageRgba8(synthetic(320, 180)).to_rgb8();
    img.save(&src).unwrap();
    let p = prepare(&src, &dir.path().join("art"), Style::Landscape).unwrap();
    assert_eq!((p.src_width, p.src_height), (320, 180));
    let out = image::open(&p.path).unwrap().to_rgba8();
    let left = out.get_pixel(20, 100);
    assert!(left[0] > 200 && left[2] < 100, "left {left:?}");
}

#[test]
fn a_jpeg_decodes_at_the_smallest_fraction_that_covers_its_styles() {
    let f = scaling_for((4000, 3000), (1120, 630));
    assert_eq!((f.num(), f.denom()), (3, 8));
    let f = scaling_for((2240, 1260), (1120, 630));
    assert_eq!((f.num(), f.denom()), (1, 2));
    let f = scaling_for((800, 600), (1120, 630));
    assert_eq!((f.num(), f.denom()), (1, 1));
}

#[test]
fn a_big_jpeg_comes_out_at_size_and_reports_its_own() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("poster.jpg");
    image::DynamicImage::ImageRgba8(synthetic(2400, 1350)).to_rgb8().save(&src).unwrap();
    let p = prepare(&src, &dir.path().join("art"), Style::Landscape).unwrap();
    assert_eq!((p.src_width, p.src_height), (2400, 1350));
    assert_eq!((p.width, p.height), Style::Landscape.target());
    let out = image::open(&p.path).unwrap().to_rgba8();
    let (left, right) = (out.get_pixel(40, 100), out.get_pixel(430, 100));
    assert!(left[0] > 200 && left[2] < 100, "left {left:?}");
    assert!(right[0] < 60, "right {right:?}");
}

#[test]
fn the_most_demanding_style_sets_the_scale() {
    let styles = [Style::Landscape, Style::Hero, Style::Poster, Style::Backdrop];
    let s = scale_needed(&styles, 1920, 1080, 1920, 1080);
    assert!((s - 1120.0 / 1920.0).abs() < 1e-6, "{s}");
    // A portrait source has to be upsampled for the Hero, so the decode is kept whole.
    let s = scale_needed(&styles, 1000, 1500, 1000, 1500);
    assert!(s > 1.0, "{s}");
    let mid = reduce(RgbaImage::new(1920, 1080), &styles, 1920, 1080).unwrap();
    assert_eq!(mid.dimensions(), (1120, 630));
}

#[test]
fn a_crop_that_is_already_the_size_is_copied() {
    let src = synthetic(1120, 840);
    let out = resample(&src, (0.0, 105.0, 1120.0, 630.0), 1120, 630).unwrap();
    assert_eq!(out.dimensions(), (1120, 630));
    assert_eq!(out.get_pixel(10, 10), src.get_pixel(10, 115));
    assert_eq!(out.get_pixel(1110, 600), src.get_pixel(1110, 705));
}

#[test]
fn halving_averages_each_block() {
    let mut img = RgbaImage::new(4, 2);
    for (x, y, p) in img.enumerate_pixels_mut() {
        *p = Rgba([(x * 10 + y * 100) as u8, 0, 255, 255]);
    }
    let half = halve(&img);
    assert_eq!(half.dimensions(), (2, 1));
    // The block at (0,0): 0, 10, 100, 110 -> 55.
    assert_eq!(half.get_pixel(0, 0), &Rgba([55, 0, 255, 255]));
    assert_eq!(half.get_pixel(1, 0), &Rgba([75, 0, 255, 255]));
    // A big region reaches the target through halving and still lands at size.
    let big = synthetic(2000, 1200);
    let out = resample(&big, (0.0, 0.0, 2000.0, 1200.0), 160, 90).unwrap();
    assert_eq!(out.dimensions(), (160, 90));
    assert!(out.get_pixel(20, 45)[0] > 200 && out.get_pixel(140, 45)[0] < 60);
}

#[test]
fn resampling_keeps_a_flat_colour_and_a_one_to_one_copy_exact() {
    let flat = RgbaImage::from_pixel(300, 200, Rgba([77, 150, 33, 255]));
    for (tw, th) in [(100u32, 66u32), (600, 400), (300, 200)] {
        let out = resample(&flat, (0.0, 0.0, 300.0, 200.0), tw, th).unwrap();
        assert!(out.pixels().all(|p| *p == Rgba([77, 150, 33, 255])), "{tw}x{th}");
    }
    let detailed = synthetic(300, 200);
    let same = resample(&detailed, (0.3, 0.2, 300.0, 200.0), 300, 200).unwrap();
    assert_eq!(same.as_raw(), detailed.as_raw());
}

#[test]
fn resampling_keeps_a_gradient_in_order() {
    let mut img = RgbaImage::new(512, 8);
    for (x, _, p) in img.enumerate_pixels_mut() {
        *p = Rgba([(x / 2) as u8, 0, 0, 255]);
    }
    for tw in [128u32, 200, 1024] {
        let out = resample(&img, (0.0, 0.0, 512.0, 8.0), tw, 4).unwrap();
        let row: Vec<u8> = (0..tw).map(|x| out.get_pixel(x, 2)[0]).collect();
        assert!(row.windows(2).all(|w| w[0] <= w[1]), "{tw}: {row:?}");
        assert!(row[0] < 4 && row[tw as usize - 1] > 250, "{tw}: ends {} {}", row[0], row[tw as usize - 1]);
    }
}

unsafe extern "C" {
    fn lounge_resize_rgba_plain(src: *const u8, sw: u32, sh: u32, left: f64, top: f64, cw: f64, ch: f64, dst: *mut u8, tw: u32, th: u32, kernel: std::os::raw::c_int) -> std::os::raw::c_int;
}

/// Noise from a fixed seed, with black and white pixels mixed in so the kernels overshoot and clamp.
fn noise(w: u32, h: u32, seed: u32) -> RgbaImage {
    let mut s = seed.max(1);
    RgbaImage::from_fn(w, h, |_, _| {
        s ^= s << 13;
        s ^= s >> 17;
        s ^= s << 5;
        match s >> 29 {
            0 => Rgba([0, 0, 0, 0]),
            1 => Rgba([255, 255, 255, 255]),
            _ => Rgba(s.to_le_bytes()),
        }
    })
}

/// The resampler's output with its horizontal pass as built for this target, then in plain C.
fn both_passes(src: &RgbaImage, (left, top, cw, ch): (f64, f64, f64, f64), tw: u32, th: u32, kernel: i32) -> (Vec<u8>, Vec<u8>) {
    let (sw, sh) = src.dimensions();
    let mut built = vec![0u8; tw as usize * th as usize * 4];
    let mut plain = built.clone();
    // SAFETY: the source holds sw*sh*4 bytes and each output tw*th*4, as the C side expects.
    unsafe {
        assert_eq!(lounge_resize_rgba(src.as_raw().as_ptr(), sw, sh, left, top, cw, ch, built.as_mut_ptr(), tw, th, kernel), 0);
        assert_eq!(lounge_resize_rgba_plain(src.as_raw().as_ptr(), sw, sh, left, top, cw, ch, plain.as_mut_ptr(), tw, th, kernel), 0);
    }
    (built, plain)
}

#[test]
fn the_built_horizontal_pass_matches_the_plain_one() {
    // Every width to 40 into every width to 40 gives every tap count and remainder, up and down.
    for sw in 1..=40u32 {
        let src = noise(sw, 3, sw);
        for tw in 1..=40u32 {
            for kernel in [0, 1] {
                let (built, plain) = both_passes(&src, (0.0, 0.0, sw as f64, 3.0), tw, 2, kernel);
                assert_eq!(built, plain, "{sw} to {tw}, kernel {kernel}");
                let crop = (sw as f64 * 0.13, 0.4, (sw as f64 * 0.8).max(0.5), 2.2);
                let (built, plain) = both_passes(&src, crop, tw, 3, kernel);
                assert_eq!(built, plain, "{sw} cropped to {tw}, kernel {kernel}");
            }
        }
    }
    for (sw, sh, tw, th, kernel) in [(1500u32, 844u32, 1120u32, 630u32, 0), (2239, 5, 1120, 3, 0), (640, 360, 1120, 630, 1), (333, 7, 1001, 9, 1), (4096, 2, 7, 1, 0)] {
        let src = noise(sw, sh, sw ^ sh);
        let (built, plain) = both_passes(&src, (0.0, 0.0, sw as f64, sh as f64), tw, th, kernel);
        assert_eq!(built, plain, "{sw}x{sh} to {tw}x{th}, kernel {kernel}");
    }
}

/// The vignette blended in floating point and rounded with `round`: the reference for the fixed-point one.
fn vignette_in_floats(img: &mut RgbaImage) {
    let (w, h) = img.dimensions();
    let cx = w as f32 / 2.0;
    let cy = h as f32 / 2.0;
    let half_diag2 = (cx * cx + cy * cy).max(1.0);
    let inner2 = 0.36 * half_diag2;
    let half_diag = half_diag2.sqrt();
    const VELVET: [f32; 3] = [0x1A as f32, 0x10 as f32, 0x16 as f32];
    for (x, y, p) in img.enumerate_pixels_mut() {
        let dx = x as f32 - cx;
        let dy = y as f32 - cy;
        let r2 = dx * dx + dy * dy;
        if r2 <= inner2 {
            continue;
        }
        let t = ((r2.sqrt() / half_diag - 0.6) / 0.4).clamp(0.0, 1.0);
        let a = t * t * (3.0 - 2.0 * t) * 0.45;
        for c in 0..3 {
            p[c] = (p[c] as f32 * (1.0 - a) + VELVET[c] * a).round().clamp(0.0, 255.0) as u8;
        }
    }
}

#[test]
fn the_vignette_stays_within_a_level_of_the_float_blend() {
    // The Hero's own size and some odd ones with values mixed at every distance, then every value flat.
    let mut cases: Vec<RgbaImage> = [(1120u32, 630u32), (1, 1), (2, 3), (641, 359)]
        .into_iter()
        .map(|(w, h)| RgbaImage::from_fn(w, h, |x, y| Rgba(std::array::from_fn(|c| ((x * 7 + y * 13 + c as u32 * 85) % 256) as u8))))
        .collect();
    cases.extend((0..=255u8).map(|v| RgbaImage::from_pixel(160, 90, Rgba([v, v, v, v]))));
    let (mut channels, mut changed) = (0u64, 0u64);
    for img in cases {
        let mut fixed = img.clone();
        vignette(&mut fixed);
        let mut float = img.clone();
        vignette_in_floats(&mut float);
        for (a, b) in fixed.pixels().zip(float.pixels()) {
            assert_eq!(a[3], b[3]);
            for c in 0..3 {
                assert!(a[c].abs_diff(b[c]) <= 1, "{a:?} against {b:?}");
                channels += 1;
                changed += (a[c] != b[c]) as u64;
            }
        }
    }
    // A level on a rare channel, never a band or a shift of the whole picture.
    assert!(changed * 1_000 <= channels, "{changed} of {channels} channels changed");
}

#[test]
fn a_webp_comes_out_right_and_a_big_one_decodes_small() {
    let dir = tempfile::tempdir().unwrap();
    for (w, h) in [(320u32, 180u32), (2400, 1350)] {
        let src = dir.path().join(format!("{w}.webp"));
        let img = image::DynamicImage::ImageRgba8(synthetic(w, h)).to_rgb8();
        img.write_with_encoder(image::codecs::webp::WebPEncoder::new_lossless(std::fs::File::create(&src).unwrap())).unwrap();
        let p = prepare(&src, &dir.path().join("art"), Style::Landscape).unwrap();
        assert_eq!((p.src_width, p.src_height), (w, h));
        assert_eq!((p.width, p.height), Style::Landscape.target());
        assert!(p.path.ends_with(".jpg"), "{}", p.path);
        let out = image::open(&p.path).unwrap().to_rgba8();
        let (left, right) = (out.get_pixel(40, 100), out.get_pixel(430, 100));
        assert!(left[0] > 200 && left[2] < 100, "{w}: left {left:?}");
        assert!(right[0] < 60, "{w}: right {right:?}");
    }
}

#[test]
fn a_webp_s_exif_chunk_is_found_past_padded_chunks() {
    let mut riff = b"RIFF\0\0\0\0WEBP".to_vec();
    riff.extend_from_slice(b"VP8X");
    riff.extend_from_slice(&3u32.to_le_bytes());
    riff.extend_from_slice(&[1, 2, 3, 0]);
    riff.extend_from_slice(b"EXIF");
    let exif = exif_orientation(6);
    let payload = [b"Exif\0\0".as_slice(), &exif].concat();
    riff.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    riff.extend_from_slice(&payload);
    assert_eq!(webp_exif_chunk(&riff), Some(exif.as_slice()));
    assert_eq!(Orientation::from_exif_chunk(webp_exif_chunk(&riff).unwrap()), Some(Orientation::Rotate90));
}

#[test]
fn a_png_s_exif_chunk_is_found_and_an_absurd_length_ends_the_search() {
    fn chunk(len: u32, kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        [&len.to_be_bytes()[..], kind, body, &[0; 4]].concat()
    }
    let exif = exif_orientation(6);
    let head = [&b"\x89PNG\r\n\x1a\n"[..], &chunk(3, b"tEXt", &[1, 2, 3])].concat();
    let good = [&head[..], &chunk(exif.len() as u32, b"eXIf", &exif)].concat();
    assert_eq!(png_exif_chunk(&good), Some(exif.as_slice()));
    for len in [u32::MAX, u32::MAX - 11, 0x8000_0000] {
        let bad = [&head[..], &chunk(len, b"tEXt", &[0; 16]), &chunk(exif.len() as u32, b"eXIf", &exif)].concat();
        assert_eq!(png_exif_chunk(&bad), None, "{len:#x}");
        assert_eq!(png_exif_chunk(&[&head[..], &chunk(len, b"eXIf", &[0; 16])].concat()), None, "{len:#x}");
    }
}

#[test]
fn a_cmyk_jpeg_is_read_through_its_inks() {
    // Cyan ink on the left, no ink on the right, in the inverted convention the files use.
    let (w, h) = (320u32, 180u32);
    let mut cmyk = vec![255u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w / 2 {
            cmyk[((y * w + x) * 4) as usize] = 0;
        }
    }
    let mut compressor = turbojpeg::Compressor::new().unwrap();
    compressor.set_quality(95).unwrap();
    let data = compressor
        .compress_to_vec(turbojpeg::Image { pixels: &cmyk[..], width: w as usize, pitch: w as usize * 4, height: h as usize, format: turbojpeg::PixelFormat::CMYK })
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("inks.jpg");
    std::fs::write(&src, &data).unwrap();
    let p = prepare(&src, &dir.path().join("art"), Style::Landscape).unwrap();
    let out = image::open(&p.path).unwrap().to_rgba8();
    let (left, right) = (out.get_pixel(40, 100), out.get_pixel(430, 100));
    assert!(left[0] < 40 && left[1] > 200 && left[2] > 200, "left {left:?}");
    assert!(right[0] > 230 && right[1] > 230 && right[2] > 230, "right {right:?}");
}

#[test]
fn pngs_of_every_depth_come_out_as_rgba() {
    let dir = tempfile::tempdir().unwrap();
    let rgba = synthetic(320, 180);
    let sources: Vec<(&str, image::DynamicImage)> = vec![
        ("rgb16.png", image::DynamicImage::ImageRgba8(rgba.clone()).to_rgb16().into()),
        ("gray.png", image::DynamicImage::ImageLuma8(image::GrayImage::from_fn(320, 180, |x, _| image::Luma([if x < 160 { 200 } else { 20 }])))),
        ("rgba.png", image::DynamicImage::ImageRgba8(rgba)),
    ];
    for (name, img) in sources {
        let src = dir.path().join(name);
        img.save(&src).unwrap();
        let p = prepare(&src, &dir.path().join("art"), Style::Landscape).unwrap();
        assert_eq!((p.src_width, p.src_height), (320, 180), "{name}");
        let out = image::open(&p.path).unwrap().to_rgba8();
        let (left, right) = (out.get_pixel(40, 100), out.get_pixel(430, 100));
        assert!(left[0] > 180 && right[0] < 60, "{name}: left {left:?} right {right:?}");
    }
}

/// A minimal big-endian EXIF block holding only an orientation.
fn exif_orientation(value: u8) -> Vec<u8> {
    vec![b'M', b'M', 0, 42, 0, 0, 0, 8, 0, 1, 0x01, 0x12, 0, 3, 0, 0, 0, 1, 0, value, 0, 0, 0, 0, 0, 0]
}

/// Orange on the left, dark on the right, saved with EXIF orientation 6: shown turned a
/// quarter clockwise, so the orange should end up on top.
fn sideways<E: image::ImageEncoder>(path: &Path, encoder: impl FnOnce(std::fs::File) -> E) {
    let img = image::DynamicImage::ImageRgba8(synthetic(64, 32)).to_rgb8();
    let mut encoder = encoder(std::fs::File::create(path).unwrap());
    encoder.set_exif_metadata(exif_orientation(6)).unwrap();
    encoder.write_image(img.as_raw(), 64, 32, image::ExtendedColorType::Rgb8).unwrap();
}

fn assert_stood_up(src: &Path, dir: &Path) {
    let p = prepare(src, &dir.join("art"), Style::WallpaperFit).unwrap();
    assert_eq!((p.src_width, p.src_height), (32, 64));
    assert_eq!((p.width, p.height), (32, 64));
    let out = image::open(&p.path).unwrap().to_rgba8();
    assert_eq!(out.dimensions(), (32, 64));
    let (top, bottom) = (out.get_pixel(16, 8), out.get_pixel(16, 56));
    assert!(top[0] > 200 && top[2] < 100, "top {top:?}");
    assert!(bottom[0] < 60, "bottom {bottom:?}");
}

#[test]
fn a_sideways_jpeg_is_stood_up() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("portrait.jpg");
    sideways(&src, |f| image::codecs::jpeg::JpegEncoder::new_with_quality(f, 95));
    assert_stood_up(&src, dir.path());
}

#[test]
fn a_sideways_webp_is_stood_up() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("portrait.webp");
    sideways(&src, image::codecs::webp::WebPEncoder::new_lossless);
    assert_stood_up(&src, dir.path());
}

#[test]
fn a_sideways_png_is_stood_up() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("portrait.png");
    sideways(&src, image::codecs::png::PngEncoder::new);
    assert_stood_up(&src, dir.path());
}

#[test]
fn huge_jpegs_are_refused_before_decoding() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("huge.jpg");
    // 5000×5000 is under the side limit and over the pixel limit.
    let img = image::RgbImage::new(5000, 5000);
    img.save(&src).unwrap();
    let err = prepare(&src, &dir.path().join("art"), Style::Landscape).unwrap_err();
    assert!(err.to_string().contains("too large"), "{err}");
}

#[test]
fn a_folder_that_cannot_be_made_is_an_io_error() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("banner.png");
    synthetic(64, 36).save(&src).unwrap();
    // A file where the output folder's parent should be.
    let out = src.join("art");
    let results = prepare_many(&src, &out, &[Style::AppBanner, Style::Icon]);
    assert_eq!(results.len(), 2);
    for r in results {
        assert!(matches!(r, Err(ArtworkError::Io(_))), "{r:?}");
    }
}

#[test]
fn a_missing_source_is_an_io_error() {
    let dir = tempfile::tempdir().unwrap();
    let err = prepare(&dir.path().join("gone.png"), &dir.path().join("art"), Style::AppBanner).unwrap_err();
    assert!(matches!(err, ArtworkError::Io(_)), "{err:?}");
}

#[test]
fn a_picture_that_will_not_decode_is_not_an_io_error() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("noise.png");
    std::fs::write(&src, b"not a picture at all").unwrap();
    let err = prepare(&src, &dir.path().join("art"), Style::AppBanner).unwrap_err();
    assert!(!matches!(err, ArtworkError::Io(_)), "{err:?}");
}

#[cfg(unix)]
#[test]
fn an_output_that_cannot_be_written_is_an_io_error() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("logo.png");
    RgbaImage::from_pixel(64, 64, Rgba([200, 40, 40, 128])).save(&src).unwrap();
    let out = dir.path().join("art");
    std::fs::create_dir(&out).unwrap();
    std::fs::set_permissions(&out, std::fs::Permissions::from_mode(0o555)).unwrap();
    // Permissions do not hold back root.
    if std::fs::write(out.join("probe"), b"").is_ok() {
        return;
    }
    let err = prepare(&src, &out, Style::Logo).unwrap_err();
    std::fs::set_permissions(&out, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(matches!(err, ArtworkError::Io(_)), "{err:?}");
}

#[test]
fn oversized_pictures_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("huge.png");
    // A PNG header claiming 20000×20000 is enough to be refused before any allocation.
    let mut bytes = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 13, b'I', b'H', b'D', b'R'];
    bytes.extend_from_slice(&20000u32.to_be_bytes());
    bytes.extend_from_slice(&20000u32.to_be_bytes());
    bytes.extend_from_slice(&[8, 2, 0, 0, 0, 0, 0, 0, 0]);
    std::fs::write(&src, &bytes).unwrap();
    assert!(prepare(&src, &dir.path().join("art"), Style::Landscape).is_err());
}

/// Halving one region on its own, a byte pushed at a time: the reference `halve` must match.
fn halve_alone(img: &RgbaImage) -> RgbaImage {
    let (w, h) = (img.width() / 2, img.height() / 2);
    let stride = img.width() as usize * 4;
    let src = img.as_raw();
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h as usize {
        let a = &src[2 * y * stride..2 * y * stride + w as usize * 8];
        let b = &src[(2 * y + 1) * stride..(2 * y + 1) * stride + w as usize * 8];
        for (pa, pb) in a.chunks_exact(8).zip(b.chunks_exact(8)) {
            for c in 0..4 {
                out.push(((pa[c] as u16 + pa[c + 4] as u16 + pb[c] as u16 + pb[c + 4] as u16 + 2) >> 2) as u8);
            }
        }
    }
    RgbaImage::from_raw(w, h, out).unwrap()
}

/// A cut made on its own, its region copied out and halved alone: what the shared halvings must match.
fn crop_resize_alone(src: &RgbaImage, (left, top, cw, ch): (f64, f64, f64, f64), tw: u32, th: u32) -> RgbaImage {
    let (sw, sh) = src.dimensions();
    if let Some((x, y)) = already_sized(sw, sh, (left, top, cw, ch), tw, th) {
        return image::imageops::crop_imm(src, x, y, tw, th).to_image();
    }
    if cw >= 2.0 * tw as f64 && ch >= 2.0 * th as f64 {
        let (x, y) = (left.floor() as u32, top.floor() as u32);
        let mut region = image::imageops::crop_imm(src, x, y, (cw.ceil() as u32).min(sw - x), (ch.ceil() as u32).min(sh - y)).to_image();
        while region.width() >= 2 * tw && region.height() >= 2 * th {
            region = halve_alone(&region);
        }
        let (w, h) = region.dimensions();
        return resample_rgba(&region, (0.0, 0.0, w as f64, h as f64), tw, th).unwrap();
    }
    resample_rgba(src, (left, top, cw, ch), tw, th).unwrap()
}

#[test]
fn cuts_from_shared_halvings_match_cuts_made_alone() {
    let styles = [
        Style::Poster, Style::Landscape, Style::AppBanner, Style::HeroBanner, Style::Hero, Style::PosterLarge, Style::HeroFit, Style::Backdrop, Style::Icon, Style::Logo,
    ];
    for (sw, sh) in [(1120u32, 630u32), (1121, 631), (641, 361), (477, 715), (3, 900), (161, 91)] {
        let src = noise(sw, sh, sw * 31 + sh);
        let mut cases: Vec<((f64, f64, f64, f64), u32, u32)> = Vec::new();
        for style in styles {
            let (tw, th) = target_for(style, sw, sh);
            cases.push((cover_rect(sw, sh, tw as f64 / th as f64), tw, th));
        }
        // The focal line's frame and the glow's strip at every height it can take.
        let (left, top, cw, ch) = cover_rect(sw, sh, 16.0 / 9.0);
        cases.push(((left, top, cw, ch), 160, 90));
        let strip_h = (ch * 0.55).max(1.0);
        for i in 0..=6 {
            cases.push(((left, top + (i as f64 / 6.0 * ch - strip_h / 2.0).clamp(0.0, ch - strip_h), cw, strip_h), 96, 24));
        }
        // Regions at odd and even places, and fractional ones.
        for (fx, fy, fw, fh) in [(0.0, 0.0, 1.0, 1.0), (1.0, 1.0, 0.9, 0.9), (2.0, 4.0, 0.8, 0.95), (0.5, 0.25, 0.99, 0.6), (3.0, 0.0, 0.7, 1.0)] {
            let rect = (fx, fy, (sw as f64 * fw - fx).max(1.0), (sh as f64 * fh - fy).max(1.0));
            for (tw, th) in [(40u32, 20u32), (97, 55), (13, 7)] {
                cases.push((rect, tw, th));
            }
        }
        // One set of halvings serves every cut, in an order that reaches its levels out of turn.
        let mut shared = Halves::new(&src);
        for (n, &(rect, tw, th)) in cases.iter().enumerate().rev() {
            let cut = crop_resize(&mut shared, rect, tw, th).unwrap();
            assert_eq!(cut.as_raw(), crop_resize_alone(&src, rect, tw, th).as_raw(), "{sw}x{sh}, case {n}: {rect:?} to {tw}x{th}");
        }
    }
    let img = noise(999, 333, 5);
    assert_eq!(halve(&img), halve_alone(&img));
}

#[test]
fn every_style_comes_out_as_it_did_when_cut_alone() {
    let dir = tempfile::tempdir().unwrap();
    let styles = [Style::Landscape, Style::Hero, Style::Backdrop, Style::Poster, Style::HeroFit, Style::PosterLarge];
    // Noise has clear pixels, so every output is a lossless PNG.
    for (sw, sh) in [(1280u32, 720u32), (600, 900), (500, 500)] {
        let src = dir.path().join(format!("{sw}x{sh}.png"));
        let img = noise(sw, sh, sw ^ (sh << 3));
        img.save(&src).unwrap();
        let out = dir.path().join(format!("art{sw}x{sh}"));
        let made = prepare_many(&src, &out, &styles);

        let s = scale_needed(&styles, sw, sh, sw, sh);
        let mid = if s < 0.999 {
            let (mw, mh) = (((sw as f64 * s).round() as u32).max(1), ((sh as f64 * s).round() as u32).max(1));
            crop_resize_alone(&img, (0.0, 0.0, sw as f64, sh as f64), mw, mh)
        } else {
            img.clone()
        };
        let (mw, mh) = mid.dimensions();
        for (style, p) in styles.iter().zip(&made) {
            let p = p.as_ref().unwrap();
            let (tw, th) = target_for(*style, sw, sh);
            let mut want = crop_resize_alone(&mid, cover_rect(mw, mh, tw as f64 / th as f64), tw, th);
            if let Some(sigma) = style.blur_sigma() {
                want = image::imageops::blur(&want, sigma);
            }
            if *style == Style::Hero {
                vignette(&mut want);
            }
            assert_eq!(image::open(&p.path).unwrap().to_rgba8().as_raw(), want.as_raw(), "{sw}x{sh} {style:?}");
        }
    }
}

/// A progressive JPEG of `img`, with its last scan written `scans` times over.
fn progressive_jpeg(img: &RgbaImage, scans: usize) -> Vec<u8> {
    let (w, h) = img.dimensions();
    let mut compressor = turbojpeg::Compressor::new().unwrap();
    compressor.set_progressive(true).unwrap();
    let image = turbojpeg::Image { pixels: img.as_raw().as_slice(), width: w as usize, pitch: w as usize * 4, height: h as usize, format: turbojpeg::PixelFormat::RGBA };
    let jpeg = compressor.compress_to_vec(image).unwrap();
    // The last scan runs from its start-of-scan marker to the end-of-image marker.
    let last_scan = jpeg.windows(2).rposition(|m| m == [0xFF, 0xDA]).unwrap();
    let end = jpeg.len() - 2;
    assert_eq!(jpeg[end..], [0xFF, 0xD9]);
    let mut out = jpeg[..last_scan].to_vec();
    for _ in 0..scans {
        out.extend_from_slice(&jpeg[last_scan..end]);
    }
    out.extend_from_slice(&jpeg[end..]);
    out
}

#[test]
fn a_progressive_jpeg_decodes_and_one_with_a_scan_repeated_without_end_is_refused() {
    let img = synthetic(640, 360);
    let dir = tempfile::tempdir().unwrap();
    let plain = dir.path().join("plain.jpg");
    std::fs::write(&plain, progressive_jpeg(&img, 1)).unwrap();
    let p = prepare(&plain, &dir.path().join("art"), Style::Landscape).unwrap();
    assert_eq!((p.src_width, p.src_height), (640, 360));

    let slow = dir.path().join("slow.jpg");
    std::fs::write(&slow, progressive_jpeg(&img, 5_000)).unwrap();
    // Refused once it passes the limit, however many scans follow.
    let refused = prepare(&slow, &dir.path().join("art"), Style::Landscape).unwrap_err().to_string();
    assert!(refused.contains("scans"), "{refused}");
}

#[test]
fn an_svg_is_passed_on_as_a_logo_and_as_nothing_else() {
    let dir = tempfile::tempdir().unwrap();
    let (src, out) = (dir.path().join("sun.svg"), dir.path().join("out"));
    std::fs::write(&src, br#"<svg viewBox="0 0 10 10" xmlns="http://www.w3.org/2000/svg"><circle cx="5" cy="5" r="4"/></svg>"#).unwrap();
    let made = prepare_many(&src, &out, &[Style::Logo, Style::Poster]);
    let logo = made[0].as_ref().unwrap();
    assert_eq!((logo.path.as_str(), logo.width, logo.height), (src.to_str().unwrap(), 0, 0));
    assert!(made[1].is_err());
    // Nothing is written for it, and one that is empty is no picture.
    assert!(!out.exists());
    std::fs::write(&src, b"").unwrap();
    assert!(prepare(&src, &out, Style::Logo).is_err());
}
