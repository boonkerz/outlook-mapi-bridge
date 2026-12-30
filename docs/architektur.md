# Architektur und Implementierungsplan

## Grundidee

Eine Anwendung ruft Simple MAPI auf. Windows lädt über seine eigene, unveränderte
`mapi32.dll` die DLL des als Standard registrierten Mailprogramms. Diese DLL ist
die Bridge: Sie schreibt aus den MAPI-Daten eine EML-Datei mit `X-Unsent: 1`
und öffnet sie im neuen Outlook. Der Benutzer prüft, bearbeitet und sendet
selbst. Die Bridge sendet nie.

```
Anwendung ──MAPISendMail──▶ mapi32.dll (Windows) ──▶ mapi-provider.dll ─┐
ScanSnap / Skript ──Argumente──▶ outlook-bridge.exe ───────────────────┤
                                                                        ▼
                                                                   bridge-core
                                                             prüfen · schreiben · öffnen
                                                              │                    │
                                                         eml-builder        outlook-launcher
                                                         (.eml-Datei)       (olk.exe / Zuordnung)
```

Es gibt keinen Hintergrundprozess. Jeder Aufruf ist ein abgeschlossener Ablauf.

## Crates

| Crate | Aufgabe | Abhängigkeiten | Stand |
|---|---|---|---|
| `eml-builder` | RFC-5322-/MIME-Datei schreiben. Kennt weder Windows noch MAPI. | keine | fertig (Phase 1) |
| `outlook-launcher` | Alle Windows-API-Aufrufe der Exe: `olk.exe` finden, Datei öffnen, Konsole, Fehlerdialog | `windows` | fertig (Phase 1) |
| `bridge-core` | Anwendungslogik: Anfrage prüfen, Entwurfsdatei anlegen, alte Entwürfe löschen, öffnen, Protokoll | `eml-builder`, `outlook-launcher`, `getrandom` | fertig (Phase 1) |
| `bridge-cli` | `outlook-bridge.exe` | `bridge-core` | fertig (Phase 1) |
| `mapi-provider` | Simple-MAPI-DLL (C-ABI), x86 und x64 | `bridge-core` | Phase 2 |
| `bridge-installer` | Registrierung als Mail-Client, Sichern/Wiederherstellen des vorherigen Standards | `windows` | Phase 2 |
| `bridge-gui` | Einstellungen, Status, Test-Mail | `bridge-core`, `bridge-installer` | Phase 4 |

Crates für spätere Phasen werden erst angelegt, wenn sie Code enthalten. Leere
Platzhalter gibt es nicht.

Abhängigkeiten von außen: `windows` (nur unter Windows) und `getrandom`.
Base64, RFC 2047/2231, Datumsformat und Argument-Parser sind selbst geschrieben
und zusammen wenige hundert Zeilen.

## Entscheidungen

**E1 – EML statt API.** Der einzige Weg ohne Zugangsdaten, Cloud-Aufruf und
Add-in. Risiko: `X-Unsent` ist im neuen Outlook nicht zugesagt
(siehe [machbarkeit.md](machbarkeit.md)). Der Start ist deshalb hinter
`outlook_launcher::Strategy` gekapselt; ein anderer Übergabeweg (z. B.
Windows-Freigabe) wäre eine weitere Variante, ohne dass sich `eml-builder`
oder die Front-Ends ändern.

**E2 – Start über den App-Ausführungsalias.** Das neue Outlook ist ein
MSIX-Paket. Gestartet wird `%LOCALAPPDATA%\Microsoft\WindowsApps\olk.exe` mit
dem Dateipfad als einzigem Argument, ohne Shell. Fehlt der Alias, greift die
Dateizuordnung für `.eml` (`ShellExecuteW`).

**E3 – Alle Inhalte Base64.** Textteile und Anhänge sind Base64-kodiert, Header
RFC-2047-kodiert. Unkodierter Fremdtext gelangt nie in die Datei; die
Multipart-Grenze enthält Zeichen, die in Base64 nicht vorkommen. Header- und
MIME-Injection sind damit konstruktiv ausgeschlossen, nicht nur gefiltert.

**E4 – Strenge Adressprüfung.** Nur `local@domain` ohne Leerraum,
Steuerzeichen und Trennzeichen. Strenger als RFC 5322, bewusst.

**E5 – Temporäre Dateien.** Je Entwurf ein Verzeichnis mit 128-Bit-Zufallsnamen
unter `%LOCALAPPDATA%\OutlookMapiBridge\drafts`. Der Ordner erbt die
Zugriffsrechte des Benutzerprofils. Der Dateiname ist fest (`message.eml`),
damit weder Betreff noch Empfänger im Dateisystem stehen. Da kein
Hintergrundprozess läuft und unbekannt ist, wann Outlook fertig gelesen hat,
löscht jeder Lauf Entwürfe, die älter als 24 Stunden sind. Testfall 16 der
Machbarkeitsprüfung klärt, ob früheres Löschen möglich ist.

**E6 – Protokoll nur auf Wunsch.** Ohne `--debug` wird nichts protokolliert.
Mit `--debug`: Anzahl, Größen, Pfade, Fehlertexte. Nie Betreff, Text, Empfänger.

**E7 – GUI-Subsystem.** Die Exe öffnet kein Konsolenfenster, wenn ScanSnap sie
startet. Aus einem Terminal gestartet, hängt sie sich an dessen Konsole. Ohne
Konsole erscheinen Fehler als Dialog.

**E8 – Lizenz MIT.** go-mapi (LGPL-3.0-or-later) wird nur als Referenz gelesen,
kein Code wird übernommen.

## Entwurf für Phase 2 (MAPI-Provider)

