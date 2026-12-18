use crate::geometry::{Dimension, Point};
use crate::level::{Block, BlockType};
use crate::rng::Rng;
use super::jump_generator::{JumpContext, JumpGenerator, JumpRules};

// Movement values (gravity, jump speed, player size...) come from ctx.jump_rules.

// Layout
const WALL_THICKNESS: i32 = 32;
const WALL_CLEARANCE: i32 = 16;    // space between a block and the wall
const GRID: i32 = 8;
const MIN_SIZE: i32 = 64;
const MAX_SIZE: i32 = 128;
const MIN_GAP: i32 = 64;
const MAX_RISE: i32 = 32;          // per jump; well under the 45u jump height
const GAP_SAFETY: f64 = 0.8;       // only use 80% of the theoretical max gap
const MIN_FIT_GAP: i32 = 32;       // smallest a gap may shrink to when fitting blocks between anchors
const MIN_LEG: i32 = MAX_SIZE + MIN_FIT_GAP;   // shortest distance between two anchors that always fits

pub struct BasicGenerator;

impl JumpGenerator for BasicGenerator {
    fn generate_jumps(&mut self, ctx: &mut JumpContext) {
        let seg = ctx.segment;
        let rules = ctx.jump_rules;

        // The path runs along a rectangle inset from the walls, so blocks hug the walls.
        let inset = WALL_THICKNESS + WALL_CLEARANCE + MAX_SIZE / 2;
        let ring = Ring {
            x0: seg.origin.x + inset,
            y0: seg.origin.y + inset,
            x1: seg.origin.x + seg.size.w - inset,
            y1: seg.origin.y + seg.size.h - inset,
        };
        let perimeter = ring.perimeter();

        // Heights: the blocks climb from the floor to player_end's height.
        // A block you jump from needs room under the sky for your head at the top of the jump.
        // The end block only needs room to stand, so it can go higher than the rest.
        let floor_top = seg.origin.z + WALL_THICKNESS;
        let sky_bottom = seg.origin.z + seg.size.d - WALL_THICKNESS;
        let jump_height = rules.jump_height().round() as i32;
        let jump_ceiling = snap(sky_bottom - rules.player_height - jump_height - GRID);
        let end_top = snap(seg.player_end.z).clamp(floor_top + GRID, snap(sky_bottom - rules.player_height - GRID));

        // How far to travel around the ring: from player_start to player_end, going forwards.
        // `length` is where the centre of the last block goes, as a distance along the ring.
        // If the end is at (or near) the start, on either side of it, do a full lap,
        // stopping short of the first block.
        let s_start = ring.param_of(seg.player_start.x, seg.player_start.y);
        let s_end = ring.param_of(seg.player_end.x, seg.player_end.y);
        let mut length = (s_end - s_start).rem_euclid(perimeter);
        if length < perimeter / 4 || length > perimeter - MAX_SIZE * 2 {
            length = perimeter - MAX_SIZE * 2;
        }

        // The path is built in legs. Each leg ends with a block centred exactly on an anchor:
        // every corner the path turns, then the end. With a block on every corner, two blocks
        // in a row always sit on the same straight edge, so the gap measured along the ring is
        // the real gap. Otherwise blocks either side of a corner end up closer than planned.
        //
        // Heights are only decided once every block is laid out, so they can be shared evenly
        // over however many blocks there turn out to be. That means each gap has to be makeable
        // whatever the rise, so gaps are capped at what the biggest rise allows.
        let gap_limit = (max_gap(rules, MAX_RISE) as f64 * GAP_SAFETY) as i32;
        let mut layout: Vec<(i32, i32)> = vec![];   // (distance along the ring of the centre, size) per block
        let mut leg_start = 0;     // distance along the ring where the current leg starts
        let mut prev_half = 0;     // half-size of the block the leg starts on; the player starts on the floor

        for anchor in anchors(&ring, s_start, length) {
            let leg_length = anchor.s - leg_start;

            // 1. Plan blocks until one reaches or passes the anchor.
            let mut steps: Vec<Step> = vec![];
            let mut s = 0;
            let mut half_before = prev_half;
            while s < leg_length {
                let size = ctx.rng.range(MIN_SIZE / 16, MAX_SIZE / 16) * 16;   // multiple of 16, so size/2 stays on the grid
                let gap = snap(ctx.rng.range(MIN_GAP, gap_limit));
                steps.push(Step { size, gap, limit: gap_limit });

                s += half_before + gap + size / 2;
                half_before = size / 2;
            }

            // 2. Give the anchor block its size, then spread the difference over the gaps
            //    so its centre lands exactly on the anchor.
            let fixed_last = anchor.size.is_some();
            set_last_size(&mut steps, anchor.size);
            if fit(&mut steps, prev_half, leg_length, fixed_last) != 0 && steps.len() > 1 {
                // Overshot by more than the gaps and sizes can absorb: drop the last block, stretch to the anchor instead.
                steps.pop();
                set_last_size(&mut steps, anchor.size);
                fit(&mut steps, prev_half, leg_length, fixed_last);
            }

            // 3. Record where this leg's blocks go. The next leg starts from its last block.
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

        // Now that the number of blocks is known, share the climb out and place them.
        let tops = heights(&mut *ctx.rng, layout.len(), floor_top, jump_ceiling, end_top);
        for (&(s, size), top) in layout.iter().zip(tops) {
            let half = size / 2;
            let (cx, cy) = ring.point_at(s_start + s);
            ctx.level.jump_blocks.push(Block {
                block_type: BlockType::Jump,
                origin: Point { x: snap(cx - half), y: snap(cy - half), z: floor_top },
                size: Dimension { w: size, h: size, d: top - floor_top },   // a pillar from the floor
            });
        }
    }
}

/// One planned block: its size and the gap before it.
struct Step {
    size: i32,
    gap: i32,      // edge-to-edge gap from the previous block (or from the start point)
    limit: i32,    // widest gap that's still makeable
}

/// A distance along the ring (from the start) that must have a block centred on it.
struct Anchor {
    s: i32,
    size: Option<i32>,   // force this size on the block there; None keeps the planned size
}

/// The corners the path turns, then the end.
///
/// A corner too close to the previous anchor to fit a block between is skipped. When the end
/// is just past a corner, the corner and end blocks are arranged so they still fit and the end
/// block still covers the end.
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
        let past = length - c;           // how far the end is past this corner
        if past < MAX_SIZE / 2 {
            // The end block can sit on the corner itself and still cover the end.
            end = c;
            break;
        }
        if past < MIN_LEG {
            // Not enough room for a full leg after the corner: use the smallest corner block,
            // and move the end block just far enough along to keep a gap. It still covers the end.
            anchors.push(Anchor { s: c, size: Some(MIN_SIZE) });
            end = length.max(c + MIN_SIZE / 2 + MIN_FIT_GAP + MAX_SIZE / 2);
            break;
        }
        anchors.push(Anchor { s: c, size: None });
        prev = c;
    }
    anchors.push(Anchor { s: end, size: Some(MAX_SIZE) });   // the end platform is always the largest size
    anchors
}

