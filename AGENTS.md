# Hinweise für Mitwirkende und Coding-Agenten

## Vor jedem Commit

```
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Windows-spezifischer Code muss zusätzlich für ein Windows-Target geprüft
werden (`--target x86_64-pc-windows-msvc` und `i686-pc-windows-msvc`); die CI
tut das.

## Regeln

- Die Bridge sendet nie Mail und meldet nie einen Versand, der nicht
  stattgefunden hat.
- Keine Netzwerkzugriffe, keine Telemetrie, keine Zugangsdaten.
- Mailinhalte (Betreff, Text, Empfänger, Dateiinhalte) gehören nicht ins
  Protokoll.
- Fremdtext gelangt nur validiert oder kodiert in eine EML-Datei. Neue Header
  oder Parameter brauchen einen Test, der Zeilenumbrüche im Eingabewert prüft.
- `unsafe` nur in `outlook-launcher::windows_impl` und später im FFI-Modul von
  `mapi-provider`, jeweils mit `SAFETY`-Kommentar.
- Neue Abhängigkeiten nur mit Begründung in `docs/architektur.md`.
- Keine Platzhalter: Eine Funktion existiert erst, wenn sie etwas tut. Nicht
  unterstützte MAPI-Funktionen geben einen ehrlichen Fehlercode zurück.
- Kein Code aus go-mapi übernehmen (LGPL-3.0-or-later, dieses Projekt ist MIT).
- `mapi32.dll` von Windows wird nie ersetzt oder verändert.

## Aufbau

Siehe [docs/architektur.md](docs/architektur.md). Kurz: `eml-builder` schreibt
die Datei, `outlook-launcher` spricht mit Windows, `bridge-core` verbindet
beides, `bridge-cli` ist die Exe.

Codekommentare und API-Dokumentation sind englisch, die Dokumente unter
`docs/` deutsch.
