"""Translate SM4 assembly while preserving the SHDR/SHEX binary literals."""
import math
from pathlib import Path
import re
import struct


IMMEDIATE_WIDTH = {0x4001: 1, 0x4002: 4}


def constants(path):
    """Read inline operands and the immediate constant buffer in one pass."""
    data = Path(path).read_bytes()
    if len(data) < 32 or data[:4] != b"DXBC":
        raise ValueError(f"{path}: invalid DXBC header")
    count = struct.unpack_from("<I", data, 28)[0]
    if count > (len(data) - 32) // 4:
        raise ValueError(f"{path}: truncated DXBC chunk directory")
    for offset in struct.unpack_from(f"<{count}I", data, 32):
        if offset < 32 + 4 * count or offset + 8 > len(data):
            raise ValueError(f"{path}: invalid chunk offset {offset}")
        tag, size = struct.unpack_from("<4sI", data, offset)
        if tag not in (b"SHDR", b"SHEX"):
            continue
        if size < 8 or size % 4 or offset + 8 + size > len(data):
            raise ValueError(f"{path}: invalid shader chunk size {size}")
        words = struct.unpack_from(f"<{size // 4}I", data, offset + 8)
        break
    else:
        raise ValueError(f"{path}: no shader chunk")

    if words[1] != len(words):
        raise ValueError(f"{path}: inconsistent shader length")
    inline, buffer = [], []
    i = 2
    while i < len(words):
        token = words[i]
        custom = token & 0x7ff == 53
        if custom and i + 1 == len(words):
            raise ValueError(f"{path}: missing custom data length at word {i}")
        # Custom data records store the length in a separate word.
        length = words[i + 1] if custom else (token >> 24) & 127
        if length < (2 if custom else 1) or i + length > len(words):
            raise ValueError(f"{path}: invalid instruction length {length} at word {i}")
        end = i + length
        if custom:
            if token >> 11 == 3:
                if (length - 2) % 4:
                    raise ValueError(f"{path}: incomplete constant vector at word {i}")
                buffer.extend(literal(words[j:j + 4]) for j in range(i + 2, end, 4))
        else:
            j = i + 1
            while j < end:
                width = IMMEDIATE_WIDTH.get(words[j])
                j += 1
                if width:
                    if j + width > end:
                        raise ValueError(f"{path}: truncated immediate at word {j}")
                    inline.append(words[j:j + width])
                    j += width
        i = end
    return iter(inline), buffer


def literal(words):
    count = len(words)
    values = struct.unpack(f"<{count}f", struct.pack(f"<{count}I", *words))
    if not all(math.isfinite(v) for v in values):
        bits = ", ".join(f"{word:#x}u" for word in words)
        return f"bitcast<vec4<f32>>(vec4<u32>({bits}))"
    return f"vec4<f32>({', '.join(map(repr, values))})"


def splitargs(text):
    return [part.strip() for part in re.split(r",\s*(?![^()]*\))", text)]


def signature(text, which):
    end = "Output" if which == "Input" else "Patch"
    section = text.split(f"// {which} signature:", 1)[1].partition(f"// {end} signature:")[0]
    pattern = r"^//\s+(\w+)\s+(\d+)\s+([xyzw]+)\s+(\d+)\s+(\w+)\s+\w+"
    return {int(slot): (name, int(index), mask, system)
            for name, index, mask, slot, system in re.findall(pattern, section, re.M)}


def resources(text):
    pattern = r"^//\s+(\w+)\s+(?:sampler|texture)\s+\w+\s+(\w+)\s+([st]\d+)\s+1"
    return {slot: (name, dimension) for name, dimension, slot in re.findall(pattern, text, re.M)}


def registers(asm):
    buffers = dict(re.findall(r"^//\s+([\w$]+)\s+cbuffer\s+\w+\s+\w+\s+cb(\d+)", asm, re.M))
    for group, body in re.findall(r"// cbuffer ([\w$]+)\n(.*?)(?=// \})", asm, re.S):
        if group not in buffers:
            continue
        for name, offset, size, tail in re.findall(
            r"//\s+float\d?\s+(\w+);\s*// Offset:\s*(\d+) Size:\s*(\d+)(.*)", body
        ):
            if "unused" not in tail:
                start, width = int(offset), int(size)
                if start % 4 or width % 4:
                    raise ValueError(f"Misaligned shader constant {group}.{name}")
                yield name, int(buffers[group]), start // 4, width // 4


