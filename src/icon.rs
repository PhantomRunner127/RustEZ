
#[derive(Clone, Copy)]
struct Rgba(f32, f32, f32, f32);

fn hex(c: u32) -> Rgba {
    Rgba(
        ((c >> 16) & 0xFF) as f32 / 255.0,
        ((c >> 8) & 0xFF) as f32 / 255.0,
        (c & 0xFF) as f32 / 255.0,
        1.0,
    )
}

fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    Rgba(a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t, a.2 + (b.2 - a.2) * t, a.3 + (b.3 - a.3) * t)
}

fn over(dst: Rgba, src: Rgba) -> Rgba {
    let a = src.3 + dst.3 * (1.0 - src.3);
    if a <= 0.0 {
        return Rgba(0.0, 0.0, 0.0, 0.0);
    }
    let c = |s: f32, d: f32| (s * src.3 + d * dst.3 * (1.0 - src.3)) / a;
    Rgba(c(src.0, dst.0), c(src.1, dst.1), c(src.2, dst.2), a)
}

fn in_convex(p: (f32, f32), poly: &[(f32, f32)]) -> bool {
    let mut sign = 0.0f32;
    for i in 0..poly.len() {
        let a = poly[i];
        let b = poly[(i + 1) % poly.len()];
        let cross = (b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0);
        if cross.abs() < 1e-9 {
            continue;
        }
        if sign == 0.0 {
            sign = cross.signum();
        } else if cross.signum() != sign {
            return false;
        }
    }
    true
}

fn rounded_square(p: (f32, f32), half: f32, radius: f32) -> f32 {
    let qx = (p.0 - 0.5).abs() - (half - radius);
    let qy = (p.1 - 0.5).abs() - (half - radius);
    let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    outside + qx.max(qy).min(0.0) - radius
}

fn sample(p: (f32, f32), size: u32) -> Rgba {
    let small = size < 32;
    let clear = Rgba(0.0, 0.0, 0.0, 0.0);
    let (x, y) = p;

    let d = if small { rounded_square(p, 0.49, 0.16) } else { rounded_square(p, 0.47, 0.2) };
    if d > 0.0 {
        return clear;
    }
    let mut c = mix(hex(0x343A5E), hex(0x15172A), y);
    let g = ((x - 0.5).powi(2) + (y - 0.48).powi(2)).sqrt();
    c = mix(c, hex(0x5A4A7A), (1.0 - g / 0.42).clamp(0.0, 1.0) * 0.45);
    if !small && d > -0.018 {
        c = mix(c, hex(0x6C74A8), 0.55);
    }

    let sx = (x - 0.5) / 0.27;
    let sy = (y - 0.855) / 0.045;
    let s = sx * sx + sy * sy;
    if s < 1.0 {
        c = over(c, Rgba(0.0, 0.0, 0.0, 0.45 * (1.0 - s)));
    }

    let (cx, cy, r) = if small { (0.47, 0.53, 0.36) } else { (0.5, 0.54, 0.30) };
    let k = r * 0.866;
    let top = (cx, cy - r);
    let ur = (cx + k, cy - r * 0.5);
    let lr = (cx + k, cy + r * 0.5);
    let bot = (cx, cy + r);
    let ll = (cx - k, cy + r * 0.5);
    let ul = (cx - k, cy - r * 0.5);
    let mid = (cx, cy);
    let edge = |a: (f32, f32), b: (f32, f32)| {
        let (abx, aby) = (b.0 - a.0, b.1 - a.1);
        let t = (((x - a.0) * abx + (y - a.1) * aby) / (abx * abx + aby * aby)).clamp(0.0, 1.0);
        ((x - a.0 - abx * t).powi(2) + (y - a.1 - aby * t).powi(2)).sqrt()
    };
    if in_convex(p, &[top, ur, mid, ul]) {
        let t = ((y - top.1) / (mid.1 - top.1)).clamp(0.0, 1.0);
        c = mix(hex(0xFFD27A), hex(0xFFB547), t);
    } else if in_convex(p, &[ul, mid, bot, ll]) {
        let t = ((y - ul.1) / (bot.1 - ul.1)).clamp(0.0, 1.0);
        c = mix(hex(0xFF8A2A), hex(0xE86A14), t);
    } else if in_convex(p, &[mid, ur, lr, bot]) {
        let t = ((y - ur.1) / (bot.1 - ur.1)).clamp(0.0, 1.0);
        c = mix(hex(0xC24E1C), hex(0x9A3712), t);
    }
    let inner = edge(ul, mid).min(edge(mid, ur)).min(edge(mid, bot));
    if inner < 0.008 && in_convex(p, &[top, ur, lr, bot, ll, ul]) {
        c = mix(c, hex(0xFFF1CF), 0.85);
    }

    let sparkles: &[(f32, f32, f32)] = if small { &[(0.80, 0.20, 0.17)] } else { &[(0.795, 0.215, 0.13), (0.215, 0.80, 0.055)] };
    for &(sx, sy, sr) in sparkles {
        let dx = ((x - sx) / sr).abs();
        let dy = ((y - sy) / sr).abs();
        let v = dx.sqrt() + dy.sqrt();
        if v < 1.0 {
            let glow = (1.0 - v).clamp(0.0, 1.0);
            c = over(c, Rgba(1.0, 0.98, 0.9, (glow * 3.0).min(1.0)));
        }
    }
    c
}

