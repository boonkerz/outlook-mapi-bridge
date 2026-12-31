# Outlook MAPI Bridge

Das neue Microsoft Outlook unterstützt kein Simple MAPI. Programme, die darüber
Mails mit Anhang anlegen (ScanSnap Home, Explorer „Senden an“, Word, Excel,
Branchensoftware), laufen deshalb ins Leere. Dieses Projekt schließt die Lücke:
Es erzeugt aus den Daten eine EML-Datei und öffnet sie im neuen Outlook als
Entwurf. Gesendet wird nur vom Benutzer selbst.

**Stand: Proof of Concept.** Vorhanden ist das Kommandozeilenprogramm
`outlook-bridge.exe`. Der Simple-MAPI-Provider folgt, sobald die
[Machbarkeitsprüfung](docs/machbarkeit.md) auf Windows abgeschlossen ist.
Ob das neue Outlook die Datei zuverlässig als Entwurf öffnet, ist noch nicht
auf einem echten System bestätigt.

## Download

Fertige Programme für x64 und x86 liegen unter
[Releases](https://github.com/boonkerz/outlook-mapi-bridge/releases).

## Benutzung

```
outlook-bridge.exe "C:\Scans\Dokument.pdf"
outlook-bridge.exe --to "Büro <buero@example.com>" --subject "Scan" --body "Anbei." a.pdf b.pdf
```

Jeder Dateipfad ohne Option wird als Anhang behandelt. Damit lässt sich die Exe
direkt als Anwendung in ScanSnap Home eintragen.

| Option | Bedeutung |
|---|---|
| `--to`, `--cc`, `--bcc` | Empfänger; wiederholbar oder mit `;` getrennt |
| `--subject`, `--body`, `--body-html` | Betreff, Text, HTML-Text |
| `--attach <Datei>` | Anhang; wiederholbar |
| `--open-with auto\|outlook\|association` | neues Outlook direkt oder über die `.eml`-Zuordnung |
| `--line-ending crlf\|lf` | nur für Kompatibilitätstests |
| `--no-open` | nur die EML schreiben und den Pfad ausgeben |
| `--debug` | Diagnose ausgeben und nach `%LOCALAPPDATA%\OutlookMapiBridge\logs\bridge.log` schreiben |
| `--help`, `--version` | |

Rückgabewerte: 0 Erfolg, 1 Fehler, 2 falscher Aufruf.

## Datenschutz

Keine Telemetrie, keine Netzwerkzugriffe, keine Zugangsdaten, kein Versand.
Entwurfsdateien liegen im Benutzerprofil und werden nach 24 Stunden gelöscht.
Protokolle gibt es nur mit `--debug`; sie enthalten keine Mailinhalte.

## Bauen

```
cargo test --workspace
cargo build --release --target x86_64-pc-windows-msvc
```

Tests und Linting laufen auf jedem Betriebssystem; die Windows-Aufrufe sind auf
anderen Plattformen durch Stubs ersetzt. Die CI baut x64 und x86.

## Dokumentation

- [Machbarkeitsprüfung und Testmatrix](docs/machbarkeit.md)
- [Architektur und Implementierungsplan](docs/architektur.md)

## Lizenz

MIT, siehe [LICENSE](LICENSE).
