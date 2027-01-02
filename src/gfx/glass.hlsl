// Wapples glass. Everything targets shader model 4.0 so it runs on any Direct3D 10-class GPU
// and on the software rasteriser.

struct V { float4 pos : SV_Position; float2 uv : TEXCOORD0; };

V vs_full(uint id : SV_VertexID)
{
    V o;
    o.uv = float2((id << 1) & 2, id & 2);
    o.pos = float4(o.uv * float2(2, -2) + float2(-1, 1), 0, 1);
    return o;
}

Texture2D t0 : register(t0);
Texture2D t1 : register(t1);
SamplerState lin : register(s0);

// ---- Blur: dual-filter pyramid. Wide and smooth for a handful of taps. ----

cbuffer Blur : register(b0) { float2 halfTexel; float spread; float pad0; };

float4 ps_down(V i) : SV_Target
{
    float2 h = halfTexel * spread;
    float4 s = t0.Sample(lin, i.uv) * 4;
    s += t0.Sample(lin, i.uv - h);
    s += t0.Sample(lin, i.uv + h);
    s += t0.Sample(lin, i.uv + float2(h.x, -h.y));
    s += t0.Sample(lin, i.uv - float2(h.x, -h.y));
    return s / 8;
}

float4 ps_up(V i) : SV_Target
{
    float2 h = halfTexel * spread;
    float4 s = t0.Sample(lin, i.uv + float2(-h.x * 2, 0));
    s += t0.Sample(lin, i.uv + float2(-h.x, h.y)) * 2;
    s += t0.Sample(lin, i.uv + float2(0, h.y * 2));
    s += t0.Sample(lin, i.uv + float2(h.x, h.y)) * 2;
    s += t0.Sample(lin, i.uv + float2(h.x * 2, 0));
    s += t0.Sample(lin, i.uv + float2(h.x, -h.y)) * 2;
    s += t0.Sample(lin, i.uv + float2(0, -h.y * 2));
    s += t0.Sample(lin, i.uv + float2(-h.x, -h.y)) * 2;
    return s / 12;
}

// ---- Glass ----

cbuffer Glass : register(b0)
{
    float4 uvMap;     // xy: this surface's origin inside the plate, px. zw: 1 / plate size.
    float4 tint;      // rgb, amount
    float4 lens;      // bezel px, thickness px, dispersion, frost
    float4 light;     // direction xy, specular, rim width px
    float4 tone;      // saturation, brightness, 1 if there is a plate and 2 to let through what is behind, inner glow
    float4 shade;     // shadow sigma px, shadow alpha, shadow drop px, opacity
    float4 misc;      // merge radius px, shape count, dark outline, unused
    float4 rects[16]; // centre xy, half size xy
    float4 props[16]; // corner radius, corner power, presence, unused
};

// Signed distance to a box whose corners follow |x|^n + |y|^n = r^n, with its gradient.
float3 boxDistance(float2 p, float4 r, float rad, float n)
{
    float2 rel = p - r.xy;
    float2 s = float2(rel.x < 0 ? -1 : 1, rel.y < 0 ? -1 : 1);
    float2 q = abs(rel) - r.zw + rad;
    float d;
    float2 g;
    if (q.x > 0 && q.y > 0)
    {
        float l = pow(pow(q.x, n) + pow(q.y, n), 1 / n);
        g = float2(pow(q.x / l, n - 1), pow(q.y / l, n - 1));
        float m = max(length(g), 0.001);
        d = (l - rad) / m;
        g /= m;
    }
    else if (q.x > q.y) { d = q.x - rad; g = float2(1, 0); }
    else                { d = q.y - rad; g = float2(0, 1); }
    return float3(d, g * s);
}

float3 scene(float2 p, out float presence, out float bezelCap)
{
    float3 a = boxDistance(p, rects[0], props[0].x, props[0].y);
    presence = props[0].z;
    bezelCap = max(props[0].x, 4);
    float k = max(misc.x, 0.001);
    int n = (int)misc.y;
    [loop] for (int i = 1; i < n; i++)
    {
        float3 b = boxDistance(p, rects[i], props[i].x, props[i].y);
        // Smooth union: near each other, surfaces pull together like droplets.
        float h = saturate(0.5 + 0.5 * (b.x - a.x) / k);
        a = float3(lerp(b.x, a.x, h) - k * h * (1 - h), lerp(b.yz, a.yz, h));
        presence = lerp(props[i].z, presence, h);
        bezelCap = lerp(max(props[i].x, 4), bezelCap, h);
    }
    float m = max(length(a.yz), 0.001);
    return float3(a.x, a.yz / m);
}