Diese Punkte sind Plan, nicht umgesetzt, und vor der Umsetzung an Microsofts
Dokumentation zu Simple MAPI und zur Mail-Client-Registrierung zu prüfen.

- **Exporte.** `MAPISendMail`, `MAPISendMailW`, `MAPISendDocuments`,
  `MAPILogon`, `MAPILogoff`, `MAPIFreeBuffer` werden umgesetzt. Die übrigen
  Simple-MAPI-Funktionen (`MAPIReadMail`, `MAPIFindNext`, `MAPISaveMail`,
  `MAPIDeleteMail`, `MAPIAddress`, `MAPIDetails`, `MAPIResolveName`) werden
  exportiert und geben `MAPI_E_NOT_SUPPORTED` zurück, damit Aufrufer einen
  definierten Fehler statt eines fehlenden Symbols sehen.
- **Kein vorgetäuschter Versand.** `MAPISendMail` öffnet immer den Entwurf,
  auch ohne `MAPI_DIALOG`. `SUCCESS_SUCCESS` bedeutet „an Outlook übergeben“.
  Schlägt das Schreiben oder Öffnen fehl, kommt ein Fehlercode zurück
  (`MAPI_E_ATTACHMENT_NOT_FOUND`, `MAPI_E_ATTACHMENT_OPEN_FAILURE`,
  `MAPI_E_BAD_RECIPTYPE`, `MAPI_E_FAILURE`). Ob der Benutzer später wirklich
  sendet, kann die Bridge nicht wissen; das wird dokumentiert.
- **ANSI und Unicode.** `MAPISendMail` wandelt alle Zeichenketten aus der
  aktiven ANSI-Codepage (`MultiByteToWideChar(CP_ACP)`), `MAPISendMailW`
  arbeitet direkt mit UTF-16. Beide münden in dieselbe `DraftRequest`.
- **Speicher.** Die DLL gibt bei den umgesetzten Funktionen keinen Speicher an
  den Aufrufer zurück. `MAPIFreeBuffer` gibt daher nur frei, was die DLL selbst
  vergeben hat, und das ist zunächst nichts.
- **Panics.** Jede exportierte Funktion umschließt ihren Rumpf mit
  `catch_unwind` und gibt bei einem Panic `MAPI_E_FAILURE` zurück. Das
  DLL-Crate braucht dafür `panic = "unwind"` (die Exe nutzt `abort`).
- **`unsafe`.** Auf ein Modul begrenzt, das die C-Strukturen liest und sofort in
  sichere Rust-Typen kopiert. Jeder Block erhält einen `SAFETY`-Kommentar
  (Clippy erzwingt das bereits).
- **32 und 64 Bit.** Eine DLL je Architektur (`i686-pc-windows-msvc`,
  `x86_64-pc-windows-msvc`), `stdcall` mit undekorierten Namen über eine
  `.def`-Datei. `olk.exe` wird aus beiden gestartet.
- **Registrierung.** `HKLM\SOFTWARE\Clients\Mail\Outlook MAPI Bridge` mit
  `DLLPath`, für 32-Bit-Programme zusätzlich unter `WOW6432Node`; danach als
  Standard-Mail-Client setzen. Der vorherige Standard wird gesichert und bei
  der Deinstallation wiederhergestellt. Schreiben nach `HKLM` braucht bei der
  Installation Administratorrechte, im Betrieb nicht.

## Implementierungsplan

### Phase 1 – Proof of Concept

- [x] Cargo-Workspace, `eml-builder`, `outlook-launcher`, `bridge-core`, `bridge-cli`
- [x] Tests, Clippy, Formatierung, CI-Workflow
- [x] Gegenprüfung der EML mit unabhängigem Parser; Lauf unter Wine
- [ ] **Testmatrix auf Windows 11 mit neuem Outlook** ([machbarkeit.md](machbarkeit.md))
- [ ] ScanSnap Home mit der Exe testen
- [ ] Entscheidung: EML-Ansatz trägt / Ausweichweg

### Phase 2 – MAPI-Provider

1. Registrierung und Ladeverhalten von `mapi32.dll` an Microsofts Dokumentation
   und auf einem Testsystem klären (offene Punkte in machbarkeit.md).
2. `mapi-provider`: Strukturen, Konvertierung, sechs Funktionen, Tests mit
   einem kleinen C-ABI-Testprogramm für x86 und x64.
3. `bridge-installer`: registrieren, deregistrieren, Standard sichern.
4. Tests: Explorer „Senden an → E-Mail-Empfänger“, Word, Excel, ScanSnap,
   eine 32-Bit-Anwendung.

### Phase 3 – Produktreife

Fehlerbilder aus den Tests abarbeiten, Integrationstests in `tests/`,
WiX-MSI (x64 mit beiden DLLs, unbeaufsichtigt, Upgrade, Wiederherstellung),
Release-Workflow mit signierten Artefakten, Dokumentation für GPO/RMM,
WinGet-Manifest.

### Phase 4 – Erweiterungen

Native Einstellungsoberfläche, weitere Zielprogramme (klassisches Outlook,
Thunderbird), ARM64 (`aarch64-pc-windows-msvc`), Richtlinien für Unternehmen.

## Bekannte Lücken im Prototyp

- Ohne Konsole zeigt die Exe Fehler als modalen Dialog. In unbeaufsichtigten
  Umgebungen (Dienst, RMM) würde das blockieren; dafür fehlt noch ein Schalter.
- Keine Größenprüfung der Anhänge. Outlook-Grenzen sind kontoabhängig.
- Der MSVC-Build ist lokal nur typgeprüft; gebaut wird er in der CI.