/// Top heights for `n` blocks, climbing from the floor; every rise is between GRID and MAX_RISE.
/// All blocks but the last stay at or under the jump ceiling. The last one is the end block,
/// which nobody jumps from, so it goes as close to `end_top` as one more jump allows.
fn heights(rng: &mut dyn Rng, n: usize, floor_top: i32, jump_ceiling: i32, end_top: i32) -> Vec<i32> {
    if n == 0 {
        return vec![];
    }

    // Where the block before the end should be: one jump below end_top, but no higher than the
    // ceiling, and within what the blocks before it can climb.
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

/// `count` rises that add up to `total`, each a multiple of GRID between GRID and MAX_RISE,
/// with some noise so the climb isn't perfectly even.
fn spread(rng: &mut dyn Rng, count: usize, total: i32) -> Vec<i32> {
    if count == 0 {
        return vec![];
    }
    let average = total / count as i32;
    let mut rises: Vec<i32> = (0..count)
        .map(|_| snap(average + rng.range(-GRID, GRID) + GRID / 2).clamp(GRID, MAX_RISE))
        .collect();

    // The noise and rounding leave the sum a bit off: nudge random rises by GRID until it adds up.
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

/// Distance along the ring from the leg's first centre to the centre of its last block.
fn end_of(steps: &[Step], first_half: i32) -> i32 {
    let mut s = 0;
    let mut half_before = first_half;
    for step in steps {
        s += half_before + step.gap + step.size / 2;
        half_before = step.size / 2;
    }
    s
}

/// Make the last block's centre land at `target`: adjust the gaps first, and if they run out
/// of room, resize blocks 16 units at a time and adjust the gaps again. The last block keeps
/// its size when `fixed_last` is set. Returns how far off it still is (0 when it fits exactly).
fn fit(steps: &mut [Step], first_half: i32, target: i32, fixed_last: bool) -> i32 {
    let mut remaining = fit_gaps(steps, first_half, target);
    while remaining != 0 {
        // Shrink the biggest block when overshooting, grow the smallest when falling short.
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

/// Widen or narrow the gaps so the last block's centre lands at `target`.
/// Each gap stays between MIN_FIT_GAP and its own makeable limit.
/// Returns how far off it still is (0 when it fits exactly).
fn fit_gaps(steps: &mut [Step], first_half: i32, target: i32) -> i32 {
    let mut remaining = target - end_of(steps, first_half);
    loop {
        // Gaps that can still move in the direction we need.
        let adjustable: Vec<usize> = (0..steps.len())
            .filter(|&i| if remaining > 0 { steps[i].gap < steps[i].limit } else { steps[i].gap > MIN_FIT_GAP })
            .collect();
        if remaining == 0 || adjustable.is_empty() {
            return remaining;
        }

        // Share the difference evenly; the first few gaps take the remainder, one unit each.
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

/// Widest edge-to-edge gap you can clear when landing `rise` units higher than takeoff.
/// Assumes knife speed (max_speed) the whole way, with no speed gained from strafing.
fn max_gap(rules: &JumpRules, rise: i32) -> i32 {
    let disc = rules.jump_speed * rules.jump_speed - 2.0 * rules.gravity * rise as f64;
    if disc < 0.0 {
        return 0;
    }
    let air_time = (rules.jump_speed + disc.sqrt()) / rules.gravity;   // later root: landing on the way down
    (rules.max_speed * air_time) as i32 + rules.player_width           // hull can hang half off takeoff and land half on
}

fn snap(v: i32) -> i32 {
    v.div_euclid(GRID) * GRID
}

/// A rectangle the path walks around, counter-clockwise starting at (x0, y0).
/// Positions on it are given as a distance `s` along the edge.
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

    /// The (x, y) at distance `s` along the ring.
    fn point_at(&self, s: i32) -> (i32, i32) {
        let (w, l) = (self.width(), self.length());
        let s = s.rem_euclid(self.perimeter());
        if s < w {
            (self.x0 + s, self.y0)                     // bottom edge, going +x
        } else if s < w + l {
            (self.x1, self.y0 + (s - w))               // right edge, going +y
        } else if s < 2 * w + l {
            (self.x1 - (s - w - l), self.y1)           // top edge, going -x
        } else {
            (self.x0, self.y1 - (s - 2 * w - l))       // left edge, going -y
        }
    }

    /// The distance along the ring of the edge point closest to (x, y).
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
