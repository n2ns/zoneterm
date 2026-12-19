//! Display-only correction for low-contrast text in sRGB.
use std::sync::LazyLock;

static LINEAR: LazyLock<[f64; 256]> = LazyLock::new(|| {
    std::array::from_fn(|channel| {
        let c = channel as f64 / 255.;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    })
});

fn luminance(rgb: u32) -> f64 {
    let [_, r, g, b] = rgb.to_be_bytes();
    let table = &*LINEAR;
    0.2126 * table[r as usize] + 0.7152 * table[g as usize] + 0.0722 * table[b as usize]
}

// Black and white have equal contrast at (L + 0.05)^2 = 1.05 * 0.05.
fn prefers_black(background: f64) -> bool {
    (background + 0.05).powi(2) >= 1.05 * 0.05
}

pub(super) fn light_background(bg: u32) -> bool {
    prefers_black(luminance(bg))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Text,
    Alert,
    Dim,
    Inactive,
    Icon,
}

impl Role {
    fn target(self) -> f64 {
        match self {
            Self::Text => 5.5,
            Self::Alert => 4.5,
            Self::Dim => 3.5,
            Self::Inactive => 4.,
            Self::Icon => 3.,
        }
    }
}

/// Blend only low-contrast foregrounds, preserving the original contrast polarity
/// when possible. On mid-tone backgrounds even black and white may fall short.
pub fn readable(fg: u32, bg: u32, role: Role) -> u32 {
    let front = luminance(fg);
    let back = luminance(bg);
    let target = role.target();
    let sufficient = |value: f64| value.max(back) + 0.05 >= target * (value.min(back) + 0.05);
    if sufficient(front) {
        return fg;
    }
    let white = match (sufficient(0.), sufficient(1.)) {
        (true, true) => front > back,
        (false, false) => return if prefers_black(back) { 0 } else { 0xffffff },
        (_, white) => white,
    };
    let blend = |amount: u32| {
        let bias = if white { 255 * amount } else { 0 };
        let channel = |c: u8| ((u32::from(c) * (255 - amount) + bias + 127) / 255) as u8;
        let [_, r, g, b] = fg.to_be_bytes();
        u32::from_be_bytes([0, channel(r), channel(g), channel(b)])
    };
    let (mut low, mut high) = (0, 255);
    while high > low + 1 {
        let mid = (low + high) / 2;
        if sufficient(luminance(blend(mid))) {
            high = mid;
        } else {
            low = mid;
        }
    }
    blend(high)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ratio(a: u32, b: u32) -> f64 {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn preserves_legible_colors_and_respects_each_floor() {
        assert_eq!(readable(0x767676, 0xffffff, Role::Alert), 0x767676);
        assert_eq!(readable(0x777777, 0xffffff, Role::Alert), 0x767676);
        assert_eq!(readable(0xffff80, 0x282a36, Role::Text), 0xffff80);
        assert_eq!(readable(0x808080, 0x808080, Role::Text), 0);
        assert_eq!(readable(0x707070, 0x707070, Role::Text), 0xffffff);
        for (role, floor) in [
            (Role::Text, 5.5),
            (Role::Alert, 4.5),
            (Role::Dim, 3.5),
            (Role::Inactive, 4.),
            (Role::Icon, 3.),
        ] {
            for gray in 0..=255 {
                let bg = gray * 0x010101;
                let possible = ratio(0, bg).max(ratio(0xffffff, bg));
                for fg in [0, bg, 0x808080, 0xff2200, 0xffffff] {
                    let adjusted = readable(fg, bg, role);
                    assert!(ratio(adjusted, bg) >= possible.min(floor));
                    assert_eq!(adjusted, readable(adjusted, bg, role));
                    if ratio(fg, bg) >= floor {
                        assert_eq!(adjusted, fg);
                    }
                }
            }
        }
    }
}
