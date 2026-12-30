//! Executes a [`Frame`]'s drawing commands with Direct2D, either into a window or into a
//! PNG file. The PNG path is what the tests and the README demo use; it draws with exactly
//! the same code as the live flyout.

use super::com::wide;
use lineout_core::theme::Color;
use lineout_core::ui::{Align, DrawCmd, Frame, Glyph, Rect};
use std::collections::HashMap;
use std::path::Path;
use windows::core::{w, Interface, Result, BOOL, PCWSTR};
use windows::Win32::Foundation::{GENERIC_WRITE, HWND};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_RECT_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Bitmap, ID2D1Factory, ID2D1HwndRenderTarget, ID2D1RenderTarget,
    ID2D1SolidColorBrush, D2D1_ANTIALIAS_MODE_ALIASED, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
    D2D1_BITMAP_PROPERTIES, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_FEATURE_LEVEL_DEFAULT, D2D1_HWND_RENDER_TARGET_PROPERTIES, D2D1_PRESENT_OPTIONS_NONE,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT,
    D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_RENDER_TARGET_USAGE_NONE, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteFontCollection, IDWriteTextFormat,
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_MEASURING_MODE_NATURAL,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
    DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
    DWRITE_WORD_WRAPPING_NO_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatPng, GUID_WICPixelFormat32bppPBGRA,
    IWICImagingFactory, WICBitmapCacheOnLoad, WICBitmapEncoderNoCache,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct FormatKey {
    /// Font size in tenths of a pixel.
    size: u32,
    bold: bool,
    icon: bool,
    align: u8,
}

pub struct Renderer {
    d2d: ID2D1Factory,
    dwrite: IDWriteFactory,
    icon_font: Option<PCWSTR>,
    formats: HashMap<FormatKey, IDWriteTextFormat>,
    /// App key -> square premultiplied BGRA pixels.
    icons: HashMap<String, (u32, Vec<u8>)>,
    /// Icons uploaded to the current render target. Direct2D bitmaps belong to the target
    /// that made them, so this is emptied whenever a new target is created.
    bitmaps: HashMap<String, ID2D1Bitmap>,
}

fn color(c: Color) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: c.r as f32 / 255.0,
        g: c.g as f32 / 255.0,
        b: c.b as f32 / 255.0,
        a: c.a as f32 / 255.0,
    }
}

fn rect(r: &Rect) -> D2D_RECT_F {
    D2D_RECT_F {
        left: r.x,
        top: r.y,
        right: r.x + r.w,
        bottom: r.y + r.h,
    }
}

fn target_properties(software: bool) -> D2D1_RENDER_TARGET_PROPERTIES {
    D2D1_RENDER_TARGET_PROPERTIES {
        r#type: if software {
            D2D1_RENDER_TARGET_TYPE_SOFTWARE
        } else {
            D2D1_RENDER_TARGET_TYPE_DEFAULT
        },
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        // We lay out in physical pixels ourselves, so Direct2D must not scale again.
        dpiX: 96.0,
        dpiY: 96.0,
        usage: D2D1_RENDER_TARGET_USAGE_NONE,
        minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
    }
}

/// Code points shared by Segoe Fluent Icons (Windows 11) and Segoe MDL2 Assets (Windows 10).
fn code_point(glyph: Glyph) -> u16 {
    match glyph {
        Glyph::Volume0 => 0xE992,
        Glyph::Volume1 => 0xE993,
        Glyph::Volume2 => 0xE994,
        Glyph::Volume3 => 0xE995,
        Glyph::VolumeMuted => 0xE74F,
        Glyph::Microphone => 0xE720,
        Glyph::MicrophoneMuted => 0xEC54,
        Glyph::Route => 0xE8AB,
        Glyph::Menu => 0xE712,
    }
}

impl Renderer {
    pub fn new() -> Result<Self> {
        // SAFETY: documented factory creation; both factories are used on this thread only.
        unsafe {
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let icon_font = [w!("Segoe Fluent Icons"), w!("Segoe MDL2 Assets")]
                .into_iter()
                .find(|family| font_exists(&dwrite, *family));
            Ok(Self {
                d2d,
                dwrite,
                icon_font,
                formats: HashMap::new(),
                icons: HashMap::new(),
                bitmaps: HashMap::new(),
            })
        }
    }

    pub fn has_icon(&self, app_key: &str) -> bool {
        self.icons.contains_key(app_key)
    }

