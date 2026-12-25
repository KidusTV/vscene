//! Direct3D 11 device and the one draw call the compositor needs.

use std::sync::{Mutex, MutexGuard};

use anyhow::{anyhow, bail, Context, Result};
use vscene_core::geometry::Rect;
use windows::core::{Interface, PCSTR};
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;

#[derive(Clone)]
pub struct Texture {
    pub raw: ID3D11Texture2D,
    pub srv: ID3D11ShaderResourceView,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone)]
pub struct Target {
    pub texture: Texture,
    pub rtv: ID3D11RenderTargetView,
}

#[derive(Clone, Copy, Default)]
#[repr(u32)]
pub enum Mode {
    #[default]
    Texture = 0,
    Color = 1,
    Blur = 2,
    Pixelate = 3,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Params {
    dst: [f32; 4],
    uv: [f32; 4],
    color: [f32; 4],
    canvas: [f32; 2],
    rotation: [f32; 2],
    texel: [f32; 2],
    opacity: f32,
    mode: u32,
    backdrop: u32,
    pad: [f32; 3],
}

pub struct Quad {
    pub dst: Rect,
    pub uv: Rect,
    pub rotation_deg: f32,
    pub opacity: f32,
    pub mode: Mode,
    /// Straight alpha, used by [`Mode::Color`].
    pub color: [f32; 4],
    pub backdrop: bool,
}

impl Quad {
    pub fn new(dst: Rect) -> Self {
        Self {
            dst,
            uv: Rect { x: 0.0, y: 0.0, w: 1.0, h: 1.0 },
            rotation_deg: 0.0,
            opacity: 1.0,
            mode: Mode::Texture,
            color: [0.0; 4],
            backdrop: false,
        }
    }
}

pub struct Gpu {
    pub device: ID3D11Device,
    /// The immediate context is shared by the engine and the editor. Whoever locks it must set
    /// all the pipeline state it depends on.
    context: Mutex<ID3D11DeviceContext>,
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    params: ID3D11Buffer,
    sampler: ID3D11SamplerState,
    blend: ID3D11BlendState,
    raster: ID3D11RasterizerState,
    pub software: bool,
}

pub fn compile(source: &str, entry: &str, target: &str) -> Result<Vec<u8>> {
    let entry = std::ffi::CString::new(entry)?;
    let target = std::ffi::CString::new(target)?;
    let (mut code, mut errors) = (None, None);
    unsafe {
        let r = D3DCompile(
            source.as_ptr().cast(),
            source.len(),
            PCSTR::null(),
            None,
            None,
            PCSTR(entry.as_ptr().cast()),
            PCSTR(target.as_ptr().cast()),
            0,
            0,
            &mut code,
            Some(&mut errors),
        );
        let bytes =
            |b: &ID3DBlob| std::slice::from_raw_parts(b.GetBufferPointer().cast::<u8>(), b.GetBufferSize()).to_vec();
        if let Err(e) = r {
            let log = errors.as_ref().map(bytes).unwrap_or_default();
            bail!("shader compilation failed: {e} {}", String::from_utf8_lossy(&log));
        }
        Ok(bytes(code.as_ref().context("no shader code")?))
    }
}

fn create_device() -> Result<(ID3D11Device, ID3D11DeviceContext, bool)> {
    let mut last = anyhow!("no Direct3D 11 driver");
    for (driver, software) in [(D3D_DRIVER_TYPE_HARDWARE, false), (D3D_DRIVER_TYPE_WARP, true)] {
        let (mut device, mut context) = (None, None);
        let r = unsafe {
            D3D11CreateDevice(
                None,
                driver,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&[D3D_FEATURE_LEVEL_11_0]),
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )
        };
        match (r, device, context) {
            (Ok(()), Some(d), Some(c)) => return Ok((d, c, software)),
            (Err(e), ..) => last = e.into(),
            _ => {}
        }
    }
    Err(last.context("creating the Direct3D 11 device"))
}

