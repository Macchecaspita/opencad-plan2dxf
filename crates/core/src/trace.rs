// SPDX-License-Identifier: GPL-3.0-only
//! From ink to lines at any angle: the ink is thinned to its middle line
//! (one pixel wide), the middle lines are followed from end to end and
//! straightened into as few pieces as they allow.

/// A distance in thirds of a pixel (3 across, 4 diagonally) from each ink
/// pixel to the nearest paper. With `border_is_paper`, outside the picture
/// counts as paper.
pub fn chamfer(mask: &[u8], w: usize, h: usize, border_is_paper: bool) -> Vec<u16> {
    const FAR: u16 = u16::MAX / 2;
    let edge = if border_is_paper { 0 } else { FAR };
    let mut d: Vec<u16> = mask.iter().map(|&v| if v != 0 { FAR } else { 0 }).collect();
    let get = |d: &Vec<u16>, x: i64, y: i64| -> u16 {
        if x < 0 || y < 0 || x >= w as i64 || y >= h as i64 {
            edge
        } else {
            d[y as usize * w + x as usize]
        }
    };
    for y in 0..h as i64 {
        for x in 0..w as i64 {
            let i = y as usize * w + x as usize;
            if d[i] == 0 {
                continue;
            }
            let m = (get(&d, x - 1, y) + 3).min(get(&d, x, y - 1) + 3).min(get(&d, x - 1, y - 1) + 4).min(get(&d, x + 1, y - 1) + 4);
            d[i] = d[i].min(m);
        }
    }
    for y in (0..h as i64).rev() {
        for x in (0..w as i64).rev() {
            let i = y as usize * w + x as usize;
            if d[i] == 0 {
                continue;
            }
            let m = (get(&d, x + 1, y) + 3).min(get(&d, x, y + 1) + 3).min(get(&d, x + 1, y + 1) + 4).min(get(&d, x - 1, y + 1) + 4);
            d[i] = d[i].min(m);
        }
    }
    d
}

/// Thins the ink (1) to lines one pixel wide, keeping how they connect
/// (Zhang and Suen). The outermost rows and columns are cleared.
pub fn thin(m: &mut [u8], w: usize, h: usize) {
    if w < 3 || h < 3 {
        m.iter_mut().for_each(|v| *v = 0);
        return;
    }
    for x in 0..w {
        m[x] = 0;
        m[(h - 1) * w + x] = 0;
    }
    for y in 0..h {
        m[y * w] = 0;
        m[y * w + w - 1] = 0;
    }
    let mut pts: Vec<usize> = (0..m.len()).filter(|&i| m[i] != 0).collect();
    let mut del = Vec::new();
    loop {
        let mut changed = false;
        for step in 0..2 {
            del.clear();
            for &i in &pts {
                if m[i] == 0 {
                    continue;
                }
                let n = [m[i - w], m[i - w + 1], m[i + 1], m[i + w + 1], m[i + w], m[i + w - 1], m[i - 1], m[i - w - 1]];
                let b: u8 = n.iter().sum();
                if !(2..=6).contains(&b) {
                    continue;
                }
                let a = (0..8).filter(|&k| n[k] == 0 && n[(k + 1) % 8] == 1).count();
                if a != 1 {
                    continue;
                }
                let (p2, p4, p6, p8) = (n[0], n[2], n[4], n[6]);
                let keep = if step == 0 { p2 * p4 * p6 != 0 || p4 * p6 * p8 != 0 } else { p2 * p4 * p8 != 0 || p2 * p6 * p8 != 0 };
                if !keep {
                    del.push(i);
                }
            }
            for &i in &del {
                m[i] = 0;
            }
            changed |= !del.is_empty();
        }
        pts.retain(|&i| m[i] != 0);
        if !changed {
            break;
        }
    }
    // Thinning leaves steps two pixels thick on slanting lines: a pixel
    // whose neighbours touch one another without it is one too many.
    for &i in &pts {
        // Clockwise from above: N, NE, E, SE, S, SW, W, NW.
        let n = [m[i - w], m[i - w + 1], m[i + 1], m[i + w + 1], m[i + w], m[i + w - 1], m[i - 1], m[i - w - 1]];
        let on: Vec<usize> = (0..8).filter(|&k| n[k] != 0).collect();
        if on.len() < 2 {
            continue;
        }
        // Neighbours touching: next to each other round the ring, or two
        // sides (N and E…) across a corner.
        let touch = |a: usize, b: usize| {
            let d = (a as i64 - b as i64).rem_euclid(8).min((b as i64 - a as i64).rem_euclid(8));
            d == 1 || d == 2 && a % 2 == 0 && b % 2 == 0
        };
        let mut group = vec![on[0]];
        let mut grew = true;
        while grew {
            grew = false;
            for &k in &on {
                if !group.contains(&k) && group.iter().any(|&g| touch(g, k)) {
                    group.push(k);
                    grew = true;
                }
            }
        }
        if group.len() == on.len() {
            m[i] = 0;
        }
    }
}

