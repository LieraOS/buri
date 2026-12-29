# Buri

**Ein Linux-Installer, der exakt das System installiert, das du gerade
getestet hast — keine Mirrors, keine Überraschungen, kein
Neuinstallieren-eines-anderen-Systems.**
Geschrieben in Rust mit GTK4/libadwaita. Für LieraOS entworfen,
durch eine einzige Konfigurationsdatei von jeder
Debian-Familien-Distribution adoptierbar. GPLv3-or-later.

> Der Name: In der nordischen Mythologie ist Búri der erste Gott, der
> Ursprung von allem — der Installer ist das Erste, was auf einer
> Maschine läuft, und alles im installierten System stammt von ihm ab.

---

## Status: Der Korrektheitskern ist boot-erwiesen

Das installierte System **bootet** — nicht in der Theorie, sondern
gemessen: verschlüsselte und unverschlüsselte Installationen, in
**beiden Firmware-Modi** (BIOS und UEFI), bis zum Login-Prompt, mit
der LUKS-Passphrase im initramfs über die serielle Leitung beantwortet.
Die komplette Software-Semantik — kopieren, entfernen, hinzufügen,
aktualisieren — läuft end-to-end gegen echte Infrastruktur grün
(live Mirrors, github.com, flathub.org), ohne einzigen Mock.

Aktueller Fokus: Partitionierungstiefe jenseits von Erase-Disk, dann
die Generalprobe auf einer echten Distributions-ISO. Offene Aufgaben
in [TODO_de.md](TODO_de.md) (Englisch: [TODO.md](TODO.md)).

## Das Installationsmodell — was Buri anders macht

Buri lädt das Basissystem niemals herunter. Es installiert das
Live-System **exakt so, wie der Nutzer es getestet hat** — Bit für Bit:

1. **Kopieren** — das squashfs des Mediums wird read-only
   loop-gemountet und von Buris eigener dichter Kopier-Engine auf die
   Zieldisk geschrieben (wahrheitsgetreuer Byte-Fortschritt, getreue
   xattr/ACL/Hardlink-Behandlung).
2. **Entfernen** — der Subtraktionspass nimmt heraus, was nicht
   gehört: das Live-Gerüst, die `filesystem.packages-remove`-Liste
   des Mediums und jeder mitgelieferte Software-Eintrag, den der
   Nutzer im Wizard *abgewählt* hat. Die Zusammenfassungsseite nennt
   die Opfer beim Namen, bevor sie sterben.
3. **Hinzufügen** — Treiberzweige und Kernel-Varianten liegen auf dem
   Medium selbst als .deb-Bundles; Downloads passieren nur für
   Einträge, die die Distribution ausdrücklich als Download-Kanal
   deklariert (verifizierte GitHub-Release-Assets, Flatpak mit
   expliziten Distributions-Vorbedingungen).
4. **Aktualisieren** — optional, und nur gegen die eigenen
   Repositorien der Distribution, best-effort mit ehrlicher Meldung.

## Architektur

| Schicht | Wahrheit |
|---|---|
| **Wizard** | Unprivilegiertes GTK4/libadwaita — sammelt nur *Absicht*: Willkommen → Ort → Tastatur → Netzwerk → Nutzer → Treiber → Kernel → Software → Partitionierung → Zusammenfassung → Fortschritt. Tastatur vor Netzwerk, weil maskiert getippte WLAN-Passphrasen mit dem falschen Layout still zu falschen Passphrasen werden. |
| **Helper** | `buri-helper` — bewusst außerhalb von PATH, gestartet über pkexec/polkit. Eine geschlossene, serde-erzwungene Verb-Menge über ein versioniertes NDJSON-Drahtprotokoll; darunter Standard-Systemwerkzeuge (sfdisk, mkfs, cryptsetup, …); Ergebnisse werden gegen Kernel-Wahrheit verifiziert, nicht gegen Exit-Codes. |
| **Konfiguration** | `/usr/share/buri/distribution.toml` — alles Distributionsspezifische ist *Daten*: Branding, Netzwerk-Backend, Treiberzweige mit PCI-Generationserkennung, Kernel-Varianten, Software-Katalog, Installationsquelle. |

