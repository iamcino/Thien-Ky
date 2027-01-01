"""What a crash file says: signal, where, and the stack's addresses by module."""
import glob, struct, sys
seen = 0
for path in sorted(glob.glob(sys.argv[1] + '/**/*.dmp', recursive=True))[:int(sys.argv[2])]:
    d = open(path, 'rb').read(); u = lambda f, at: struct.unpack_from('<' + f, d, at)
    _, _, n, at = u('4I', 0); streams = {}
    for i in range(n): k, size, rva = u('3I', at + 12 * i); streams[k] = (size, rva)
    mods = []
    size, rva = streams[4]
    for i in range(u('I', rva)[0]):
        base, msize, _, _, name = u('QIIII', rva + 4 + 108 * i); ln = u('I', name)[0]
        mods.append((base, base + msize, d[name + 4:name + 4 + ln].decode('utf-16le').split('/')[-1]))
    def where(a):
        for lo, hi, name in mods:
            if lo <= a < hi: return f'{name}+{a - lo:#x}'
    _, rva = streams[6]; tid, _, code, flags, _, addr = u('IIIIQQ', rva); csize, crva = u('II', rva + 160)
    rip, rsp = u('Q', crva + 0xf8)[0], u('Q', crva + 0x98)[0]
    regs = ' '.join(f'{x}={u("Q", crva + 0x78 + 8 * i)[0]:#x}' for i, x in enumerate('rax rcx rdx rbx rsp rbp rsi rdi r8 r9 r10 r11 r12 r13 r14 r15'.split()))
    print(path.split('/')[-1], f'signal {code} flags {flags:#x} address {addr:#x} at {where(rip) or "no module " + hex(rip)}'); print('  ', regs)
    size, rva = streams[3]; stack = []
    for i in range(u('I', rva)[0]):
        t = u('IIIIQQIIII', rva + 4 + 48 * i)
        if t[0] == tid:
            start, slen, srva = t[5], t[6], t[7]
            for a in range(max(rsp, start) & ~7, min(start + slen, rsp + 6000), 8):
                w = where(u('Q', srva + a - start)[0]); v = u('Q', srva + a - start)[0]
                if w and not w.startswith('['): stack.append(w)
    print('  ', ' '.join(stack[:60]))
