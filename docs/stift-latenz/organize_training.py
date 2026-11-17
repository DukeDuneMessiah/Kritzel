#!/usr/bin/env python3
"""Collects complete recordings, checks for duplicates and writes the shared corpus."""
from pathlib import Path
import hashlib
import json
import shutil
from train_context_model import load

ROOT = Path(__file__).resolve().parents[2]


def main():
    destination = ROOT / 'trainingsdaten/predict'
    destination.mkdir(parents=True, exist_ok=True)
    # Recordings already in trainingsdaten/predict/ stay available even without local target/ files.
    sources = sorted(destination.glob('*.log'))
    sources += sorted((ROOT / 'docs/stift-latenz').glob('stift-*.log'))
    sources += sorted((ROOT / 'target/ink-training').glob('stift-*.log'))
    prior_file = ROOT / 'trainingsdaten/corpus.json'
    prior = json.loads(prior_file.read_text(encoding='utf-8')) if prior_file.exists() else {}
    provenance = {r['sha256']: r['source'] for r in prior.get('recordings', [])}
    seen = set()
    recordings = []
    for source in sources:
        raw = source.read_bytes()
        sha = hashlib.sha256(raw).hexdigest()
        # Historical doc/ copies may have different line endings because of Git autocrlf.
        # The canonical predict/ bytes are kept; such copies do not count twice.
        content_sha = hashlib.sha256(raw.replace(b'\r\n', b'\n')).hexdigest()
        if content_sha in seen:
            continue
        seen.add(content_sha)
        strokes = load(source)
        eligible = sum(max(0, len(s) - 3) for s in strokes)
        entry = dict(source=provenance.get(sha, source.relative_to(ROOT).as_posix()),
                     sha256=sha, bytes=source.stat().st_size, contacts=len(strokes),
                     contact_samples=sum(map(len, strokes)), training_samples=eligible,
                     status='included' if eligible else 'no_eligible_pen_samples')
        if eligible:
            target = destination / source.name
            if target.exists() and hashlib.sha256(target.read_bytes()).hexdigest() != sha:
                raise ValueError('Namenskollision: ' + str(target))
            if source != target:
                shutil.copy2(source, target)
            entry['file'] = target.relative_to(ROOT).as_posix()
        recordings.append(entry)
    manifest = dict(format=1, scope='Alle vollständigen Aufnahmen, SHA-256-dedupliziert; keine abgeleiteten Splits.',
                    recordings=recordings)
    prior_file.write_text(json.dumps(manifest, indent=2, ensure_ascii=False) + '\n', encoding='utf-8')
    print(f'{sum(r["status"] == "included" for r in recordings)} Aufnahmen, '
          f'{sum(r["training_samples"] for r in recordings)} Trainingspositionen')


if __name__ == '__main__':
    main()
