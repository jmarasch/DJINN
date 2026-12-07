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

# ---- The line styles: drawn with custom waves, leaving short trails. ----

# A color for a hue h (0 to 1), as the shader's pal().
HUE = """r = 0.5 + 0.5*cos(6.283*(h + 0.72));
g = 0.5 + 0.5*cos(6.283*(h + 0.52));
b = 0.5 + 0.5*cos(6.283*(h + 0.20));"""

# The bars' strokes (16 to a bar) spread apart on a big screen, so the last
# pass fills each bar: every pixel takes the brightest of its neighbors a
# little way either side (in screen fractions, so the same at any size).
def fill_comp(taps):
    lines = "\n".join(f"    c = max(c, tex2D(sampler_main, uv + float2({x:.4f}, {y:.4f})).xyz);" for x, y in taps)
    return """shader_body
{
    float3 c = tex2D(sampler_main, uv).xyz;
%s
    float3 blur = GetBlur1(uv);
    ret = c + blur*0.9;
}""" % lines

# Sideways, for upright bars: wide enough to close the gap between two
# strokes (0.0036).
SIDEWAYS = fill_comp([(s*0.0005, 0.0) for s in (-5, -4, -3, -2, -1, 1, 2, 3, 4, 5)])
# Every way, for the Ring's bars that point out from the middle.
import math
AROUND = fill_comp([(round(r*math.cos(a*math.pi/4), 4), round(r*math.sin(a*math.pi/4), 4))
                    for r in (0.002, 0.004, 0.006) for a in range(8)])

# One bar per 16 points: upright strokes with flat tops (bottom, top, top,
# bottom, ... at seven places across the bar), starting and ending at the
# bar's base, so bars are joined along their base line. xs (0 to 1) is the
# place across the bar, top whether the point is at its top, e whether it's
# one of the two base points. lv is the bar's level, worked out at its first
# point: lifted for quiet sounds and the higher bands, which are much weaker.
BAR = """n = 32;
k = int(sample*n*0.9999);
f = sample*n - k;
j = min(int(f*16), 15);
lv = if(equal(k, lastk), lv, min(pow(max(value1, 0)*0.3*(1 + sample*3), 0.7), 0.9));
lastk = k;
m = max(min(j - 1, 13), 0);
xs = int(m/2)/6;
qq = m - 4*int(m/4);
e = equal(j, 0) + equal(j, 15);
top = above(qq, 0.5)*below(qq, 2.5)*(1 - e);
h = k/n*0.8 + time*0.02;
""" + HUE

write("bars", "Bars", warp=fading(0.6), comp=SIDEWAYS,
      extra=wave(0, BAR + """
x = (k + 0.15 + 0.7*xs)/n;
y = 0.03 + top*lv;
a = 1;""", spectrum=True))

write("mirror", "Mirror", warp=fading(0.6), comp=SIDEWAYS,
      extra=wave(0, BAR + """
x = (k + 0.15 + 0.7*xs)/n;
y = if(e, 0.5, 0.5 + (top - 0.5)*lv*0.9);
a = 1;""", spectrum=True))

write("ring", "Ring", warp=fading(0.55), comp=AROUND,
      extra=wave(0, BAR + """
ang = (k + 0.15 + 0.7*xs)/n*6.283 + time*0.05;
rr = 0.2 + top*lv*0.3;
x = 0.5 + cos(ang)*rr;
y = 0.5 + sin(ang)*rr;
a = 1;""", spectrum=True))

write("wave", "Wave", warp=fading(0.75), comp=GLOW_COMP,
      extra=wave(0, """x = sample;
y = 0.5 + max(min(value1*1.5, 1), -1)*0.3;
h = sample*0.3 + time*0.03;
""" + HUE + """
a = 1;""", samples=256, smoothing=0.8) + "\n" + wave(1, """x = sample;
y = 0.5 + max(min(value2*1.5, 1), -1)*0.3;
h = sample*0.3 + time*0.03 + 0.4;
""" + HUE + """
a = 0.6;""", samples=256, smoothing=0.8))

write("scope", "Scope", warp=fading(0.8), comp=GLOW_COMP,
      extra=wave(0, """x = 0.5 + max(min(value1*2.5, 1), -1)*0.35;
y = 0.5 + max(min(value2*2.5, 1), -1)*0.35;
h = 0.35 + time*0.01;
""" + HUE + """
a = 1;""", samples=256, smoothing=0.5))

write("circle", "Circle", warp=fading(0.7), comp=GLOW_COMP,
      extra=wave(0, """ang = sample*6.283;
ends = min(sample*8, 1)*min((1 - sample)*8, 1);
rr = 0.24 + max(min(value1*1.6, 1), -1)*0.1*ends + min(bass*0.02, 0.05);
x = 0.5 + cos(ang)*rr;
y = 0.5 + sin(ang)*rr;
h = sample + time*0.04;
""" + HUE + """
a = 1;""", samples=192, smoothing=0.75))

write("particles", "Particles", warp=fading(0.86), comp=GLOW_COMP,
      extra=wave(0, """seed = sample*977.3;
ang = seed*6.283;
speed = 0.15 + 0.35*(seed*13.71 - int(seed*13.71));
life = time*speed + (seed*71.3 - int(seed*71.3));
life = life - int(life);
dist = life*0.75*(1 + bass_att*0.15);
x = 0.5 + cos(ang)*dist;
y = 0.5 + sin(ang)*dist;
h = seed*0.01 + time*0.02;
""" + HUE + """
a = (1 - life)*min(0.35 + bass*0.3, 1);""", dots=True))