impl Gpu {
    pub fn new() -> Result<Self> {
        let (device, context, software) = create_device()?;
        // Windows Graphics Capture and Direct2D use the device from their own threads.
        unsafe {
            let _ = context.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true);
        }
        let src = include_str!("shader.hlsl");
        let vs_code = compile(src, "vs", "vs_5_0")?;
        let ps_code = compile(src, "ps", "ps_5_0")?;
        let (mut vs, mut ps, mut params, mut sampler, mut blend, mut raster) = (None, None, None, None, None, None);
        unsafe {
            device.CreateVertexShader(&vs_code, None, Some(&mut vs))?;
            device.CreatePixelShader(&ps_code, None, Some(&mut ps))?;
            device.CreateBuffer(
                &D3D11_BUFFER_DESC {
                    ByteWidth: size_of::<Params>() as u32,
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                    ..Default::default()
                },
                None,
                Some(&mut params),
            )?;
            device.CreateSamplerState(
                &D3D11_SAMPLER_DESC {
                    Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                    AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                    MaxLOD: f32::MAX,
                    ..Default::default()
                },
                Some(&mut sampler),
            )?;
            device.CreateBlendState(&premultiplied_blend(), Some(&mut blend))?;
            device.CreateRasterizerState(
                &D3D11_RASTERIZER_DESC {
                    FillMode: D3D11_FILL_SOLID,
                    CullMode: D3D11_CULL_NONE,
                    DepthClipEnable: true.into(),
                    ..Default::default()
                },
                Some(&mut raster),
            )?;
        }
        Ok(Self {
            device,
            context: Mutex::new(context),
            vs: vs.context("vs")?,
            ps: ps.context("ps")?,
            params: params.context("params")?,
            sampler: sampler.context("sampler")?,
            blend: blend.context("blend")?,
            raster: raster.context("raster")?,
            software,
        })
    }

    pub fn context(&self) -> MutexGuard<'_, ID3D11DeviceContext> {
        self.context.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// An error if the device was removed, for example after a driver update or GPU reset.
    pub fn check(&self) -> Result<()> {
        unsafe { self.device.GetDeviceRemovedReason() }.context("GPU device lost")
    }

    /// Creates a BGRA texture. With `mips` it can be filled with [`Gpu::context`] and
    /// `GenerateMips`, which keeps captures readable when they are drawn much smaller.
    pub fn texture(&self, width: u32, height: u32, mips: bool, data: Option<&[u8]>) -> Result<Texture> {
        let mut flags = D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0;
        if data.is_some() {
            flags = D3D11_BIND_SHADER_RESOURCE.0;
        }
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: if mips { 0 } else { 1 },
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: flags as u32,
            CPUAccessFlags: 0,
            MiscFlags: if mips { D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32 } else { 0 },
        };
        let init = data.map(|d| {
            assert_eq!(d.len(), width as usize * height as usize * 4);
            D3D11_SUBRESOURCE_DATA { pSysMem: d.as_ptr().cast(), SysMemPitch: width * 4, SysMemSlicePitch: 0 }
        });
        let (mut raw, mut srv) = (None, None);
        unsafe {
            self.device
                .CreateTexture2D(&desc, init.as_ref().map(|i| i as *const _), Some(&mut raw))
                .with_context(|| format!("creating a {width}x{height} texture"))?;
            let raw: ID3D11Texture2D = raw.context("no texture")?;
            self.device.CreateShaderResourceView(&raw, None, Some(&mut srv))?;
            Ok(Texture { raw, srv: srv.context("no view")?, width, height })
        }
    }

    pub fn target(&self, width: u32, height: u32) -> Result<Target> {
        let texture = self.texture(width, height, false, None)?;
        let rtv = self.rtv(&texture.raw)?;
        Ok(Target { texture, rtv })
    }

    pub fn rtv(&self, raw: &ID3D11Texture2D) -> Result<ID3D11RenderTargetView> {
        let mut rtv = None;
        unsafe { self.device.CreateRenderTargetView(raw, None, Some(&mut rtv))? };
        rtv.context("no render target view")
    }

    /// Binds and clears a render target and sets all state needed by [`Gpu::draw`].
    pub fn begin(&self, ctx: &ID3D11DeviceContext, rtv: &ID3D11RenderTargetView, w: u32, h: u32, clear: [f32; 4]) {
        unsafe {
            ctx.ClearState();
            ctx.OMSetRenderTargets(Some(&[Some(rtv.clone())]), None);
            ctx.ClearRenderTargetView(rtv, &clear);
            ctx.RSSetViewports(Some(&[D3D11_VIEWPORT {
                Width: w as f32,
                Height: h as f32,
                MaxDepth: 1.0,
                ..Default::default()
            }]));
            ctx.RSSetState(&self.raster);
            ctx.OMSetBlendState(&self.blend, None, u32::MAX);
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            ctx.VSSetShader(&self.vs, None);
            ctx.PSSetShader(&self.ps, None);
            ctx.VSSetConstantBuffers(0, Some(&[Some(self.params.clone())]));
            ctx.PSSetConstantBuffers(0, Some(&[Some(self.params.clone())]));
            ctx.PSSetSamplers(0, Some(&[Some(self.sampler.clone())]));
        }
    }

    /// Draws one quad onto the target bound by [`Gpu::begin`], whose size is `canvas`.
    pub fn draw(&self, ctx: &ID3D11DeviceContext, canvas: (u32, u32), texture: Option<&Texture>, q: &Quad) {
        let (sin, cos) = q.rotation_deg.to_radians().sin_cos();
        let canvas = [canvas.0 as f32, canvas.1 as f32];
        let [r, g, b, a] = q.color;
        let params = Params {
            dst: [q.dst.x, q.dst.y, q.dst.w, q.dst.h],
            uv: [q.uv.x, q.uv.y, q.uv.w, q.uv.h],
            color: [r * a, g * a, b * a, a],
            canvas,
            rotation: [cos, sin],
            texel: if q.backdrop { [1.0 / canvas[0], 1.0 / canvas[1]] } else { [q.uv.w / q.dst.w, q.uv.h / q.dst.h] },
            opacity: q.opacity,
            mode: q.mode as u32,
            backdrop: q.backdrop.into(),
            pad: [0.0; 3],
        };
        unsafe {
            ctx.UpdateSubresource(&self.params, 0, None, (&raw const params).cast(), 0, 0);
            ctx.PSSetShaderResources(0, Some(&[texture.map(|t| t.srv.clone())]));
            ctx.Draw(4, 0);
        }
    }

    /// Copies a texture to the CPU as RGBA. Only for snapshots, never on the frame path.
    pub fn read(&self, t: &Texture) -> Result<Vec<u8>> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: t.width,
            Height: t.height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_STAGING,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            ..Default::default()
        };
        let mut out = Vec::with_capacity(t.width as usize * t.height as usize * 4);
        unsafe {
            let mut staging = None;
            self.device.CreateTexture2D(&desc, None, Some(&mut staging))?;
            let staging = staging.context("no staging texture")?;
            let ctx = self.context();
            ctx.CopySubresourceRegion(&staging, 0, 0, 0, 0, &t.raw, 0, None);
            let mut map = D3D11_MAPPED_SUBRESOURCE::default();
            ctx.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
            for y in 0..t.height as usize {
                let row = map.pData.cast::<u8>().add(y * map.RowPitch as usize);
                for px in std::slice::from_raw_parts(row, t.width as usize * 4).as_chunks::<4>().0 {
                    out.extend([px[2], px[1], px[0], px[3]]);
                }
            }
            ctx.Unmap(&staging, 0);
        }
        Ok(out)
    }
}

pub fn premultiplied_blend() -> D3D11_BLEND_DESC {
    let mut desc = D3D11_BLEND_DESC::default();
    desc.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
        BlendEnable: true.into(),
        SrcBlend: D3D11_BLEND_ONE,
        DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
        BlendOp: D3D11_BLEND_OP_ADD,
        SrcBlendAlpha: D3D11_BLEND_ONE,
        DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
        BlendOpAlpha: D3D11_BLEND_OP_ADD,
        RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
    };
    desc
}
