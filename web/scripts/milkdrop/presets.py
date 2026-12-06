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
