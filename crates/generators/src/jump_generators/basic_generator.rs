use kz_map_il::geometry::{Dimension, Point};
use kz_map_il::map_il::{Block, BlockType};
use crate::settings::{GameType, Length};
use crate::segment::{IntraSegmentPoint, Segment, SegmentDimension};
use crate::rng::Rng;
use super::jump_generator::{JumpContext, JumpGenerator, JumpRules};

const WALL_THICKNESS: i32 = 32;
const WALL_CLEARANCE: i32 = 16;
const GRID: i32 = 8;
const MIN_SIZE: i32 = 64;
const MAX_SIZE: i32 = 128;
const MIN_GAP: i32 = 64;
const MAX_RISE: i32 = 32;
const GAP_SAFETY: f64 = 0.8;
const MIN_FIT_GAP: i32 = 32;
const MIN_LEG: i32 = MAX_SIZE + MIN_FIT_GAP;

pub struct BasicGenerator;

impl JumpGenerator for BasicGenerator {
    fn room(&self, _game_type: GameType, _length: Length) -> SegmentDimension {
        SegmentDimension { w: 1, h: 4, d: 1 }
    }

    fn generate_jumps(&self, ctx: &mut JumpContext, segment: Segment) -> Result<IntraSegmentPoint, String> {
        let rules = ctx.jump_rules;

        let inset = WALL_THICKNESS + WALL_CLEARANCE + MAX_SIZE / 2;
        let ring = Ring {
            x0: segment.origin.x + inset,
            y0: segment.origin.y + inset,
            x1: segment.origin.x + segment.size.w - inset,
            y1: segment.origin.y + segment.size.h - inset,
        };
        let perimeter = ring.perimeter();

        let floor_top = segment.origin.z + WALL_THICKNESS;
        let sky_bottom = segment.origin.z + segment.size.d - WALL_THICKNESS;
        let jump_height = rules.jump_height().round() as i32;
        let jump_ceiling = snap(sky_bottom - rules.player_height - jump_height - GRID);
        let end_top = snap(segment.player_end.z).clamp(floor_top + GRID, snap(sky_bottom - rules.player_height - GRID));

        let s_start = ring.param_of(segment.player_start.x, segment.player_start.y);
        let s_end = ring.param_of(segment.player_end.x, segment.player_end.y);
        let mut length = (s_end - s_start).rem_euclid(perimeter);
        if length < perimeter / 4 || length > perimeter - MAX_SIZE * 2 {
            length = perimeter - MAX_SIZE * 2;
        }

        let gap_limit = (max_gap(rules, MAX_RISE) as f64 * GAP_SAFETY) as i32;
        let mut layout: Vec<(i32, i32)> = vec![];
        let mut leg_start = 0;
        let mut prev_half = 0;

        for anchor in anchors(&ring, s_start, length) {
            let leg_length = anchor.s - leg_start;

            let mut steps: Vec<Step> = vec![];
            let mut s = 0;
            let mut half_before = prev_half;
            while s < leg_length {
                let size = ctx.rng.range(MIN_SIZE / 16, MAX_SIZE / 16) * 16;
                let gap = snap(ctx.rng.range(MIN_GAP, gap_limit));
                steps.push(Step { size, gap, limit: gap_limit });

                s += half_before + gap + size / 2;
                half_before = size / 2;
            }

            let fixed_last = anchor.size.is_some();
            set_last_size(&mut steps, anchor.size);
            if fit(&mut steps, prev_half, leg_length, fixed_last) != 0 && steps.len() > 1 {
                steps.pop();
                set_last_size(&mut steps, anchor.size);
                fit(&mut steps, prev_half, leg_length, fixed_last);
            }

            let mut s = leg_start;
            let mut half_before = prev_half;
            for step in &steps {
                s += half_before + step.gap + step.size / 2;
                half_before = step.size / 2;
                layout.push((s, step.size));
            }
            leg_start = s;
            prev_half = half_before;
        }

        let tops = heights(&mut *ctx.rng, layout.len(), floor_top, jump_ceiling, end_top);
        for (&(s, size), top) in layout.iter().zip(tops) {
            let half = size / 2;
            let (cx, cy) = ring.point_at(s_start + s);
            ctx.map_il.jump_blocks.push(Block {
                block_type: BlockType::Jump,
                origin: Point { x: snap(cx - half), y: snap(cy - half), z: floor_top },
                size: Dimension { w: size, h: size, d: top - floor_top },
                group_id: ctx.segment_index.to_string(),
            });
        }
        // On the last block
        Ok(segment.get_end_intra_segment_point() - IntraSegmentPoint { x: 80, y: 80, z: 80 })
    }
}

struct Step {
    size: i32,
    gap: i32,
    limit: i32,
}

struct Anchor {
    s: i32,
    size: Option<i32>,
}

fn anchors(ring: &Ring, s_start: i32, length: i32) -> Vec<Anchor> {
    let (w, l, p) = (ring.width(), ring.length(), ring.perimeter());
    let mut corners: Vec<i32> = [0, w, w + l, 2 * w + l]
        .iter()
        .map(|corner| (corner - s_start).rem_euclid(p))
        .filter(|&c| c > 0 && c < length)
        .collect();
    corners.sort();

    let mut anchors = vec![];
    let mut prev = 0;
    let mut end = length;
    for c in corners {
        if c - prev < MIN_LEG {
            continue;
        }
        let past = length - c;
        if past < MAX_SIZE / 2 {
            end = c;
            break;
        }
        if past < MIN_LEG {
            anchors.push(Anchor { s: c, size: Some(MIN_SIZE) });
            end = length.max(c + MIN_SIZE / 2 + MIN_FIT_GAP + MAX_SIZE / 2);
            break;
        }
        anchors.push(Anchor { s: c, size: None });
        prev = c;
    }
    anchors.push(Anchor { s: end, size: Some(MAX_SIZE) });
    anchors
}

