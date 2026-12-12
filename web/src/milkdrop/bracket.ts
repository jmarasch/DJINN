// The preset converter's HLSL parser reads any operator whose left side is
// itself an operation wrongly: `a * b + c` and `a + b + c` come out as
// `bool(a * b) && bool(c)`. Fully bracketed code, `(a * b) + c`, comes out
// right, so every preset's shaders are bracketed here first: each operation
// with two sides gets brackets of its own, by HLSL's order of operations.

const TOKEN =
  /\s+|\/\/[^\n]*|\/\*[\s\S]*?\*\/|#[^\n]*|(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?[fFhH]?|[A-Za-z_]\w*|<<=|>>=|&&|\|\||<<|>>|<=|>=|==|!=|\+=|-=|\*=|\/=|%=|&=|\|=|\^=|\+\+|--|[-+*/%<>&|^!~=?:;,.()[\]{}]/y

/** Binary operators by how tightly they bind (higher binds tighter). */
const BINARY: Record<string, number> = {
  '*': 10,
  '/': 10,
  '%': 10,
  '+': 9,
  '-': 9,
  '<<': 8,
  '>>': 8,
  '<': 7,
  '>': 7,
  '<=': 7,
  '>=': 7,
  '==': 6,
  '!=': 6,
  '&': 5,
  '^': 4,
  '|': 3,
  '&&': 2,
  '||': 1,
}

/** Where one expression ends and the next begins. */
const BREAKS = new Set([
  ';',
  ',',
  '?',
  ':',
  '{',
  '}',
  '=',
  '+=',
  '-=',
  '*=',
  '/=',
  '%=',
  '&=',
  '|=',
  '^=',
  '<<=',
  '>>=',
])
const UNARY = new Set(['-', '+', '!', '~', '++', '--'])
const KEYWORDS = new Set(['return', 'else', 'do', 'in', 'out', 'inout', 'uniform', 'const', 'static'])

function tokenize(source: string): string[] {
  const tokens: string[] = []
  TOKEN.lastIndex = 0
  while (TOKEN.lastIndex < source.length) {
    const at = TOKEN.lastIndex
    const m = TOKEN.exec(source)
    if (!m) {
      // Something odd: keep it as it is.
      tokens.push(source[at])
      TOKEN.lastIndex = at + 1
      continue
    }
    const text = m[0]
    if (/^\s/.test(text) || text.startsWith('//') || text.startsWith('/*')) continue
    tokens.push(text)
  }
  return tokens
}

const isName = (t: string) => /^[A-Za-z_]/.test(t)
const isValue = (t: string) => isName(t) || /^[\d.]/.test(t)

/** Reads tokens into bracketed text. */
class Bracketer {
  private at = 0
  private tokens: string[]
  constructor(tokens: string[]) {
    this.tokens = tokens
  }

  private peek(ahead = 0): string | undefined {
    return this.tokens[this.at + ahead]
  }

  /** Everything up to `until` (or the end), expression by expression. */
  run(until?: string): string {
    const out: string[] = []
    while (this.at < this.tokens.length) {
      const t = this.peek()!
      if (t === until) break
      if (t.startsWith('#')) {
        out.push(`\n${t}\n`)
        this.at++
      } else if (BREAKS.has(t) || t === ')' || t === ']') {
        out.push(t === ';' || t === '{' || t === '}' ? `${t}\n` : ` ${t} `)
        this.at++
      } else {
        out.push(this.expression())
      }
    }
    return out.join('')
  }

  /** An expression, up to the next break: operands and operators,
   * bracketed by precedence. A run with no operators (`float3 c`, `return`)
   * comes out as it was. */
  private expression(): string {
    const operands: string[] = []
    const operators: string[] = []
    const lead: string[] = []
    while (this.at < this.tokens.length) {
      const t = this.peek()!
      if (BREAKS.has(t) || t === ')' || t === ']' || t.startsWith('#')) break
      if (KEYWORDS.has(t) && operands.length === operators.length) {
        // `return -x`: the keyword stands apart, and what follows is new.
        if (operands.length) lead.push(this.combine(operands, operators))
        operands.length = 0
        operators.length = 0
        lead.push(t)
        this.at++
        continue
      }
      if (operands.length > operators.length && t in BINARY) {
        operators.push(t)
        this.at++
        continue
      }
      if (operands.length > operators.length) {
        // Two operands side by side: a declaration (`float3 c`) or a
        // keyword (`return x`): what came so far stands apart.
        lead.push(this.combine(operands, operators))
        operands.length = 0
        operators.length = 0
      }
      operands.push(this.operand())
    }
    if (operands.length) lead.push(this.combine(operands, operators))
    return lead.join(' ')
  }

  /** Operands and the operators between them, bracketed. */
  private combine(operands: string[], operators: string[]): string {
    if (!operands.length) return operators.join(' ')
    const values = [operands[0]]
    const ops: string[] = []
    const reduce = () => {
      const right = values.pop()!
      const left = values.pop()!
      values.push(`(${left} ${ops.pop()} ${right})`)
    }
    operators.forEach((op, i) => {
      while (ops.length && BINARY[ops[ops.length - 1]] >= BINARY[op]) reduce()
      ops.push(op)
      values.push(operands[i + 1] ?? '')
    })
    while (ops.length) reduce()
    return values[0]
  }

