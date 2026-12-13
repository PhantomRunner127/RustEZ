
use std::path::Path;

const N: u32 = 512;


fn hash(x: i32, y: i32, seed: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x8da6b343) ^ (y as u32).wrapping_mul(0xd8163841) ^ seed.wrapping_mul(0xcb1ab31f);
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1e995);
    h ^= h >> 15;
    (h & 0xffffff) as f32 / 0xffffff as f32
}

fn noise(x: f32, y: f32, period: i32, seed: u32) -> f32 {
    let (xi, yi) = (x.floor() as i32, y.floor() as i32);
    let (fx, fy) = (x - xi as f32, y - yi as f32);
    let s = |t: f32| t * t * (3.0 - 2.0 * t);
    let at = |dx: i32, dy: i32| hash((xi + dx).rem_euclid(period), (yi + dy).rem_euclid(period), seed);
    let top = at(0, 0) + (at(1, 0) - at(0, 0)) * s(fx);
    let bot = at(0, 1) + (at(1, 1) - at(0, 1)) * s(fx);
    top + (bot - top) * s(fy)
}

fn fbm(u: f32, v: f32, base: i32, octaves: u32, seed: u32) -> f32 {
    let (mut sum, mut amp, mut norm, mut p) = (0.0, 0.5, 0.0, base);
    for o in 0..octaves {
        sum += amp * noise(u * p as f32, v * p as f32, p, seed + o);
        norm += amp;
        amp *= 0.5;
        p *= 2;
    }
    sum / norm
}


struct Maps {
    color: Vec<[f32; 3]>,
    height: Vec<f32>,
    rough: Vec<f32>,
    ao: Option<Vec<f32>>,
    metal: Option<Vec<f32>>,
    bump: f32,
}

impl Maps {
    fn new() -> Self {
        let n = (N * N) as usize;
        Maps { color: vec![[0.0; 3]; n], height: vec![0.0; n], rough: vec![0.0; n], ao: None, metal: None, bump: 4.0 }
    }
}

fn gray_png(path: &Path, v: &[f32]) {
    let px: Vec<u8> = v.iter().map(|x| (x.clamp(0.0, 1.0) * 255.0).round() as u8).collect();
    image::GrayImage::from_raw(N, N, px).unwrap().save(path).unwrap();
}

fn write(name: &str, m: &Maps) {
    let dir = Path::new("Textures").join(name);
    std::fs::create_dir_all(&dir).unwrap();
    let file = |map: &str| dir.join(format!("{name}_{map}.png"));

    let color: Vec<u8> =
        m.color.iter().flat_map(|c| c.map(|x| (x.clamp(0.0, 1.0) * 255.0).round() as u8)).collect();
    image::RgbImage::from_raw(N, N, color).unwrap().save(file("Color")).unwrap();

    let h = |x: i32, y: i32| m.height[(y.rem_euclid(N as i32) * N as i32 + x.rem_euclid(N as i32)) as usize];
    let mut normal = Vec::with_capacity((N * N * 3) as usize);
    for y in 0..N as i32 {
        for x in 0..N as i32 {
            let dx = (h(x + 1, y) - h(x - 1, y)) * 0.5 * m.bump;
            let dy = (h(x, y + 1) - h(x, y - 1)) * 0.5 * m.bump;
            let (nx, ny, nz) = (-dx, dy, 1.0);
            let len = (nx * nx + ny * ny + nz * nz).sqrt();
            for c in [nx / len, ny / len, nz / len] {
                normal.push(((c * 0.5 + 0.5) * 255.0).round() as u8);
            }
        }
    }
    image::RgbImage::from_raw(N, N, normal).unwrap().save(file("NormalGL")).unwrap();

    gray_png(&file("Roughness"), &m.rough);
    if let Some(ao) = &m.ao {
        gray_png(&file("AO"), ao);
    }
    if let Some(metal) = &m.metal {
        gray_png(&file("Metalness"), metal);
    }
    println!("wrote {}", dir.display());
}

