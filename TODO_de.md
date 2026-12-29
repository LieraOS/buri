# TODO — Buri

## Spezifikation

- [x] Partitionierungs-Spezifikation — diktiert (VISION_de.md Abschnitt 3)
- [x] Software-Auswahl — Subtraktionsmodell diktiert 2026-12-28:
      das Live-System wird exakt so installiert wie getestet;
      Abwahl ENTFERNT Software, Medium/Repo-Quellen nur für das,
      was das Live-System nicht mitbringt
- [x] Netzwerk-Schritt — diktiert; Position nach der Tastatur
      entschieden (maskierte Passwörter mit falschem Layout
      werden still zu falschen Passwörtern)
- [x] Ablauf-Vervollständigung — diktiert (Zusammenfassung, immer
      erreichbare Aktionsbuttons, Fortschritt, Fertig/Neustart)
- [x] Ausführungsanforderungen — diktiert (EFI UND BIOS,
      Treiber/Kernel-Kohärenz, 100% Korrektheit)
- [x] Projektname, Privilegien-Architektur — entschieden 2026-12-27/28
- [x] Kernel-Modell entschieden 2026-12-28: der squashfs-Kernel ist
      der Standard; Varianten kommen später als Medium/Repo-Pakete,
      konfigurationsgesteuert; ohne Variante sagt die Seite das ehrlich
- [x] Installer-Übersetzungen — Compile-Zeit-Structtabellen in
      allen vier Sprachen (en/es/fr/de), Sprachwechsel baut den
      Ablauf live neu (Verlustfreiheits-Nachweis noch offen)
- [ ] Offene Details: Vorbefüllung der Installer-Sprache

## Erledigt und bewiesen

- [x] Helfer-Kern — Sitzungsschleife, geschlossene serde-erzwungene
      Verb-Menge, ein auditierter Ausführungspunkt, NDJSON-Protokoll
- [x] Verben: ping, probe, partition, format, luks_*, mount/unmount,
      copy (eigene dichte Engine), fstab, hostname, locale, users,
      initramfs, bootloader, software, Netzwerk-Übernahme (beide
      Backends), source_mount/source_unmount (squashfs),
      remove_packages, install_medium_debs (multiarch/dkms-fähig)
- [x] udisks2-Inhibierung — verbindungsgebunden, absturzsicher
- [x] Test-Harness — Mount-Namespace mit Slave-Propagation, flock,
      Host-Mount-Selbstüberwachung, udisks-resilienter Teardown
- [x] QEMU-End-to-End-Bootbeweis 2026-12-28 — BIOS und UEFI booten
      beide bis zum Login-Prompt
- [x] squashfs-Installationspfad bewiesen 2026-12-28 — Fixture als
      squashfs gepackt, durch die exakten Produktionsverben
      installiert; Entfernungsdurchgang und Medium-deb-Pfad
      (inkl. i386-Multiarch) verifiziert
- [x] GTK4-Wizard — kompletter Fluss implementiert und rauchgetestet:
      Willkommen/Ort/Tastatur (echte xkb-Registry + Varianten)/
      Netzwerk (iwd- + NM-Backends, Worker-Threads)/Benutzer
      (Live-Validierung)/Treiber/Kernel/Software/Partitionierung/
      Zusammenfassung/Fortschritt/Fertig
- [x] Grafik-Generationserkennung — NVIDIA-Device-ID-Schwellen
      (produktionsbewährter lieragpu-Mechanismus); GTX 1060 landet
      korrekt im Legacy-Zweig, live auf echter Hardware verifiziert
- [x] Distributionskonfiguration — Typen, Validierung, dokumentierte
      Referenzkonfiguration, Installationsabschnitt,
      shipped/remove-Software-Semantik
- [x] Software-Seite — kategorisierte Seitenleiste
      (Spiele/Büro/Internet), mitgelieferte Einträge vorausgewählt,
      Subtraktionssemantik
- [x] Kernel-Seite — ehrlicher Nichts-zu-wählen-Zustand ohne Varianten
- [x] Verschlüsselter End-to-End-Boot-Beweis 2026-12-29 — die
      exakte Wizard-LUKS-Form (unverschlüsselte /boot-Partition,
      argon2id-starker Container, Passwort einmal im initramfs)
      installiert und bootet in BIOS UND UEFI durch QEMU, Passwort
      auf der seriellen Leitung beantwortet; unverschlüsselte Form
      daneben ebenfalls grün. Unterwegs gefunden und behoben:
      Mount-Ordnung nach Komponententiefe (Slash-Zählung sortiert
      "/" und "/boot" gleich — die Root-Mount überdeckte /boot
      vollständig)
