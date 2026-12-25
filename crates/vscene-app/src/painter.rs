//! Draws egui output with the engine's Direct3D device, so the live preview needs no copies.

use std::collections::HashMap;
use std::sync::Arc;

use anyhow::{Context, Result};
use egui::epaint::{ImageDelta, Primitive, Vertex};
use egui::{ColorImage, ImageData, TextureId};
use vscene_win::gpu::{compile, premultiplied_blend, Gpu, Texture};
use vscene_win::output::create_swapchain;
use vscene_win::windows::core::s;
use vscene_win::windows::Win32::Foundation::{HWND, RECT};
use vscene_win::windows::Win32::Graphics::Direct3D::*;
use vscene_win::windows::Win32::Graphics::Direct3D11::*;
use vscene_win::windows::Win32::Graphics::Dxgi::Common::*;
use vscene_win::windows::Win32::Graphics::Dxgi::*;

const SHADER: &str = r"
cbuffer Screen : register(b0) { float2 size; float2 pad; };
Texture2D image : register(t0);
SamplerState smp : register(s0);
struct V { float4 pos : SV_Position; float2 uv : TEXCOORD0; float4 color : COLOR0; };
V vs(float2 pos : POSITION, float2 uv : TEXCOORD0, float4 color : COLOR0) {
    V o;
    o.pos = float4(pos.x / size.x * 2 - 1, 1 - pos.y / size.y * 2, 0, 1);
    o.uv = uv; o.color = color;
    return o;
}
float4 ps(V i) : SV_Target { return i.color * image.Sample(smp, i.uv); }
";

pub struct Painter {
    pub gpu: Arc<Gpu>,
    hwnd: HWND,
    swapchain: Option<IDXGISwapChain1>,
    rtv: Option<ID3D11RenderTargetView>,
    size: (u32, u32),
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    layout: ID3D11InputLayout,
    screen: ID3D11Buffer,
    sampler: ID3D11SamplerState,
    blend: ID3D11BlendState,
    raster: ID3D11RasterizerState,
    vertices: Option<(ID3D11Buffer, usize)>,
    indices: Option<(ID3D11Buffer, usize)>,
    textures: HashMap<TextureId, Texture>,
}

/// CPU copies of egui's own textures, which outlive a lost GPU device.
#[derive(Default)]
pub struct TextureStore {
    images: HashMap<TextureId, ColorImage>,
    dirty: Vec<TextureId>,
}

impl TextureStore {
    pub fn update(&mut self, delta: &[(TextureId, ImageDelta)]) {
        for (id, d) in delta {
            let part = match &d.image {
                ImageData::Color(c) => (**c).clone(),
                ImageData::Font(f) => ColorImage { size: f.size, pixels: f.srgba_pixels(None).collect() },
            };
            match (d.pos, self.images.get_mut(id)) {
                (Some([x, y]), Some(whole)) => {
                    for row in 0..part.size[1] {
                        let to = (y + row) * whole.size[0] + x;
                        let from = row * part.size[0];
                        whole.pixels[to..to + part.size[0]].copy_from_slice(&part.pixels[from..from + part.size[0]]);
                    }
                }
                _ => {
                    self.images.insert(*id, part);
                }
            }
            self.dirty.push(*id);
        }
    }

    pub fn free(&mut self, ids: &[TextureId]) {
        for id in ids {
            self.images.remove(id);
        }
    }

    pub fn invalidate(&mut self) {
        self.dirty = self.images.keys().copied().collect();
    }
}

fn bytes<T>(v: &[T]) -> &[u8] {
    // Only used with plain-old-data vertices and indices.
    unsafe { std::slice::from_raw_parts(v.as_ptr().cast(), size_of_val(v)) }
}

