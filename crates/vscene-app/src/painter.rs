//! Draws egui output with the engine's Direct3D device, so the live preview needs no copies.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use anyhow::{Context, Result};
use egui::epaint::{ImageDelta, Primitive, Vertex};
use egui::{ColorImage, ImageData, TextureId};
use vscene_win::gpu::{compile, premultiplied_blend, Gpu, Target, Texture};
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

// Smooth enlargement of the tiny glow picture (cubic B-spline in four samples), with a little noise
// so that dark gradients show no bands.
float4 ps_glow(V i) : SV_Target {
    float2 dim; image.GetDimensions(dim.x, dim.y);
    float2 p = i.uv * dim - 0.5;
    float2 f = frac(p); p -= f;
    float2 a = (1 - f) * (1 - f) * (1 - f) / 6;
    float2 b = (4 - 6 * f * f + 3 * f * f * f) / 6;
    float2 d = f * f * f / 6;
    float2 c = 1 - a - b - d;
    float2 g0 = a + b, g1 = c + d;
    float2 h0 = (p - 0.5 + b / g0) / dim, h1 = (p + 1.5 + d / g1) / dim;
    float3 col = g0.y * (g0.x * image.Sample(smp, h0).rgb + g1.x * image.Sample(smp, float2(h1.x, h0.y)).rgb)
               + g1.y * (g0.x * image.Sample(smp, float2(h0.x, h1.y)).rgb + g1.x * image.Sample(smp, h1).rgb);
    float noise = frac(52.9829189 * frac(dot(i.pos.xy, float2(0.06711056, 0.00583715))));
    return float4(col * i.color.rgb + (noise - 0.5) / 255, 1);
}

struct F { float4 pos : SV_Position; float2 uv : TEXCOORD0; };
F vs_full(uint id : SV_VertexID) {
    F o; o.uv = float2((id << 1) & 2, id & 2);
    o.pos = float4(o.uv * float2(2, -2) + float2(-1, 1), 0, 1);
    return o;
}
float4 ps_copy(F i) : SV_Target { return float4(image.Sample(smp, i.uv).rgb, 1); }
// Wide blur of a small mip level. The alpha makes the light follow the picture softly.
float4 ps_blur(F i) : SV_Target {
    float3 sum = 0; float total = 0;
    for (int y = -3; y <= 3; y++) for (int x = -3; x <= 3; x++) {
        float w = exp(-(x * x + y * y) / 6.0);
        sum += w * image.SampleLevel(smp, i.uv + float2(x, y) * float2(0.05, 0.07), 4).rgb; total += w;
    }
    return float4(sum / total, 1) * 0.12;
}
";

/// The blurred picture behind the editor. Paint it with this texture id.
pub const GLOW: TextureId = TextureId::User(2);
const GLOW_SIZE: (u32, u32) = (32, 18);
/// Longest side of the small scene pictures.
const THUMB: f32 = 480.0;

/// What [`Painter::paint`] shows besides egui's own textures.
pub struct Live<'a> {
    /// The current picture, drawn wherever egui uses the given id.
    pub picture: Option<(TextureId, Texture)>,
    /// Keep a small copy of the picture under this id.
    pub remember: Option<TextureId>,
    /// Small copies that are still needed.
    pub thumbs: &'a HashSet<TextureId>,
}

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
    vs_full: ID3D11VertexShader,
    ps_glow: ID3D11PixelShader,
    ps_copy: ID3D11PixelShader,
    ps_blur: ID3D11PixelShader,
    glow: Target,
    thumbs: HashMap<TextureId, Target>,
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

