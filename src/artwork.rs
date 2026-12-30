use gpui::{Hsla, RenderImage, rgba};
use image::{Frame, ImageBuffer, Rgba, imageops::FilterType};
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use tokio::sync::Semaphore;

const MAX_CACHED_IMAGES: usize = 256;
const THUMB_SIZE: u32 = 192;
const FAILURE_COOLDOWN: Duration = Duration::from_secs(20);
const MAX_CONCURRENT_FETCHES: usize = 10;
const ARTWORK_UA: &str =
    "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

fn shared_http() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .user_agent(ARTWORK_UA)
            .timeout(Duration::from_secs(12))
            .pool_max_idle_per_host(12)
            .build()
            .unwrap_or_else(|_| reqwest::Client::new())
    })
}

fn fetch_semaphore() -> &'static Semaphore {
    static SEM: OnceLock<Semaphore> = OnceLock::new();
    SEM.get_or_init(|| Semaphore::new(MAX_CONCURRENT_FETCHES))
}

#[derive(Clone)]
pub struct CachedArtwork {
    pub image: Arc<RenderImage>,
    pub accent: Hsla,
}

pub struct ArtworkCache {
    entries: HashMap<String, (CachedArtwork, Cell<u64>)>,
    clock: Cell<u64>,
    in_flight: HashSet<String>,
    failed_until: HashMap<String, Instant>,
}

impl ArtworkCache {
    pub fn new() -> Self {
        Self {
            entries: HashMap::new(),
            clock: Cell::new(0),
            in_flight: HashSet::new(),
            failed_until: HashMap::new(),
        }
    }

    pub fn get(&self, url: &str) -> Option<CachedArtwork> {
        let (entry, last_used) = self.entries.get(url)?;
        let tick = self.clock.get().wrapping_add(1);
        self.clock.set(tick);
        last_used.set(tick);
        Some(entry.clone())
    }

    pub fn begin_fetch(&mut self, url: &str) -> bool {
        if self.entries.contains_key(url) || self.in_flight.contains(url) {
            return false;
        }
        if let Some(&until) = self.failed_until.get(url) {
            if Instant::now() < until {
                return false;
            }
            self.failed_until.remove(url);
        }
        self.in_flight.insert(url.to_string());
        true
    }

    pub fn finish_fetch(&mut self, url: String, result: Option<CachedArtwork>) {
        self.in_flight.remove(&url);
        let Some(art) = result else {
            self.failed_until
                .insert(url, Instant::now() + FAILURE_COOLDOWN);
            return;
        };
        self.failed_until.remove(&url);
        if self.entries.len() >= MAX_CACHED_IMAGES
            && !self.entries.contains_key(&url)
            && let Some(oldest_key) = self
                .entries
                .iter()
                .min_by_key(|(_, (_, used))| used.get())
                .map(|(k, _)| k.clone())
        {
            self.entries.remove(&oldest_key);
        }
        let tick = self.clock.get().wrapping_add(1);
        self.clock.set(tick);
        self.entries.insert(url, (art, Cell::new(tick)));
    }
}

pub async fn fetch_and_decode(url: &str) -> Option<CachedArtwork> {
    let _permit = fetch_semaphore().acquire().await.ok()?;
    let client = shared_http();
    let mut candidates = vec![url.to_string()];
    if url.contains("-t500x500.") {
        candidates.push(url.replace("-t500x500.", "-t300x300."));
        candidates.push(url.replace("-t500x500.", "-large."));
    } else if url.contains("-t300x300.") {
        candidates.push(url.replace("-t300x300.", "-large."));
    }

    for candidate in candidates {
        let Ok(resp) = client.get(&candidate).send().await else {
            continue;
        };
        if !resp.status().is_success() {
            continue;
        }
        let Ok(bytes) = resp.bytes().await else {
            continue;
        };
        if let Some(decoded) = decode_artwork_bytes(bytes.to_vec()) {
            return Some(decoded);
        }
    }
    None
}

fn decode_artwork_bytes(bytes: Vec<u8>) -> Option<CachedArtwork> {
    let decoded = image::load_from_memory(&bytes).ok()?;
    let resized = decoded.resize_to_fill(THUMB_SIZE, THUMB_SIZE, FilterType::Triangle);
    let rgba_img = resized.to_rgba8();
    let accent = extract_dominant_accent(&rgba_img);
    let bgra = rgba_to_bgra(rgba_img);
    let frame = Frame::new(bgra);
    Some(CachedArtwork {
        image: Arc::new(RenderImage::new(vec![frame])),
        accent,
    })
}

pub fn decode_embedded_image(bytes: &[u8]) -> Option<Arc<RenderImage>> {
    let decoded = image::load_from_memory(bytes).ok()?;
    let bgra = rgba_to_bgra(decoded.to_rgba8());
    Some(Arc::new(RenderImage::new(vec![Frame::new(bgra)])))
}

fn rgba_to_bgra(mut img: ImageBuffer<Rgba<u8>, Vec<u8>>) -> ImageBuffer<Rgba<u8>, Vec<u8>> {
    for pixel in img.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    img
}

fn extract_dominant_accent(img: &ImageBuffer<Rgba<u8>, Vec<u8>>) -> Hsla {
    let mut r_sum = 0f64;
    let mut g_sum = 0f64;
    let mut b_sum = 0f64;
    let mut weight_sum = 0f64;

    for (idx, pixel) in img.pixels().enumerate() {
        if idx % 13 != 0 {
            continue;
        }
        let r = pixel.0[0] as f64;
        let g = pixel.0[1] as f64;
        let b = pixel.0[2] as f64;
        let max_c = r.max(g).max(b);
        let min_c = r.min(g).min(b);
        let sat = if max_c > 1.0 { (max_c - min_c) / max_c } else { 0.0 };
        let luma = (0.299 * r + 0.587 * g + 0.114 * b) / 255.0;
        let weight = 0.08 + sat * 1.4 * (1.0 - (luma - 0.52).abs());
        r_sum += r * weight;
        g_sum += g * weight;
        b_sum += b * weight;
        weight_sum += weight;
    }

    if weight_sum <= 0.001 {
        return rgba(0xff5500ff).into();
    }

    let r = (r_sum / weight_sum).clamp(0.0, 255.0) as u32;
    let g = (g_sum / weight_sum).clamp(0.0, 255.0) as u32;
    let b = (b_sum / weight_sum).clamp(0.0, 255.0) as u32;
    let mut color: Hsla = rgba((r << 24) | (g << 16) | (b << 8) | 0xff).into();
    color.s = color.s.clamp(0.45, 0.88);
    color.l = color.l.clamp(0.46, 0.62);
    color
}

pub fn placeholder_gradient_for(seed: u64) -> (Hsla, Hsla) {
    let palettes: [(u32, u32); 6] = [
        (0x2a140aff, 0x0b0b0fff),
        (0x0c2230ff, 0x0b0b0fff),
        (0x2d0f1aff, 0x0b0b0fff),
        (0x161838ff, 0x0b0b0fff),
        (0x2c1f0aff, 0x0b0b0fff),
        (0x0b261fff, 0x0b0b0fff),
    ];
    let (a, b) = palettes[(seed as usize) % palettes.len()];
    (rgba(a).into(), rgba(b).into())
}

pub fn placeholder_accent_for(seed: u64) -> Hsla {
    let accents: [u32; 6] = [
        0xff5500ff,
        0x38bdf8ff,
        0xf43f5eff,
        0x6366f1ff,
        0xf59e0bff,
        0x10b981ff,
    ];
    rgba(accents[(seed as usize) % accents.len()]).into()
}
