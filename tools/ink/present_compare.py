#!/usr/bin/env python3
"""Evaluates the frame times of a recording made with KRITZEL_PEN_LOG: when does the compositor take a frame, and does the tip hit?

    python3 tools/ink/present_compare.py trainingsdaten/vergleich/linux/NAME.log

PC: present, PS: visible with the time of the frame flip, PD: replaced, PT: tip of the present thread.
Per frame flip, two frames bound the true deadline: the one shown was still in time, the next one no longer.
"""
import sys
from collections import Counter


def pct(values, *qs):
    values = sorted(v for v in values if v == v)
    if not values:
        return "-"
    return " ".join(f"p{q}={values[min(len(values) - 1, int(len(values) * q / 100))]:.2f}" for q in qs) + f" n={len(values)}"


def main():
    calls, shown, discarded, tails = {}, [], 0, []
    cursor_calls, cursor_shown = {}, []
    nearby_tails = {}
    last_tail = None
    for line in open(sys.argv[1], errors="replace"):
        p = line.split()
        if not p:
            continue
        if p[0] == "PC":
            count, at = int(p[2]), float(p[1])
            calls[count] = at
            # PT has no frame ID. A nearby PT since the last PC is evidence of the
            # sample used for this image, but a late overlay can still be skipped.
            if last_tail is not None and 0 <= at - last_tail[0] <= 2:
                nearby_tails[count] = last_tail
            last_tail = None
        elif p[0] == "PS":
            shown.append(dict(flip=float(p[1]), count=int(p[2]), refresh=int(p[3]) / 1e6, vsync=p[4] == "1", zero=p[5] == "1"))
        elif p[0] == "PD":
            discarded += 1
        elif p[0] == "PT":
            tail = (float(p[1]), float(p[2]), float(p[3]), float(p[4]))
            tails.append(tail)
            last_tail = tail
        elif p[0] == "CC":
            cursor_calls[int(p[2])] = float(p[1])
        elif p[0] == "CS":
            cursor_shown.append((float(p[1]), int(p[2])))
    print(f"Presents {len(calls)}, sichtbar {len(shown)}, ersetzt {discarded}, Spitzen im Present-Thread {len(tails)}")
    if not shown:
        return
    print("Flags (vsync, ohne Kopie):", Counter((s["vsync"], s["zero"]) for s in shown).most_common())
    print("Gemeldete Bildperiode ms:", pct([s["refresh"] for s in shown if s["refresh"] > 0], 50))
    unsynced = [s for s in shown if not s["vsync"]]
    print(f"Ohne VSync gemeldet: {len(unsynced)}/{len(shown)} ({100 * len(unsynced) / len(shown):.1f} %)")
    shown = [s for s in shown if s["count"] in calls]
    if not shown:
        return
    shown.sort(key=lambda s: s["count"])
    for s in shown:
        s["d"] = s["flip"] - calls[s["count"]]
        following = calls.get(s["count"] + 1)
        s["missed"] = s["flip"] - following if following is not None and following < s["flip"] else float("nan")

    def summary(name, part):
        if not part:
            return
        print(f"== {name}: {len(part)} sichtbare Bilder")
        print("   Present bis Bildwechsel, gezeigt:", pct([s["d"] for s in part], 1, 10, 50, 90, 99))
        point_ages = []
        for s in part:
            tail = nearby_tails.get(s["count"])
            if tail is not None and s["flip"] >= tail[0]:
                point_ages.append(s["flip"] - tail[0] + tail[1])
        if point_ages:
            print("   Geschätztes Punktalter am Bildwechsel:", pct(point_ages, 50, 90, 99))
        if not part[0]["vsync"]:
            return
        print("   Nächstes Bild verpasste um      :", pct([s["missed"] for s in part], 50, 90, 99, 100))
        tight = [s for s in part if s["missed"] == s["missed"] and s["d"] - s["missed"] < 3]
        print("   Geschätzter Stichtag (Spanne < 3 ms):", pct([(s["d"] + s["missed"]) / 2 for s in tight], 10, 50, 90))

    summary("Synchronisiert, mit Compositor", [s for s in shown if s["vsync"] and not s["zero"]])
    summary("Synchronisiert, ohne Kopie", [s for s in shown if s["vsync"] and s["zero"]])
    summary("Ohne VSync, mit Compositor", [s for s in shown if not s["vsync"] and not s["zero"]])
    summary("Ohne VSync, ohne Kopie", [s for s in shown if not s["vsync"] and s["zero"]])

    if unsynced:
        print("Phasenvergleich entfällt bei asynchronen Bildwechseln.")
    else:
        compare_refresh_phase(shown, calls)

    # Cursor tip: own frames on the cursor plane, same evaluation as for the window.
    if cursor_calls:
        ways = [flip - cursor_calls[count] for flip, count in cursor_shown if count in cursor_calls]
        print(f"Cursor-Spitze: {len(cursor_calls)} Bilder, {len(cursor_shown)} sichtbar gemeldet")
        print("   Commit bis Bildwechsel:", pct(ways, 1, 10, 50, 90, 99))
        if not cursor_shown:
            print("   KWin meldet für die Cursor-Fläche keine Anzeigezeiten. Der Stichtag bleibt bei der Annahme von 2 ms.")
    if tails:
        print("Spitze im Present-Thread: Alter", pct([t[1] for t in tails], 50, 95), "| Licht", pct([t[2] for t in tails], 5, 50, 95),
              "| Vorlauf", pct([t[3] for t in tails], 50, 95))


def compare_refresh_phase(shown, calls):
    # The replay assumes a fixed VBlank cadence. Wayland reports 0 if no fixed period is known.
    if any(s["refresh"] <= 0 for s in shown):
        print("Phasenvergleich entfällt bei unbekannter Bildperiode.")
        return
    period = sorted(s["refresh"] for s in shown)[len(shown) // 2]
    real_flip, index, pending = {}, 0, sorted(calls)
    for s in shown:
        while index < len(pending) and pending[index] <= s["count"]:
            real_flip[pending[index]] = s["flip"]
            index += 1
    visible = {s["count"] for s in shown}
    flips = sorted(shown, key=lambda s: s["flip"])

    def rule(name, pick, length=31):
        position, window, counted = 0, [], Counter()
        for count in pending:
            at = calls[count]
            while position < len(flips) and flips[position]["flip"] < at:
                window = (window + [flips[position]["d"]])[-length:]
                position += 1
            if len(window) < 8 or count not in visible:
                continue
            flip = period - (at - flips[position - 1]["flip"]) % period
            deadline = pick(sorted(window))
            while flip < deadline:
                flip += period
            counted[round((at + flip - real_flip[count]) / period)] += 1
        total = sum(counted.values())
        if not total:
            print(f"   {name:30} zu wenige passende Bilder")
            return
        far = sum(v for k, v in counted.items() if k > 0)
        short = sum(v for k, v in counted.items() if k < 0)
        print(f"   {name:30} zu weit {100 * far / total:5.1f} %  richtig {100 * counted[0] / total:5.1f} %  zu kurz {100 * short / total:5.1f} %")

    print("Sichtbare Bilder: Trifft die Spitze den Bildwechsel?")
    rule("unteres Dezil von 31", lambda v: v[len(v) // 10])
    rule("zweitkleinster von 31", lambda v: v[1])
    rule("kleinster von 31", lambda v: v[0])
    rule("kleinster von 61", lambda v: v[0], 61)


if __name__ == "__main__":
    main()
