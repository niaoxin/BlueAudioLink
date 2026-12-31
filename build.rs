use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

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

fn sd_rounded_box(px: f32, py: f32, bx: f32, by: f32, r: f32) -> f32 {
    let qx = px.abs() - bx + r;
    let qy = py.abs() - by + r;
    let ox = qx.max(0.0);
    let oy = qy.max(0.0);
    (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - r
}

fn sd_capsule_v(px: f32, py: f32, cx: f32, cy: f32, hh: f32, r: f32) -> f32 {
    let dx = px - cx;
    let dy = (py - cy).abs() - hh;
    let cl_y = dy.max(0.0);
    (dx * dx + cl_y * cl_y).sqrt() - r
}

fn render_brand_icon_bgra(size: u32) -> Vec<u32> {
    let s = size as usize;
    let mut out = vec![0u32; s * s];
    let c_top = Rgb(56.0, 189.0, 248.0);
    let c_bot = Rgb(79.0, 70.0, 229.0);
    let compact = size <= 32;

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
                    let nx = fx * 2.0 - 1.0;
                    let ny = fy * 2.0 - 1.0;

                    let d_badge = sd_rounded_box(nx, ny, 0.90, 0.90, 0.44);
                    let badge_alpha = 1.0 - smoothstep(-px_step * 0.45, px_step * 0.45, d_badge);
                    if badge_alpha <= 0.001 {
                        continue;
                    }

                    let t_grad = (fx * 0.42 + fy * 0.72).clamp(0.0, 1.0);
                    let mut bg = lerp_rgb(c_top, c_bot, t_grad);

                    let sheen_dist = ((nx + 0.45).powi(2) + (ny + 0.55).powi(2)).sqrt();
                    let sheen = (1.0 - smoothstep(0.0, 1.25, sheen_dist)) * 0.24;
                    bg = lerp_rgb(bg, Rgb(255.0, 255.0, 255.0), sheen);

                    let rim = smoothstep(-0.10, -0.02, d_badge)
                        * (1.0 - smoothstep(-0.02, 0.03, d_badge));
                    bg = lerp_rgb(bg, Rgb(255.0, 255.0, 255.0), rim * 0.26);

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

fn build_multi_res_ico(sizes: &[u32]) -> Vec<u8> {
    let mut entries: Vec<(u32, Vec<u8>)> = Vec::with_capacity(sizes.len());

    for &sz in sizes {
        let pixels = render_brand_icon_bgra(sz);
        let mask_stride = ((sz + 31) / 32) * 4;
        let mask_bytes = (mask_stride * sz) as usize;
        let img_bytes = (sz * sz * 4) as usize;

        let mut blob = Vec::with_capacity(40 + img_bytes + mask_bytes);
        // BITMAPINFOHEADER (40 bytes)
        blob.extend_from_slice(&40u32.to_le_bytes()); // biSize
        blob.extend_from_slice(&(sz as i32).to_le_bytes()); // biWidth
        blob.extend_from_slice(&((sz * 2) as i32).to_le_bytes()); // biHeight (XOR + AND)
        blob.extend_from_slice(&1u16.to_le_bytes()); // biPlanes
        blob.extend_from_slice(&32u16.to_le_bytes()); // biBitCount
        blob.extend_from_slice(&0u32.to_le_bytes()); // biCompression (BI_RGB)
        blob.extend_from_slice(&((img_bytes + mask_bytes) as u32).to_le_bytes()); // biSizeImage
        blob.extend_from_slice(&0i32.to_le_bytes());
        blob.extend_from_slice(&0i32.to_le_bytes());
        blob.extend_from_slice(&0u32.to_le_bytes());
        blob.extend_from_slice(&0u32.to_le_bytes());

        // Bottom-up BGRA pixels
        for y in (0..sz as usize).rev() {
            for x in 0..sz as usize {
                let px = pixels[y * sz as usize + x];
                blob.extend_from_slice(&px.to_le_bytes());
            }
        }
        // Zero AND mask (alpha channel controls transparency)
        blob.resize(blob.len() + mask_bytes, 0);
        entries.push((sz, blob));
    }

    let count = entries.len() as u16;
    let header_size = 6 + (entries.len() * 16);
    let mut ico = Vec::new();
    // ICONDIR
    ico.extend_from_slice(&0u16.to_le_bytes());
    ico.extend_from_slice(&1u16.to_le_bytes());
    ico.extend_from_slice(&count.to_le_bytes());

    let mut offset = header_size as u32;
    for (sz, blob) in &entries {
        let dim = if *sz >= 256 { 0u8 } else { *sz as u8 };
        ico.push(dim); // bWidth
        ico.push(dim); // bHeight
        ico.push(0); // bColorCount
        ico.push(0); // bReserved
        ico.extend_from_slice(&1u16.to_le_bytes()); // wPlanes
        ico.extend_from_slice(&32u16.to_le_bytes()); // wBitCount
        ico.extend_from_slice(&(blob.len() as u32).to_le_bytes()); // dwBytesInRes
        ico.extend_from_slice(&offset.to_le_bytes()); // dwImageOffset
        offset += blob.len() as u32;
    }

    for (_, blob) in entries {
        ico.extend_from_slice(&blob);
    }
    ico
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");

    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let ico_path = out_dir.join("app.ico");
    let rc_path = out_dir.join("app.rc");
    let res_path = out_dir.join("app.res");

    // Generate crisp multi-resolution ICO (16, 24, 32, 48, 64, 128)
    let ico_bytes = build_multi_res_ico(&[16, 24, 32, 48, 64, 128]);
    fs::write(&ico_path, ico_bytes).expect("failed to write app.ico");

    let rc_content = r#"#pragma code_page(65001)
1 ICON "app.ico"

1 VERSIONINFO
FILEVERSION 1,0,0,0
PRODUCTVERSION 1,0,0,0
FILEFLAGSMASK 0x3fL
FILEFLAGS 0x0L
FILEOS 0x40004L
FILETYPE 0x1L
FILESUBTYPE 0x0L
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "080404B0"
        BEGIN
            VALUE "CompanyName", "BlueAudioLink"
            VALUE "FileDescription", "BlueAudioLink 蓝牙音频接收器"
            VALUE "FileVersion", "1.0.0.0"
            VALUE "InternalName", "BlueAudioLink"
            VALUE "OriginalFilename", "BlueAudioLink.exe"
            VALUE "ProductName", "BlueAudioLink"
            VALUE "ProductVersion", "1.0.0.0"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x0804, 1200
    END
END
"#;
    fs::write(&rc_path, rc_content).expect("failed to write app.rc");

    // Compile resource script using Windows SDK rc.exe (available in vcvars64 environment)
    if let Ok(status) = Command::new("rc.exe")
        .arg("/nologo")
        .arg("/fo")
        .arg(&res_path)
        .arg(&rc_path)
        .current_dir(&out_dir)
        .status()
    {
        if status.success() && res_path.exists() {
            println!("cargo:rustc-link-arg-bins={}", res_path.display());
        }
    }
}
