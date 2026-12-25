cbuffer Params : register(b0) {
    float4 dst;      // x, y, width, height in canvas pixels
    float4 uv;       // x, y, width, height in texture coordinates
    float4 color;    // premultiplied
    float2 canvas;
    float2 rotation; // cos, sin
    float2 texel;    // texture coordinates per canvas pixel
    float opacity;
    uint mode;       // 0 texture, 1 color, 2 blur, 3 pixelate
    uint backdrop;   // sample the canvas below the layer instead of a source
    float3 pad;
};

Texture2D image : register(t0);
SamplerState linear_clamp : register(s0);

struct V { float4 pos : SV_Position; float2 uv : TEXCOORD0; };

V vs(uint id : SV_VertexID) {
    float2 t = float2(id & 1, id >> 1);
    float2 d = (t - 0.5) * dst.zw;
    float2 p = dst.xy + dst.zw * 0.5
        + float2(d.x * rotation.x - d.y * rotation.y, d.x * rotation.y + d.y * rotation.x);
    V o;
    o.pos = float4(p.x / canvas.x * 2 - 1, 1 - p.y / canvas.y * 2, 0, 1);
    o.uv = uv.xy + t * uv.zw;
    return o;
}

static const float PIXELATE_BLOCK = 24;
static const float BLUR_STEP = 4;

float4 ps(V i) : SV_Target {
    if (mode == 1) return color * opacity;

    float2 lo = uv.xy, hi = uv.xy + uv.zw;
    float2 p = i.uv;
    if (backdrop) { lo = 0; hi = 1; p = i.pos.xy / canvas; }

    float4 c = 0;
    if (mode == 2) {
        float total = 0;
        [loop] for (int y = -7; y <= 7; y++)
        [loop] for (int x = -7; x <= 7; x++) {
            float w = exp(-(x * x + y * y) / 24.0);
            c += w * image.SampleLevel(linear_clamp, clamp(p + float2(x, y) * BLUR_STEP * texel, lo, hi), 0);
            total += w;
        }
        c /= total;
    } else if (mode == 3) {
        float2 block = PIXELATE_BLOCK * texel;
        float2 origin = floor((p - lo) / block) * block + lo;
        [loop] for (int y = 0; y < 4; y++)
        [loop] for (int x = 0; x < 4; x++)
            c += image.SampleLevel(linear_clamp, clamp(origin + (float2(x, y) + 0.5) / 4 * block, lo, hi), 0);
        c /= 16;
    } else {
        c = image.Sample(linear_clamp, p);
    }
    return c * opacity;
}
