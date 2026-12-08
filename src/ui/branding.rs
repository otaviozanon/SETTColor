const BACKGROUND: [u8; 3] = [20, 20, 23]; // #141417, mesma base dos ícones SETT
const GOLD: [u8; 3] = [212, 175, 55]; // #D4AF37

pub fn icon_rgba(size: u32) -> Vec<u8> {
    const SUPERSAMPLE: u32 = 4;
    let mut rgba = vec![0u8; (size * size * 4) as usize];

    for y in 0..size {
        for x in 0..size {
            let mut samples = 0u32;
            let mut red = 0u32;
            let mut green = 0u32;
            let mut blue = 0u32;
            for sy in 0..SUPERSAMPLE {
                for sx in 0..SUPERSAMPLE {
                    let px = x as f32 + (sx as f32 + 0.5) / SUPERSAMPLE as f32;
                    let py = y as f32 + (sy as f32 + 0.5) / SUPERSAMPLE as f32;
                    if let Some(color) = sample(px, py, size as f32) {
                        samples += 1;
                        red += color[0] as u32;
                        green += color[1] as u32;
                        blue += color[2] as u32;
                    }
                }
            }
            if samples == 0 {
                continue;
            }
            let index = ((y * size + x) * 4) as usize;
            rgba[index] = (red / samples) as u8;
            rgba[index + 1] = (green / samples) as u8;
            rgba[index + 2] = (blue / samples) as u8;
            rgba[index + 3] = ((samples * 255) / (SUPERSAMPLE * SUPERSAMPLE)) as u8;
        }
    }

    rgba
}

fn sample(x: f32, y: f32, size: f32) -> Option<[u8; 3]> {
    if !inside_rounded_square(x, y, size) {
        return None;
    }
    if inside_droplet(x, y, size) {
        Some(GOLD)
    } else {
        Some(BACKGROUND)
    }
}

fn inside_rounded_square(x: f32, y: f32, size: f32) -> bool {
    let radius = size * 0.22;
    let left = x;
    let right = size - x;
    let top = y;
    let bottom = size - y;
    if left < 0.0 || top < 0.0 || right < 0.0 || bottom < 0.0 {
        return false;
    }
    let near_x = left.min(right);
    let near_y = top.min(bottom);
    if near_x < radius && near_y < radius {
        let dx = radius - near_x;
        let dy = radius - near_y;
        dx * dx + dy * dy <= radius * radius
    } else {
        true
    }
}

fn inside_droplet(x: f32, y: f32, size: f32) -> bool {
    let center_x = size * 0.5;
    let center_y = size * 0.60;
    let radius = size * 0.21;
    let dx = x - center_x;
    let dy = y - center_y;
    if dx * dx + dy * dy <= radius * radius {
        return true;
    }

    let tip = (size * 0.5, size * 0.16);
    let left = (size * 0.31, size * 0.63);
    let right = (size * 0.69, size * 0.63);
    point_in_triangle((x, y), tip, left, right)
}

fn point_in_triangle(point: (f32, f32), a: (f32, f32), b: (f32, f32), c: (f32, f32)) -> bool {
    let sign = |p1: (f32, f32), p2: (f32, f32), p3: (f32, f32)| {
        (p1.0 - p3.0) * (p2.1 - p3.1) - (p2.0 - p3.0) * (p1.1 - p3.1)
    };
    let d1 = sign(point, a, b);
    let d2 = sign(point, b, c);
    let d3 = sign(point, c, a);
    let has_neg = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
    let has_pos = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
    !(has_neg && has_pos)
}
