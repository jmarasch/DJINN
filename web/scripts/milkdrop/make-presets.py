# Writes DJINN's own MilkDrop presets (web/src/milkdrop/presets/*.milk) from
# the descriptions in presets.py: the shared settings, the sound as DJINN's
# styles hear it (q1 to q9) and shader tools go into each. Run from web/:
#   python3 scripts/milkdrop/make-presets.py src/milkdrop/presets
#   sh scripts/milkdrop/check.sh . src/milkdrop/presets/*.milk
# The .milk files are what ships; this only saves writing the same parts twice.
import sys, os
OUT = sys.argv[1]

BASE = dict(
    fRating=5, fGammaAdj=1.0, fDecay=1.0, fVideoEchoZoom=1.0, fVideoEchoAlpha=0.0,
    nVideoEchoOrientation=0, nWaveMode=0, bAdditiveWaves=0, bWaveDots=0, bWaveThick=0,
    bModWaveAlphaByVolume=0, bMaximizeWaveColor=0, bTexWrap=1, bDarkenCenter=0,
    bRedBlueStereo=0, bBrighten=0, bDarken=0, bSolarize=0, bInvert=0,
    fWaveAlpha=0.0, fWaveScale=1.0, fWaveSmoothing=0.5, fWaveParam=0.0,
    fModWaveAlphaStart=0.75, fModWaveAlphaEnd=0.95, fWarpAnimSpeed=1.0, fWarpScale=1.0,
    fZoomExponent=1.0, fShader=0.0, zoom=1.0, rot=0.0, cx=0.5, cy=0.5, dx=0.0, dy=0.0,
    warp=0.0, sx=1.0, sy=1.0, wave_r=1.0, wave_g=1.0, wave_b=1.0, wave_x=0.5, wave_y=0.5,
    ob_size=0.0, ob_r=0.0, ob_g=0.0, ob_b=0.0, ob_a=0.0,
    ib_size=0.0, ib_r=0.0, ib_g=0.0, ib_b=0.0, ib_a=0.0,
    nMotionVectorsX=12.0, nMotionVectorsY=9.0, mv_dx=0.0, mv_dy=0.0, mv_l=0.9,
    mv_r=1.0, mv_g=1.0, mv_b=1.0, mv_a=0.0,
)

# The sound, the way DJINN's own styles hear it: levels 0 to 1 (q1 bass, q2
# mid, q3 treble), a beat (q4), slow versions (q5 to q7) and two travel
# distances (q8 fast, q9 slow).
SOUND = """b = min(max((bass - 0.5)*0.7, 0), 1);
m = min(max((mid - 0.5)*0.7, 0), 1);
t = min(max((treb - 0.5)*0.7, 0), 1);
sb = sb*0.93 + 0.07*b;
sm = sm*0.93 + 0.07*m;
st = st*0.93 + 0.07*t;
beat = max(beat*0.85, min(max(bass - bass_att*1.15, 0)*2, 1));
fast = fast + (0.35 + 0.5*sb)/max(fps, 10);
fast = fast - 3600*above(fast, 3600);
slow = slow + (0.05 + 0.03*sb)/max(fps, 10);
slow = slow - above(slow, 1);
q1 = b; q2 = m; q3 = t; q4 = beat; q5 = sb; q6 = sm; q7 = st; q8 = fast; q9 = slow;
wave_a = 0;"""

# Shared shader tools, put before each shader body.
TOOLS = """#define TAU 6.2831853
float3 pal(float x) { return 0.5 + 0.5*cos(TAU*(x + float3(0.72, 0.52, 0.20))); }
float2 centered(float2 p) { return (p - 0.5)*2.0*aspect.xy*aspect.w; }
float band(float x) { x = saturate(x); return x < 0.5 ? lerp(q1, q2, x*2.0) : lerp(q2, q3, x*2.0 - 1.0); }
float hash(float2 p) { p = frac(p * float2(123.34, 456.21)); p += dot(p, p + 45.32); return frac(p.x * p.y); }
float noise(float2 p) {
    float2 i = floor(p); float2 f = frac(p); f = (f * f) * (3.0 - 2.0 * f);
    return lerp(lerp(hash(i), hash(i + float2(1.0, 0.0)), f.x), lerp(hash(i + float2(0.0, 1.0)), hash(i + float2(1.0, 1.0)), f.x), f.y);
}"""

