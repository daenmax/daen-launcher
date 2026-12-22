//! 颜色转换算法（HSV/HSL/HWB/LAB/LCH/CMYK），与 C# 版本一致。

#[derive(Debug, Clone, Copy, Default)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Hsv {
    pub h: f64,
    pub s: f64,
    pub v: f64,
}

fn round_to_u8(value: f64) -> u8 {
    // C# Math.Round 默认银行家舍入 (MidpointRounding.ToEven)
    let rounded = value.round_ties_even();
    rounded.clamp(0.0, 255.0) as u8
}

pub fn hsv_to_rgb(hsv: Hsv) -> Rgb {
    let h = ((hsv.h % 360.0) + 360.0) % 360.0;
    let s = hsv.s.clamp(0.0, 1.0);
    let v = hsv.v.clamp(0.0, 1.0);
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = v - c;
    let (r, g, b) = if h < 60.0 {
        (c, x, 0.0)
    } else if h < 120.0 {
        (x, c, 0.0)
    } else if h < 180.0 {
        (0.0, c, x)
    } else if h < 240.0 {
        (0.0, x, c)
    } else if h < 300.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };
    Rgb {
        r: round_to_u8((r + m) * 255.0),
        g: round_to_u8((g + m) * 255.0),
        b: round_to_u8((b + m) * 255.0),
    }
}

pub fn rgb_to_hsv(rgb: Rgb) -> Hsv {
    let r = rgb.r as f64 / 255.0;
    let g = rgb.g as f64 / 255.0;
    let b = rgb.b as f64 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;
    let mut h = 0.0;
    if delta > 0.0 {
        if max == r {
            h = 60.0 * (((g - b) / delta) % 6.0);
            if h < 0.0 {
                h += 360.0;
            }
        } else if max == g {
            h = 60.0 * ((b - r) / delta + 2.0);
        } else {
            h = 60.0 * ((r - g) / delta + 4.0);
        }
    }
    let s = if max == 0.0 { 0.0 } else { delta / max };
    Hsv { h, s, v: max }
}

pub fn rgb_to_hsl(rgb: Rgb) -> (f64, f64, f64) {
    let hsv = rgb_to_hsv(rgb);
    let l = hsv.v * (1.0 - hsv.s / 2.0);
    let sl = if l == 0.0 || l == 1.0 {
        0.0
    } else {
        (hsv.v - l) / l.min(1.0 - l)
    };
    (hsv.h, sl, l)
}

pub fn rgb_to_hwb(rgb: Rgb, hue_deg: f64) -> (f64, f64, f64) {
    let w = rgb.r.min(rgb.g).min(rgb.b) as f64 / 255.0;
    let b = 1.0 - rgb.r.max(rgb.g).max(rgb.b) as f64 / 255.0;
    (hue_deg, w, b)
}

pub fn rgb_to_cmyk(rgb: Rgb) -> (f64, f64, f64, f64) {
    let r = rgb.r as f64 / 255.0;
    let g = rgb.g as f64 / 255.0;
    let b = rgb.b as f64 / 255.0;
    let k = 1.0 - r.max(g).max(b);
    if k >= 1.0 {
        return (0.0, 0.0, 0.0, 1.0);
    }
    let denom = 1.0 - k;
    (
        (1.0 - r - k) / denom,
        (1.0 - g - k) / denom,
        (1.0 - b - k) / denom,
        k,
    )
}

fn srgb_to_linear(channel: u8) -> f64 {
    let c = channel as f64 / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn lab_f(t: f64) -> f64 {
    if t > 0.008856 {
        t.cbrt()
    } else {
        7.787 * t + 16.0 / 116.0
    }
}

pub fn rgb_to_lab(rgb: Rgb) -> (f64, f64, f64) {
    let r = srgb_to_linear(rgb.r);
    let g = srgb_to_linear(rgb.g);
    let b = srgb_to_linear(rgb.b);
    let x = r * 0.4124564 + g * 0.3575761 + b * 0.1804375;
    let y = r * 0.2126729 + g * 0.7151522 + b * 0.0721750;
    let z = r * 0.0193339 + g * 0.1191920 + b * 0.9503041;
    let fx = lab_f(x / 0.95047);
    let fy = lab_f(y / 1.0);
    let fz = lab_f(z / 1.08883);
    (
        116.0 * fy - 16.0,
        500.0 * (fx - fy),
        200.0 * (fy - fz),
    )
}

pub fn rgb_to_lch(rgb: Rgb) -> (f64, f64, f64) {
    let (l, a, b) = rgb_to_lab(rgb);
    let c = (a * a + b * b).sqrt();
    let mut h = b.atan2(a) * 180.0 / std::f64::consts::PI;
    if h < 0.0 {
        h += 360.0;
    }
    (l, c, h)
}

/// 生成颜色选择器的 8 行输出文本（LF 分隔，与 C# 一致）。
pub fn color_output_text(hsv: Hsv, rgb: Rgb) -> String {
    let (hsl_h, hsl_s, hsl_l) = rgb_to_hsl(rgb);
    let hsv_from_rgb = rgb_to_hsv(rgb);
    let (hwb_h, hwb_w, hwb_b) = rgb_to_hwb(rgb, hsv.h);
    let (lab_l, lab_a, lab_b) = rgb_to_lab(rgb);
    let (lch_l, lch_c, lch_h) = rgb_to_lch(rgb);
    let (c, m, y, k) = rgb_to_cmyk(rgb);
    format!(
        "HEX: #{:02X}{:02X}{:02X}\nRGB: rgb({}, {}, {})\nHSL: hsl({:.0}, {:.0}%, {:.0}%)\nHSV: hsv({:.0}, {:.0}%, {:.0}%)\nHWB: hwb({:.0}, {:.0}%, {:.0}%)\nLAB: lab({:.1}, {:.1}, {:.1})\nLCH: lch({:.1}, {:.1}, {:.0})\nCMYK: cmyk({:.0}%, {:.0}%, {:.0}%, {:.0}%)",
        rgb.r,
        rgb.g,
        rgb.b,
        rgb.r,
        rgb.g,
        rgb.b,
        hsl_h,
        hsl_s * 100.0,
        hsl_l * 100.0,
        hsv.h,
        hsv.s * 100.0,
        hsv.v * 100.0,
        hwb_h,
        hwb_w * 100.0,
        hwb_b * 100.0,
        lab_l,
        lab_a,
        lab_b,
        lch_l,
        lch_c,
        lch_h,
        c * 100.0,
        m * 100.0,
        y * 100.0,
        k * 100.0,
    )
}