/// A middle line followed from one end to the other, in pixels.
#[derive(Debug, Clone)]
pub struct Path {
    pub pts: Vec<[f64; 2]>,
    /// The pixels it runs through (for the width and what they belong to).
    pub px: Vec<usize>,
    /// Ends that are loose (not on a crossing), at the start and at the end.
    pub free: [bool; 2],
    pub closed: bool,
}

const NB: [(i64, i64); 8] = [(1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0), (-1, -1), (0, -1), (1, -1)];

/// Follows the thinned lines: from crossing to crossing, or end to end.
pub fn trace(sk: &[u8], w: usize, h: usize) -> Vec<Path> {
    let nbrs = |i: usize| -> [Option<usize>; 8] {
        let (x, y) = ((i % w) as i64, (i / w) as i64);
        let mut out = [None; 8];
        for (k, (dx, dy)) in NB.iter().enumerate() {
            let (nx, ny) = (x + dx, y + dy);
            if nx >= 0 && ny >= 0 && nx < w as i64 && ny < h as i64 {
                let j = ny as usize * w + nx as usize;
                if sk[j] != 0 {
                    out[k] = Some(j);
                }
            }
        }
        out
    };
    let deg = |i: usize| nbrs(i).iter().flatten().count();
    // Crossings and ends: pixels that do not have exactly two neighbours,
    // grouped when they touch.
    let mut node = vec![u32::MAX; w * h];
    let mut clusters: Vec<(f64, f64, usize, bool)> = Vec::new(); // sum x, sum y, count, loose end
    for i in 0..w * h {
        if sk[i] == 0 || node[i] != u32::MAX || deg(i) == 2 {
            continue;
        }
        let id = clusters.len() as u32;
        let mut stack = vec![i];
        node[i] = id;
        let (mut sx, mut sy, mut n, mut d1) = (0.0, 0.0, 0usize, 0usize);
        while let Some(p) = stack.pop() {
            sx += (p % w) as f64 + 0.5;
            sy += (p / w) as f64 + 0.5;
            n += 1;
            d1 = deg(p);
            for q in nbrs(p).into_iter().flatten() {
                if node[q] == u32::MAX && deg(q) != 2 {
                    node[q] = id;
                    stack.push(q);
                }
            }
        }
        clusters.push((sx, sy, n, n == 1 && d1 <= 1));
    }
    let centre = |id: u32| {
        let c = clusters[id as usize];
        [c.0 / c.2 as f64, c.1 / c.2 as f64]
    };
    let at = |i: usize| [(i % w) as f64 + 0.5, (i / w) as f64 + 0.5];
    let mut seen = vec![false; w * h];
    let mut paths = Vec::new();
    let walk = |start: usize, first: usize, seen: &mut Vec<bool>| -> (Vec<usize>, Option<usize>) {
        let mut px = vec![first];
        seen[first] = true;
        let (mut prev, mut cur) = (start, first);
        loop {
            let next = nbrs(cur).into_iter().flatten().find(|&q| q != prev && (node[q] != u32::MAX || !seen[q]));
            match next {
                Some(q) if node[q] != u32::MAX => return (px, Some(q)),
                Some(q) => {
                    seen[q] = true;
                    px.push(q);
                    prev = cur;
                    cur = q;
                }
                None => return (px, None),
            }
        }
    };
    for i in 0..w * h {
        if node[i] == u32::MAX {
            continue;
        }
        for q in nbrs(i).into_iter().flatten() {
            if node[q] != u32::MAX || seen[q] {
                continue;
            }
            let (px, end) = walk(i, q, &mut seen);
            let a = node[i];
            let mut pts = vec![centre(a)];
            pts.extend(px.iter().map(|&p| at(p)));
            let free_end = match end {
                Some(e) => {
                    pts.push(centre(node[e]));
                    clusters[node[e] as usize].3
                }
                None => true,
            };
            paths.push(Path { pts, px, free: [clusters[a as usize].3, free_end], closed: false });
        }
    }
    // Rings with no crossing (a small circle).
    for i in 0..w * h {
        if sk[i] == 0 || seen[i] || node[i] != u32::MAX {
            continue;
        }
        let first = nbrs(i).into_iter().flatten().next();
        let Some(_) = first else { continue };
        seen[i] = true;
        let mut px = vec![i];
        let (mut prev, mut cur) = (usize::MAX, i);
        loop {
            let next = nbrs(cur).into_iter().flatten().find(|&q| q != prev && !seen[q]);
            match next {
                Some(q) => {
                    seen[q] = true;
                    px.push(q);
                    prev = cur;
                    cur = q;
                }
                None => break,
            }
        }
        let mut pts: Vec<[f64; 2]> = px.iter().map(|&p| at(p)).collect();
        pts.push(pts[0]);
        paths.push(Path { pts, px, free: [false, false], closed: true });
    }
    paths
}

