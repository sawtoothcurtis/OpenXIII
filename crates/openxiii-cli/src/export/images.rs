//! Image files: PNG, TGA (32-bit, uncompressed) and DDS (32-bit BGRA with every mip level).

use super::ImageFormat;
use openxiii_assets::world::Image;
use std::path::Path;

pub fn png_bytes(image: &Image) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, image.width, image.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(std::io::Error::other)?;
        writer.write_image_data(&image.rgba).map_err(std::io::Error::other)?;
    }
    Ok(bytes)
}

pub fn tga_bytes(image: &Image) -> Vec<u8> {
    let mut b = Vec::with_capacity(18 + image.rgba.len());
    b.extend_from_slice(&[0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    b.extend_from_slice(&(image.width as u16).to_le_bytes());
    b.extend_from_slice(&(image.height as u16).to_le_bytes());
    // 32 bits per pixel, 8 alpha bits, rows from the top.
    b.extend_from_slice(&[32, 0x28]);
    for p in image.rgba.chunks_exact(4) {
        b.extend_from_slice(&[p[2], p[1], p[0], p[3]]);
    }
    b
}

pub fn dds_bytes(images: &[Image]) -> Vec<u8> {
    let first = &images[0];
    let mips = images.len() as u32;
    let mut b = Vec::new();
    let u = |v: u32, b: &mut Vec<u8>| b.extend_from_slice(&v.to_le_bytes());
    b.extend_from_slice(b"DDS ");
    u(124, &mut b);
    // CAPS | HEIGHT | WIDTH | PITCH | PIXELFORMAT | MIPMAPCOUNT
    u(0x1 | 0x2 | 0x4 | 0x8 | 0x1000 | 0x20000, &mut b);
    u(first.height, &mut b);
    u(first.width, &mut b);
    u(first.width * 4, &mut b);
    u(0, &mut b);
    u(mips, &mut b);
    for _ in 0..11 {
        u(0, &mut b);
    }
    // Pixel format: RGB with alpha, 32 bits, BGRA in memory.
    u(32, &mut b);
    u(0x41, &mut b);
    u(0, &mut b);
    u(32, &mut b);
    u(0x00FF_0000, &mut b);
    u(0x0000_FF00, &mut b);
    u(0x0000_00FF, &mut b);
    u(0xFF00_0000, &mut b);
    // TEXTURE, plus COMPLEX | MIPMAP when there are several levels.
    u(if mips > 1 { 0x1000 | 0x8 | 0x40_0000 } else { 0x1000 }, &mut b);
    for _ in 0..4 {
        u(0, &mut b);
    }
    for image in images {
        for p in image.rgba.chunks_exact(4) {
            b.extend_from_slice(&[p[2], p[1], p[0], p[3]]);
        }
    }
    b
}

pub fn write(path: &Path, images: &[Image], format: ImageFormat) -> std::io::Result<()> {
    let bytes = match format {
        ImageFormat::Png => png_bytes(&images[0])?,
        ImageFormat::Tga => tga_bytes(&images[0]),
        ImageFormat::Dds => dds_bytes(images),
    };
    std::fs::write(path, bytes)
}
