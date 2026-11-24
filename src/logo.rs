/// Ferrite's mark as RGBA pixels: an orange rounded diamond. Shared with the build script.
pub fn logo_rgba(size: u32) -> Vec<u8> {
    const SAMPLES: u32 = 4;
    let middle = size as f32 / 2.0;
    let half = size as f32 * 0.335;
    let radius = half * 0.28;
    let inside = |x: f32, y: f32| {
        let (u, v) = (((x + y) / std::f32::consts::SQRT_2).abs(), ((y - x) / std::f32::consts::SQRT_2).abs());
        let (du, dv) = ((u - (half - radius)).max(0.0), (v - (half - radius)).max(0.0));
        u <= half && v <= half && du * du + dv * dv <= radius * radius
    };
    let mut pixels = Vec::with_capacity((size * size * 4) as usize);
    for py in 0..size {
        for px in 0..size {
            let mut hits = 0;
            for sy in 0..SAMPLES {
                for sx in 0..SAMPLES {
                    let x = px as f32 + (sx as f32 + 0.5) / SAMPLES as f32 - middle;
                    let y = py as f32 + (sy as f32 + 0.5) / SAMPLES as f32 - middle;
                    hits += u32::from(inside(x, y));
                }
            }
            let shade = py as f32 / size.max(2) as f32;
            let mix = |top: f32, bottom: f32| (top + (bottom - top) * shade) as u8;
            pixels.extend([mix(250.0, 196.0), mix(150.0, 76.0), mix(96.0, 28.0), (hits * 255 / (SAMPLES * SAMPLES)) as u8]);
        }
    }
    pixels
}
