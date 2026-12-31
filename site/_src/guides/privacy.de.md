# Datenschutzerklärung

Das ist eine gekürzte Fassung auf Deutsch. Vollständig und verbindlich ist die [englische Fassung](/privacy/), sie führt jede Verbindung einzeln auf.

## Kurz gesagt

- Es gibt kein Zenith-Konto, keine Analyse und keine Werbung.
- Deine Daten bleiben auf deinem Computer. Nur zwei Dinge gehen an einen Server des Autors: ein Bericht nach einem Absturz oder Einfrieren und eine Installationszählung, einmal pro Version. Beides ist anfangs eingeschaltet und lässt sich mit einem Schalter abstellen.
- Zenith verbindet sich mit YouTube Music, den Songtext-Quellen und GitHub. Alles andere passiert erst, wenn du es einschaltest oder benutzt.

## Was auf deinem Computer bleibt

Einstellungen, Favoriten, Hörverlauf, Downloads, gespeicherte Cover und Songtexte, Plugins und ein Protokoll bis 2 MB. Im Protokoll stehen keine Cookies, Tokens, E-Mail-Adressen und kein Benutzername. In einer privaten Sitzung wird es nicht auf die Festplatte geschrieben.

Nach der Google-Anmeldung liegen die Sitzungscookies in einer Datei, die mit deinem Windows-Konto, dem macOS-Schlüsselbund, GNOME Keyring oder KWallet verschlüsselt ist. Unter Linux ohne Schlüsselbund ist die Datei nicht verschlüsselt, die Einstellungen weisen darauf hin. Cookies gehen nur an Google und YouTube.

Um alles zu löschen, melde dich ab und entferne die Ordner von Zenith. Die Pfade stehen in der [englischen Fassung](/privacy/#data-on-your-computer).

## Was Zenith von sich aus sendet

- YouTube Music und Google: deine Anfragen und, wenn du angemeldet bist, deine Google-Cookies. YouTube verlangt vor dem Abspielen einen Token, deshalb öffnet Zenith einen leeren YouTube-Player in einem versteckten Fenster. Diese Seite bekommt deine Anmelde-Cookies nicht.
- Songtext-Quellen: Titel, Interpret und Länge des Songs. YouTube Music und Unison bekommen auch die YouTube-ID. Jede Quelle hat einen eigenen Schalter.
- GitHub: Suche nach Updates und YouTube-Korrekturen und deren Download. Antwortet GitHub nicht, fragt Zenith bei zenithplayer.me nach.

## Was erst passiert, wenn du es benutzt

- Verbundene Dienste wie Last.fm, ListenBrainz, Spotify, Discord oder dein eigener Musikserver bekommen, was du hörst oder anforderst.
- Ein Link in der Suche oder ein Playlist-Import ist eine Anfrage an den Dienst, von dem der Link stammt. Die Songerkennung schickt einen Audio-Fingerabdruck an Shazam, nicht die Aufnahme.
- Hörraum, Internet-Fernbedienung und gemeinsame Mediathek laufen verschlüsselt über ntfy.sh oder deinen Server. Dieser sieht die IP-Adresse, aber nicht den Inhalt.
- Ein Lautsprecher oder Fernseher bekommt die Stream-Adresse, den Titel und das Cover.
- Die Übersetzung von Songtexten schickt die Zeilen an Google Übersetzer.
- Songtexte, die du an öffentliche Datenbanken schickst, und YouTube-Kommentare sind für alle sichtbar.
- Karaoke und andere Funktionen mit Mikrofon arbeiten auf deinem Computer. Sie nehmen nichts auf und senden nichts.

Jeder dieser Dienste hat eine eigene Datenschutzerklärung. Die [vollständige Liste der Verbindungen](/privacy/#network-connections) ist auf Englisch.

## Absturzberichte und Installationszählung

Stürzt Zenith ab oder friert länger als 10 Sekunden ein, geht beim nächsten Start ein Bericht an crash.zenithplayer.me, einen kleinen Server von tonieninja. Abschalten kannst du das im Windows-Installer, auf dem ersten Bildschirm oder in den Einstellungen. Eine private Sitzung sendet nie einen Bericht.

- Der Bericht enthält die Version von Zenith und des Systems, den Prozessortyp, die Grafikkarten, die Stelle im Code, eingeschaltete Plugins und die letzten 80 Protokollzeilen ohne Pfade, Links, E-Mail-Adressen, Cookies und Song-IDs. Manchmal kommt ein Speicherabbild des betroffenen Threads dazu, aus dem alles außer Code-Adressen entfernt ist.
- Die Installationszählung besteht aus der Version von Zenith und des Systems, dem Prozessortyp und der Angabe, ob es eine neue Installation oder ein Update war. Eine Kennung gibt es nicht.
- Der Server protokolliert keine IP-Adressen. Berichte werden nach 30 Tagen gelöscht, dienen nur der Fehlersuche und werden weder verkauft noch weitergegeben.

Rechtsgrundlage ist das berechtigte Interesse an einer funktionierenden App (Art. 6 Abs. 1 lit. f DSGVO). Nichts in einem Bericht weist auf dich hin, deshalb lässt sich ein einzelner Bericht auf Anfrage weder finden noch löschen.

## Website und Browser-Erweiterung

zenithplayer.me hat keine Cookies und keine Analyse und lädt nichts von anderen Websites. Die einzige Ausnahme ist die Seite der Internet-Fernbedienung. Die Website liegt auf GitHub Pages, und GitHub speichert Serverprotokolle mit IP-Adressen.

Die Erweiterung Open in Zenith läuft nur auf YouTube-Seiten und sendet nichts über das Netz.

## Kontakt

privacy@zenithplayer.me (tonieninja). In der EU kannst du dich auch bei deiner Datenschutzbehörde beschweren.
