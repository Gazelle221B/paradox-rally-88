//! 手元の画像を GPU 用の BC ブロックと mip に変換する。
//! 色は線形空間で縮め、法線は各段で正規化する。1〜2画素の段も4×4へ端を複製する。
use image::{ImageReader, Rgba, Rgba32FImage, RgbaImage, imageops::FilterType};
use std::io::Cursor;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Bc1,
    Bc5,
    Bc7,
    Bc6h,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Space {
    Srgb,
    Linear,
    Normal,
}
#[derive(Debug)]
pub struct Level {
    pub width: u32,
    pub height: u32,
    pub bytes: Vec<u8>,
}
#[derive(Debug)]
pub struct Texture {
    pub format: Format,
    pub levels: Vec<Level>,
}

const MAX_INPUT: usize = 128 * 1024 * 1024;
const MAX_SIDE: u32 = 8192;

fn reader(bytes: &[u8]) -> Result<ImageReader<Cursor<&[u8]>>, String> {
    if bytes.is_empty() || bytes.len() > MAX_INPUT {
        return Err("画像の入力は1〜128MiBです".into());
    }
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(512 * 1024 * 1024);
    reader.limits(limits);
    Ok(reader)
}
pub fn decode(bytes: &[u8]) -> Result<RgbaImage, String> {
    reader(bytes)?
        .decode()
        .map(|x| x.to_rgba8())
        .map_err(|e| format!("画像を読めません: {e}"))
}
fn size_ok(size: u32) -> Result<(), String> {
    if size == 0 || !size.is_power_of_two() || size > 2048 {
        return Err("画像の辺は1〜2048の2の累乗です".into());
    }
    Ok(())
}
fn image_ok(image: &RgbaImage) -> Result<(), String> {
    if image.width() == 0
        || image.height() == 0
        || image.width() > MAX_SIDE
        || image.height() > MAX_SIDE
    {
        return Err("画像の幅と高さは1〜8192です".into());
    }
    Ok(())
}
fn linear(x: f32) -> f32 {
    if x <= 0.04045 {
        x / 12.92
    } else {
        ((x + 0.055) / 1.055).powf(2.4)
    }
}
fn srgb(x: f32) -> f32 {
    if x <= 0.0031308 {
        x * 12.92
    } else {
        1.055 * x.powf(1. / 2.4) - 0.055
    }
}
fn byte(x: f32) -> u8 {
    (x.clamp(0., 1.) * 255.).round() as u8
}
fn normalized(mut x: [f32; 4]) -> [f32; 4] {
    let len = (x[0] * x[0] + x[1] * x[1] + x[2] * x[2]).sqrt();
    if len > 1e-6 {
        for c in &mut x[..3] {
            *c /= len;
        }
    } else {
        x[..3].copy_from_slice(&[0., 0., 1.]);
    }
    x
}
fn floats(image: &RgbaImage, space: Space) -> Rgba32FImage {
    Rgba32FImage::from_fn(image.width(), image.height(), |x, y| {
        let mut p = image.get_pixel(x, y).0.map(|v| f32::from(v) / 255.);
        match space {
            Space::Srgb => {
                for c in &mut p[..3] {
                    *c = linear(*c);
                }
            }
            Space::Normal => {
                for c in &mut p[..3] {
                    *c = *c * 2. - 1.;
                }
                p = normalized(p);
            }
            Space::Linear => {}
        }
        Rgba(p)
    })
}
fn resize(image: &Rgba32FImage, size: u32, space: Space) -> Rgba32FImage {
    let mut result = image::imageops::resize(image, size, size, FilterType::Triangle);
    if space == Space::Normal {
        for p in result.pixels_mut() {
            p.0 = normalized(p.0);
        }
    }
    result
}
fn encoded(image: &Rgba32FImage, space: Space) -> RgbaImage {
    RgbaImage::from_fn(image.width(), image.height(), |x, y| {
        let mut p = image.get_pixel(x, y).0;
        match space {
            Space::Srgb => {
                for c in &mut p[..3] {
                    *c = srgb(*c);
                }
            }
            Space::Normal => {
                p = normalized(p);
                for c in &mut p[..3] {
                    *c = *c * 0.5 + 0.5;
                }
            }
            Space::Linear => {}
        }
        Rgba(p.map(byte))
    })
}
fn compress(image: &RgbaImage, format: Format) -> Result<Vec<u8>, String> {
    let (w, h) = (
        image.width().next_multiple_of(4),
        image.height().next_multiple_of(4),
    );
    let padded = RgbaImage::from_fn(w, h, |x, y| {
        *image.get_pixel(x.min(image.width() - 1), y.min(image.height() - 1))
    });
    let surface = intel_tex_2::RgbaSurface {
        data: padded.as_raw(),
        width: w,
        height: h,
        stride: w * 4,
    };
    Ok(match format {
        Format::Bc1 => intel_tex_2::bc1::compress_blocks(&surface),
        Format::Bc7 => {
            intel_tex_2::bc7::compress_blocks(&intel_tex_2::bc7::alpha_basic_settings(), &surface)
        }
        Format::Bc5 => {
            let rg: Vec<_> = padded.pixels().flat_map(|p| [p[0], p[1]]).collect();
            intel_tex_2::bc5::compress_blocks(&intel_tex_2::RgSurface {
                data: &rg,
                width: w,
                height: h,
                stride: w * 2,
            })
        }
        Format::Bc6h => return Err("BC6H は HDR の cubemap で使います".into()),
    })
}
pub fn texture(
    image: &RgbaImage,
    size: u32,
    format: Format,
    space: Space,
) -> Result<Texture, String> {
    size_ok(size)?;
    image_ok(image)?;
    if format == Format::Bc6h {
        return Err("BC6H は HDR の cubemap で使います".into());
    }
    if format == Format::Bc1 && space == Space::Srgb && image.pixels().any(|p| p[3] != 255) {
        return Err(
            "この BC1 エンコーダーは不透明専用です。透明度がある画像には BC7 を使います".into(),
        );
    }
    if (format == Format::Bc5) != (space == Space::Normal) {
        return Err("法線は BC5、色と質感は BC1 または BC7 を使います".into());
    }
    let mut current = resize(&floats(image, space), size, space);
    let mut levels = Vec::new();
    loop {
        levels.push(Level {
            width: current.width(),
            height: current.height(),
            bytes: compress(&encoded(&current, space), format)?,
        });
        if current.width() == 1 {
            break;
        }
        current = resize(&current, current.width() / 2, space);
    }
    Ok(Texture { format, levels })
}