- [x] Bühnen-Räum-Architektur 2026-12-29 — reset_target-Verb
      (gemessene Räumung von Mounts und device-mapper-Mapping),
      Failure-Path-Cleanup im Wizard, Host-Namespace-Pre-Clean im
      Testrunner; die Automounter-Leichnam-Problemklasse ist auf
      allen Ebenen geschlossen. Am selben Tag erweitert: der
      Pre-Clean fegt nun auch loop-Device-Leichname (der
      sysfs-Backing-Pfad nennt die Suite selbst nach Löschen der
      Datei; Automounter-Mounts von Leichnam-Partitionen werden
      zuerst ausgehängt, hartnäckige Leichname warnen statt
      abzubrechen)
- [x] Rollenbasierte Layout-Ableitung — Format/Mount/Fstab-Ableitung
      lebt in der Plan-Bibliothek als reine Funktionen, geteilt von
      Wizard und Tests; keine hardcodierten Partitionsindizes mehr
- [x] Systemaktualisierungs-Pass — offer_updates-Konfigurationsschalter,
      UI-Checkbox mit Offline-Ehrlichkeit, SystemUpdate-Verb,
      best-effort mit ehrlicher Warnung; live im UI bewiesen
- [x] Upstream-Download-Kanäle — InstallGithubRelease (Release-API-
      Auflösung, exakt-ein-Asset-Matching) und InstallFlatpak-Verben;
      Software-Seite trennt shipped vs. zusätzlich ehrlich;
      Offline-Deaktivierung der Download-Einträge
- [x] software_network_loop-root-Test GRÜN (2026) — der volle
      e2e-Beweis in einem gemessenen Lauf gegen echte Infrastruktur:
      apt-Installation/-Entfernung (hello) und System-Update-Pass
      gegen Live-Mirrors, Medium-Debs-Multiarch-Artefakte, der
      GitHub-Download-Kanal (echtes bat-Release: API-Auflösung,
      Asset-Matching, Download, gestaffelte Installation), der
      Flatpak-Kanal (echtes Flatseal inkl. GNOME-Runtime von
      Flathub), Netzwerk-Übernahme — plus drei Produktionsbugs, die
      der Test dabei erlegt hat: Reverse-DNS-Validierung verweigerte
      Großbuchstaben (hätte com.obsproject.Studio in Produktion
      abgelehnt), fehlende ca-certificates-Vorbedingungsprüfung,
      ehrliche Zieldisk-Dimensionierung

- [x] Paketierung — build-deb.sh erzeugt ein vollständiges .deb:
      Helfer außerhalb PATH, polkit-Richtlinie, Desktop-Eintrag,
      distribution.toml, automatisch aufgelöste Abhängigkeiten

- [x] Vollständigkeitsprüfung der Zusammenfassungsseite —
      GESCHLOSSEN: Die Zusammenfassung rendert jetzt jeden
      Entscheidungsbereich in Wizard-Reihenfolge — Zeitzone,
      Netzwerk-Übernahme, Treiber (Label über die Config aufgelöst,
      Auto-Badge nur bei Erkennung), Kernel (stumm, wenn die
      Distribution keine Wahl anbietet), Software in der
      Subtraktionswahrheit (ENTFERNT weil abgewählt / zusätzlich
      installiert, Labels über dieselbe Config aufgelöst wie die
      Orchestrierung), der Update-Pass unter exakt der
      Produktions-Konjunktion — bewiesen durch fünf eingebettete
      Tests, die gegen die echte Referenz-Config rendern


- [x] Fortschrittsseiten-Ehrlichkeit — der Balken sagt jetzt in
      beiden Modi die Wahrheit: messbare Kopierphasen tragen
      byte-exakten Fortschritt, indeterminierte Phasen pulsieren
      KONTINUIERLICH (ein eingefrorener Balken ist keine Information),
      Schrittübergänge setzen Position und Modus zurück statt die
      100% der Kopierphase in die nächste Phase zu verschleppen, ein
      Fehlschlag stoppt den Anschein lebendiger Arbeit, und das
      hardcodierte englische "done" ist weg. Navigationswahrheit
      (Seiten-Enum, Fluss, Namensmapping) in eigenes Modul extrahiert
      — window.rs wieder im Hausmaß

