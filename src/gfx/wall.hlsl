// Built-in wallpapers: folded silk, computed rather than shipped as images.

struct V { float4 pos : SV_Position; float2 uv : TEXCOORD0; };

cbuffer Wall : register(b0)
{
    float4 pal[6];   // four cloth colours, a deep fold colour, a light colour
    float4 opt;      // aspect, seed, sheen, grain
};

// Repeatedly bending the coordinates into each other gives long, soft, cloth-like folds.
float2 warp(float2 q, float s)
{
    q.x += 0.44 * sin(1.35 * q.y + s * 1.3 + 0.9);
    q.y += 0.38 * cos(1.20 * q.x + s * 0.7 - 1.4);
    q.x += 0.24 * sin(2.70 * q.y + s * 1.3 + 1.8);
    q.y += 0.20 * cos(2.45 * q.x + s * 0.7 - 2.8);
    q.x += 0.11 * sin(4.60 * q.y + s * 1.3 + 2.7);
    q.y += 0.09 * cos(4.10 * q.x + s * 0.7 - 4.2);
    return q;
}

float cloth(float2 p)
{
    float2 q = warp(p, opt.y);
    return sin(q.x * 2.3 + q.y * 1.5 + opt.y) * 0.5 + sin(q.y * 3.1 - q.x * 0.9) * 0.28;
}

float4 ps_wall(V i) : SV_Target
{
    float2 p = (i.uv - 0.5) * float2(opt.x, 1) * 1.25;
    float2 q = warp(p, opt.y);

    float a = smoothstep(0, 1, 0.5 + 0.5 * sin(q.x * 1.7 + opt.y));
    float b = smoothstep(0, 1, 0.5 + 0.5 * sin(q.y * 2.1 - q.x * 0.5 + opt.y * 2.1));
    float3 col = lerp(lerp(pal[0].rgb, pal[1].rgb, b), lerp(pal[2].rgb, pal[3].rgb, b), a);

    // Treat the cloth as a height field and light it from the upper left.
    const float e = 0.004;
    float h = cloth(p);
    float2 g = float2(cloth(p + float2(e, 0)) - h, cloth(p + float2(0, e)) - h) / e;
    float3 n = normalize(float3(-g * 0.55, 1));
    float lit = dot(n, normalize(float3(-0.55, -0.70, 0.62)));
    float spec = pow(saturate(dot(n, normalize(float3(-0.30, -0.42, 0.95)))), 26);
    col = lerp(col, pal[4].rgb, saturate(0.42 - lit) * 0.85);
    col += pal[5].rgb * (saturate(lit - 0.55) * 0.22 + spec * 0.20) * opt.z;

    float grain = frac(sin(dot(i.pos.xy, float2(12.9898, 78.233))) * 43758.5453) - 0.5;
    return float4(saturate(col + grain * opt.w), 1);
}