float noise(float2 p) { return frac(52.9829189 * frac(dot(p, float2(0.06711056, 0.00583715)))) - 0.5; }

float4 ps_glass(V i) : SV_Target
{
    float2 p = i.pos.xy;
    float presence, cap;
    float3 s = scene(p, presence, cap);
    float d = s.x;
    float2 g = s.yz;

    float inside = saturate(0.5 - d);
    float under = 0;
    [branch] if (inside < 1)
    {
        // The shadow falls from a copy of the shape lowered a little. Distance is continuous between
        // neighbouring shapes, so there is no seam where one shadow meets the next.
        float sp, sc;
        float reach = max(scene(p - float2(0, shade.z), sp, sc).x, 0);
        // Reaches exactly zero at 2.5 sigma, so windows can be sized to hold all of it.
        float drop = shade.y * exp(-reach * reach / (2 * shade.x * shade.x)) * saturate(1.6 - 0.64 * reach / shade.x);
        under = saturate(drop + misc.z * saturate(1.5 - abs(d - 0.5))) * (1 - inside);
        if (inside <= 0) return float4(0, 0, 0, under * presence) * shade.w;
    }

    // Convex bezel: steep at the rim, flat in the middle.
    float depth = max(-d, 0);
    float bezel = min(lens.x, cap);
    float x = saturate(depth / bezel);
    float inv = 1 - x;
    float inv4 = inv * inv * inv * inv;
    float height = pow(max(1 - inv4, 0.0001), 0.25);
    float slope = inv * inv * inv / max(height * height * height, 0.02) * (lens.y / bezel);

    // Snell's law for a ray looking straight down into the tilted surface.
    float3 nrm = normalize(float3(g * slope, 1));
    const float eta = 1 / 1.5;
    float bendK = eta * nrm.z - sqrt(max(1 - eta * eta * (1 - nrm.z * nrm.z), 0));
    float3 ray = float3(nrm.xy * bendK, -eta + bendK * nrm.z);
    float2 shift = ray.xy / max(-ray.z, 0.2) * (height * 0.5 + 0.9) * lens.y;

    float3 col = tint.rgb;
    float alpha = 1;
    if (tone.z > 1.5) alpha = tint.a;
    else if (tone.z > 0.5)
    {
        float2 uv = (p + uvMap.xy) * uvMap.zw;
        float2 o = shift * uvMap.zw;
        float ca = lens.z * inv * inv;
        float3 clear = float3(t0.Sample(lin, uv + o * (1 - ca)).r, t0.Sample(lin, uv + o).g, t0.Sample(lin, uv + o * (1 + ca)).b);
        float3 soft = float3(t1.Sample(lin, uv + o * (1 - ca)).r, t1.Sample(lin, uv + o).g, t1.Sample(lin, uv + o * (1 + ca)).b);
        // The rim stays clearer than the body, which is what sells it as a lens and not a blur.
        col = lerp(clear, soft, lens.w * lerp(0.5, 1, smoothstep(0, 1, x)));
        float lum = dot(col, float3(0.2126, 0.7152, 0.0722));
        col = max(lerp(lum.xxx, col, tone.x), 0) * tone.y;
        col = lerp(col, tint.rgb, tint.a);
    }
    else alpha = max(tint.a, 0.9);

    // Light: a bright rim where the edge faces the light, a weaker one opposite, a soft inner glow.
    float rim = 1 - smoothstep(0, light.w, depth);
    float facing = dot(g, light.xy);
    float spec = pow(saturate(facing), 1.6) + 0.55 * pow(saturate(-facing), 2.2);
    float glow = inv * inv * inv * tone.w;
    float shine = light.z * (rim * (0.16 + spec) + glow * (0.35 + 0.65 * abs(facing)));
    if (tone.z > 1.5)
    {
        // Light lies on top of the glass, however much of it is see-through.
        float s = saturate(shine);
        col = lerp(saturate(col) * alpha, 1, s) + noise(p) / 255;
        return float4(saturate(col), lerp(alpha, 1, s)) * inside * presence * shade.w;
    }
    col = 1 - (1 - saturate(col)) * (1 - saturate(shine));
    col += noise(p) / 255;

    float a = inside * alpha;
    return float4(saturate(col) * a, a + under) * presence * shade.w;
}
