use std::collections::VecDeque;
use std::hash::Hash;
use std::io::Cursor;

use image::codecs::png::PngEncoder;
use image::imageops::FilterType;
use image::{ColorType, DynamicImage, ImageEncoder, RgbaImage};

/// Bộ nhớ đệm LRU giới hạn chặt số phần tử giữ trên RAM cho Ảnh thu nhỏ & Avatar.
#[derive(Debug)]
pub struct BoundedLruCache<K, V> {
    capacity: usize,
    entries: VecDeque<(K, V)>,
}

impl<K: Eq + Hash + Clone, V: Clone> BoundedLruCache<K, V> {
    pub fn new(capacity: usize) -> Self {
        let cap = capacity.max(1);
        Self {
            capacity: cap,
            entries: VecDeque::with_capacity(cap),
        }
    }

    pub fn get(&mut self, key: &K) -> Option<V> {
        if let Some(pos) = self.entries.iter().position(|(k, _)| k == key) {
            let pair = self.entries.remove(pos)?;
            let val = pair.1.clone();
            self.entries.push_back(pair);
            Some(val)
        } else {
            None
        }
    }

    pub fn insert(&mut self, key: K, value: V) {
        if let Some(pos) = self.entries.iter().position(|(k, _)| k == &key) {
            self.entries.remove(pos);
        } else if self.entries.len() >= self.capacity {
            self.entries.pop_front();
        }
        self.entries.push_back((key, value));
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

/// Thu nhỏ ảnh bất kỳ xuống kích thước xem trước tối đa `max_dim` (ví dụ 420px) và nén ra PNG gọn nhẹ
/// để hiển thị trong khung chat mà không giữ ảnh gốc 4K trên RAM.
pub fn downscale_image_bytes_to_png(
    raw_bytes: &[u8],
    max_dim: u32,
) -> Result<(u32, u32, Vec<u8>), image::ImageError> {
    let decoded = image::load_from_memory(raw_bytes)?;
    encode_resized_png(&decoded, max_dim)
}

/// Nén vùng đệm RGBA thô (ví dụ ảnh chụp màn hình từ Clipboard Windows `Ctrl+V`) thành PNG thu nhỏ.
pub fn encode_rgba_to_thumbnail_png(
    width: u32,
    height: u32,
    rgba: Vec<u8>,
    max_dim: u32,
) -> Option<(u32, u32, Vec<u8>)> {
    let img = RgbaImage::from_raw(width, height, rgba)?;
    let dyn_img = DynamicImage::ImageRgba8(img);
    encode_resized_png(&dyn_img, max_dim).ok()
}

fn encode_resized_png(
    img: &DynamicImage,
    max_dim: u32,
) -> Result<(u32, u32, Vec<u8>), image::ImageError> {
    let resized = if img.width() > max_dim || img.height() > max_dim {
        img.resize(max_dim, max_dim, FilterType::Triangle)
    } else {
        img.clone()
    };

    let rgba = resized.to_rgba8();
    let (w, h) = rgba.dimensions();
    let mut out = Vec::new();
    let encoder = PngEncoder::new(Cursor::new(&mut out));
    encoder.write_image(rgba.as_raw(), w, h, ColorType::Rgba8.into())?;
    Ok((w, h, out))
}

/// Sinh nhanh ảnh PNG minh họa có bố cục hình học/chuyển sắc đẹp mắt (dùng cho dữ liệu Mock & Demo)
/// mà không cần nhúng file ảnh tĩnh nặng vào repository.
pub fn generate_artwork_png(width: u32, height: u32, variant: u8) -> Vec<u8> {
    let mut img = RgbaImage::new(width, height);
    for y in 0..height {
        let yf = y as f32 / height.max(1) as f32;
        for x in 0..width {
            let xf = x as f32 / width.max(1) as f32;
            let (mut r, mut g, mut b) = match variant % 3 {
                0 => (
                    (22.0 + 45.0 * xf + 25.0 * (1.0 - yf)) as u8,
                    (52.0 + 115.0 * (1.0 - yf * 0.6) + 30.0 * xf) as u8,
                    (125.0 + 95.0 * (1.0 - yf)) as u8,
                ),
                1 => (
                    (48.0 + 140.0 * (1.0 - yf * 0.7)) as u8,
                    (36.0 + 75.0 * xf) as u8,
                    (92.0 + 110.0 * yf) as u8,
                ),
                _ => (
                    (18.0 + 55.0 * xf) as u8,
                    (85.0 + 95.0 * (1.0 - yf)) as u8,
                    (78.0 + 85.0 * xf) as u8,
                ),
            };

            // Mặt trời / vầng sáng trang trí
            let dx = xf - 0.76;
            let dy = yf - 0.28;
            let dist_sq = dx * dx + dy * dy;
            if dist_sq < 0.014 {
                r = 250;
                g = 214;
                b = 115;
            } else if dist_sq < 0.028 {
                r = r.saturating_add(40);
                g = g.saturating_add(35);
                b = b.saturating_add(20);
            }

            // Đường chân trời / dãy núi cách điệu kiểu Đà Lạt / Tây Nguyên
            let ridge1 = 0.62 + 0.08 * (xf * 5.2).sin() + 0.04 * (xf * 11.0).cos();
            let ridge2 = 0.75 + 0.06 * (xf * 7.5 + 1.1).sin();
            if yf > ridge2 {
                r = (r as u16 * 38 / 100) as u8;
                g = (g as u16 * 42 / 100) as u8;
                b = (b as u16 * 50 / 100) as u8;
            } else if yf > ridge1 {
                r = (r as u16 * 58 / 100) as u8;
                g = (g as u16 * 62 / 100) as u8;
                b = (b as u16 * 70 / 100) as u8;
            }

            img.put_pixel(x, y, image::Rgba([r, g, b, 255]));
        }
    }

    let mut out = Vec::new();
    let encoder = PngEncoder::new(Cursor::new(&mut out));
    let _ = encoder.write_image(img.as_raw(), width, height, ColorType::Rgba8.into());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_lru_cache_evicts_least_recently_used_entry() {
        let mut cache = BoundedLruCache::new(2);
        cache.insert("a", 1);
        cache.insert("b", 2);
        assert_eq!(cache.get(&"a"), Some(1)); // "a" trở thành mới dùng gần nhất
        cache.insert("c", 3); // "b" phải bị đẩy ra
        assert_eq!(cache.get(&"b"), None);
        assert_eq!(cache.get(&"a"), Some(1));
        assert_eq!(cache.get(&"c"), Some(3));
    }

    #[test]
    fn generates_and_downscales_png_cleanly() {
        let raw_png = generate_artwork_png(640, 400, 0);
        let (w, h, thumb) = downscale_image_bytes_to_png(&raw_png, 320).unwrap();
        assert!(w <= 320 && h <= 320);
        assert!(!thumb.is_empty());
    }
}
