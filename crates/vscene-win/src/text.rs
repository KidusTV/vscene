//! Text rendering with DirectWrite into a Direct3D texture.

use anyhow::Result;
use vscene_core::{parse_color, Align};
use windows::core::{Interface, HSTRING};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Dxgi::IDXGISurface;

use crate::gpu::{Gpu, Texture};

pub struct TextRenderer {
    d2d: ID2D1Factory,
    dwrite: IDWriteFactory,
}

pub struct Style<'a> {
    pub font: &'a str,
    pub size: f32,
    pub color: &'a str,
    pub bold: bool,
    pub align: Align,
}

impl TextRenderer {
    pub fn new() -> Result<Self> {
        unsafe {
            Ok(Self {
                d2d: D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?,
                dwrite: DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?,
            })
        }
    }

    pub fn render(&self, gpu: &Gpu, text: &str, style: &Style, width: u32, height: u32) -> Result<Texture> {
        let texture = gpu.texture(width, height, false, None)?;
        let [r, g, b, a] = parse_color(style.color)?;
        let text: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            let format = self.dwrite.CreateTextFormat(
                &HSTRING::from(style.font),
                None,
                if style.bold { DWRITE_FONT_WEIGHT_BOLD } else { DWRITE_FONT_WEIGHT_NORMAL },
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                style.size,
                &HSTRING::from("en-us"),
            )?;
            format.SetTextAlignment(match style.align {
                Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            })?;
            format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;

            // Direct2D uses the immediate context internally.
            let _ctx = gpu.context();
            let target = self.d2d.CreateDxgiSurfaceRenderTarget(
                &texture.raw.cast::<IDXGISurface>()?,
                &D2D1_RENDER_TARGET_PROPERTIES {
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    dpiX: 96.0,
                    dpiY: 96.0,
                    ..Default::default()
                },
            )?;
            let brush = target.CreateSolidColorBrush(&D2D1_COLOR_F { r, g, b, a }, None)?;
            target.BeginDraw();
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            target.Clear(Some(&D2D1_COLOR_F::default()));
            target.DrawText(
                &text,
                &format,
                &D2D_RECT_F { left: 0.0, top: 0.0, right: width as f32, bottom: height as f32 },
                &brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                DWRITE_MEASURING_MODE_NATURAL,
            );
            target.EndDraw(None, None)?;
        }
        Ok(texture)
    }
}
