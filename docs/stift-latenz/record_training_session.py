#!/usr/bin/env python3
"""Bounded background recording with a completion manifest; optionally a narrowly scoped Git push."""
import argparse
from datetime import datetime, timezone
import hashlib
import json
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]


def now():
    return datetime.now(timezone.utc).isoformat()


def write(path, data):
    temporary = path.with_suffix('.tmp')
    temporary.write_text(json.dumps(data, indent=2, ensure_ascii=False) + '\n', encoding='utf-8')
    temporary.replace(path)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--seconds', type=int, default=600)
    parser.add_argument('--publish', action='store_true')
    parser.add_argument('--label', default='onenote-alltag')
    parser.add_argument('--feedback', default='')
    args = parser.parse_args()
    if not 1 <= args.seconds <= 3600:
        parser.error('Dauer muss zwischen 1 und 3600 Sekunden liegen')
    stamp = datetime.now().strftime('%Y%m%d-%H%M%S')
    session_id = args.label + '-' + stamp
    source_commit = subprocess.run(['git', '-C', str(ROOT), 'rev-parse', '--short', 'HEAD'],
                                   check=True, capture_output=True, text=True).stdout.strip()
    raw = ROOT / 'trainingsdaten/predict' / ('stift-' + session_id + '.log')
    session_file = ROOT / 'trainingsdaten/sitzungen' / (session_id + '.json')
    diagnostics = ROOT / 'target/ink-training/sessions' / session_id
    raw.parent.mkdir(parents=True, exist_ok=True)
    session_file.parent.mkdir(parents=True, exist_ok=True)
    diagnostics.mkdir(parents=True, exist_ok=True)
    if raw.exists() or session_file.exists():
        raise RuntimeError('Sitzungsdatei existiert bereits')
    session = dict(id=session_id, status='starting', started_utc=now(), duration_seconds=args.seconds,
                   raw_file=raw.relative_to(ROOT).as_posix(), usage='Normale Handschrift in OneNote',
                   source_commit=source_commit,
                   user_feedback=args.feedback,
                   model_sha256=hashlib.sha256((ROOT / 'kritzel-core/src/ink_model.bin').read_bytes()).hexdigest(),
                   features=False, publish_requested=args.publish)
    write(session_file, session)
    with (diagnostics / 'stdout.txt').open('w', encoding='utf-8') as stdout, (diagnostics / 'stderr.txt').open('w', encoding='utf-8') as stderr:
        child = subprocess.Popen([sys.executable, str(ROOT / 'docs/stift-latenz/windows_stift_mitschnitt.py'),
                                  '--dauer', str(args.seconds), '--label', args.label,
                                  '--output', str(raw)], cwd=ROOT, stdin=subprocess.DEVNULL,
                                 stdout=stdout, stderr=stderr,
                                 creationflags=getattr(subprocess, 'CREATE_NO_WINDOW', 0))
        session.update(status='recording', recorder_pid=child.pid)
        write(session_file, session)
        try:
            returncode = child.wait(timeout=args.seconds + 30)
        except subprocess.TimeoutExpired:
            # Only stop the recorder started here, never Kritzel or OneNote.
            child.kill()
            returncode = child.wait()
            session['watchdog_timeout'] = True
    session.update(status='completed' if returncode == 0 else 'failed', ended_utc=now(), exit_code=returncode)
    if raw.exists():
        session.update(bytes=raw.stat().st_size, sha256=hashlib.sha256(raw.read_bytes()).hexdigest())
    write(session_file, session)
    if returncode != 0:
        return
    from train_context_model import load
    strokes = load(raw)
    session.update(contacts=len(strokes), contact_samples=sum(map(len, strokes)),
                   training_samples=sum(max(0, len(s) - 3) for s in strokes))
    write(session_file, session)
    subprocess.run([sys.executable, str(ROOT / 'docs/stift-latenz/organize_training.py')], cwd=ROOT, check=True)
    completion = dict(status='saved_and_indexed', ended_utc=now(), session_file=session_file.relative_to(ROOT).as_posix())
    write(diagnostics / 'completion.json', completion)
    if not args.publish:
        return
    # Do not include unrelated staged changes in an automatic commit.
    git = lambda *a: subprocess.run(['git', '-C', str(ROOT), *a], check=True, capture_output=True, text=True, encoding='utf-8')
    allowed = {raw.relative_to(ROOT).as_posix(), session_file.relative_to(ROOT).as_posix(), 'trainingsdaten/corpus.json'}
    try:
        if git('branch', '--show-current').stdout.strip() != 'main':
            raise RuntimeError('Branch wurde gewechselt; Aufnahme bleibt lokal gesichert, kein automatischer Commit.')
        staged = set(git('diff', '--cached', '--name-only').stdout.splitlines())
        if staged - allowed:
            raise RuntimeError('Andere vorgemerkte Änderungen vorhanden; Aufnahme bleibt lokal gesichert.')
        git('add', '--', *sorted(allowed))
        git('commit', '-m', f'data: OneNote-Stiftaufnahme {session_id} und Korpusmanifest')
        commit = git('rev-parse', 'HEAD').stdout.strip()
        git('push', 'upstream', 'main')
        completion.update(status='pushed', commit=commit)
    except (subprocess.CalledProcessError, RuntimeError) as error:
        completion.update(status='saved_publish_pending', error=str(error),
                          details=getattr(error, 'stderr', None))
    write(diagnostics / 'completion.json', completion)


if __name__ == '__main__':
    main()