  /** One operand: signs, then a name, number or bracketed part, then any
   * calls, indexes, fields and ++/--. */
  private operand(): string {
    let text = ''
    while (UNARY.has(this.peek() ?? '')) text += this.tokens[this.at++]
    const t = this.peek()
    if (t === undefined) return text
    if (t === '(') {
      this.at++
      const inner = this.run(')')
      this.at++
      text += `(${inner})`
    } else {
      text += t
      this.at++
    }
    for (;;) {
      const next = this.peek()
      if (next === '(') {
        this.at++
        text += `(${this.run(')')})`
        this.at++
      } else if (next === '[') {
        this.at++
        text += `[${this.run(']')}]`
        this.at++
      } else if (next === '.' && isValue(this.peek(1) ?? '')) {
        text += `.${this.tokens[this.at + 1]}`
        this.at += 2
      } else if (next === '++' || next === '--') {
        text += next
        this.at++
      } else {
        return text
      }
    }
  }
}

/** MilkDrop's GetBlur1 to 3 shortcuts are added by the converter after
 * bracketing, unbracketed (`...xyz*scale1 + bias1`), so they're swapped for
 * functions of the same meaning put in front. */
function ownBlurs(source: string): string {
  const used = [1, 2, 3].filter((n) => source.includes(`GetBlur${n}`))
  if (!used.length) return source
  const tools = used
    .map((n) => `float3 djinnBlur${n}(float2 at) { return (tex2D(sampler_blur${n}, at).xyz * scale${n}) + bias${n}; }`)
    .join('\n')
  return `${tools}\n${source.replace(/\bGetBlur([123])\b/g, 'djinnBlur$1')}`
}

/** HLSL's `round`, which the converter doesn't know, as functions of DJINN's. */
function ownRound(source: string): string {
  if (!/\bround\s*\(/.test(source)) return source
  const tools = ['float', 'float2', 'float3', 'float4']
    .map((type) => `${type} djinnRound(${type} x) { return floor(x + 0.5); }`)
    .join('\n')
  return `${tools}\n${source.replace(/\bround(\s*\()/g, 'djinnRound$1')}`
}

/** A shader with every operation bracketed. */
export function bracketShader(source: string): string {
  return new Bracketer(tokenize(source)).run()
}

/** A whole `.milk` preset with its warp and comp shaders bracketed (each
 * shader is its `warp_N=`/`comp_N=` lines, a backtick starting each). */
export function bracketPreset(text: string): string {
  const lines = text.split(/\r?\n/)
  const shaders: Record<string, string[]> = { warp: [], comp: [] }
  const kept: string[] = []
  for (const line of lines) {
    const m = line.match(/^(warp|comp)_\d+=`?(.*)$/)
    if (m) shaders[m[1]].push(m[2])
    else kept.push(line)
  }
  for (const kind of ['warp', 'comp'] as const) {
    if (!shaders[kind].length) continue
    const source = ownRound(ownBlurs(shaders[kind].join('\n')))
    // The part before `shader_body` (tools) and the body are both code.
    const bracketed = bracketShader(source)
    bracketed
      .split('\n')
      .filter((l) => l.trim())
      .forEach((l, i) => kept.push(`${kind}_${i + 1}=\`${l.trim()}`))
  }
  return kept.join('\n')
}

/** Textures Butterchurn declares itself. */
const OWN_SAMPLERS =
  /^\s*sampler[23]D\s+sampler_(?:main|fw_main|fc_main|pw_main|pc_main|blur[123]|noise_lq|noise_lq_lite|noise_mq|noise_hq|pw_noise_lq|noisevol_lq|noisevol_hq)\s*;\s*$/gm

/** Fixes what the converter writes that Butterchurn can't compile:
 * - The shader's code goes into a function (`main_shader_sentinel`) that
 *   can't see what MilkDrop gives every shader (`rad`, `ang`, and in the
 *   comp shader `uv_orig` and `hue_shader`, all locals of Butterchurn's
 *   main), so they're handed in.
 * - A texture a preset names (`sampler sampler_clouds`) comes out without
 *   `uniform`; it's declared as one (it reads as empty), and the ones
 *   Butterchurn already declares are left out. */
export function fixConverted(shader: string, kind: 'warp' | 'comp'): string {
  if (!shader) return shader
  const given =
    kind === 'warp' ? ['float rad', 'float ang'] : ['float rad', 'float ang', 'vec2 uv_orig', 'vec3 hue_shader']
  const names = given.map((g) => g.split(' ')[1])
  return shader
    .replace(OWN_SAMPLERS, '')
    .replace(/^(\s*)(sampler[23]D\s+\w+\s*;)/gm, '$1uniform $2')
    .replace(/\bmain_shader_sentinel\s*\(\s*vec2\s+uv\s*\)/, `main_shader_sentinel(vec2 uv, ${given.join(', ')})`)
    .replace(/\bmain_shader_sentinel\s*\(\s*uv\s*\)/, `main_shader_sentinel(uv, ${names.join(', ')})`)
}
