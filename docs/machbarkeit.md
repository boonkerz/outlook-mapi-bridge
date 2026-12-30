# Machbarkeitsprüfung: EML mit `X-Unsent: 1` im neuen Outlook

Stand: 30.12.2026

## Ergebnis in Kürze

- Der Prototyp (`outlook-bridge.exe`) ist fertig und erzeugt standardkonforme
  EML-Dateien. Das ist unter Linux und Wine geprüft (siehe „Was geprüft ist“).
- **Die eigentliche Kernfrage ist noch offen:** ob das neue Outlook eine solche
  Datei zuverlässig als bearbeitbaren Entwurf öffnet. Das lässt sich nur auf
  einem Windows-11-Rechner mit neuem Outlook prüfen. Die Entwicklungsumgebung
  ist Linux; dort wurde kein Outlook gestartet.
- Die Recherche ergibt ein uneinheitliches Bild (siehe unten). Phase 2 sollte
  erst beginnen, wenn die Testmatrix in diesem Dokument ausgefüllt ist.

## Recherche

| Aussage | Quelle | Bewertung |
|---|---|---|
| Neues Outlook unterstützt weder Simple MAPI noch Extended MAPI; als Ersatz nennt Microsoft die „Share target API“ | [Feature-Vergleich von Microsoft](https://support.microsoft.com/en-us/outlook/getstarted/feature-comparison-between-new-outlook-and-classic-outlook) | offiziell |
| Neues Outlook kann `.eml`, `.msg`, `.oft` öffnen („Öffnen mit → Outlook (new)“) | [Microsoft-Support](https://support.microsoft.com/en-us/outlook/mail/open-eml-msg-and-oft-files-in-new-outlook-and-outlook-on-the-web) | offiziell, sagt aber nichts zu Entwürfen |
| `olk.exe <datei.eml>` öffnet mit `X-Unsent: 1` einen Entwurf | [Microsoft Q&A](https://learn.microsoft.com/en-au/answers/questions/4649483/how-to-open-new-outlook-olk-exe-with-an-eml-file-f), [Beispiel-Gist](https://gist.github.com/SelimBasyouni/efec48a197bfefb59d4ff75797aae15e) | Anwenderberichte |
| `X-Unsent` wird nicht erkannt | [Q&A 2024](https://learn.microsoft.com/en-gb/answers/questions/1644875/x-unsent-1-doesnt-work-on-windows-11-and-new-outlo), [Q&A](https://learn.microsoft.com/en-us/answers/questions/4635248/header-x-unsent-for-eml-files-is-not-recognized-in) | Anwenderberichte, älter |
| Entwürfe aus EML ließen sich zeitweise nicht speichern; behoben ab Version 1.2026.105.100; Outlook verlangt eine gültige `Message-ID` | [Q&A „FIXED“](https://learn.microsoft.com/en-us/answers/questions/5594291/new-eml-files-will-not-save-to-draft-folder-fixed) | Anwenderbericht |
| Bei einem Entwickler funktionierte es erst mit LF- statt CRLF-Zeilenenden | Q&A-Thread zu `olk.exe` (oben) | Einzelbericht |

Eine offizielle Zusage von Microsoft für `X-Unsent` im neuen Outlook wurde nicht
gefunden. Das Verhalten hängt offenbar vom Outlook-Build ab und kann sich mit
jedem Update ändern. Das ist das zentrale Projektrisiko.

Konsequenzen für den Prototyp:

- `X-Unsent: 1` steht als erste Zeile der Datei.
- Jede Datei enthält `Message-ID` und `Date`.
- Kein `From`-Header: Outlook wählt das Absenderkonto.
- Zeilenenden sind CRLF; zum Vergleich gibt es `--line-ending lf`.
- Öffnen per `olk.exe` oder per Dateizuordnung ist umschaltbar (`--open-with`).

## Was geprüft ist

| Prüfung | Ergebnis |
|---|---|
| Unit-Tests (24) für Encoder, Adressen, Injection-Schutz, Argumente | bestanden |
| EML mit Text + HTML, To/Cc/Bcc, drei Anhängen, Unicode-Dateinamen (Umlaute, CJK, 110 Zeichen) mit Pythons `email`-Parser gelesen | alle Header korrekt, Anhänge bytegleich, keine Parser-Defekte, keine Zeile über 78 Zeichen |
| `cargo clippy -D warnings` für Linux, `x86_64-pc-windows-gnullvm`, `i686-pc-windows-msvc` | ohne Befund |
| Release-Exe für Windows x64 gelinkt | 420 KB, hängt nur von System-DLLs ab |
| Exe unter Wine: `--version`, `--no-open` mit Unicode-Pfaden, Fehlerfälle | Datei landet in `%LOCALAPPDATA%\OutlookMapiBridge\drafts\<zufällig>\message.eml`, Inhalt korrekt |

Nicht geprüft: alles, was ein echtes Windows oder Outlook braucht. Der
MSVC-Build (x64/x86) läuft erst in der CI; lokal wurde er nur typgeprüft.

## Testmatrix für Windows 11 (noch auszufüllen)

Vorbereitung: `outlook-bridge.exe` aus dem CI-Artefakt, eine Test-PDF
`C:\Scans\Test.pdf`. Outlook-Version aus *Einstellungen → Allgemein → Info*
notieren.

| Nr. | Fall | Befehl bzw. Schritt | Erwartung | Ergebnis |
|---|---|---|---|---|
| 1 | Ein Anhang, `olk.exe` | `outlook-bridge --open-with outlook C:\Scans\Test.pdf` | Entwurfsfenster mit Anhang | |
| 2 | Dateizuordnung | `outlook-bridge --open-with association C:\Scans\Test.pdf` | wie 1, sofern `.eml` dem neuen Outlook zugeordnet ist | |
| 3 | Mehrere Anhänge | `outlook-bridge a.pdf b.docx "Größe – 日本.pdf"` | alle Anhänge, Namen korrekt | |
| 4 | Nur Text | `--body "Zeile 1"` + Anhang | Text im Entwurf | |
| 5 | Text + HTML | `--body "x" --body-html "<p><b>fett</b></p>"` | HTML-Darstellung | |
| 6 | Empfänger | `--to "Name <a@x.de>; b@x.de" --cc c@x.de --bcc d@x.de` | alle Felder gefüllt | |
| 7 | Outlook geschlossen | Outlook beenden, dann Fall 1 | Outlook startet und zeigt den Entwurf | |
| 8 | Outlook geöffnet | Fall 1 bei laufendem Outlook | neues Entwurfsfenster | |
| 9 | Als Entwurf speichern | Entwurf schließen/speichern | liegt im Ordner „Entwürfe“ | |
| 10 | Senden | Entwurf an eigenes Postfach senden | kommt mit Anhang an, korrektes Absenderkonto | |
| 11 | Signatur | Konto mit automatischer Signatur | Signatur wird eingefügt (ja/nein notieren) | |
| 12 | Postfachtypen | Microsoft 365, Outlook.com, Gmail, IMAP je einmal Fall 10 | je Typ notieren | |
| 13 | LF-Zeilenenden | Fall 1 mit `--line-ending lf` | nur relevant, falls 1 scheitert | |
| 14 | Große Datei | 20-MB-PDF | Verhalten und Dauer notieren | |
| 15 | ScanSnap Home | Exe als Anwendung hinterlegen, scannen | Entwurf mit Scan | |
| 16 | Temp-Datei | EML direkt nach dem Öffnen von Hand löschen, dann senden | zeigt, ob Outlook die Datei nach dem Öffnen noch braucht | |

Mit `--debug` schreibt die Exe ein Protokoll nach
`%LOCALAPPDATA%\OutlookMapiBridge\logs\bridge.log` (gefundene `olk.exe`,
`.eml`-Zuordnung, Dateigröße, Startergebnis; keine Mailinhalte).

Abbruchkriterium: Scheitern die Fälle 1, 9 oder 10 auf einem aktuellen
Outlook-Build auch mit Fall 13, trägt der EML-Ansatz nicht.

## Alternativen, falls EML nicht trägt

| Ansatz | Anhänge | Vereinbar mit den Anforderungen | Einschätzung |
|---|---|---|---|
| `mailto:`-Link | nein | ja | nur für Mails ohne Anhang brauchbar |
| Windows-Freigabe (Share Contract, `DataTransferManager`) mit Outlook als Ziel | ja | ja | von Microsoft als MAPI-Ersatz genannt; der Benutzer muss Outlook im Freigabedialog wählen; Empfänger/Betreff lassen sich vermutlich nicht vorgeben; braucht ein eigenes Fenster. Beste Ausweichlösung, eigener PoC nötig |
| UI-Automatisierung des Outlook-Fensters | ja | ja | bricht bei jedem Oberflächen-Update; nicht empfohlen |
| Microsoft Graph (Entwurf im Postfach anlegen) | ja | **nein** (Zugangsdaten, Cloud-Aufruf durch die Bridge) | technisch am robustesten, aber ausgeschlossen |
| Klassisches Outlook, falls installiert | ja | ja | kein Ersatz, aber als wählbares Ziel in Phase 4 sinnvoll |

## Referenzprojekt go-mapi

[marcfargas/go-mapi](https://github.com/marcfargas/go-mapi) steht unter
**LGPL-3.0-or-later**. Dieses Projekt steht unter MIT. Es wird deshalb **kein
Quellcode übernommen**; das Projekt dient nur als Beleg dafür, dass der
Registrierungsweg funktioniert. Gelesen wurden README, `ENTERPRISE.md` und die
Interceptor-Quellen (`mapi_exports.def`, `mapi_impl.cpp`, `main.cpp`).

Übernommene Erkenntnisse (keine Codeübernahme):

- Registrierung unter `HKLM\SOFTWARE\Clients\Mail\<Name>` mit `DLLPath`;
  getrennte DLLs für x86 und x64; Installation braucht Administratorrechte.
- Exportiert werden `MAPISendMail`, `MAPISendMailW`, `MAPILogon`, `MAPILogoff`,
  `MAPIFreeBuffer`, `MAPISendDocuments`.
- Anhänge müssen vor der Rückkehr aus `MAPISendMail` gesichert sein, weil der
  Aufrufer seine Temp-Dateien danach löschen darf. Der EML-Ansatz erfüllt das
  von selbst: Die Anhänge sind beim Rückkehren bereits in die EML kopiert.
- `DllMain` darf keine Ein-/Ausgabe machen (Loader-Lock).
- Laufende Programme müssen nach der Installation neu gestartet werden.

Nicht geklärt, in Phase 2 an Microsofts Dokumentation und am echten System zu
prüfen: genaue Werte im Registrierungsschlüssel (`DLLPathEx`, Standardwert),
Verhalten unter `WOW6432Node`, ob eine Registrierung unter `HKCU` genügt,
Strukturausrichtung von `MapiMessage`/`MapiMessageW`.
