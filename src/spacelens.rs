//! Space Lens: a size map of a folder, drawn as bubbles you can open to go deeper.

use crate::fsutil;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// Levels kept in memory per scan; deeper folders are measured as one total and scanned again
/// when opened.
pub const KEEP_DEPTH: usize = 4;
pub const MAX_BUBBLES: usize = 28;

#[derive(Clone, Debug, Default)]
pub struct Node {
    pub name: String,
    pub path: PathBuf,
    pub size: u64,
    pub files: u64,
    pub is_dir: bool,
    pub children: Vec<Node>,
    /// children were not read (deeper than KEEP_DEPTH)
    pub partial: bool,
}

#[derive(Default)]
pub struct LensJob {
    pub status: String,
    pub files: u64,
    pub bytes: u64,
    pub done: bool,
    pub cancel: bool,
    pub root: Option<Node>,
}

pub type SharedLens = Arc<Mutex<LensJob>>;

fn build(p: &Path, depth: usize, job: &SharedLens, last: &mut std::time::Instant) -> Node {
    let name = p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| p.display().to_string());
    let md = match fs::symlink_metadata(p) {
        Ok(m) => m,
        Err(_) => return Node { name, path: p.to_path_buf(), ..Default::default() },
    };
    if md.file_type().is_symlink() {
        return Node { name, path: p.to_path_buf(), ..Default::default() };
    }
    if !md.is_dir() {
        if let Ok(mut j) = job.lock() {
            j.files += 1;
            j.bytes += md.len();
        }
        return Node { name, path: p.to_path_buf(), size: md.len(), files: 1, is_dir: false, ..Default::default() };
    }
    let mut node = Node { name, path: p.to_path_buf(), is_dir: true, ..Default::default() };
    if job.lock().map(|j| j.cancel).unwrap_or(true) {
        return node;
    }
    if last.elapsed().as_millis() > 120 {
        *last = std::time::Instant::now();
        if let Ok(mut j) = job.lock() {
            j.status = fsutil::display_path(p);
        }
    }
    let is_package = node.name.ends_with(".app") || node.name.ends_with(".photoslibrary") || node.name.ends_with(".bundle");
    if depth >= KEEP_DEPTH || is_package {
        let (size, files) = fsutil::dir_size(p, usize::MAX);
        if let Ok(mut j) = job.lock() {
            j.files += files as u64;
            j.bytes += size;
        }
        node.size = size;
        node.files = files as u64;
        node.partial = !is_package;
        return node;
    }
    if let Ok(rd) = fs::read_dir(p) {
        for e in rd.flatten() {
            let c = build(&e.path(), depth + 1, job, last);
            node.size += c.size;
            node.files += c.files;
            node.children.push(c);
        }
    }
    node.children.sort_by(|a, b| b.size.cmp(&a.size));
    node
}

pub fn spawn(root: PathBuf) -> SharedLens {
    let job: SharedLens = Arc::new(Mutex::new(LensJob { status: "Starting…".into(), ..Default::default() }));
    let j = job.clone();
    std::thread::spawn(move || {
        let mut last = std::time::Instant::now();
        let n = build(&root, 0, &j, &mut last);
        if let Ok(mut g) = j.lock() {
            g.root = Some(n);
            g.done = true;
        }
    });
    job
}

/// Finds a node by path inside a tree.
pub fn find<'a>(n: &'a Node, p: &Path) -> Option<&'a Node> {
    if n.path == p {
        return Some(n);
    }
    n.children.iter().filter(|c| p.starts_with(&c.path)).find_map(|c| find(c, p))
}

pub fn find_mut<'a>(n: &'a mut Node, p: &Path) -> Option<&'a mut Node> {
    if n.path == p {
        return Some(n);
    }
    n.children.iter_mut().filter(|c| p.starts_with(&c.path)).find_map(|c| find_mut(c, p))
}

