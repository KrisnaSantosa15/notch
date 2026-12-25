//! What makes the notch feel like a liquid: a bottom edge that bows with speed, a bubble that
//! pinches off the pill like a drop, and sparks that spill out when something is finished.

use crate::ui::*;
use tiny_skia as sk;

/// Distance the bubble travels from inside the pill to its resting place.
pub const BUBBLE: f32 = 32.0;
pub const BUBBLE_TRAVEL: f32 = BUBBLE + 17.0;

/// How far the bottom edge bows, from the vertical speed (dp per second).
pub fn sag(speed: f32) -> f32 {
    (speed * 0.007).clamp(-5.0, 8.0)
}

/// The neck between pill and bubble. It thins as they part and snaps before the bubble settles.
pub fn neck(pill_right: f32, bubble_left: f32, h: f32) -> Option<sk::Path> {
    const SNAP: f32 = 13.0;
    let gap = bubble_left - pill_right;
    if !(0.0..SNAP).contains(&gap) {
        return None;
    }
    let (cy, root) = (h / 2.0, h * 0.40);
    let waist = root * (1.0 - gap / SNAP).powf(0.8);
    let (a, b) = (pill_right - 3.0, bubble_left + 5.0);
    let mid = (a + b) / 2.0;
    // a quadratic passes halfway between its control point and its ends
    let pull = 2.0 * waist - root;
    let mut pb = sk::PathBuilder::new();
    pb.move_to(a, cy - root);
    pb.quad_to(mid, cy - pull, b, cy - root);
    pb.line_to(b, cy + root);
    pb.quad_to(mid, cy + pull, a, cy + root);
    pb.close();
    pb.finish()
}

pub struct Spark {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    angle: f32,
    spin: f32,
    size: f32,
    age: f32,
    life: f32,
    rgb: [u8; 3],
}

/// `n` sparks falling out from under the pill between `x0` and `x1`.
pub fn burst(n: usize, x0: f32, x1: f32, h: f32, accent: [u8; 3], seed: u64) -> Vec<Spark> {
    let colors = [accent, WHITE, [255, 214, 92], GREEN, accent];
    let mut state = seed | 1;
    let mut rnd = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 40) as f32 / (1u64 << 24) as f32
    };
    (0..n)
        .map(|i| {
            let along = rnd();
            Spark {
                x: x0 + 14.0 + (x1 - x0 - 28.0) * along,
                y: h - 5.0,
                vx: (along - 0.5) * 300.0 + (rnd() - 0.5) * 120.0,
                vy: 70.0 + rnd() * 270.0,
                angle: rnd() * 360.0,
                spin: (rnd() - 0.5) * 900.0,
                size: 3.0 + rnd() * 3.6,
                age: 0.0,
                life: 0.9 + rnd() * 0.9,
                rgb: colors[i % colors.len()],
            }
        })
        .collect()
}

pub fn step(sparks: &mut Vec<Spark>, dt: f32) {
    for s in sparks.iter_mut() {
        s.age += dt;
        s.vy += 230.0 * dt;
        let drag = (-1.9 * dt).exp();
        s.vx *= drag;
        s.vy *= drag;
        s.x += s.vx * dt;
        s.y += s.vy * dt;
        s.angle += s.spin * dt;
    }
    sparks.retain(|s| s.age < s.life);
}

pub fn draw(sparks: &[Spark], pm: &mut sk::Pixmap, ts: sk::Transform) {
    for s in sparks {
        let left = 1.0 - s.age / s.life;
        // a flake turning in the air shows its edge, then its face
        let turn = (s.angle * 0.9).to_radians().cos().abs().max(0.18);
        let Some(p) = rrect(s.x - s.size / 2.0, s.y - s.size * turn / 2.0, s.size, s.size * turn, 1.0) else { continue };
        let spin = ts.pre_concat(sk::Transform::from_rotate_at(s.angle, s.x, s.y));
        pm.fill_path(&p, &solid(s.rgb, (left * 2.2).min(1.0)), sk::FillRule::Winding, spin, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neck_thins_then_snaps() {
        let width_at = |gap: f32| neck(100.0, 100.0 + gap, 32.0).map(|p| p.bounds().height());
        assert!(width_at(1.0).is_some());
        assert!(width_at(13.5).is_none(), "neck must be gone before the bubble rests");
        assert!(neck(100.0, 90.0, 32.0).is_none(), "no neck while the bubble is inside the pill");
    }

    #[test]
    fn sparks_always_burn_out() {
        let mut sparks = burst(80, 0.0, 200.0, 32.0, ORANGE, 42);
        for _ in 0..(2.0 * 180.0) as usize {
            step(&mut sparks, 1.0 / 180.0);
        }
        assert!(sparks.is_empty(), "leftover sparks would keep the frame clock running");
    }
}
