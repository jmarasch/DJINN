write("plasma", "Plasma", comp="""shader_body
{
    float2 p = centered(uv) * (1.6 + (q5 * 0.7));
    float t = time * 0.45;
    float v = sin((p.x * 2.1) + t) + sin((p.y * 2.7) - (t * 1.3))
        + sin(((p.x + p.y) * 1.7) + (t * 0.7)) + sin(((length(p) * 3.3) - (t * 1.9)) + (q6 * 3.0));
    v += 0.8 * sin(((p.x * 5.0) * q7) + (p.y * 3.0) + t);
    float3 c = pal((v * 0.17) + (time * 0.03));
    c *= 0.55 + (0.45 * sin((v * 2.2) + (q4 * 2.0)));
    c += (0.28 * q4) * pal(v * 0.3);
    ret = c;
}""")

write("tunnel", "Tunnel", comp="""shader_body
{
    float2 p = centered(uv);
    float r = length(p) + 0.001;
    float a = atan2(p.y, p.x)/TAU;
    float depth = 0.45/r + q8;
    float twist = a*6.0 + depth*0.5 + q6*0.8;
    float rings = 0.5 + 0.5*sin(depth*8.0 + q5*3.0);
    float slats = 0.5 + 0.5*sin(twist*TAU);
    float level = band(abs(a)*2.0);
    float3 c = pal(depth*0.09 + 0.15*sin(a*TAU))*(rings*0.55 + slats*0.35 + level*0.8);
    c *= smoothstep(0.06, 0.5, r);
    c += pal(time*0.11)*smoothstep(0.32, 0.0, r)*(0.25 + q4*0.8);
    ret = c;
}""")

write("kaleidoscope", "Kaleidoscope", comp="""shader_body
{
    float2 p = centered(uv);
    float r = length(p);
    float a = atan2(p.y, p.x);
    float side = TAU/8.0;
    a = a + time*0.08;
    a = a - side*floor(a/side);
    a = abs(a - side*0.5);
    float2 q = r*float2(cos(a), sin(a));
    q *= 1.4 + 0.6*q5;
    q += float2(time*0.11, sin(time*0.13));
    float n = noise(q*3.0)*0.6 + noise(q*7.0 + time*0.2)*0.3 + noise(q*15.0)*0.1;
    float level = band(r*0.7);
    float edge = smoothstep(0.02, 0.0, abs(frac(n*4.0 + q6) - 0.5) - 0.2);
    float3 c = pal(n + r*0.3 + time*0.04)*(0.25 + edge*0.7 + level*0.75);
    c *= smoothstep(1.7, 0.2, r);
    c += q4*0.2*pal(r + time*0.1);
    ret = c;
}""")

write("nebula", "Nebula", comp="""float fbm(float2 p)
{
    float v = 0.0;
    float a = 0.5;
    for (int i = 0; i < 4; i++)
    {
        v += a*noise(p);
        p = p*2.03 + float2(1.7, 9.2);
        a *= 0.5;
    }
    return v;
}
shader_body
{
    float2 p = centered(uv)*1.3;
    float t = time*0.07;
    float2 w = float2(fbm(p + float2(t, -t)), fbm(p + float2(5.2 - t, 1.3 + t)));
    float n = fbm(p + 2.2*w + q5*0.5);
    float3 c = pal(n*0.9 + w.x*0.4 + time*0.015)*smoothstep(0.15, 0.65, n);
    c *= 0.9 + q6*1.1;
    float glow = smoothstep(1.1, 0.0, length(p));
    c += glow*glow*0.3*q5*pal(time*0.04);
    c += q4*0.14*pal(n);
    ret = c;
}""")

write("stars", "Stars", comp="""float3 layer(float2 p, float z, float pixel)
{
    float2 cell = floor(p);
    float2 f = frac(p) - 0.5;
    float id = hash(cell + z);
    float2 at = float2(hash(cell + 1.3), hash(cell + 7.7)) - 0.5;
    float d = length(f - at*0.7);
    float size = max(0.02 + 0.05*id*(0.5 + q7), pixel*2.5);
    return pal(id + time*0.02)*smoothstep(size, 0.0, d);
}
shader_body
{
    float2 p = centered(uv);
    float3 c = float3(0.0, 0.0, 0.0);
    for (int i = 0; i < 5; i++)
    {
        float z = frac(i/5.0 + q9);
        float scale = lerp(9.0, 0.6, z);
        float fade = smoothstep(0.0, 0.35, z)*smoothstep(1.0, 0.8, z);
        float pixel = scale*2.0/min(texsize.x, texsize.y);
        c += layer(p*scale + i*3.7, i, pixel)*fade*1.6;
    }
    float r = length(p);
    c += pal(time*0.03 + r)*smoothstep(0.9, 0.0, r)*(0.07 + 0.3*q5);
    c += q4*0.12*pal(time*0.08);
    ret = c;
}""")