    /// Register an app's icon: `size` x `size` premultiplied BGRA pixels.
    pub fn set_icon(&mut self, app_key: &str, size: u32, bgra: &[u8]) {
        if size > 0 && bgra.len() == (size * size * 4) as usize {
            self.icons
                .insert(app_key.to_string(), (size, bgra.to_vec()));
            self.bitmaps.remove(app_key);
        }
    }

    fn bitmap(&mut self, target: &ID2D1RenderTarget, app_key: &str) -> Option<ID2D1Bitmap> {
        if let Some(bitmap) = self.bitmaps.get(app_key) {
            return Some(bitmap.clone());
        }
        let (size, pixels) = self.icons.get(app_key)?;
        let properties = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
        };
        let extent = D2D_SIZE_U {
            width: *size,
            height: *size,
        };
        // SAFETY: `pixels` holds size*size*4 bytes (checked in `set_icon`) and the pitch
        // passed matches; Direct2D copies the data during the call.
        let bitmap = unsafe {
            target.CreateBitmap(
                extent,
                Some(pixels.as_ptr() as *const std::ffi::c_void),
                size * 4,
                &properties,
            )
        }
        .ok()?;
        self.bitmaps.insert(app_key.to_string(), bitmap.clone());
        Some(bitmap)
    }

    /// A render target for a window. Icons are uploaded again for each new target.
    pub fn window_target(
        &mut self,
        hwnd: HWND,
        width: u32,
        height: u32,
    ) -> Result<ID2D1HwndRenderTarget> {
        self.bitmaps.clear();
        let properties = D2D1_HWND_RENDER_TARGET_PROPERTIES {
            hwnd,
            pixelSize: D2D_SIZE_U { width, height },
            presentOptions: D2D1_PRESENT_OPTIONS_NONE,
        };
        // SAFETY: `hwnd` is a live window owned by this thread.
        unsafe {
            self.d2d
                .CreateHwndRenderTarget(&target_properties(false), &properties)
        }
    }

    fn format(
        &mut self,
        size: f32,
        bold: bool,
        icon: bool,
        align: Align,
    ) -> Result<IDWriteTextFormat> {
        let key = FormatKey {
            size: (size * 10.0).round().max(10.0) as u32,
            bold,
            icon,
            align: align as u8,
        };
        if let Some(format) = self.formats.get(&key) {
            return Ok(format.clone());
        }
        let family = if icon {
            self.icon_font.unwrap_or(w!("Segoe UI"))
        } else {
            w!("Segoe UI")
        };
        let weight = if bold {
            DWRITE_FONT_WEIGHT_SEMI_BOLD
        } else {
            DWRITE_FONT_WEIGHT_NORMAL
        };
        // SAFETY: plain DirectWrite calls with static strings.
        let format = unsafe {
            let format = self.dwrite.CreateTextFormat(
                family,
                None,
                weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                key.size as f32 / 10.0,
                w!(""),
            )?;
            format.SetTextAlignment(match align {
                Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            })?;
            format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            if !icon {
                let trimming = DWRITE_TRIMMING {
                    granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                    delimiter: 0,
                    delimiterCount: 0,
                };
                let sign = self.dwrite.CreateEllipsisTrimmingSign(&format)?;
                format.SetTrimming(&trimming, &sign)?;
            }
            format
        };
        self.formats.insert(key, format.clone());
        Ok(format)
    }

    /// Draw a whole frame. The caller handles `D2DERR_RECREATE_TARGET` by making a new target.
    pub fn draw(&mut self, target: &ID2D1RenderTarget, frame: &Frame) -> Result<()> {
        // SAFETY: Direct2D drawing between BeginDraw and EndDraw on a target owned by this
        // thread; every pointer passed refers to a local that outlives the call.
        unsafe {
            target.BeginDraw();
            target.Clear(Some(&D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            }));
            let brush: ID2D1SolidColorBrush =
                target.CreateSolidColorBrush(&D2D1_COLOR_F::default(), None)?;
            let mut clips = 0usize;
            for cmd in &frame.cmds {
                match cmd {
                    DrawCmd::Fill {
                        rect: r,
                        radius,
                        color: c,
                    } => {
                        brush.SetColor(&color(*c));
                        if *radius > 0.0 {
                            let rounded = D2D1_ROUNDED_RECT {
                                rect: rect(r),
                                radiusX: *radius,
                                radiusY: *radius,
                            };
                            target.FillRoundedRectangle(&rounded, &brush);
                        } else {
                            target.FillRectangle(&rect(r), &brush);
                        }
                    }
                    DrawCmd::Text {
                        rect: r,
                        text,
                        size,
                        bold,
                        color: c,
                        align,
                    } => {
                        let format = self.format(*size, *bold, false, *align)?;
                        brush.SetColor(&color(*c));
                        let text: Vec<u16> = text.encode_utf16().collect();
                        target.DrawText(
                            &text,
                            &format,
                            &rect(r),
                            &brush,
                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                            DWRITE_MEASURING_MODE_NATURAL,
                        );
                    }
                    DrawCmd::Icon {
                        rect: r,
                        glyph,
                        size,
                        color: c,
                    } => {
                        if self.icon_font.is_some() {
                            let format = self.format(*size, false, true, Align::Center)?;
                            brush.SetColor(&color(*c));
                            let text = [code_point(*glyph)];
                            target.DrawText(
                                &text,
                                &format,
                                &rect(r),
                                &brush,
                                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                                DWRITE_MEASURING_MODE_NATURAL,
                            );
                        }
                    }
                    DrawCmd::AppIcon {
                        rect: r,
                        key,
                        opacity,
                    } => {
                        if let Some(bitmap) = self.bitmap(target, key) {
                            target.DrawBitmap(
                                &bitmap,
                                Some(&rect(r)),
                                *opacity,
                                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                                None,
                            );
                        }
                    }
                    DrawCmd::PushClip(r) => {
                        target.PushAxisAlignedClip(&rect(r), D2D1_ANTIALIAS_MODE_ALIASED);
                        clips += 1;
                    }
                    DrawCmd::PopClip => {
                        if clips > 0 {
                            target.PopAxisAlignedClip();
                            clips -= 1;
                        }
                    }
                }
            }
            for _ in 0..clips {
                target.PopAxisAlignedClip();
            }
            target.EndDraw(None, None)
        }
    }

    /// Rasterise a frame to a PNG file, without a window.
    pub fn png(&mut self, frame: &Frame, path: &Path) -> Result<()> {
        let (width, height) = (frame.width.max(1.0) as u32, frame.height.max(1.0) as u32);
        let file = wide(&path.to_string_lossy());
        // SAFETY: plain WIC and Direct2D calls on this thread; out parameters are locals.
        unsafe {
            let wic: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let bitmap = wic.CreateBitmap(
                width,
                height,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapCacheOnLoad,
            )?;
            let target = self
                .d2d
                .CreateWicBitmapRenderTarget(&bitmap, &target_properties(true))?;
            self.bitmaps.clear();
            let drawn = self.draw(&target, frame);
            self.bitmaps.clear();
            drawn?;
            drop(target);

            let stream = wic.CreateStream()?;
            stream.InitializeFromFilename(PCWSTR(file.as_ptr()), GENERIC_WRITE.0)?;
            let encoder = wic.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
            encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
            let mut encoded = None;
            encoder.CreateNewFrame(&mut encoded, std::ptr::null_mut())?;
            let encoded = encoded.ok_or_else(windows::core::Error::from_thread)?;
            encoded.Initialize(None)?;
            encoded.SetSize(width, height)?;
            let mut pixel_format = GUID_WICPixelFormat32bppPBGRA;
            encoded.SetPixelFormat(&mut pixel_format)?;
            encoded.WriteSource(&bitmap, std::ptr::null())?;
            encoded.Commit()?;
            encoder.Commit()
        }
    }
}

/// Resize a window target after the flyout changed height.
pub fn resize(target: &ID2D1HwndRenderTarget, width: u32, height: u32) -> Result<()> {
    // SAFETY: plain Direct2D call.
    unsafe { target.Resize(&D2D_SIZE_U { width, height }) }
}

/// Upcast used by the flyout so one `draw` serves both kinds of target.
pub fn as_render_target(target: &ID2D1HwndRenderTarget) -> Result<ID2D1RenderTarget> {
    target.cast()
}

fn font_exists(dwrite: &IDWriteFactory, family: PCWSTR) -> bool {
    // SAFETY: out parameters are locals; a missing collection reads as "no such font".
    unsafe {
        let mut collection: Option<IDWriteFontCollection> = None;
        if dwrite
            .GetSystemFontCollection(&mut collection, false)
            .is_err()
        {
            return false;
        }
        let Some(collection) = collection else {
            return false;
        };
        let (mut index, mut exists) = (0u32, BOOL(0));
        collection
            .FindFamilyName(family, &mut index, &mut exists)
            .is_ok()
            && exists.as_bool()
    }
}