fn each(m: &mut Maps, mut f: impl FnMut(f32, f32, usize, &mut Maps)) {
    for y in 0..N {
        for x in 0..N {
            let i = (y * N + x) as usize;
            f((x as f32 + 0.5) / N as f32, (y as f32 + 0.5) / N as f32, i, m);
        }
    }
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

fn scale(c: [f32; 3], s: f32) -> [f32; 3] {
    c.map(|x| x * s)
}

fn smooth(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}


fn bricks() -> Maps {
    let mut m = Maps::new();
    m.bump = 6.0;
    let mut ao = vec![0.0; (N * N) as usize];
    each(&mut m, |u, v, i, m| {
        let rows = 4.0;
        let row = (v * rows).floor();
        let shift = if row as i32 % 2 == 1 { 0.25 } else { 0.0 };
        let bu = (u + shift).rem_euclid(1.0) * 2.0;
        let col = bu.floor();
        let (fu, fv) = (bu.fract(), (v * rows).fract());
        let edge = (fu.min(1.0 - fu) * 2.0).min(fv.min(1.0 - fv));
        let mortar = 1.0 - smooth(0.035, 0.07, edge);
        let brick_id = hash(col as i32 + (shift * 8.0) as i32, row as i32, 7);
        let grain = fbm(u, v, 16, 4, 3);
        let base = mix([0.55, 0.22, 0.15], [0.68, 0.36, 0.24], brick_id);
        let brick = scale(base, 0.8 + 0.35 * grain);
        let mortar_c = scale([0.62, 0.6, 0.56], 0.85 + 0.2 * fbm(u, v, 32, 3, 9));
        m.color[i] = mix(brick, mortar_c, mortar);
        let chips = fbm(u, v, 32, 3, 5);
        m.height[i] = (1.0 - mortar) * (0.9 + 0.1 * chips) * smooth(0.0, 0.12, edge).max(0.6);
        m.rough[i] = 0.82 + 0.1 * mortar + 0.06 * chips;
        ao[i] = 1.0 - 0.45 * mortar;
    });
    m.ao = Some(ao);
    m
}

fn wood_crate() -> Maps {
    let mut m = Maps::new();
    m.bump = 5.0;
    let mut ao = vec![0.0; (N * N) as usize];
    each(&mut m, |u, v, i, m| {
        let border = 0.13;
        let in_frame = u < border || u > 1.0 - border || v < border || v > 1.0 - border;
        let horizontal = (v < border || v > 1.0 - border) && u > 0.02 && u < 0.98;
        let (along, across) = if horizontal { (u, v) } else { (v, u) };
        let plank = (across * 5.0).floor();
        let seam_dist = if in_frame {
            let d = [u, 1.0 - u, v, 1.0 - v, (u - border).abs(), (u - 1.0 + border).abs(), (v - border).abs(), (v - 1.0 + border).abs()];
            d.iter().cloned().fold(1.0, f32::min)
        } else {
            let f = (across * 5.0).fract();
            f.min(1.0 - f) / 5.0
        };
        let seam = 1.0 - smooth(0.002, 0.008, seam_dist);
        let grain = fbm(along * 0.5 + plank * 0.37, across * 4.0, 8, 5, 21 + plank as u32);
        let streaks = (grain * 30.0).sin() * 0.5 + 0.5;
        let tone = hash(plank as i32, in_frame as i32, 4);
        let light = [0.74, 0.55, 0.33];
        let dark = [0.5, 0.33, 0.18];
        let mut c = mix(dark, light, 0.35 + 0.4 * streaks * grain + 0.25 * tone);
        if in_frame {
            c = scale(c, 0.85);
        }
        m.color[i] = scale(c, 1.0 - 0.55 * seam);
        m.height[i] = if in_frame { 1.0 } else { 0.55 } - 0.5 * seam + 0.04 * streaks;
        m.rough[i] = 0.7 + 0.15 * (1.0 - streaks) + 0.1 * seam;
        ao[i] = 1.0 - 0.5 * seam - if in_frame { 0.0 } else { 0.1 * (1.0 - smooth(0.0, 0.05, seam_dist)) };
    });
    m.ao = Some(ao);
    m
}

fn metal_plate() -> Maps {
    let mut m = Maps::new();
    m.bump = 3.0;
    let mut metal = vec![1.0; (N * N) as usize];
    each(&mut m, |u, v, i, m| {
        let cells = 8.0;
        let (cu, cv) = ((u * cells).floor(), (v * cells).floor());
        let (fu, fv) = ((u * cells).fract() - 0.5, (v * cells).fract() - 0.5);
        let flip = (cu + cv) as i32 % 2 == 0;
        let (a, b) = if flip { (fu + fv, fu - fv) } else { (fu - fv, fu + fv) };
        let bump = 1.0 - smooth(0.06, 0.1, (a.abs() * 0.25).max((b.abs() - 0.0) * 0.06).max(a.abs() * 0.2));
        let ridge = 1.0 - smooth(0.0, 0.32, (a * 0.18).abs().max((b * 0.55).abs()));
        let bump = bump.max(ridge);
        let scratches = fbm(u * 1.0, v * 6.0, 16, 4, 77);
        let rust_spots = smooth(0.62, 0.75, fbm(u, v, 4, 5, 31));
        let steel = [0.62, 0.63, 0.65];
        let c = scale(steel, 0.85 + 0.2 * scratches);
        m.color[i] = mix(c, [0.45, 0.3, 0.2], rust_spots * 0.6);
        m.height[i] = bump * 0.8 + 0.02 * scratches;
        m.rough[i] = 0.28 + 0.25 * scratches + 0.4 * rust_spots - 0.08 * bump;
        metal[i] = 1.0 - rust_spots * 0.7;
    });
    m.metal = Some(metal);
    m
}

fn floor_tiles() -> Maps {
    let mut m = Maps::new();
    m.bump = 5.0;
    let mut ao = vec![0.0; (N * N) as usize];
    each(&mut m, |u, v, i, m| {
        let n = 4.0;
        let (tu, tv) = ((u * n).floor(), (v * n).floor());
        let (fu, fv) = ((u * n).fract(), (v * n).fract());
        let edge = fu.min(1.0 - fu).min(fv.min(1.0 - fv));
        let grout = 1.0 - smooth(0.02, 0.035, edge);
        let id = hash(tu as i32, tv as i32, 12);
        let marble = fbm(u + id, v, 8, 5, 40 + (id * 10.0) as u32);
        let stone = scale(mix([0.72, 0.7, 0.66], [0.82, 0.8, 0.76], id), 0.9 + 0.15 * marble);
        m.color[i] = mix(stone, [0.36, 0.35, 0.33], grout);
        m.height[i] = (1.0 - grout) * (0.95 + 0.05 * marble);
        m.rough[i] = 0.32 + 0.2 * marble + 0.45 * grout;
        ao[i] = 1.0 - 0.4 * grout;
    });
    m.ao = Some(ao);
    m
}

fn grass() -> Maps {
    let mut m = Maps::new();
    m.bump = 2.5;
    each(&mut m, |u, v, i, m| {
        let big = fbm(u, v, 4, 4, 50);
        let blades = fbm(u, v, 64, 3, 51);
        let fine = noise(u * 256.0, v * 256.0, 256, 52);
        let c = mix([0.2, 0.36, 0.1], [0.42, 0.58, 0.2], big * 0.7 + blades * 0.3);
        let c = mix(c, [0.45, 0.42, 0.25], smooth(0.62, 0.8, big) * 0.5);
        m.color[i] = scale(c, 0.8 + 0.3 * fine);
        m.height[i] = blades * 0.7 + fine * 0.3;
        m.rough[i] = 0.9 + 0.08 * fine;
    });
    m
}

fn main() {
    write("bricks", &bricks());
    write("wood_crate", &wood_crate());
    write("metal_plate", &metal_plate());
    write("floor_tiles", &floor_tiles());
    write("grass", &grass());
}
