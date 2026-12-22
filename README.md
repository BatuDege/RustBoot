# RustBoot

RustBoot ist ein experimenteller x86-64-UEFI-Bootmanager mit einer gemeinsamen Rust-App für Windows und Linux. Eigene EFI-Dateien werden unter `EFI/RustBoot` abgelegt. Vorhandene Betriebssystem-Loader bleiben erhalten.

## Vor dem ersten Test

Zuerst in einer isolierten VM mit UEFI und GPT ausprobieren. Der Prototyp ist unsigniert. Die Installation setzt gemeldetes, deaktiviertes Secure Boot voraus. Die App verändert Secure Boot und BitLocker nicht. Änderungen der Startkette können BitLocker zur Wiederherstellung auffordern. Vor Hardwaretests den Wiederherstellungsschlüssel und einen funktionsfähigen alternativen Startweg bereithalten.

Die QEMU-Tests verwenden zwei kleine EFI-Testprogramme. Echte Windows- und Linux-Starts, die UAC-/Polkit-Dialoge und das Verhalten auf verschiedenen Mainboards müssen separat getestet werden.

## Bedienung

1. Alle drei Dateien des passenden Pakets zusammen in einem vertrauenswürdigen Verzeichnis ablegen. Unter Linux bei Bedarf `chmod +x desktop helper` ausführen. Die App als normaler Benutzer mit `desktop.exe` oder `./desktop` starten.
2. **Systeme erkennen** liest mit einem einmalig erhöhten Helfer die Firmware und die gemeinsame Konfiguration. Die App startet bei jeder geschützten Aktion einen neuen Helfer über UAC oder pkexec. Die beiden Prozesse tauschen eine Anfrage und eine Antwort über Loopback aus.
3. **Übersicht** bietet bestätigte einmalige Neustarts über BootNext an. Das geht bereits vor der Installation. Ein bestehender einmaliger Startauftrag wird nicht überschrieben. Vorher offene Dateien speichern.
4. **Hotkeys & Start** legt das Standardziel, die Wartezeit von 250 bis 10.000 ms und die Reihenfolge fest. Anfangs ist der erste erkannte Eintrag Standard. W wird dem ersten Windows Boot Manager zugeordnet, X dem ersten anderen EFI-Ziel. Vor der Installation kontrollieren, ob X wirklich Linux ist. Y öffnet bei unterstützter Firmware das Setup über einen Neustart. ESC bleibt für das Menü reserviert. Entf löscht eine Belegung. Ein Entfernen aus den Einstellungen löscht keinen Firmware-Eintrag.
5. **Installation** registriert RustBoot zuletzt in BootOrder. **Einmaliger Teststart** startet den Rechner neu. Nach erfolgreicher Übergabe die App im gestarteten System erneut öffnen und einlesen. Nur wenn BootCurrent RustBoot meldet, wird **Dauerhaft aktivieren** angeboten. Andernfalls bleibt die ursprüngliche Priorität erhalten.
6. Bei späteren Änderungen **Speichern** wählen. Import lädt einen Entwurf. Neu einlesen verwirft den Entwurf. Die JSON-Datei enthält Schema-Version 1, einen nullbasierten Standardindex und EFI-Ziele mit Bootnummer, GPT-GUID in EFI-Bytereihenfolge und Pfad. Beim Schreiben wird die letzte gültige Fassung gesichert.

## Omarchy direkt über eine UKI starten

„Systeme erkennen“ sucht unter Windows und Linux auf zugänglichen GPT-EFI-Systempartitionen in `EFI\Linux` nach x64-EFI-Anwendungen mit einer eingebetteten Linux-Sektion. Der angezeigte Omarchy-Name stammt aus dem Dateinamen. Die Erkennung prüft keine Signatur. Nur bekannte Dateien von vertrauenswürdigen Laufwerken auswählen.

1. Bei einer bestehenden Installation zuerst über „Installation“ die „EFI-Datei reparieren“, damit der Bootloader direkte UKI-Ziele versteht.
2. Unter „Hotkeys & Start“ auf „UKIs hinzufügen und freie Tasten O / L zuweisen“ klicken. O wird für eine eindeutige Omarchy-Datei ohne fallback oder rescue vorgeschlagen, L für einen eindeutigen Limine-Eintrag. Bereits belegte Tasten bleiben erhalten. Bei mehreren Varianten die gewünschte Datei manuell auswählen und unnötige Einträge aus dem Entwurf entfernen.
3. Standardziel beibehalten, speichern und bei einem einmaligen RustBoot-Teststart O halten. L startet weiterhin Limine, sofern zugewiesen.