class Port:
    def __init__(self, evidence, stage):
        self.stage = stage
        self.text = Path(evidence["asm"]).read_text().rstrip("\0")
        _, version, self.body = self.text.partition(f"{stage}_4_0\n")
        if not version:
            raise ValueError(f"{evidence['asm']}: expected {stage}_4_0 assembly")
        self.immediates, self.icb = constants(evidence["path"])
        self.lines = []
        self.temp = 0
        self.inputs = signature(self.text, "Input")
        self.outputs = signature(self.text, "Output")
        self.resources = resources(self.text)
        self.input_builtin = next((i for i, v in self.inputs.items() if v[3] == "POS"), None)
        self.output_builtin = next((i for i, v in self.outputs.items() if v[3] == "POS"), None)

    def register(self, name):
        if name.startswith("v"):
            slot = int(name[1:])
            if self.stage == "vs":
                return self.fields[self.inputs[slot][:2]]
            return "input.position" if slot == self.input_builtin else "input." + name
        if name.startswith("cb"):
            buffer, index = map(int, name[2:-1].split("["))
            return self.code_constants[index] if buffer == 0 else self.dynamic[buffer, index]
        return name

    def operand(self, arg, integer=False):
        neg = arg.startswith("-")
        arg = arg.removeprefix("-")
        absolute = arg.startswith("|")
        arg = arg.strip("|")
        if arg.startswith("l("):
            words = next(self.immediates, None)
            if words is None:
                raise ValueError(f"{self.stage}: missing binary immediate for {arg}")
            value = literal(words)
        else:
            match = re.fullmatch(r"(cb\d+\[\d+\]|icb\[r\d+\.[xyzw] \+ \d+\]|[rvo]\d+)(?:\.([xyzw]{1,4}))?", arg)
            if not match:
                raise ValueError(f"{self.stage}: unsupported operand {arg}")
            name, swizzle = match.groups()
            value = self.register(name)
            if swizzle:
                value = f"({value}).{swizzle.ljust(4, swizzle[-1])}"
        if integer:
            value = f"bitcast<vec4<i32>>({value})"
        if absolute:
            value = f"abs({value})"
        return f"-({value})" if neg else value

    def write(self, dest, expression, *, capture=False):
        """Emit one DXBC register write. A second consumer needs the unmasked value."""
        if dest == "null":
            return
        base, _, mask = dest.partition(".")
        mask = mask or "xyzw"
        index = self.temp
        self.temp += 1
        # Split masks (e.g. xzw) must not evaluate texture reads twice.
        if capture or mask not in "xyzw":
            name = f"instruction_{index}"
            self.lines.append(f"    let {name} = {expression};")
            if mask == "xyzw":
                self.lines.append(f"    {base} = {name};")
            else:
                components = [f"{name if c in mask else base}.{c}" for c in "xyzw"]
                self.lines.append(f"    {base} = vec4<f32>({', '.join(components)});")
            return name
        if mask == "xyzw":
            self.lines.append(f"    {base} = {expression};")
        elif len(mask) == 1:
            self.lines.append(f"    {base}.{mask} = ({expression}).{mask};")
        else:
            # WGSL only allows one component on the left of an assignment.
            before, _, after = "xyzw".partition(mask)
            left = f"{base}.{before}, " if before else ""
            right = f", {base}.{after}" if after else ""
            self.lines.append(f"    {base} = vec4<f32>({left}({expression}).{mask}{right});")

    def sample(self, opcode, coordinate, texture, sampler, *params):
        slot = texture.split(".")[0]
        uv = self.operand(coordinate)
        dims = "xyz" if self.resources[slot][1] in ("cube", "3d") else "xy"
        args = [self.texture_vars[slot], self.sampler_vars[sampler], f"({uv}).{dims}"]
        suffix = {"sample": "", "sample_l": "Level", "sample_b": "Bias", "sample_d": "Grad"}[opcode]
        if suffix:
            mask = dims if suffix == "Grad" else "x"
            args.extend(f"({self.operand(p)}).{mask}" for p in params)
        return f"textureSample{suffix}({', '.join(args)})"

    def expression(self, opcode, args):
        if opcode in ("sample", "sample_l", "sample_b", "sample_d"):
            return self.sample(opcode, *args)
        values = [self.operand(arg, integer=opcode == "iadd") for arg in args]
        if opcode in FUNCTIONS:
            return f"{FUNCTIONS[opcode]}({', '.join(values)})"
        if opcode in ("dp2", "dp3", "dp4"):
            mask = "xyzw"[:int(opcode[-1])]
            a, b = values
            return f"vec4<f32>(dot(({a}).{mask}, ({b}).{mask}))"
        if opcode in COMPARISONS:
            a, b = values
            test = f"({a}) {COMPARISONS[opcode]} ({b})"
            return f"bitcast<vec4<f32>>(select(vec4<u32>(0u), vec4<u32>(0xffffffffu), {test}))"
        if opcode not in OPERATIONS:
            raise ValueError(f"{self.stage}: unsupported instruction {opcode}")
        return OPERATIONS[opcode].format(*values)

    def translate(self):
        registers = set(re.findall(r"\b([ro]\d+)\b", self.body))
        for name in sorted(registers, key=lambda r: (r[0], int(r[1:]))):
            self.lines.append(f"    var {name}: vec4<f32>;")
        for line in self.body.splitlines():
            line = line.strip()
            if not line or line.startswith(("dcl_", "//")) or line == "ret":
                continue
            if line in ("else", "endif"):
                self.lines.append("    } else {" if line == "else" else "    }")
                continue
            raw, operands = line.split(maxsplit=1)
            opcode = raw.removesuffix("_sat")
            dest, *args = splitargs(operands)
            self.instruction = opcode, args
            if opcode in ("if_nz", "if_z", "discard_nz"):
                compare = "==" if opcode == "if_z" else "!="
                action = " discard; }" if opcode == "discard_nz" else ""
                self.lines.append(f"    if bitcast<vec4<u32>>({self.operand(dest)}).x {compare} 0u {{{action}")
            elif opcode == "sincos":
                # Either output may overlap the input register.
                angle = f"angle{self.temp}"
                self.lines.append(f"    let {angle} = {self.operand(args[1])};")
                self.write(dest, f"sin({angle})")
                self.write(args[0], f"cos({angle})")
            else:
                rhs = self.expression(opcode, args)
                if raw.endswith("_sat"):
                    rhs = f"clamp({rhs}, vec4<f32>(0.0), vec4<f32>(1.0))"
                self.write(dest, rhs)
        if next(self.immediates, None) is not None:
            raise ValueError(f"{self.stage}: unconsumed binary immediates")
        return "\n".join(self.lines)


FUNCTIONS = {
    "mad": "fma", "min": "min", "max": "max", "sqrt": "sqrt", "rsq": "inverseSqrt",
    "exp": "exp2", "log": "log2", "frc": "fract", "round_ni": "floor", "round_z": "trunc",
    "deriv_rtx": "dpdx", "deriv_rty": "dpdy",
}
COMPARISONS = {"lt": "<", "ge": ">=", "eq": "==", "ne": "!="}
OPERATIONS = {
    "mov": "{0}",
    "add": "({0}) + ({1})",
    "mul": "({0}) * ({1})",
    "div": "({0}) / ({1})",
    "movc": "select({2}, {1}, bitcast<vec4<u32>>({0}) != vec4<u32>(0u))",
    "iadd": "bitcast<vec4<f32>>({0} + {1})",
    "and": "bitcast<vec4<f32>>(bitcast<vec4<u32>>({0}) & bitcast<vec4<u32>>({1}))",
    "or": "bitcast<vec4<f32>>(bitcast<vec4<u32>>({0}) | bitcast<vec4<u32>>({1}))",
    "ftoi": "bitcast<vec4<f32>>(vec4<i32>({0}))",
    "itof": "vec4<f32>(bitcast<vec4<i32>>({0}))",
}