/// Uses floats, because small steps towards a color would get stuck when rounded to 8 bits.
fn glow_target(gpu: &Gpu) -> Result<Target> {
    let (width, height) = GLOW_SIZE;
    let desc = D3D11_TEXTURE2D_DESC {
        Width: width,
        Height: height,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_R16G16B16A16_FLOAT,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32,
        ..Default::default()
    };
    let (mut raw, mut srv) = (None, None);
    unsafe { gpu.device.CreateTexture2D(&desc, None, Some(&mut raw))? };
    let raw: ID3D11Texture2D = raw.context("glow texture")?;
    unsafe { gpu.device.CreateShaderResourceView(&raw, None, Some(&mut srv))? };
    let rtv = gpu.rtv(&raw)?;
    Ok(Target { texture: Texture { raw, srv: srv.context("glow view")?, width, height }, rtv })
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
        let pixel = |entry| {
            let code = compile(SHADER, entry, "ps_5_0")?;
            let mut shader = None;
            unsafe { d.CreatePixelShader(&code, None, Some(&mut shader))? };
            shader.context("pixel shader")
        };
        let (ps_glow, ps_copy, ps_blur) = (pixel("ps_glow")?, pixel("ps_copy")?, pixel("ps_blur")?);
        let full_code = compile(SHADER, "vs_full", "vs_5_0")?;
        let mut vs_full = None;
        unsafe { d.CreateVertexShader(&full_code, None, Some(&mut vs_full))? };
        let glow = glow_target(&gpu)?;
        unsafe { gpu.context().ClearRenderTargetView(&glow.rtv, &[0.05, 0.05, 0.07, 1.0]) };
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
            vs_full: vs_full.context("vs")?,
            ps_glow,
            ps_copy,
            ps_blur,
            glow,
            thumbs: HashMap::new(),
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

    /// All small copies with their width divided by their height.
    pub fn thumbs(&self) -> HashMap<TextureId, f32> {
        let aspect = |t: &Texture| t.width as f32 / t.height as f32;
        self.thumbs.iter().map(|(id, t)| (*id, aspect(&t.texture))).collect()
    }

    /// Draws one texture over a whole target.
    fn cover(&self, ctx: &ID3D11DeviceContext, target: &Target, source: &Texture, ps: &ID3D11PixelShader) {
        let (w, h) = (target.texture.width, target.texture.height);
        unsafe {
            ctx.ClearState();
            ctx.OMSetRenderTargets(Some(&[Some(target.rtv.clone())]), None);
            let view = D3D11_VIEWPORT { Width: w as f32, Height: h as f32, MaxDepth: 1.0, ..Default::default() };
            ctx.RSSetViewports(Some(&[view]));
            ctx.RSSetState(&self.raster);
            ctx.RSSetScissorRects(Some(&[RECT { left: 0, top: 0, right: w as i32, bottom: h as i32 }]));
            ctx.OMSetBlendState(&self.blend, None, u32::MAX);
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            ctx.VSSetShader(&self.vs_full, None);
            ctx.PSSetShader(ps, None);
            ctx.PSSetSamplers(0, Some(&[Some(self.sampler.clone())]));
            ctx.PSSetShaderResources(0, Some(&[Some(source.srv.clone())]));
            ctx.Draw(3, 0);
            ctx.ClearState();
        }
    }

    /// Updates the small copy of the picture and the light behind the editor.
    fn follow(&mut self, ctx: &ID3D11DeviceContext, live: &Live) -> Result<()> {
        self.thumbs.retain(|id, _| live.thumbs.contains(id));
        let (Some((_, picture)), Some(id)) = (&live.picture, live.remember) else { return Ok(()) };
        let (w, h) = (picture.width as f32, picture.height as f32);
        let scale = (THUMB / w.max(h)).min(1.0);
        let size = (((w * scale) as u32).max(1), ((h * scale) as u32).max(1));
        if !self.thumbs.get(&id).is_some_and(|t| (t.texture.width, t.texture.height) == size) {
            let texture = self.gpu.texture(size.0, size.1, true, None)?;
            let rtv = self.gpu.rtv(&texture.raw)?;
            self.thumbs.insert(id, Target { texture, rtv });
        }
        let thumb = &self.thumbs[&id];
        self.cover(ctx, thumb, picture, &self.ps_copy);
        unsafe { ctx.GenerateMips(&thumb.texture.srv) };
        self.cover(ctx, &self.glow, &thumb.texture, &self.ps_blur);
        Ok(())
    }

    pub fn paint(
        &mut self,
        size: (u32, u32),
        pixels_per_point: f32,
        primitives: &[egui::ClippedPrimitive],
        store: &mut TextureStore,
        live: Live,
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
        self.follow(&ctx, &live)?;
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
            ctx.ClearRenderTargetView(self.rtv.as_ref().context("rtv")?, &[0.047, 0.051, 0.071, 1.0]);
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
                let id = m.texture_id;
                let texture = match &live.picture {
                    Some((picture, t)) if *picture == id => Some(t),
                    _ if id == GLOW => Some(&self.glow.texture),
                    _ => self.textures.get(&id).or_else(|| self.thumbs.get(&id).map(|t| &t.texture)),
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
                    ctx.PSSetShader(if id == GLOW { &self.ps_glow } else { &self.ps }, None);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_light_follows_the_picture_and_costs_little() {
        let gpu = Arc::new(Gpu::new().unwrap());
        let mut painter = Painter::new(gpu.clone(), HWND::default()).unwrap();
        let picture = gpu.target(1920, 1080).unwrap();
        // BGRA: strong blue, some green, little red.
        unsafe { gpu.context().ClearRenderTargetView(&picture.rtv, &[0.2, 0.4, 0.8, 1.0]) };
        let id = TextureId::User(16);
        let thumbs = HashSet::from([id]);
        let live =
            Live { picture: Some((TextureId::User(1), picture.texture.clone())), remember: Some(id), thumbs: &thumbs };
        let start = std::time::Instant::now();
        for _ in 0..90 {
            painter.follow(&gpu.context(), &live).unwrap();
        }
        let near = |pixel: &[u8]| pixel.iter().zip([51u8, 102, 204]).all(|(a, b)| a.abs_diff(b) <= 2);
        // Reading waits for the GPU, so the time covers the drawing as well.
        let copy = gpu.target(GLOW_SIZE.0, GLOW_SIZE.1).unwrap();
        painter.cover(&gpu.context(), &copy, &painter.glow.texture, &painter.ps_copy);
        let glow = gpu.read(&copy.texture).unwrap();
        println!("light and scene picture: {:.3} ms per frame", start.elapsed().as_secs_f64() * 1000.0 / 90.0);
        assert!(glow.chunks(4).all(near), "{:?}", &glow[..4]);
        let thumb = &painter.thumbs[&id].texture;
        assert_eq!((thumb.width, thumb.height), (480, 270));
        assert_eq!(painter.thumbs()[&id], 480.0 / 270.0);

        // Pictures of deleted scenes are dropped, and a paused output changes nothing.
        let live = Live { picture: live.picture, remember: None, thumbs: &HashSet::new() };
        painter.follow(&gpu.context(), &live).unwrap();
        assert!(painter.thumbs().is_empty());
    }
}