## Distributionsunabhängigkeit — ehrlicher Stand

Alles Distributionsspezifische ist Konfigurationsdaten; der funktionale
Code trägt **null** hart verdrahtete LieraOS-Abhängigkeiten. Buri zu
adoptieren heißt, eine `distribution.toml` zu schreiben — siehe
`data/distribution.toml` für die dokumentierte Referenz.

Zwei ehrliche Grenzen:

- **Nur Debian-Familie**, by design: apt/dpkg/deb-Bundles sind die
  Paketmechanik darunter.
- **Bisher mit einer Konfiguration bewiesen** — der LieraOS-Referenz.
  Distributionsagnostisch *by construction* ist die Architektur;
  distributionsagnostisch *bewiesen* will seine erste echte Adoption.

## Was bewiesen ist, nicht behauptet

- **Hybride Boot-Korrektheit** — QEMU bootet das installierte System
  im BIOS- *und* UEFI-Modus bis zum Login-Prompt, verschlüsselt
  (LUKS2, Passphrase im initramfs beantwortet) und unverschlüsselt.
- **Software end-to-end** — apt install/removal gegen live Mirrors,
  Systemaktualisierungs-Pass, Multiarch-Medium-.debs (i386 inklusive),
  echter GitHub-Release-Download, echte Flatpak-Installation inklusive
  GNOME-Runtime von Flathub. Diese Testsuite hat auf dem Weg *echte
  Produktionsbugs* erlegt (eine Flatpak-id-Validierung enger als die
  Wirklichkeit, fehlende CA-Zertifikate als kryptische curl-Fehler).
- **Netzwerk-Mitnahme** — beide Backends (NetworkManager-Keyfiles,
  iwd-Profile), byte-exakt, 0600 erzwungen — Zugangsdaten lecken nie.
- **Treiber-Autoerkennung** — NVIDIA-PCI-Ids steigen pro Generation;
  produktionserwiesen auf echter Hardware: eine GTX 1060 landet im
  Legacy-Zweig, niemals in current.
- **Wizard-Zustandsintegrität** — Sprachwechsel mitten im Wizard ist
  verlustfrei (auditiert; vier stille Datenverluste einer Familie
  gefunden und behoben), die Zusammenfassungsseite rendert jede
  Entscheidung auditierbar in Wizard-Reihenfolge, die Fortschrittsanzeige
  pulsiert ehrlich durch indeterminierte Phasen statt einzufrieren.
- **Host-Sicherheit** — Integrationstests laufen in einem
  Slave-Propagation-Mount-Namespace; udisks2-Inhibition ist
  verbindungsgebunden und crash-sicher; Leichnam-Räumung fegt, was
  Fehler-Ären hinterlassen.

## Testen — alles ist reproduzierbar

User-Level-Tests: `cargo test` — **74 grün**.

Root-Integrationstests (vom Nutzer ausgeführt): Slave-Propagation-
Mount-Namespace, Loop-Devices, ein debootstrap-Fixture als Modell der
Distribution — der erste Lauf dauert einmalig einige Minuten
(Netzwerk nötig):

```
tests/run-root-tests.sh                                # volle Suite
tests/run-root-tests.sh --test boot_qemu               # der Boot-Beweis
tests/run-root-tests.sh --test software_network_loop   # Software/Netzwerk end-to-end
```

## Bauen

```
./build-deb.sh     # → target/debian/buri_<version>_amd64.deb
```

Voraussetzungen: Rust stable, GTK4/libadwaita-Systembibliotheken,
util-linux ≥ 2.37, squashfs-tools (Tests), cargo-deb (Paketierung).

## Prinzipien

- Die UI sammelt Absicht; der Helper führt aus; nichts sonst ist privilegiert.
- Keine Fake-Daten, keine stillen Fallbacks — jede Abweichung wird in der Sprache des Nutzers gemeldet.
- Korrektheit schlägt Features. Alles muss 100% korrekt sein — gemessen, nicht geglaubt.

## Lizenz

GNU General Public License v3.0 oder später — siehe [LICENSE](LICENSE).