fn seg_dist(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let (vx, vy) = (b[0] - a[0], b[1] - a[1]);
    let l2 = vx * vx + vy * vy;
    let t = if l2 > 0.0 { (((p[0] - a[0]) * vx + (p[1] - a[1]) * vy) / l2).clamp(0.0, 1.0) } else { 0.0 };
    let (dx, dy) = (a[0] + vx * t - p[0], a[1] + vy * t - p[1]);
    (dx * dx + dy * dy).sqrt()
}

/// The points to keep so that no point strays more than `eps` from the
/// straight pieces between them (Douglas and Peucker). Returns their indexes.
pub fn simplify(pts: &[[f64; 2]], eps: f64) -> Vec<usize> {
    if pts.len() <= 2 {
        return (0..pts.len()).collect();
    }
    let mut keep = vec![false; pts.len()];
    keep[0] = true;
    keep[pts.len() - 1] = true;
    let mut stack = vec![(0, pts.len() - 1)];
    while let Some((a, b)) = stack.pop() {
        let (mut far, mut at) = (0.0, 0);
        for i in a + 1..b {
            let d = seg_dist(pts[i], pts[a], pts[b]);
            if d > far {
                far = d;
                at = i;
            }
        }
        if far > eps {
            keep[at] = true;
            stack.push((a, at));
            stack.push((at, b));
        }
    }
    (0..pts.len()).filter(|&i| keep[i]).collect()
}

/// Where the lines through `a1`–`a2` and `b1`–`b2` cross.
pub fn intersect(a1: [f64; 2], a2: [f64; 2], b1: [f64; 2], b2: [f64; 2]) -> Option<[f64; 2]> {
    let (r, s) = ([a2[0] - a1[0], a2[1] - a1[1]], [b2[0] - b1[0], b2[1] - b1[1]]);
    let den = r[0] * s[1] - r[1] * s[0];
    if den.abs() < 1e-9 {
        return None;
    }
    let t = ((b1[0] - a1[0]) * s[1] - (b1[1] - a1[1]) * s[0]) / den;
    Some([a1[0] + r[0] * t, a1[1] + r[1] * t])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draw(w: usize, h: usize, f: impl Fn(usize, usize) -> bool) -> Vec<u8> {
        (0..w * h).map(|i| f(i % w, i / w) as u8).collect()
    }

    #[test]
    fn a_thick_oblique_line_becomes_one_piece() {
        let (w, h) = (300, 200);
        // A 4 px band from (20, 30) to (280, 170).
        let (a, b) = ([20.0, 30.0], [280.0, 170.0]);
        let mut m = draw(w, h, |x, y| seg_dist([x as f64 + 0.5, y as f64 + 0.5], a, b) <= 2.0);
        thin(&mut m, w, h);
        let paths = trace(&m, w, h);
        assert_eq!(paths.len(), 1, "{}", paths.len());
        let p = &paths[0];
        let k = simplify(&p.pts, 1.2);
        assert_eq!(k.len(), 2, "{k:?}");
        let (s, e) = (p.pts[k[0]], p.pts[k[1]]);
        let len = ((e[0] - s[0]).powi(2) + (e[1] - s[1]).powi(2)).sqrt();
        assert!((len - 295.3).abs() < 6.0, "{len}");
        assert!(p.free[0] && p.free[1]);
    }

    #[test]
    fn a_cross_has_four_arms() {
        let (w, h) = (200, 200);
        let m0 = draw(w, h, |x, y| (98..101).contains(&x) && (20..180).contains(&y) || (98..101).contains(&y) && (20..180).contains(&x));
        let mut m = m0.clone();
        thin(&mut m, w, h);
        let paths = trace(&m, w, h);
        assert_eq!(paths.len(), 4, "{paths:?}");
        assert!(paths.iter().all(|p| p.free.iter().filter(|f| **f).count() == 1));
    }

    #[test]
    fn distances_to_the_paper() {
        let m = draw(9, 9, |x, y| (2..7).contains(&x) && (2..7).contains(&y));
        let d = chamfer(&m, 9, 9, true);
        assert_eq!(d[4 * 9 + 4], 9);
        assert_eq!(d[2 * 9 + 4], 3);
        assert_eq!(d[0], 0);
    }
}