RustBoot lädt die Datei anhand der GPT-Partitions-ID und des gespeicherten Pfads ohne zusätzliche Kernelparameter. Die UKI muss die zum Entsperren und Einhängen benötigten Informationen selbst enthalten. Ändert sich nach einem Update der Dateiname, neu einlesen und das alte Ziel durch den neuen Pfad ersetzen. UKIs erhalten keinen BootNext-Eintrag. Vor dem Speichern mit einer älteren Desktop-Version auf die neue Version wechseln, damit die UKI-Kennzeichnung erhalten bleibt.

## Grenzen und Wiederherstellung

- Wenn die Firmware Esc abfängt, öffnet auch die Leertaste das RustBoot-Menü im Startzeitfenster. Bei einer älteren Installation zuerst über **EFI-Datei reparieren** die neue EFI-Datei übernehmen.
- Fehlt RustBoot in BootOrder, kann **UEFI-Eintrag wiederherstellen** vorhandene Dateien auf der erkannten EFI-Partition wieder registrieren. Die App prüft die gespeicherte Konfiguration und die Bootziele. Sie hängt den Eintrag hinten an und lässt die Dateien unverändert. Danach einmalig testen und bei Bedarf dauerhaft aktivieren.

- Erkannt werden aktive GPT-Starteinträge aus BootOrder mit eigenem EFI-Dateipfad. Mehrere Laufwerke sind möglich. Ein gemeinsam genutztes GRUB-Menü bleibt ein einzelnes Ziel. Ein nachgelagerter Bootloader kann sein eigenes Menü anzeigen.
- Bei der ersten Installation wird bevorzugt die EFI-Partition des Windows Boot Managers verwendet, sonst die des ersten erkannten Ziels. Die App zeigt die GUID vor der Installation an. Unter Windows muss ein Volume-GUID-Pfad zugänglich sein. Unter Linux werden efivarfs, systemd, pkexec, lsblk, mount und umount unter /usr/bin benötigt. Die ESP wird temporär unter /run eingebunden.
- Die Markierung „Aktuell“ verwendet BootCurrent. Nach einer Übergabe durch RustBoot kann dort nur RustBoot selbst stehen.
- Bei ausgeblendetem Menü bleiben standardmäßig zwei Sekunden ab Start des Bootmanagers. Firmware-Eingaben werden ohne Reset gelesen. Für USB-Boot-Tastaturen wird zusätzlich der aktuelle HID-Bericht angefragt. Ein Tastendruck vor der Initialisierung kann verloren gehen. Dann während des Zeitfensters erneut drücken. Bei Y/Z die Zuordnung mit ESC und **Tastaturtest** prüfen.
- Bei einer ungültigen Hauptdatei greift die Sicherung. Fehlen beide, öffnet sich das Rettungsmenü. Auch bei einem fehlenden Ziel oder zurückkehrenden Loader erscheint das Menü. Pfeile und Enter wählen ein Ziel. **Zur Firmware** gibt die Kontrolle zurück.
- Wenn RustBoot nicht startet, den ursprünglichen Betriebssystemeintrag über das Startmenü des Mainboards auswählen. Die App kann eine fehlende EFI-Datei bei bestehender Registrierung ersetzen. Die Deinstallation entfernt nur den eigenen Eintrag aus der aktuellen Reihenfolge und die bekannten RustBoot-Dateien. Damit bleiben zwischenzeitliche Änderungen anderer Systeme bestehen. Die ursprüngliche Reihenfolge liegt bis zur Deinstallation als little-endian u16-Liste in order.bin vor.

## Native Builds und Tests

Rust stable mit Edition 2024, Windows MSVC oder Linux x86-64. Der Linux-Cross-Build im lokalen Paket zielt auf glibc 2.35. Für die grafische Oberfläche wird ein funktionierender Grafikstack benötigt.

```sh
rustup target add x86_64-unknown-uefi
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
cargo build --locked --release -p desktop -p helper
cargo build --locked --release -p bootloader --target x86_64-unknown-uefi
```

Die beiden Hostprogramme liegen unter `target/release`. Die Datei `target/x86_64-unknown-uefi/release/bootloader.efi` neben die beiden Programme kopieren. Der Workspace baut die UEFI-Anwendung separat. Die Hosttests verwenden simulierte Firmware und temporäre Verzeichnisse.

### QEMU unter Windows

Nach dem EFI-Build mit QEMU 10.2 und den mitgelieferten EDK2-Dateien ausführen. Den Pfad zum QEMU-Ordner bei Bedarf als ersten Parameter übergeben. Die Skripte verwenden standardmäßig `target/vm/qemu` und erzeugen virtuelle Laufwerke unter `target/vm`.

```powershell
.\scripts\smoke.ps1
.\scripts\handoff.ps1
```

Der erste Test prüft das Rettungsmenü und die Tastatureingabe über die serielle Ausgabe. Der zweite erzeugt ein GPT-Abbild und prüft die Übergabe ohne Taste und mit gehaltenem X während der Firmware-Ladephase. Die Testanwendung fixture.efi ist ausschließlich für das virtuelle Testlaufwerk bestimmt und wird nicht verteilt.