fn heights(rng: &mut dyn Rng, n: usize, floor_top: i32, jump_ceiling: i32, end_top: i32) -> Vec<i32> {
    if n == 0 {
        return vec![];
    }

    let before_end = n as i32 - 1;
    let target = (end_top - GRID)
        .min(jump_ceiling)
        .min(floor_top + before_end * MAX_RISE)
        .max(floor_top + before_end * GRID);

    let mut tops = Vec::with_capacity(n);
    let mut top = floor_top;
    for rise in spread(rng, n - 1, target - floor_top) {
        top += rise;
        tops.push(top);
    }
    tops.push(end_top.clamp(top + GRID, top + MAX_RISE));
    tops
}

fn spread(rng: &mut dyn Rng, count: usize, total: i32) -> Vec<i32> {
    if count == 0 {
        return vec![];
    }
    let average = total / count as i32;
    let mut rises: Vec<i32> = (0..count)
        .map(|_| snap(average + rng.range(-GRID, GRID) + GRID / 2).clamp(GRID, MAX_RISE))
        .collect();

    let mut diff = total - rises.iter().sum::<i32>();
    while diff.abs() >= GRID {
        let step = GRID * diff.signum();
        let first = rng.range(0, count as i32 - 1) as usize;
        let Some(i) = (0..count)
            .map(|k| (first + k) % count)
            .find(|&i| (GRID..=MAX_RISE).contains(&(rises[i] + step)))
        else {
            break;
        };
        rises[i] += step;
        diff -= step;
    }
    rises
}

fn set_last_size(steps: &mut [Step], size: Option<i32>) {
    if let (Some(last), Some(size)) = (steps.last_mut(), size) {
        last.size = size;
    }
}

fn end_of(steps: &[Step], first_half: i32) -> i32 {
    let mut s = 0;
    let mut half_before = first_half;
    for step in steps {
        s += half_before + step.gap + step.size / 2;
        half_before = step.size / 2;
    }
    s
}

fn fit(steps: &mut [Step], first_half: i32, target: i32, fixed_last: bool) -> i32 {
    let mut remaining = fit_gaps(steps, first_half, target);
    while remaining != 0 {
        let last = steps.len() - 1;
        let candidates = (0..steps.len())
            .filter(|&i| !(fixed_last && i == last))
            .filter(|&i| if remaining < 0 { steps[i].size > MIN_SIZE } else { steps[i].size < MAX_SIZE });
        let pick = if remaining < 0 {
            candidates.max_by_key(|&i| steps[i].size)
        } else {
            candidates.min_by_key(|&i| steps[i].size)
        };
        let Some(i) = pick else { break };

        steps[i].size += 16 * remaining.signum();
        remaining = fit_gaps(steps, first_half, target);
    }
    remaining
}

fn fit_gaps(steps: &mut [Step], first_half: i32, target: i32) -> i32 {
    let mut remaining = target - end_of(steps, first_half);
    loop {
        let adjustable: Vec<usize> = (0..steps.len())
            .filter(|&i| if remaining > 0 { steps[i].gap < steps[i].limit } else { steps[i].gap > MIN_FIT_GAP })
            .collect();
        if remaining == 0 || adjustable.is_empty() {
            return remaining;
        }

        let n = adjustable.len() as i32;
        let share = remaining / n;
        let extra = remaining % n;
        for (k, &i) in adjustable.iter().enumerate() {
            let want = share + if (k as i32) < extra.abs() { extra.signum() } else { 0 };
            let new_gap = (steps[i].gap + want).clamp(MIN_FIT_GAP, steps[i].limit);
            remaining -= new_gap - steps[i].gap;
            steps[i].gap = new_gap;
        }
    }
}

fn max_gap(rules: &JumpRules, rise: i32) -> i32 {
    let disc = rules.jump_speed * rules.jump_speed - 2.0 * rules.gravity * rise as f64;
    if disc < 0.0 {
        return 0;
    }
    let air_time = (rules.jump_speed + disc.sqrt()) / rules.gravity;
    (rules.max_speed * air_time) as i32 + rules.player_width
}

fn snap(v: i32) -> i32 {
    v.div_euclid(GRID) * GRID
}

struct Ring {
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
}

impl Ring {
    fn width(&self) -> i32 { self.x1 - self.x0 }
    fn length(&self) -> i32 { self.y1 - self.y0 }
    fn perimeter(&self) -> i32 { 2 * (self.width() + self.length()) }

    fn point_at(&self, s: i32) -> (i32, i32) {
        let (w, l) = (self.width(), self.length());
        let s = s.rem_euclid(self.perimeter());
        if s < w {
            (self.x0 + s, self.y0)
        } else if s < w + l {
            (self.x1, self.y0 + (s - w))
        } else if s < 2 * w + l {
            (self.x1 - (s - w - l), self.y1)
        } else {
            (self.x0, self.y1 - (s - 2 * w - l))
        }
    }

    fn param_of(&self, x: i32, y: i32) -> i32 {
        let (w, l) = (self.width(), self.length());
        let x = x.clamp(self.x0, self.x1);
        let y = y.clamp(self.y0, self.y1);

        let to_bottom = y - self.y0;
        let to_right = self.x1 - x;
        let to_top = self.y1 - y;
        let to_left = x - self.x0;
        let nearest = to_bottom.min(to_right).min(to_top).min(to_left);

        if nearest == to_bottom {
            x - self.x0
        } else if nearest == to_right {
            w + (y - self.y0)
        } else if nearest == to_top {
            w + l + (self.x1 - x)
        } else {
            2 * w + l + (self.y1 - y)
        }
    }
}