impl Painter {
    pub fn new(gpu: Arc<Gpu>, hwnd: HWND) -> Result<Self> {
        let vs_code = compile(SHADER, "vs", "vs_5_0")?;
        let ps_code = compile(SHADER, "ps", "ps_5_0")?;
        let element = |name, format, offset| D3D11_INPUT_ELEMENT_DESC {
            SemanticName: name,
            Format: format,
            AlignedByteOffset: offset,
            InputSlotClass: D3D11_INPUT_PER_VERTEX_DATA,
            ..Default::default()
        };
        let elements = [
            element(s!("POSITION"), DXGI_FORMAT_R32G32_FLOAT, 0),
            element(s!("TEXCOORD"), DXGI_FORMAT_R32G32_FLOAT, 8),
            element(s!("COLOR"), DXGI_FORMAT_R8G8B8A8_UNORM, 16),
        ];
        let d = gpu.device.clone();
        let (mut vs, mut ps, mut layout, mut screen, mut sampler, mut blend, mut raster) =
            (None, None, None, None, None, None, None);
        unsafe {
            d.CreateVertexShader(&vs_code, None, Some(&mut vs))?;
            d.CreatePixelShader(&ps_code, None, Some(&mut ps))?;
            d.CreateInputLayout(&elements, &vs_code, Some(&mut layout))?;
            let desc = D3D11_BUFFER_DESC {
                ByteWidth: 16,
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                ..Default::default()
            };
            d.CreateBuffer(&desc, None, Some(&mut screen))?;
            let desc = D3D11_SAMPLER_DESC {
                Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                MaxLOD: f32::MAX,
                ..Default::default()
            };
            d.CreateSamplerState(&desc, Some(&mut sampler))?;
            d.CreateBlendState(&premultiplied_blend(), Some(&mut blend))?;
            let desc = D3D11_RASTERIZER_DESC {
                FillMode: D3D11_FILL_SOLID,
                CullMode: D3D11_CULL_NONE,
                DepthClipEnable: true.into(),
                ScissorEnable: true.into(),
                ..Default::default()
            };
            d.CreateRasterizerState(&desc, Some(&mut raster))?;
        }
        Ok(Self {
            gpu,
            hwnd,
            swapchain: None,
            rtv: None,
            size: (0, 0),
            vs: vs.context("vs")?,
            ps: ps.context("ps")?,
            layout: layout.context("layout")?,
            screen: screen.context("buffer")?,
            sampler: sampler.context("sampler")?,
            blend: blend.context("blend")?,
            raster: raster.context("raster")?,
            vertices: None,
            indices: None,
            textures: HashMap::new(),
        })
    }

    fn upload(&mut self, store: &mut TextureStore) -> Result<()> {
        self.textures.retain(|id, _| store.images.contains_key(id));
        for id in std::mem::take(&mut store.dirty) {
            let Some(image) = store.images.get(&id) else { continue };
            let bgra: Vec<u8> = image.pixels.iter().flat_map(|p| [p.b(), p.g(), p.r(), p.a()]).collect();
            let texture = self.gpu.texture(image.size[0] as u32, image.size[1] as u32, false, Some(&bgra))?;
            self.textures.insert(id, texture);
        }
        Ok(())
    }