# The last frame, turned and pulled in a little, with the sound drawn on top:
# the trails and swirls come from feeding each frame into the next.
write("warp", "Warp", warp="""shader_body
{
    float2 p = uv_orig - 0.5;
    float asp = texsize.x/texsize.y;
    p.x *= asp;
    float r = length(p);
    float a = atan2(p.y, p.x);
    a += 0.012*sin(time*0.21) + 0.018*q2*sin(time*0.53 + r*5.0);
    float zoom = 0.985 - 0.035*q1 - 0.02*q4 + 0.006*sin(a*5.0 + time*0.7)*q3;
    r *= zoom;
    float2 w = float2(cos(a), sin(a))*r;
    w += 0.004*float2(sin(time*0.31 + w.y*9.0), cos(time*0.37 + w.x*9.0));
    w.x /= asp;
    float3 c = tex2D(sampler_main, w + 0.5).xyz*(0.955 + 0.03*q1);
    float2 s = centered(uv_orig);
    float angle = atan2(s.y, s.x)/TAU + 0.5;
    float radius = length(s);
    float level = band(abs(angle - 0.5)*2.0);
    float ring = 0.34 + 0.12*q1 + 0.16*(level*level - 0.3);
    float line = smoothstep(0.022, 0.0, abs(radius - ring));
    c += line*pal(time*0.05 + angle)*(0.55 + q4);
    c += smoothstep(0.4, 0.0, radius)*q4*0.16*pal(time*0.09 + 0.5);
    ret = min(c, float3(1.0, 1.0, 1.0));
}""", comp="""shader_body
{
    ret = tex2D(sampler_main, uv).xyz;
}""")

# ---- The bar styles: painted pixel by pixel from DJINN's own levels. ----

# DJINN's frame hands its presets a texture of its own measurements
# (`sampler_djinn`, see `DjinnLevels` in src/milkdrop/main.ts): row 0 the 24
# bands, row 2 the wave, row 3 the needles, bass, mid, treble and beat,
# row 4 the bass and beats of the last moments, moving as DJINN's
# own styles see them, so these draw what the originals draw.
LEVELS = """sampler sampler_djinn;
float level(float i, float row) { return tex2D(sampler_djinn, float2((i + 0.5)/128.0, (row + 0.5)/5.0)).x; }
float3 tint(float h) { return saturate(abs(frac(h + float3(0.0, 0.6667, 0.3333))*6.0 - 3.0) - 1.0); }
float3 paint(float lv, float pos) {
    float3 low = 0.275 + 0.725*tint(time/30.0 + pos*0.35);
    return lerp(low, float3(1.0, 1.0, 1.0), saturate(lv*lv)*0.6);
}
float roundBox(float2 p, float2 extent, float r) {
    float2 q = abs(p) - extent + r;
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - r;
}"""

# 24 rounded bars (a fifth of each slot a gap) from the bottom, or from the
# middle both ways for Mirror: the color and how much of the pixel is
# covered (edges smoothed over a pixel).
BARS = LEVELS + """
float4 shape(float2 uv) {
    float2 size = texsize.xy;
    float2 px = float2(uv.x, 1.0 - uv.y)*size;
    float slot = size.x/24.0;
    float i = min(floor(px.x/slot), 23.0);
    float w = slot*0.8;
    float lv = level(i, 0.0);
    lv = lv*lv;
    float cx = (i + 0.5)*slot;
    float h = MIRROR > 0.5 ? max(w*0.5, size.y*0.5*lv) : max(w, size.y*0.85*lv)*0.5;
    float cy = MIRROR > 0.5 ? size.y*0.5 : h;
    float d = roundBox(px - float2(cx, cy), float2(w*0.5, h), w*0.5);
    return float4(paint(lv, i/24.0), saturate(0.5 - d));
}"""

# 48 spokes round a ring that swells on the beat, the bands mirrored so
# the two sides meet: each a line with round ends from the ring outwards.
RING = LEVELS + """
float4 shape(float2 uv) {
    float2 size = texsize.xy;
    float2 p = uv*size - size*0.5;
    float m = min(size.x, size.y);
    float inner = m*(0.22 + 0.04*level(5.0, 3.0));
    float longest = m*0.26;
    float turn = frac((atan2(p.y, p.x) + 1.5708)/TAU);
    float k = floor(turn*48.0 + 0.5);
    k = k - 48.0*step(47.5, k);
    float ang = k/48.0*TAU - 1.5708;
    float band = k < 24.0 ? k : 47.0 - k;
    float lv = level(band, 0.0);
    lv = lv*lv;
    float2 dir = float2(cos(ang), sin(ang));
    float along = dot(p, dir);
    float across = abs(dot(p, float2(-dir.y, dir.x)));
    float reach = inner + 2.0 + longest*lv;
    float t = clamp(along, inner, reach);
    float width = TAU*inner/48.0*0.8;
    float d = length(float2(along - t, across)) - width*0.5;
    return float4(paint(lv, band/24.0), saturate(0.5 - d));
}"""