- [x] i18n-Sprachwechsel-Verlustfreiheit — AUDITIERT, vier
      echte Datenverluste einer Familie gefunden und erlegt. Die
      Familie: Schreibzugriffe zur Bauzeit, die State zerstören, den
      ein Neuaufbau trägt. (1) Tastaturvariante still gewischt — die
      Varianten-Dropdown hatte keinerlei Restaurierung, und zwei
      Kaskaden (Initial-Commit, Refill-Selektion) zerstörten die
      Wahrheit, bevor eine Restaurierung sie lesen konnte; behoben
      mit Momentaufnahme bei Baubeginn plus einem Commit, der die
      Variante eines unveränderten Layouts bewahrt. (2) Software-
      Reseeding: „erster Besuch" wurde als LEERE Selektion erkannt —
      die legitime Alles-abgewählt-Entscheidung wurde mit Defaults
      überschrieben; behoben mit dem ehrlichen Option-Modell — None
      heißt nie besucht, Some(leer) heißt bewusst nichts. (3) Treiber:
      der „Standard-Entscheid"-Schreibzugriff lief bedingungslos bei
      jedem Bau und drehte eine manuelle Branch-Wahl beim Neuaufbau
      still auf Erkennung zurück. (4) Kernel: eine Distributions-
      Default-Variante überschrieb die bewusste Standard-Wahl, weil
      None nie-besucht mit Standard-gewählt verschmolz; behoben mit
      der kernel_decided-Besuchswahrheit. Location, Users und
      Partitionierung durch genaue Lektüre als korrekt verifiziert
      (Snapshot-first-Muster); Netzwerk ist Laufzeitwahrheit und
      verliert per Design nichts

## Offen — vor der ersten echten ISO-Integration

- [ ] Vollständige End-to-End-Generalprobe auf einem echten
      LieraOS-Live-Medium: ISO booten, Wizard gegen eine Ersatzplatte/
      VM laufen lassen, das installierte System verifizieren (Treiber
      landen, Software-Entfernungen angewendet, Netzwerk übernommen)
- [ ] LUKS-Vorwärtsvalidierung im Wizard — die Partitionierungsseite
      mit gesetzter Verschlüsselung darf bei leeren/abweichenden
      Passphrasen nicht weitergehen; Rauchtest war nicht eindeutig
- [ ] Treiberinstallations-Verifikation auf echter NVIDIA-Hardware —
      der Medium-deb-Pfad ist testbewiesen, aber die echten 580/620-
      Bündel mit ihren Abhängigkeitsketten brauchen eine echte
      Generalprobe
- [ ] Kernel-Headers-Kohärenz: dkms braucht die Header des
      installierten Kernels im Image — auf der echten ISO verifizieren
      (liera-kernel-Paketierung)
- [ ] Fortschrittsseite: ehrliche Schrittanzeige inkl. Entfernungs-/
      Treiberphasen und dem Warnungskanal (Treiberversagen muss im
      Abschlussbericht erscheinen, derzeit nur im Log)
- [ ] Partitionierungsseite: manueller Layout-Editor
      (mausziehbar, Partition-Magic-Stil) — derzeit nur ganze Platte
- [ ] Swap-Entscheidungs-UI und -Implementierung
- [ ] Separate /home-Option
- [ ] Dual-Boot-Erkennung und ehrliche Darstellung
- [ ] NetworkManager-Backend-Laufzeittest (Host läuft mit iwd — der
      NM-Pfad ist implementiert, aber nie gegen ein lebendiges NM
      ausgeführt)
- [ ] Echter WLAN-Verbindungstest in einer Live-Sitzung (niemals auf
      dem Entwicklungshost — würde den Host-Netzwerkzustand ändern)
- [ ] plymouth/Bootsplash-Kohärenz im installierten System
- [ ] Den Installer selbst aus dem installierten System entfernen?
      (Distributionsentscheidung — live_remove-Eintrag, in der
      Referenzkonfiguration dokumentiert)
- [ ] Übersetzungsinfrastruktur für die Wizard-UI