    /// Grows a dynamic buffer if needed and fills it.
    fn fill(
        gpu: &Gpu,
        ctx: &ID3D11DeviceContext,
        slot: &mut Option<(ID3D11Buffer, usize)>,
        bind: D3D11_BIND_FLAG,
        data: &[u8],
    ) -> Result<ID3D11Buffer> {
        if slot.as_ref().is_none_or(|(_, capacity)| *capacity < data.len()) {
            let capacity = data.len().next_power_of_two().max(65536);
            let desc = D3D11_BUFFER_DESC {
                ByteWidth: capacity as u32,
                Usage: D3D11_USAGE_DYNAMIC,
                BindFlags: bind.0 as u32,
                CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
                ..Default::default()
            };
            let mut buffer = None;
            unsafe { gpu.device.CreateBuffer(&desc, None, Some(&mut buffer))? };
            *slot = Some((buffer.context("buffer")?, capacity));
        }
        let buffer = slot.as_ref().context("buffer")?.0.clone();
        unsafe {
            let mut map = D3D11_MAPPED_SUBRESOURCE::default();
            ctx.Map(&buffer, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut map))?;
            std::ptr::copy_nonoverlapping(data.as_ptr(), map.pData.cast(), data.len());
            ctx.Unmap(&buffer, 0);
        }
        Ok(buffer)
    }

    pub fn paint(
        &mut self,
        size: (u32, u32),
        pixels_per_point: f32,
        primitives: &[egui::ClippedPrimitive],
        store: &mut TextureStore,
        preview: Option<(TextureId, Texture)>,
    ) -> Result<()> {
        if size.0 == 0 || size.1 == 0 {
            return Ok(());
        }
        self.upload(store)?;
        let (mut vertices, mut indices): (Vec<Vertex>, Vec<u32>) = (Vec::new(), Vec::new());
        for p in primitives {
            if let Primitive::Mesh(m) = &p.primitive {
                vertices.extend_from_slice(&m.vertices);
                indices.extend_from_slice(&m.indices);
            }
        }
        let gpu = self.gpu.clone();
        let ctx = gpu.context();
        unsafe {
            if self.swapchain.is_none() {
                self.swapchain = Some(create_swapchain(&gpu, self.hwnd, size)?);
            } else if size != self.size {
                self.rtv = None;
                ctx.ClearState();
                let chain = self.swapchain.as_ref().context("swapchain")?;
                chain.ResizeBuffers(0, size.0, size.1, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(0))?;
            }
            self.size = size;
            let chain = self.swapchain.as_ref().context("swapchain")?;
            if self.rtv.is_none() {
                self.rtv = Some(gpu.rtv(&chain.GetBuffer(0)?)?);
            }
            ctx.ClearState();
            ctx.OMSetRenderTargets(Some(std::slice::from_ref(&self.rtv)), None);
            ctx.ClearRenderTargetView(self.rtv.as_ref().context("rtv")?, &[0.1, 0.1, 0.1, 1.0]);
            if !indices.is_empty() {
                let vb = Self::fill(&gpu, &ctx, &mut self.vertices, D3D11_BIND_VERTEX_BUFFER, bytes(&vertices))?;
                let ib = Self::fill(&gpu, &ctx, &mut self.indices, D3D11_BIND_INDEX_BUFFER, bytes(&indices))?;
                let screen = [size.0 as f32 / pixels_per_point, size.1 as f32 / pixels_per_point, 0.0f32, 0.0];
                ctx.UpdateSubresource(&self.screen, 0, None, screen.as_ptr().cast(), 0, 0);
                ctx.RSSetViewports(Some(&[D3D11_VIEWPORT {
                    Width: size.0 as f32,
                    Height: size.1 as f32,
                    MaxDepth: 1.0,
                    ..Default::default()
                }]));
                ctx.RSSetState(&self.raster);
                ctx.OMSetBlendState(&self.blend, None, u32::MAX);
                ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
                ctx.IASetInputLayout(&self.layout);
                ctx.IASetVertexBuffers(0, 1, Some(&Some(vb)), Some(&(size_of::<Vertex>() as u32)), Some(&0));
                ctx.IASetIndexBuffer(&ib, DXGI_FORMAT_R32_UINT, 0);
                ctx.VSSetShader(&self.vs, None);
                ctx.PSSetShader(&self.ps, None);
                ctx.VSSetConstantBuffers(0, Some(&[Some(self.screen.clone())]));
                ctx.PSSetSamplers(0, Some(&[Some(self.sampler.clone())]));
            }
            let (mut first, mut base) = (0u32, 0i32);
            for p in primitives {
                let Primitive::Mesh(m) = &p.primitive else { continue };
                let texture = match &preview {
                    Some((id, t)) if *id == m.texture_id => Some(t),
                    _ => self.textures.get(&m.texture_id),
                };
                let r = p.clip_rect;
                let px = |v: f32, max: u32| (v * pixels_per_point).round().clamp(0.0, max as f32) as i32;
                let clip = RECT {
                    left: px(r.min.x, size.0),
                    top: px(r.min.y, size.1),
                    right: px(r.max.x, size.0),
                    bottom: px(r.max.y, size.1),
                };
                if let Some(t) = texture.filter(|_| clip.right > clip.left && clip.bottom > clip.top) {
                    ctx.RSSetScissorRects(Some(&[clip]));
                    ctx.PSSetShaderResources(0, Some(&[Some(t.srv.clone())]));
                    ctx.DrawIndexed(m.indices.len() as u32, first, base);
                }
                first += m.indices.len() as u32;
                base += m.vertices.len() as i32;
            }
            ctx.ClearState();
            chain.Present(0, DXGI_PRESENT(0)).ok()?;
        }
        Ok(())
    }
}