# What was drawn stays a moment as a dim afterglow; on top, the shape sharp
# with MilkDrop's soft glow around it.
SHAPE_WARP = """
shader_body
{
    float4 s = shape(uv);
    ret = tex2D(sampler_main, uv).xyz*0.8 + s.xyz*s.w*0.15;
}"""
SHAPE_COMP = """
shader_body
{
    float4 s = shape(uv);
    float3 glow = GetBlur1(uv);
    float3 c = tex2D(sampler_main, uv).xyz*0.5 + glow*0.9;
    ret = lerp(c, s.xyz, s.w);
}"""

def painted(name, title, tools):
    write(name, title, warp=tools + SHAPE_WARP, comp=tools + SHAPE_COMP)

painted("bars", "Bars", BARS.replace("MIRROR", "0.0"))
painted("mirror", "Mirror", BARS.replace("MIRROR", "1.0"))
painted("ring", "Ring", RING)

# ---- The line styles: painted from DJINN's wave (row 2). ----

LINES = LEVELS + """
float2 lr(float i) { return tex2D(sampler_djinn, float2((i + 0.5)/128.0, 2.5/5.0)).xy*2.0 - 1.0; }
float mono(float i) { float2 s = lr(clamp(i, 0.0, 127.0)); return (s.x + s.y)*0.5; }
float seg(float2 p, float2 a, float2 b) {
    float2 pa = p - a;
    float2 ba = b - a;
    float h = saturate(dot(pa, ba)/max(dot(ba, ba), 0.000001));
    return length(pa - ba*h);
}
float3 hsl(float h, float l) { return l + 0.9*min(l, 1.0 - l)*(tint(h)*2.0 - 1.0); }"""

# The wave across the screen, thicker with the bass, brighter on the beat
# (each pixel measures to the three nearest pieces of the line).
WAVE = LINES + """
float2 wavePoint(float k, float2 size) { return float2(k/127.0*size.x, size.y*0.5 - mono(k)*size.y*0.45); }
float4 shape(float2 uv) {
    float2 size = texsize.xy;
    float2 px = float2(uv.x, 1.0 - uv.y)*size;
    float j = clamp(floor(px.x/size.x*127.0), 0.0, 126.0);
    float d = seg(px, wavePoint(j, size), wavePoint(j + 1.0, size));
    d = min(d, seg(px, wavePoint(max(j - 1.0, 0.0), size), wavePoint(j, size)));
    d = min(d, seg(px, wavePoint(j + 1.0, size), wavePoint(min(j + 2.0, 127.0), size)));
    float width = max(2.0, size.y/180.0)*(1.0 + 1.5*level(2.0, 3.0));
    return float4(paint(0.5 + level(5.0, 3.0)*0.5, 0.0), saturate(width*0.5 + 0.5 - d));
}"""

# The wave wrapped round a ring that swells with the bass (around once and
# back, so the ends meet), with a fainter one inside, turning slowly.
CIRCLE = LINES + """
float2 ringPoint(float i, float radius, float reach, float turn) {
    float w = i - 256.0*floor(i/256.0);
    float k = w < 128.0 ? w : 255.0 - w;
    float ang = w/256.0*TAU + turn;
    return float2(cos(ang), sin(ang))*(radius + mono(k)*reach);
}
float ringNear(float2 p, float j, float radius, float reach, float turn) {
    float d = seg(p, ringPoint(j, radius, reach, turn), ringPoint(j + 1.0, radius, reach, turn));
    d = min(d, seg(p, ringPoint(j - 1.0 + 256.0, radius, reach, turn), ringPoint(j, radius, reach, turn)));
    return min(d, seg(p, ringPoint(j + 1.0, radius, reach, turn), ringPoint(j + 2.0, radius, reach, turn)));
}
float4 shape(float2 uv) {
    float2 size = texsize.xy;
    float2 p = float2(uv.x, 1.0 - uv.y)*size - size*0.5;
    float m = min(size.x, size.y);
    float radius = m*(0.25 + 0.06*level(6.0, 3.0) + 0.03*level(5.0, 3.0));
    float reach = m*0.14;
    float turn = time/8.0;
    float j = floor(frac((atan2(p.y, p.x) - turn)/TAU)*256.0);
    float width = max(2.0, size.y/220.0)*(1.0 + level(2.0, 3.0));
    float outer = saturate(width*0.5 + 0.5 - ringNear(p, j, radius, reach, turn));
    float inner = saturate(width*0.5 + 0.5 - ringNear(p, j, radius*0.82, reach*0.82, turn))*0.45;
    float3 c = hsl(turn*0.2/TAU + 0.3, 0.65)*outer + hsl(turn*0.2/TAU + 0.246, 0.65)*inner*(1.0 - outer);
    float a = saturate(outer + inner);
    return float4(c/max(a, 0.001), a);
}"""