PLAIN_WARP = "shader_body\n{\n    ret = tex2D(sampler_main, uv).xyz;\n}"

# The last frame, dimmed: what custom waves leave behind as trails.
def fading(keep):
    return "shader_body\n{\n    ret = tex2D(sampler_main, uv).xyz*%s;\n}" % keep

# A soft glow around what was drawn, for the line styles.
GLOW_COMP = """shader_body
{
    float3 c = tex2D(sampler_main, uv).xyz;
    float3 blur = GetBlur1(uv);
    ret = c + blur*0.9;
}"""

def wave(i, per_point, per_frame="", samples=512, spectrum=False, dots=False, thick=True,
         additive=True, scaling=1.0, smoothing=0.0):
    """A custom wave: `per_point` places each of its points (x, y, r, g, b,
    a from sample 0 to 1, value1 and value2 the left and right sound, or the
    spectrum with `spectrum`)."""
    lines = [
        f"wavecode_{i}_enabled=1", f"wavecode_{i}_samples={samples}", f"wavecode_{i}_sep=0",
        f"wavecode_{i}_bSpectrum={int(spectrum)}", f"wavecode_{i}_bUseDots={int(dots)}",
        f"wavecode_{i}_bDrawThick={int(thick)}", f"wavecode_{i}_bAdditive={int(additive)}",
        f"wavecode_{i}_scaling={scaling:.6f}", f"wavecode_{i}_smoothing={smoothing:.6f}",
        f"wavecode_{i}_r=1.000000", f"wavecode_{i}_g=1.000000", f"wavecode_{i}_b=1.000000",
        f"wavecode_{i}_a=1.000000",
    ]
    for n, l in enumerate(x for x in per_frame.strip().split("\n") if x.strip()):
        lines.append(f"wave_{i}_per_frame{n+1}={l.strip()}")
    for n, l in enumerate(x for x in per_point.strip().split("\n") if x.strip()):
        lines.append(f"wave_{i}_per_point{n+1}={l.strip()}")
    return "\n".join(lines)

def shader(kind, text):
    lines = text.strip("\n").split("\n")
    return "\n".join(f"{kind}_{i+1}=`{l}" for i, l in enumerate(lines))

def write(name, title, values=None, per_frame="", warp=PLAIN_WARP, comp=None, extra=""):
    v = dict(BASE); v.update(values or {})
    out = ["MILKDROP_PRESET_VERSION=201", "PSVERSION=2", "PSVERSION_WARP=2", "PSVERSION_COMP=2", "[preset00]"]
    for k, x in v.items():
        out.append(f"{k}={x:.6f}" if isinstance(x, float) else f"{k}={x}")
    # Custom waves and shapes stay off unless a preset says otherwise (the
    # converter leaves an unset switch empty, which Butterchurn takes as on).
    for i in range(4):
        if f"wavecode_{i}_enabled" not in extra:
            out.append(f"wavecode_{i}_enabled=0")
        if f"shapecode_{i}_enabled" not in extra:
            out.append(f"shapecode_{i}_enabled=0")
    out.append(extra.strip("\n")) if extra.strip() else None
    frame = (SOUND + "\n" + per_frame).strip("\n").split("\n")
    out += [f"per_frame_{i+1}={l}" for i, l in enumerate(frame)]
    out.append(shader("warp", TOOLS + "\n" + warp))
    if comp:
        out.append(shader("comp", TOOLS + "\n" + comp))
    with open(os.path.join(OUT, name + ".milk"), "w") as f:
        f.write("\n".join(x for x in out if x) + "\n")

exec(open(os.path.join(os.path.dirname(__file__), "presets.py")).read())
