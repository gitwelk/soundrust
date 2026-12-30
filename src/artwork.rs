use gpui::{Hsla, RenderImage, rgba};
use image::{Frame, ImageBuffer, Rgba, imageops::FilterType};
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use tokio::sync::Semaphore;

const MAX_CACHED_IMAGES: usize = 256;
const THUMB_SIZE: u32 = 192;
const HERO_SIZE: u32 = 500;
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

#[derive(Clone)]
pub struct HeroArtwork {
    pub image: Arc<RenderImage>,
    pub palette: [Hsla; 3],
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
    let bytes = fetch_artwork_bytes(url).await?;
    decode_artwork_bytes(bytes)
}

pub async fn fetch_hero_artwork(url: &str) -> Option<HeroArtwork> {
    let bytes = fetch_artwork_bytes(url).await?;
    decode_hero_bytes(bytes)
}

async fn fetch_artwork_bytes(url: &str) -> Option<Vec<u8>> {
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
        if !bytes.is_empty() {
            return Some(bytes.to_vec());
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

fn decode_hero_bytes(bytes: Vec<u8>) -> Option<HeroArtwork> {
    let decoded = image::load_from_memory(&bytes).ok()?;
    let sample_img = decoded
        .resize_to_fill(64, 64, FilterType::Triangle)
        .to_rgba8();
    let palette = extract_palette(&sample_img);
    let hero_img = if decoded.width() > HERO_SIZE || decoded.height() > HERO_SIZE {
        decoded.resize_to_fill(HERO_SIZE, HERO_SIZE, FilterType::Lanczos3)
    } else {
        decoded
    };
    let bgra = rgba_to_bgra(hero_img.to_rgba8());
    Some(HeroArtwork {
        image: Arc::new(RenderImage::new(vec![Frame::new(bgra)])),
        palette,
    })
}

pub fn build_ambient_glow(color: Hsla, size_px: u32, peak_alpha: f32, power: f32) -> Arc<RenderImage> {
    let (r, g, b) = hsla_to_rgb_u8(color);
    let mut img = ImageBuffer::<Rgba<u8>, Vec<u8>>::new(size_px, size_px);
    let center = (size_px as f32 - 1.0) * 0.5;
    let margin = 4.0_f32;
    let inv_r = 1.0 / (center - margin).max(1.0);
    for (x, y, pixel) in img.enumerate_pixels_mut() {
        let dx = (x as f32 - center) * inv_r;
        let dy = (y as f32 - center) * inv_r;
        let dist = (dx * dx + dy * dy).sqrt();
        if dist >= 1.0 {
            *pixel = Rgba([0, 0, 0, 0]);
        } else {
            let alpha = ((1.0 - dist).powf(power) * peak_alpha * 255.0).round() as u8;
            *pixel = if alpha == 0 {
                Rgba([0, 0, 0, 0])
            } else {
                Rgba([b, g, r, alpha])
            };
        }
    }
    Arc::new(RenderImage::new(vec![Frame::new(img)]))
}

pub fn palette_key(palette: [Hsla; 3]) -> [u32; 3] {
    palette.map(|c| {
        let (r, g, b) = hsla_to_rgb_u8(c);
        ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
    })
}

pub fn derive_palette_from_accent(accent: Hsla) -> [Hsla; 3] {
    let mut c0 = accent;
    c0.s = c0.s.clamp(0.42, 0.85);
    c0.l = c0.l.clamp(0.32, 0.52);

    let mut c1 = accent;
    c1.h = (c1.h + 0.11).rem_euclid(1.0);
    c1.s = (c1.s * 0.85).clamp(0.30, 0.78);
    c1.l = (c1.l * 0.78).clamp(0.24, 0.44);

    let mut c2 = accent;
    c2.h = (c2.h - 0.14).rem_euclid(1.0);
    c2.s = (c2.s * 0.72).clamp(0.22, 0.72);
    c2.l = (c2.l * 0.68).clamp(0.20, 0.40);

    [c0, c1, c2]
}

pub fn lerp_hsla(from: Hsla, to: Hsla, t: f32) -> Hsla {
    let t = t.clamp(0.0, 1.0);
    let mut dh = to.h - from.h;
    if dh > 0.5 {
        dh -= 1.0;
    } else if dh < -0.5 {
        dh += 1.0;
    }
    Hsla {
        h: (from.h + dh * t).rem_euclid(1.0),
        s: from.s + (to.s - from.s) * t,
        l: from.l + (to.l - from.l) * t,
        a: from.a + (to.a - from.a) * t,
    }
}

fn hsla_to_rgb_u8(c: Hsla) -> (u8, u8, u8) {
    let h = c.h.rem_euclid(1.0) * 6.0;
    let s = c.s.clamp(0.0, 1.0);
    let l = c.l.clamp(0.0, 1.0);
    let chroma = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = chroma * (1.0 - (h.rem_euclid(2.0) - 1.0).abs());
    let (r1, g1, b1) = match h.floor() as i32 {
        0 => (chroma, x, 0.0),
        1 => (x, chroma, 0.0),
        2 => (0.0, chroma, x),
        3 => (0.0, x, chroma),
        4 => (x, 0.0, chroma),
        _ => (chroma, 0.0, x),
    };
    let m = l - chroma * 0.5;
    (
        ((r1 + m).clamp(0.0, 1.0) * 255.0).round() as u8,
        ((g1 + m).clamp(0.0, 1.0) * 255.0).round() as u8,
        ((b1 + m).clamp(0.0, 1.0) * 255.0).round() as u8,
    )
}

fn extract_palette(img: &ImageBuffer<Rgba<u8>, Vec<u8>>) -> [Hsla; 3] {
    const BINS: usize = 12;
    let mut bin_w = [0.0f64; BINS];
    let mut bin_r = [0.0f64; BINS];
    let mut bin_g = [0.0f64; BINS];
    let mut bin_b = [0.0f64; BINS];
    let mut total_sat_weight = 0.0f64;

    for (idx, pixel) in img.pixels().enumerate() {
        if idx % 3 != 0 {
            continue;
        }
        let r = pixel.0[0] as f64;
        let g = pixel.0[1] as f64;
        let b = pixel.0[2] as f64;
        let max_c = r.max(g).max(b);
        let min_c = r.min(g).min(b);
        let delta = max_c - min_c;
        let sat = if max_c > 1.0 { delta / max_c } else { 0.0 };
        let luma = (0.299 * r + 0.587 * g + 0.114 * b) / 255.0;
        if !(0.06..=0.94).contains(&luma) {
            continue;
        }

        let hue = if delta <= 1.0 {
            0.0
        } else if (max_c - r).abs() < 0.01 {
            ((g - b) / delta).rem_euclid(6.0) / 6.0
        } else if (max_c - g).abs() < 0.01 {
            (((b - r) / delta) + 2.0) / 6.0
        } else {
            (((r - g) / delta) + 4.0) / 6.0
        };
        let bin = ((hue * BINS as f64) as usize).min(BINS - 1);
        let luma_score = 1.0 - ((luma - 0.48).abs() * 1.4).min(0.85);
        let w = (0.04 + sat.powf(1.3) * 2.2) * luma_score;
        bin_w[bin] += w;
        bin_r[bin] += r * w;
        bin_g[bin] += g * w;
        bin_b[bin] += b * w;
        if sat > 0.14 {
            total_sat_weight += w;
        }
    }

    if total_sat_weight < 1.5 {
        return [
            rgba(0x464e62ff).into(),
            rgba(0x282d3aff).into(),
            rgba(0x5d576bff).into(),
        ];
    }

    let mut ranked: Vec<usize> = (0..BINS).filter(|&i| bin_w[i] > 0.05).collect();
    ranked.sort_by(|&a, &b| bin_w[b].partial_cmp(&bin_w[a]).unwrap_or(std::cmp::Ordering::Equal));

    let bin_to_hsla = |bin: usize, l_min: f32, l_max: f32, s_min: f32, s_max: f32| -> Hsla {
        let w = bin_w[bin].max(0.001);
        let r = (bin_r[bin] / w).clamp(0.0, 255.0) as u32;
        let g = (bin_g[bin] / w).clamp(0.0, 255.0) as u32;
        let b = (bin_b[bin] / w).clamp(0.0, 255.0) as u32;
        let mut c: Hsla = rgba((r << 24) | (g << 16) | (b << 8) | 0xff).into();
        c.s = c.s.clamp(s_min, s_max);
        c.l = c.l.clamp(l_min, l_max);
        c
    };

    let primary_bin = ranked[0];
    let primary = bin_to_hsla(primary_bin, 0.34, 0.54, 0.44, 0.88);
    let fallback = derive_palette_from_accent(primary);

    let bin_distance = |a: usize, b: usize| -> usize {
        let d = a.abs_diff(b);
        d.min(BINS - d)
    };

    let secondary_bin = ranked
        .iter()
        .copied()
        .skip(1)
        .find(|&b| bin_distance(b, primary_bin) >= 2 && bin_w[b] >= bin_w[primary_bin] * 0.14);
    let secondary = secondary_bin
        .map(|b| bin_to_hsla(b, 0.28, 0.48, 0.38, 0.82))
        .unwrap_or(fallback[1]);

    let tertiary_bin = ranked.iter().copied().skip(1).find(|&b| {
        bin_distance(b, primary_bin) >= 2
            && secondary_bin.is_none_or(|sb| bin_distance(b, sb) >= 2)
            && bin_w[b] >= bin_w[primary_bin] * 0.10
    });
    let tertiary = tertiary_bin
        .map(|b| bin_to_hsla(b, 0.24, 0.44, 0.34, 0.78))
        .unwrap_or(fallback[2]);

    [primary, secondary, tertiary]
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