# Left against right, turned so mono stands upright: drawn into the picture
# that fades, so it leaves trails as the original does.
SCOPE = LINES + """
float2 scopePoint(float k, float2 size) {
    float2 s = lr(k);
    float m = min(size.x, size.y)*0.42*1.6;
    return size*0.5 + float2(s.x - s.y, -(s.x + s.y))*0.7071*m;
}
float4 shape(float2 uv) {
    float2 size = texsize.xy;
    float2 px = float2(uv.x, 1.0 - uv.y)*size;
    float d = 100000.0;
    float2 a = scopePoint(0.0, size);
    for (float k = 1.0; k < 128.0; k += 1.0) {
        float2 b = scopePoint(k, size);
        d = min(d, seg(px, a, b));
        a = b;
    }
    float width = max(1.5, size.y/300.0);
    float3 c = hsl(0.75 + level(7.0, 3.0)*0.3, 0.65 + level(5.0, 3.0)*0.25);
    return float4(c, saturate(width*0.5 + 0.5 - d));
}"""
SCOPE_WARP = """
shader_body
{
    float4 s = shape(uv);
    ret = lerp(tex2D(sampler_main, uv).xyz*0.82, s.xyz, s.w);
}"""
SCOPE_COMP = """
shader_body
{
    float3 glow = GetBlur1(uv);
    ret = tex2D(sampler_main, uv).xyz + glow*0.9;
}"""

painted("wave", "Wave", WAVE)
painted("circle", "Circle", CIRCLE)
write("scope", "Scope", warp=SCOPE + SCOPE_WARP, comp=SCOPE_COMP)

# Sparks fired from the middle: a few with the bass, a burst on each beat,
# slowing as they fly and fading out, leaving trails. Each thirtieth of a
# second (a moment, row 4) fires its sparks; a spark's direction falls in
# one of 256 slices, so a pixel only looks at its own slice and two either
# side for each moment still in the air (sparks start small and grow as
# they fly, so none is wider than that).
PARTICLES = LINES + """
float4 shape(float2 uv) {
    float2 size = texsize.xy;
    float2 p = (uv - 0.5)*size;
    float m = min(size.x, size.y);
    float into = level(8.0, 3.0);
    float newest = floor(level(9.0, 3.0)*255.0 + 0.5);
    float slice = floor(frac(atan2(p.y, p.x)/TAU)*256.0);
    float grow = 1.0 + level(4.0, 3.0);
    float3 c = float3(0.0, 0.0, 0.0);
    float a = 0.0;
    for (float age = 0.0; age < 50.0; age += 1.0) {
        float t = (age + into)/30.0;
        float life = 1.0 - 0.6*t;
        float2 then = tex2D(sampler_djinn, float2((age + 0.5)/128.0, 4.5/5.0)).xy;
        float chance = (then.x*8.0 + then.y*60.0)/256.0;
        float id = newest - age;
        id = id - 256.0*floor(id/256.0);
        float reach = (1.0 - exp(-0.6*t))/0.6;
        for (float side = -2.0; side < 2.5; side += 1.0) {
            float s = slice + side;
            s = s - 256.0*floor(s/256.0);
            float2 seed = float2(id, s);
            if (hash(seed) < chance) {
                float ang = (s + hash(seed + 7.1))/256.0*TAU;
                float speed = m*(0.15 + hash(seed + 3.3)*0.5)*(0.5 + then.x);
                float2 at = float2(cos(ang), sin(ang))*speed*reach;
                float radius = min(m*(0.003 + hash(seed + 5.7)*0.006)*grow, length(at)*0.035);
                float cover = saturate(radius + 0.5 - length(p - at))*saturate(life);
                float3 tone = hsl(hash(seed + 9.9)*0.8 + 0.55, 0.65);
                c = lerp(c, tone, cover);
                a = max(a, cover);
            }
        }
    }
    return float4(c, a);
}"""
PARTICLES_WARP = """
shader_body
{
    float4 s = shape(uv);
    ret = lerp(tex2D(sampler_main, uv).xyz*0.78, s.xyz, s.w);
}"""

write("particles", "Particles", warp=PARTICLES + PARTICLES_WARP, comp=SCOPE_COMP)
