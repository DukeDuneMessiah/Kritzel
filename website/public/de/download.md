> Lade Kritzl (früher Kritzel), die freie Handschrift-App, für Windows 10 und 11, Linux (AppImage, Flatpak, AUR) und Android-Tablets herunter.
>
> Web page: https://kritzl.org/de/download

Gratis, für immer

# Kritzl herunterladen

Immer die neueste Version, direkt von unserer öffentlichen Release-Seite. Kein Konto, keine Anmeldung, kein Haken.

[ Alle Downloads ansehen ](https://kritzl.org/de/download.md#all)

**Eine App-Store-Version für das iPad kommt noch.** Auf dem iPad läuft Kritzl schon, der App Store ist für ein freies Studierendenprojekt aber teuer, deshalb ist es dort nicht gelistet. Du kannst es nach der [iPad-Anleitung](https://github.com/DukeDuneMessiah/Kritzel/blob/main/docs/IPAD_INSTALLATION.md) selbst bauen und installieren. Es ist noch experimentell. Für iPhone und Mac gibt es noch keine Version.

## Windows

Windows 10 und 11, 64 Bit

Dein Gerät

[ **Installationsprogramm**Empfohlen · fügt Kritzl ins Startmenü ein** ](https://github.com/DukeDuneMessiah/Kritzel/releases/latest/download/Kritzel-Setup.exe) [ **Portable App**Eine Datei, läuft ohne Installation, z. B. vom USB-Stick** ](https://github.com/DukeDuneMessiah/Kritzel/releases/latest/download/kritzel-windows-x64.exe)

### So installierst du es

- Öffne die heruntergeladene `Kritzel-Setup.exe`.
- Zeigt Windows *«Der Computer wurde durch Windows geschützt»*, klick auf **Weitere Informationen** und dann auf **Trotzdem ausführen**. Das erscheint, weil Kritzl ein junges freies Projekt ohne bezahltes Zertifikat ist, nicht weil etwas nicht stimmt.
- Folge dem Installationsprogramm. Danach startest du Kritzl aus dem Startmenü.

Am besten mit Stift (Surface, Wacom, Convertibles), Maus und Touch gehen aber auch.

## Linux

64 Bit, Wayland und X11

Dein Gerät

[ **AppImage**Empfohlen · läuft auf den meisten Distributionen** ](https://github.com/DukeDuneMessiah/Kritzel/releases/latest/download/Kritzel-x86_64.AppImage) [ **Flatpak**In der Sandbox, der Strich folgt etwas später** ](https://github.com/DukeDuneMessiah/Kritzel/releases/latest/download/Kritzel-x86_64.flatpak) [ **Archiv (.tar.gz)**Einfaches Programm zum Entpacken, wo du willst** ](https://github.com/DukeDuneMessiah/Kritzel/releases/latest/download/kritzel-linux-x64.tar.gz)

### So installierst du es

- **AppImage:** Rechtsklick auf die Datei › Eigenschaften › als Programm ausführen erlauben, dann doppelklicken. Oder im Terminal: `chmod +x Kritzel-x86_64.AppImage`.
- **Flatpak:** Datei mit dem Software-Center öffnen oder `flatpak install Kritzel-x86_64.flatpak` ausführen.
- **Arch Linux:** `kritzel` aus dem AUR installieren. Das gibt den schnellsten Stift.

## Android

Tablets mit Android 8 oder neuer

Dein Gerät

[ **Android-App (APK)**Für Tablets mit Stift, z. B. Samsung Galaxy Tab** ](https://github.com/DukeDuneMessiah/Kritzel/releases/latest/download/kritzel-android-arm64.apk)

### So installierst du es

- Öffne diese Seite auf deinem Tablet und tipp oben auf den Download.
- Öffne die heruntergeladene Datei. Android fragt, ob dein Browser Apps installieren darf: einmal erlauben.
- Tipp auf **Installieren**. Kritzl erscheint nun bei deinen anderen Apps.

Kritzl ist noch nicht im Play Store, darum fragt Android nach.

**Sicher und offen.** Jeder Download wird automatisch aus dem öffentlichen Quellcode auf GitHub gebaut. Nichts wird hinzugefügt, nichts versteckt, und Kritzl verfolgt dich nicht.

**Ältere Versionen und Neuerungen.** Jede Version mit einer verständlichen Liste der Änderungen findest du auf der [Release-Seite](https://github.com/DukeDuneMessiah/Kritzel/releases). Deine Hefte funktionieren auch nach Updates weiter.

**iPad?** Noch nicht im App Store, aber du kannst es [selbst installieren](https://github.com/DukeDuneMessiah/Kritzel/blob/main/docs/IPAD_INSTALLATION.md). Eine Mac-Version gibt es nicht.

**Selbst bauen.** Kritzl ist eine einzige Rust-Codebasis. Das [README auf GitHub](https://github.com/DukeDuneMessiah/Kritzel#readme) zeigt, wie du es für jede Plattform baust.

Installiert? [So legst du los →](https://kritzl.org/de/docs.md#start)
