use crate::bt_manager::ConnectionState;
use std::mem::size_of;
use windows::Win32::Graphics::Gdi::{
    CreateBitmap, CreateDIBSection, DeleteObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    DIB_RGB_COLORS, HBITMAP,
};
use windows::Win32::UI::WindowsAndMessaging::{CreateIconIndirect, HICON, ICONINFO};

#[derive(Clone, Copy)]
struct Rgb(f32, f32, f32);

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn lerp_rgb(a: Rgb, b: Rgb, t: f32) -> Rgb {
    Rgb(lerp(a.0, b.0, t), lerp(a.1, b.1, t), lerp(a.2, b.2, t))
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Signed distance to a rounded box centered at (0, 0) with half-extents (bx, by) and corner radius r.
fn sd_rounded_box(px: f32, py: f32, bx: f32, by: f32, r: f32) -> f32 {
    let qx = px.abs() - bx + r;
    let qy = py.abs() - by + r;
    let ox = qx.max(0.0);
    let oy = qy.max(0.0);
    (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - r
}

/// Signed distance to a vertical rounded capsule centered at (cx, cy) with half-height hh and radius r.
fn sd_capsule_v(px: f32, py: f32, cx: f32, cy: f32, hh: f32, r: f32) -> f32 {
    let dx = px - cx;
    let dy = (py - cy).abs() - hh;
    let cl_y = dy.max(0.0);
    (dx * dx + cl_y * cl_y).sqrt() - r
}

fn gradient_for_state(state: ConnectionState) -> (Rgb, Rgb) {
    match state {
        // Connected: vivid emerald -> aqua teal
        ConnectionState::Connected => (Rgb(52.0, 211.0, 153.0), Rgb(13.0, 148.0, 136.0)),
        // Connecting / Reconnecting: warm amber -> vibrant orange
        ConnectionState::Connecting | ConnectionState::Reconnecting => {
            (Rgb(251.0, 191.0, 36.0), Rgb(234.0, 88.0, 12.0))
        }
        // Error: coral rose -> crimson
        ConnectionState::Error => (Rgb(251.0, 113.0, 133.0), Rgb(220.0, 38.0, 38.0)),
        // Standby / Brand icon: sky cyan -> royal indigo
        ConnectionState::Disconnected => (Rgb(56.0, 189.0, 248.0), Rgb(79.0, 70.0, 229.0)),
    }
}

/// Renders a crisp, 4x4 supersampled BGRA bitmap (premultiplied-compatible straight RGBA packed as 0xAARRGGBB)
/// for any size from 16x16 up to 256x256.
pub fn render_icon_bgra(size: u32, state: ConnectionState) -> Vec<u32> {
    let s = size as usize;
    let mut out = vec![0u32; s * s];
    let (c_top, c_bot) = gradient_for_state(state);
    let compact = size <= 32;

    // 4x4 subpixel supersampling -> zero jagged edges even at 16x16 tray size!
    const SS: usize = 4;
    let inv_ss = 1.0 / (SS as f32);
    let inv_total = 1.0 / ((SS * SS) as f32);
    let px_step = 2.0 / (size as f32);

    for y in 0..s {
        for x in 0..s {
            let mut acc_r = 0.0_f32;
            let mut acc_g = 0.0_f32;
            let mut acc_b = 0.0_f32;
            let mut acc_a = 0.0_f32;

            for sy in 0..SS {
                for sx in 0..SS {
                    let fx = (x as f32 + (sx as f32 + 0.5) * inv_ss) / (size as f32);
                    let fy = (y as f32 + (sy as f32 + 0.5) * inv_ss) / (size as f32);
                    // Normalized coordinates in [-1, 1]
                    let nx = fx * 2.0 - 1.0;
                    let ny = fy * 2.0 - 1.0;

                    // Outer Fluent rounded squircle badge
                    let d_badge = sd_rounded_box(nx, ny, 0.90, 0.90, 0.44);
                    let badge_alpha = 1.0 - smoothstep(-px_step * 0.45, px_step * 0.45, d_badge);
                    if badge_alpha <= 0.001 {
                        continue;
                    }

                    // Diagonal smooth gradient background
                    let t_grad = (fx * 0.42 + fy * 0.72).clamp(0.0, 1.0);
                    let mut bg = lerp_rgb(c_top, c_bot, t_grad);

                    // Subtle top-left frosted glass highlight sheen
                    let sheen_dist = ((nx + 0.45).powi(2) + (ny + 0.55).powi(2)).sqrt();
                    let sheen = (1.0 - smoothstep(0.0, 1.25, sheen_dist)) * 0.24;
                    bg = lerp_rgb(bg, Rgb(255.0, 255.0, 255.0), sheen);

                    // Crisp subtle inner rim border
                    let rim = smoothstep(-0.10, -0.02, d_badge) * (1.0 - smoothstep(-0.02, 0.03, d_badge));
                    bg = lerp_rgb(bg, Rgb(255.0, 255.0, 255.0), rim * 0.26);

                    // Minimalist stereo audio waveform glyph (3 bold bars for tray <=32px, 5 bars for HD >=48px)
                    let d_glyph = if compact {
                        let b1 = sd_capsule_v(nx, ny, -0.36, 0.0, 0.16, 0.115);
                        let b2 = sd_capsule_v(nx, ny, 0.0, 0.0, 0.36, 0.115);
                        let b3 = sd_capsule_v(nx, ny, 0.36, 0.0, 0.22, 0.115);
                        b1.min(b2).min(b3)
                    } else {
                        let b1 = sd_capsule_v(nx, ny, -0.50, 0.0, 0.06, 0.075);
                        let b2 = sd_capsule_v(nx, ny, -0.25, 0.0, 0.25, 0.075);
                        let b3 = sd_capsule_v(nx, ny, 0.0, 0.0, 0.42, 0.080);
                        let b4 = sd_capsule_v(nx, ny, 0.25, 0.0, 0.30, 0.075);
                        let b5 = sd_capsule_v(nx, ny, 0.50, 0.0, 0.12, 0.075);
                        b1.min(b2).min(b3).min(b4).min(b5)
                    };

                    // Soft drop shadow beneath waveform bars for depth
                    let d_shadow = if compact {
                        let s1 = sd_capsule_v(nx, ny - 0.05, -0.36, 0.0, 0.16, 0.125);
                        let s2 = sd_capsule_v(nx, ny - 0.05, 0.0, 0.0, 0.36, 0.125);
                        let s3 = sd_capsule_v(nx, ny - 0.05, 0.36, 0.0, 0.22, 0.125);
                        s1.min(s2).min(s3)
                    } else {
                        let s1 = sd_capsule_v(nx, ny - 0.04, -0.50, 0.0, 0.06, 0.09);
                        let s2 = sd_capsule_v(nx, ny - 0.04, -0.25, 0.0, 0.25, 0.09);
                        let s3 = sd_capsule_v(nx, ny - 0.04, 0.0, 0.0, 0.42, 0.095);
                        let s4 = sd_capsule_v(nx, ny - 0.04, 0.25, 0.0, 0.30, 0.09);
                        let s5 = sd_capsule_v(nx, ny - 0.04, 0.50, 0.0, 0.12, 0.09);
                        s1.min(s2).min(s3).min(s4).min(s5)
                    };
                    let shadow_cov = (1.0 - smoothstep(-0.02, 0.12, d_shadow)) * 0.22;
                    bg = lerp_rgb(bg, Rgb(8.0, 12.0, 24.0), shadow_cov);

                    let glyph_cov = 1.0 - smoothstep(-px_step * 0.45, px_step * 0.45, d_glyph);
                    let final_rgb = lerp_rgb(bg, Rgb(255.0, 255.0, 255.0), glyph_cov * 0.97);

                    acc_r += final_rgb.0 * badge_alpha;
                    acc_g += final_rgb.1 * badge_alpha;
                    acc_b += final_rgb.2 * badge_alpha;
                    acc_a += badge_alpha;
                }
            }

            let a = (acc_a * inv_total).clamp(0.0, 1.0);
            if a > 0.001 {
                // Un-premultiply for clean BGRA HICON / ICO pixel storage
                let r = ((acc_r * inv_total) / a).clamp(0.0, 255.0).round() as u32;
                let g = ((acc_g * inv_total) / a).clamp(0.0, 255.0).round() as u32;
                let b = ((acc_b * inv_total) / a).clamp(0.0, 255.0).round() as u32;
                let a8 = (a * 255.0).round() as u32;
                out[y * s + x] = (a8 << 24) | (r << 16) | (g << 8) | b;
            }
        }
    }

    out
}

pub fn create_status_hicon(state: ConnectionState, size: u32) -> HICON {
    let pixels_src = render_icon_bgra(size, state);
    let sz = size as i32;
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: sz,
            biHeight: -sz, // top-down
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };

    unsafe {
        let mut bits_ptr: *mut core::ffi::c_void = std::ptr::null_mut();
        let Ok(color_bmp) = CreateDIBSection(None, &bmi, DIB_RGB_COLORS, &mut bits_ptr, None, 0) else {
            return HICON::default();
        };
        if !bits_ptr.is_null() {
            let dst = std::slice::from_raw_parts_mut(bits_ptr as *mut u32, pixels_src.len());
            dst.copy_from_slice(&pixels_src);
        }
        let mask_bmp: HBITMAP = CreateBitmap(sz, sz, 1, 1, None);
        let ii = ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask_bmp,
            hbmColor: color_bmp,
        };
        let hicon = CreateIconIndirect(&ii).unwrap_or_default();
        let _ = DeleteObject(color_bmp);
        let _ = DeleteObject(mask_bmp);
        hicon
    }
}
