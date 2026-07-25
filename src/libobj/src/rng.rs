//! Мини-генератор псевдослучайных чисел без внешних зависимостей.
//!
//! Потокно-локальный xorshift64*, затравка — из системного времени
//! (пропущенного через шаг SplitMix64, чтобы близкие затравки давали
//! непохожие последовательности). Для воспроизводимых тестов есть
//! [`reseed`].

use std::cell::Cell;
use std::time::{SystemTime, UNIX_EPOCH};

thread_local! {
    static STATE: Cell<u64> = const { Cell::new(0) };
}

fn seed_from_time() -> u64 {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x9E37_79B9_7F4A_7C15);
    // Шаг SplitMix64 — размешивает биты затравки.
    let mut z = nanos.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    (z ^ (z >> 31)) | 1 // состояние xorshift не должно быть нулевым
}

fn next_u64() -> u64 {
    STATE.with(|state| {
        let mut x = state.get();
        if x == 0 {
            x = seed_from_time();
        }
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        state.set(x);
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    })
}

/// Устанавливает затравку текущего потока (для воспроизводимых тестов).
pub fn reseed(seed: u64) {
    STATE.with(|state| state.set(seed | 1));
}

/// Случайное `f32` в диапазоне `[0, 1)`.
pub fn random_f32() -> f32 {
    ((next_u64() >> 40) as f32) / (1u64 << 24) as f32
}

/// Случайное `f32` в диапазоне `[min, max)`.
pub fn range_f32(min: f32, max: f32) -> f32 {
    min + (max - min) * random_f32()
}

/// `true` с вероятностью `p` (`p <= 0` — никогда, `p >= 1` — всегда).
pub fn chance(p: f32) -> bool {
    random_f32() < p
}

/// Случайный индекс в диапазоне `[0, n)`. `n` должно быть больше нуля.
pub fn range_usize(n: usize) -> usize {
    (next_u64() % n as u64) as usize
}

/// Случайное `u32` (все биты равновероятны) — для условного содержимого
/// штрих-кода.
pub fn range_u32() -> u32 {
    (next_u64() >> 32) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reseed_makes_sequence_reproducible() {
        reseed(42);
        let a: Vec<f32> = (0..8).map(|_| random_f32()).collect();
        reseed(42);
        let b: Vec<f32> = (0..8).map(|_| random_f32()).collect();
        assert_eq!(a, b);
    }

    #[test]
    fn random_f32_in_unit_range() {
        reseed(7);
        for _ in 0..10_000 {
            let x = random_f32();
            assert!((0.0..1.0).contains(&x), "{x}");
        }
    }

    #[test]
    fn range_usize_within_bounds() {
        reseed(9);
        for _ in 0..1000 {
            assert!(range_usize(6) < 6);
        }
    }

    #[test]
    fn chance_edges() {
        reseed(11);
        for _ in 0..100 {
            assert!(!chance(0.0));
            assert!(chance(1.0));
        }
    }
}