/// AO、粗さ、金属、発光の強さを RGBA に詰める。未指定は AO=1、粗さ=1、金属=0、発光=0。
/// metallic_roughness は glTF の G=粗さ・B=金属。発光は sRGB を線形に直した最大値。
pub fn material(
    occlusion: Option<&RgbaImage>,
    metallic_roughness: Option<&RgbaImage>,
    emissive: Option<&RgbaImage>,
    size: u32,
) -> Result<RgbaImage, String> {
    size_ok(size)?;
    let sources = [occlusion, metallic_roughness, emissive]
        .into_iter()
        .enumerate()
        .map(|(index, src)| {
            src.map(|img| {
                image_ok(img)?;
                let space = if index == 2 {
                    Space::Srgb
                } else {
                    Space::Linear
                };
                Ok(resize(&floats(img, space), size, Space::Linear))
            })
            .transpose()
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok(RgbaImage::from_fn(size, size, |x, y| {
        let ao = sources[0]
            .as_ref()
            .map_or(255, |i| byte(i.get_pixel(x, y)[0]));
        let mr = sources[1].as_ref().map(|i| i.get_pixel(x, y));
        let rough = mr.map_or(255, |p| byte(p[1]));
        let metal = mr.map_or(0, |p| byte(p[2]));
        let emit = sources[2].as_ref().map_or(0, |i| {
            byte(i.get_pixel(x, y).0[..3].iter().copied().fold(0., f32::max))
        });
        Rgba([ao, rough, metal, emit])
    }))
}

// 非負の有限 HDR を IEEE 754 binary16 にする。BC6H UF16 の上限で飽和する。
fn half(x: f32) -> u16 {
    let bits = x.clamp(0., 65504.).to_bits();
    let exponent = ((bits >> 23) & 255) as i32 - 127 + 15;
    let mantissa = bits & 0x7fffff;
    if exponent <= 0 {
        if exponent < -10 {
            return 0;
        }
        let shift = (14 - exponent) as u32;
        let value = mantissa | 0x800000;
        return ((value + ((1 << (shift - 1)) - 1) + ((value >> shift) & 1)) >> shift) as u16;
    }
    let rounded = mantissa + 0xfff + ((mantissa >> 13) & 1);
    ((exponent as u32 * 1024) + (rounded >> 13)).min(0x7bff) as u16
}
fn hdr_compress(image: &Rgba32FImage) -> Vec<u8> {
    let w = image.width().next_multiple_of(4);
    let h = image.height().next_multiple_of(4);
    let mut data = Vec::with_capacity((w * h * 8) as usize);
    for y in 0..h {
        for x in 0..w {
            for v in image
                .get_pixel(x.min(image.width() - 1), y.min(image.height() - 1))
                .0
            {
                data.extend_from_slice(&half(v).to_le_bytes());
            }
        }
    }
    intel_tex_2::bc6h::compress_blocks(
        &intel_tex_2::bc6h::basic_settings(),
        &intel_tex_2::RgbaSurface {
            data: &data,
            width: w,
            height: h,
            stride: w * 8,
        },
    )
}
fn direction(face: usize, u: f32, v: f32) -> [f32; 3] {
    let d = match face {
        0 => [1., -v, -u],
        1 => [-1., -v, u],
        2 => [u, 1., v],
        3 => [u, -1., -v],
        4 => [u, -v, 1.],
        _ => [-u, -v, -1.],
    };
    let n = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    d.map(|x| x / n)
}
fn latlong(image: &Rgba32FImage, d: [f32; 3]) -> Rgba<f32> {
    let w = image.width() as f32;
    let h = image.height() as f32;
    let x = (d[2].atan2(d[0]) / std::f32::consts::TAU + 0.5) * w - 0.5;
    let y = d[1].clamp(-1., 1.).acos() / std::f32::consts::PI * h - 0.5;
    let (ix, iy) = (x.floor() as i32, y.floor() as i32);
    let (fx, fy) = (x - x.floor(), y - y.floor());
    let mut out = [0.; 4];
    for dy in 0..2 {
        for dx in 0..2 {
            let p = image.get_pixel(
                (ix + dx).rem_euclid(image.width() as i32) as u32,
                (iy + dy).clamp(0, image.height() as i32 - 1) as u32,
            );
            let weight =
                (if dx == 0 { 1. - fx } else { fx }) * (if dy == 0 { 1. - fy } else { fy });
            for c in 0..4 {
                out[c] += p[c] * weight;
            }
        }
    }
    Rgba(out)
}
// Hammersley 列で GGX の法線を標本化。N=V の環境を NdotL で重み付けする。
fn environment(image: &Rgba32FImage, n: [f32; 3], roughness: f32) -> Rgba<f32> {
    if roughness == 0. {
        return latlong(image, n);
    }
    let n = glam::Vec3::from(n);
    let up = if n.z.abs() < 0.999 {
        glam::Vec3::Z
    } else {
        glam::Vec3::X
    };
    let t = up.cross(n).normalize();
    let b = n.cross(t);
    let a = roughness * roughness;
    let mut sum = [0.; 4];
    let mut weight = 0.;
    for i in 0u32..32 {
        let u = i as f32 / 32.;
        let v = i.reverse_bits() as f32 * 2.328_306_4e-10;
        let phi = std::f32::consts::TAU * u;
        let cos = ((1. - v) / (1. + (a * a - 1.) * v)).sqrt();
        let sin = (1. - cos * cos).max(0.).sqrt();
        let h = t * (phi.cos() * sin) + b * (phi.sin() * sin) + n * cos;
        let l = 2. * n.dot(h) * h - n;
        let w = n.dot(l).max(0.);
        if w > 0. {
            let p = latlong(image, l.to_array());
            for c in 0..4 {
                sum[c] += p[c] * w;
            }
            weight += w;
        }
    }
    Rgba(sum.map(|v| v / weight.max(1e-6)))
}

/// HDR/EXR lat-long を +X,-X,+Y,-Y,+Z,-Z 順の unsigned BC6H 立方体へ変換。
/// 最大段は元画像の双線形補間。小さい段ほど粗さを上げ、GGX を32標本で積分する。
pub fn cubemap(bytes: &[u8], size: u32) -> Result<[Texture; 6], String> {
    size_ok(size)?;
    let image = reader(bytes)?
        .decode()
        .map_err(|e| e.to_string())?
        .to_rgba32f();
    if image.width() != image.height() * 2 {
        return Err("環境の画像は横2:縦1の lat-long が必要です".into());
    }
    if image
        .pixels()
        .any(|p| p.0.iter().any(|x| !x.is_finite() || *x < 0.))
    {
        return Err("HDR に負または有限でない値があります".into());
    }
    let last = size.ilog2().max(1);
    Ok(std::array::from_fn(|face| {
        let levels = (0..=size.ilog2())
            .map(|level| {
                let side = size >> level;
                let roughness = level as f32 / last as f32;
                let current = Rgba32FImage::from_fn(side, side, |x, y| {
                    let d = direction(
                        face,
                        2. * (x as f32 + 0.5) / side as f32 - 1.,
                        2. * (y as f32 + 0.5) / side as f32 - 1.,
                    );
                    environment(&image, d, roughness)
                });
                Level {
                    width: side,
                    height: side,
                    bytes: hdr_compress(&current),
                }
            })
            .collect();
        Texture {
            format: Format::Bc6h,
            levels,
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn color_mips_are_linear_and_normal_mips_are_unit_vectors() {
        let source = RgbaImage::from_fn(2, 2, |x, _| Rgba([if x == 0 { 0 } else { 255 }; 4]));
        let mid = resize(&floats(&source, Space::Srgb), 1, Space::Srgb);
        assert_eq!(encoded(&mid, Space::Srgb).get_pixel(0, 0)[0], 188);
        let n = RgbaImage::from_fn(2, 2, |x, _| {
            if x == 0 {
                Rgba([255, 128, 128, 255])
            } else {
                Rgba([128, 255, 128, 255])
            }
        });
        let mip = resize(&floats(&n, Space::Normal), 1, Space::Normal);
        let p = mip.get_pixel(0, 0);
        assert!((p[0] * p[0] + p[1] * p[1] + p[2] * p[2] - 1.).abs() < 1e-5);
    }
    #[test]
    fn bc_formats_have_complete_padded_mips() {
        let img = RgbaImage::from_pixel(5, 3, Rgba([200, 100, 50, 255]));
        for (format, space, block) in [
            (Format::Bc1, Space::Srgb, 8),
            (Format::Bc5, Space::Normal, 16),
            (Format::Bc7, Space::Linear, 16),
        ] {
            let t = texture(&img, 8, format, space).unwrap();
            assert_eq!(t.format, format);
            assert_eq!(
                t.levels
                    .iter()
                    .map(|l| (l.width, l.height, l.bytes.len()))
                    .collect::<Vec<_>>(),
                vec![
                    (8, 8, 4 * block),
                    (4, 4, block),
                    (2, 2, block),
                    (1, 1, block)
                ]
            );
            assert!(t.levels.iter().all(|l| l.bytes.iter().any(|v| *v != 0)));
        }
        assert!(texture(&img, 3, Format::Bc1, Space::Srgb).is_err());
        assert!(texture(&img, 8, Format::Bc5, Space::Srgb).is_err());
        let cutout = RgbaImage::from_pixel(1, 1, Rgba([255, 255, 255, 0]));
        assert!(texture(&cutout, 1, Format::Bc1, Space::Srgb).is_err());
        assert!(texture(&cutout, 1, Format::Bc7, Space::Srgb).is_ok());
        assert!(decode(b"bad image").is_err());
    }
    #[test]
    fn channel_defaults_and_gltf_material_channels() {
        let d = material(None, None, None, 1).unwrap();
        assert_eq!(d.get_pixel(0, 0).0, [255, 255, 0, 0]);
        let p = RgbaImage::from_pixel(1, 1, Rgba([70, 128, 240, 255]));
        let m = material(Some(&p), Some(&p), Some(&p), 1).unwrap();
        assert_eq!(m.get_pixel(0, 0).0, [70, 128, 240, 222]);
    }
    #[test]
    fn half_values_and_cubemap_axes() {
        assert_eq!(half(0.), 0);
        assert_eq!(half(1.), 0x3c00);
        assert_eq!(half(2.), 0x4000);
        assert_eq!(half(65504.), 0x7bff);
        assert_eq!(half(2f32.powi(-24)), 1);
        for (f, d) in [
            [1., 0., 0.],
            [-1., 0., 0.],
            [0., 1., 0.],
            [0., -1., 0.],
            [0., 0., 1.],
            [0., 0., -1.],
        ]
        .iter()
        .enumerate()
        {
            assert_eq!(&direction(f, 0., 0.), d);
        }
    }
    #[test]
    fn hdr_cube_has_six_faces_and_finite_mips() {
        let pixels = vec![image::Rgb([1., 2., 4.]); 8 * 4];
        let mut input = Vec::new();
        image::codecs::hdr::HdrEncoder::new(&mut input)
            .encode(&pixels, 8, 4)
            .unwrap();
        let cube = cubemap(&input, 4).unwrap();
        for face in cube {
            assert_eq!(
                face.levels
                    .iter()
                    .map(|l| l.bytes.len())
                    .collect::<Vec<_>>(),
                [16, 16, 16]
            );
            assert!(face.levels.iter().all(|l| l.bytes.iter().any(|x| *x != 0)));
        }
        assert!(cubemap(b"bad hdr", 4).is_err());
    }

    #[test]
    fn ggx_preserves_constant_radiance_and_samples_other_directions() {
        let constant = Rgba32FImage::from_pixel(8, 4, Rgba([1., 2., 4., 1.]));
        for rough in [0., 0.1, 0.5, 1.] {
            let p = environment(&constant, [0., 1., 0.], rough);
            for (a, b) in p.0.into_iter().zip([1., 2., 4., 1.]) {
                assert!((a - b).abs() < 1e-5);
            }
        }
        let patch = Rgba32FImage::from_fn(64, 32, |x, _| {
            Rgba([if x > 30 && x < 34 { 10. } else { 0. }, 0., 0., 1.])
        });
        let n = [1., 0., 0.];
        assert!(environment(&patch, n, 0.)[0] > environment(&patch, n, 1.)[0]);
        let source = RgbaImage::from_fn(2, 2, |x, _| Rgba([if x == 0 { 0 } else { 255 }; 4]));
        assert_eq!(
            material(None, None, Some(&source), 1)
                .unwrap()
                .get_pixel(0, 0)[3],
            128
        );
    }

    /// 手元にある CC0 画像だけを明示的に指定して変換する。生成物は Git 外へ出す。
    #[test]
    #[ignore = "PR88_TEX_TEST_DIR と3つの CC0 入力が必要"]
    fn authorized_local_cc0_and_hdr_blocks() {
        let out = std::path::PathBuf::from(
            std::env::var_os("PR88_TEX_TEST_DIR").expect("output directory"),
        );
        std::fs::create_dir_all(&out).unwrap();
        for (var, format, space, name) in [
            ("PR88_TEX_COLOR", Format::Bc1, Space::Srgb, "color"),
            ("PR88_TEX_NORMAL", Format::Bc5, Space::Normal, "normal"),
        ] {
            let source = std::fs::read(std::env::var_os(var).expect(var)).unwrap();
            let image = decode(&source).unwrap();
            let converted = texture(&image, 512, format, space).unwrap();
            assert_eq!(converted.levels.len(), 10);
            let mut total = 0;
            for (i, level) in converted.levels.iter().enumerate() {
                total += level.bytes.len();
                std::fs::write(out.join(format!("{name}-{i}.bc")), &level.bytes).unwrap();
            }
            println!(
                "{name}: {}x{} -> {format:?} 512, 10 levels, {total} bytes",
                image.width(),
                image.height()
            );
        }
        let source = std::fs::read(std::env::var_os("PR88_TEX_HDR").expect("HDR source")).unwrap();
        let env = cubemap(&source, 256).unwrap();
        let mut total = 0;
        for (face, tex) in env.iter().enumerate() {
            assert_eq!(tex.levels.len(), 9);
            for (level, mip) in tex.levels.iter().enumerate() {
                total += mip.bytes.len();
                std::fs::write(
                    out.join(format!("environment-{face}-{level}.bc6h")),
                    &mip.bytes,
                )
                .unwrap();
            }
        }
        let probe = hdr_compress(&Rgba32FImage::from_pixel(4, 4, Rgba([1., 2., 4., 1.])));
        assert_eq!(probe.len(), 16);
        std::fs::write(out.join("rgb-1-2-4.bc6h"), probe).unwrap();
        println!("HDR environment: 6 faces, 256 square, GGX 32 samples, {total} bytes");
    }
}