pub fn rgba(size: u32) -> Vec<u8> {
    let n = 5;
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for py in 0..size {
        for px in 0..size {
            let (mut r, mut g, mut b, mut a) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
            for sy in 0..n {
                for sx in 0..n {
                    let p = (
                        (px as f32 + (sx as f32 + 0.5) / n as f32) / size as f32,
                        (py as f32 + (sy as f32 + 0.5) / n as f32) / size as f32,
                    );
                    let c = sample(p, size);
                    r += c.0 * c.3;
                    g += c.1 * c.3;
                    b += c.2 * c.3;
                    a += c.3;
                }
            }
            let count = (n * n) as f32;
            let alpha = a / count;
            let un = |v: f32| if a > 0.0 { (v / a * 255.0).round().clamp(0.0, 255.0) as u8 } else { 0 };
            out.extend([un(r), un(g), un(b), (alpha * 255.0).round() as u8]);
        }
    }
    out
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in data {
        crc ^= byte as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

pub fn png(size: u32) -> Vec<u8> {
    let pixels = rgba(size);
    let mut raw = Vec::with_capacity(pixels.len() + size as usize);
    for row in pixels.chunks((size * 4) as usize) {
        raw.push(0);
        raw.extend_from_slice(row);
    }
    let mut z = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = raw.chunks(65535).collect();
    for (i, block) in blocks.iter().enumerate() {
        z.push((i == blocks.len() - 1) as u8);
        let len = block.len() as u16;
        z.extend(len.to_le_bytes());
        z.extend((!len).to_le_bytes());
        z.extend_from_slice(block);
    }
    let (mut s1, mut s2) = (1u32, 0u32);
    for &b in &raw {
        s1 = (s1 + b as u32) % 65521;
        s2 = (s2 + s1) % 65521;
    }
    z.extend(((s2 << 16) | s1).to_be_bytes());

    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut chunk = |kind: &[u8; 4], data: &[u8]| {
        out.extend((data.len() as u32).to_be_bytes());
        let mut c = kind.to_vec();
        c.extend_from_slice(data);
        out.extend_from_slice(&c);
        out.extend(crc32(&c).to_be_bytes());
    };
    let mut ihdr = Vec::new();
    ihdr.extend(size.to_be_bytes());
    ihdr.extend(size.to_be_bytes());
    ihdr.extend([8, 6, 0, 0, 0]);
    chunk(b"IHDR", &ihdr);
    chunk(b"IDAT", &z);
    chunk(b"IEND", &[]);
    out
}

pub fn ico() -> Vec<u8> {
    let sizes = [16u32, 24, 32, 48, 64, 128, 256];
    let images: Vec<Vec<u8>> = sizes.iter().map(|s| png(*s)).collect();
    let mut out = Vec::new();
    out.extend(0u16.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend((sizes.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * sizes.len() as u32;
    for (s, img) in sizes.iter().zip(&images) {
        let dim = if *s >= 256 { 0 } else { *s as u8 };
        out.extend([dim, dim, 0, 0]);
        out.extend(1u16.to_le_bytes());
        out.extend(32u16.to_le_bytes());
        out.extend((img.len() as u32).to_le_bytes());
        out.extend(offset.to_le_bytes());
        offset += img.len() as u32;
    }
    for img in images {
        out.extend(img);
    }
    out
}