/// Removes a path from the tree and subtracts its size from every parent.
pub fn remove(n: &mut Node, p: &Path) -> u64 {
    if let Some(i) = n.children.iter().position(|c| c.path == p) {
        let c = n.children.remove(i);
        n.size = n.size.saturating_sub(c.size);
        n.files = n.files.saturating_sub(c.files);
        return c.size;
    }
    for c in n.children.iter_mut() {
        if p.starts_with(&c.path) {
            let s = remove(c, p);
            n.size = n.size.saturating_sub(s);
            return s;
        }
    }
    0
}

/// Circle packing: radius ∝ √size; each circle goes to the free spot nearest the centre that
/// touches two placed circles. Returns (x, y, r) in a unit space centred on 0.
pub fn pack(sizes: &[u64]) -> Vec<(f32, f32, f32)> {
    let total: f64 = sizes.iter().map(|s| *s as f64).sum::<f64>().max(1.0);
    let radii: Vec<f32> = sizes.iter().map(|s| ((*s as f64 / total).sqrt() as f32).max(0.035)).collect();
    let mut placed: Vec<(f32, f32, f32)> = vec![];
    let gap = 0.012;
    for (i, &r) in radii.iter().enumerate() {
        if i == 0 {
            placed.push((0.0, 0.0, r));
            continue;
        }
        if i == 1 {
            placed.push((placed[0].2 + r + gap, 0.0, r));
            continue;
        }
        let mut best: Option<(f32, f32, f32)> = None;
        let mut best_d = f32::MAX;
        for a in 0..placed.len() {
            for b in (a + 1)..placed.len() {
                let (x1, y1, r1) = placed[a];
                let (x2, y2, r2) = placed[b];
                let (ra, rb) = (r1 + r + gap, r2 + r + gap);
                let dx = x2 - x1;
                let dy = y2 - y1;
                let d = (dx * dx + dy * dy).sqrt();
                if d > ra + rb || d < (ra - rb).abs() || d == 0.0 {
                    continue;
                }
                let aa = (ra * ra - rb * rb + d * d) / (2.0 * d);
                let h = (ra * ra - aa * aa).max(0.0).sqrt();
                let mx = x1 + aa * dx / d;
                let my = y1 + aa * dy / d;
                for sgn in [-1.0f32, 1.0] {
                    let cx = mx + sgn * h * dy / d;
                    let cy = my - sgn * h * dx / d;
                    let ok = placed.iter().all(|&(px, py, pr)| ((cx - px).powi(2) + (cy - py).powi(2)).sqrt() >= pr + r + gap * 0.9);
                    if ok {
                        let dist = (cx * cx + cy * cy).sqrt() + r;
                        if dist < best_d {
                            best_d = dist;
                            best = Some((cx, cy, r));
                        }
                    }
                }
            }
        }
        placed.push(best.unwrap_or((0.0, placed.iter().map(|p| p.1 + p.2).fold(0.0, f32::max) + r + gap, r)));
    }
    // centre and normalise to fit a unit circle
    if placed.is_empty() {
        return placed;
    }
    let (minx, maxx) = placed.iter().fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p.0 - p.2), b.max(p.0 + p.2)));
    let (miny, maxy) = placed.iter().fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p.1 - p.2), b.max(p.1 + p.2)));
    let (cx, cy) = ((minx + maxx) / 2.0, (miny + maxy) / 2.0);
    let scale = 2.0 / (maxx - minx).max(maxy - miny).max(0.001);
    placed.iter().map(|&(x, y, r)| ((x - cx) * scale, (y - cy) * scale, r * scale)).collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn packs_without_overlap() {
        let p = super::pack(&[100, 60, 40, 30, 20, 10, 5, 5, 3]);
        for i in 0..p.len() {
            for j in (i + 1)..p.len() {
                let d = ((p[i].0 - p[j].0).powi(2) + (p[i].1 - p[j].1).powi(2)).sqrt();
                assert!(d + 1e-3 >= p[i].2 + p[j].2, "{i} {j}");
            }
        }
    }
}
