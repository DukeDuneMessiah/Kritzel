#!/usr/bin/env python3
"""Erzeugt Kotlin-/Swift-Bindings aus derselben UniFFI-Bibliothek und normalisiert nur Leerraum."""
import os
from pathlib import Path
import platform
import subprocess

ROOT = Path(__file__).resolve().parents[2]
subprocess.run(['cargo', 'build', '--locked', '-p', 'kritzel-ffi', '--features', 'bindgen'], cwd=ROOT, check=True)
lib = {'Windows': 'kritzel_ffi.dll', 'Darwin': 'libkritzel_ffi.dylib'}.get(platform.system(), 'libkritzel_ffi.so')
target = Path(os.environ.get('CARGO_TARGET_DIR', str(ROOT / 'target')))
if not target.is_absolute():
    target = ROOT / target
for lang in ('kotlin', 'swift'):
    out = ROOT / 'kritzel-ffi/bindings' / lang
    subprocess.run(['cargo', 'run', '--locked', '-q', '-p', 'kritzel-ffi', '--features', 'bindgen',
                    '--bin', 'uniffi-bindgen', '--', 'generate', '--library', str(target / 'debug' / lib),
                    '--language', lang, '--out-dir', str(out), '--no-format'], cwd=ROOT, check=True)
    for path in out.rglob('*'):
        if path.is_file():
            path.write_text('\n'.join(line.rstrip() for line in path.read_text(encoding='utf-8').splitlines()).rstrip() + '\n', encoding='utf-8')
