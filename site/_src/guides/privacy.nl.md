# Privacybeleid

Dit is een korte versie in het Nederlands. De volledige en bindende tekst is de [Engelse versie](/privacy/), die elke verbinding apart noemt.

## In het kort

- Er is geen Zenith-account, geen gebruiksanalyse en geen reclame.
- Je gegevens blijven op je computer. Slechts twee dingen gaan naar een server van de maker: een rapport na een crash of vastloper en een installatietelling, één keer per versie. Beide staan in het begin aan en één schakelaar zet ze uit.
- Zenith maakt verbinding met YouTube Music, de songtekstbronnen en GitHub. Al het andere gebeurt pas als je het aanzet of gebruikt.

## Wat op je computer blijft

Instellingen, favorieten, luistergeschiedenis, downloads, bewaarde hoezen en songteksten, plug-ins en een logboek van hoogstens 2 MB. In het logboek staan geen cookies, tokens, e-mailadressen of gebruikersnaam. In een privésessie wordt het niet op schijf gezet.

Na het inloggen bij Google staan de sessiecookies in een bestand dat versleuteld is met je Windows-account, de macOS-sleutelhanger, GNOME Keyring of KWallet. Op Linux zonder sleutelhanger is het bestand niet versleuteld, en dat staat dan in de instellingen. Cookies gaan alleen naar Google en YouTube.

Wil je alles wissen, log dan uit en verwijder de mappen van Zenith. De paden staan in de [Engelse versie](/privacy/#data-on-your-computer).

## Wat Zenith uit zichzelf verstuurt

- YouTube Music en Google: je verzoeken en, als je bent ingelogd, je Google-cookies. YouTube vraagt om een token voordat het afspeelt, dus opent Zenith een lege YouTube-speler in een verborgen venster. Die pagina krijgt je inlogcookies niet.
- Songtekstbronnen: titel, artiest en lengte van het nummer. YouTube Music en Unison krijgen ook de YouTube-id. Elke bron heeft een eigen schakelaar.
- GitHub: zoeken naar updates en YouTube-reparaties en die downloaden. Geeft GitHub geen antwoord, dan vraagt Zenith het aan zenithplayer.me.

## Wat pas gebeurt als je het gebruikt

- Gekoppelde diensten zoals Last.fm, ListenBrainz, Spotify, Discord of je eigen muziekserver krijgen wat je luistert of opvraagt.
- Een link in het zoekveld of het importeren van een playlist is een verzoek aan de dienst waar de link vandaan komt. Muziekherkenning stuurt een geluidsvingerafdruk naar Shazam, niet de opname.
- De luisterkamer, de afstandsbediening via internet en de gedeelde bibliotheek lopen versleuteld via ntfy.sh of je eigen server. Die ziet het IP-adres, maar niet de inhoud.
- Een luidspreker of tv krijgt het adres van de stream, de titel en de hoes.
- Songteksten vertalen stuurt de regels naar Google Translate.
- Songteksten die je naar openbare databanken stuurt en YouTube-reacties zijn voor iedereen zichtbaar.
- Karaoke en andere functies met de microfoon werken op je computer. Ze nemen niets op en versturen niets.

Elke dienst heeft een eigen privacybeleid. De [volledige lijst met verbindingen](/privacy/#network-connections) is in het Engels.

## Crashrapporten en installatietelling

Als Zenith crasht of langer dan 10 seconden vastloopt, stuurt het bij de volgende start een rapport naar crash.zenithplayer.me, een kleine server van tonieninja. Je kunt dat uitzetten in het Windows-installatieprogramma, op het eerste scherm of in de instellingen. Een privésessie verstuurt nooit een rapport.

- In het rapport staan de versie van Zenith en van het systeem, het type processor, de videokaarten, de plek in de code, de ingeschakelde plug-ins en de laatste 80 logregels zonder paden, links, e-mailadressen, cookies of nummer-id's. Soms zit er een geheugendump van de vastgelopen thread bij, waaruit alles behalve codeadressen is gewist.
- De installatietelling bevat de versie van Zenith en van het systeem, het type processor en of het een nieuwe installatie of een update was. Er zit geen id in.
- De server bewaart geen IP-adressen. Rapporten worden na 30 dagen gewist, dienen alleen om fouten te herstellen en worden niet verkocht of gedeeld.

De rechtsgrond is het gerechtvaardigd belang van een werkende app (art. 6 lid 1 onder f AVG). Niets in een rapport wijst naar jou, dus één rapport opzoeken of wissen op verzoek kan niet.

## Website en browserextensie

zenithplayer.me heeft geen cookies of gebruiksanalyse en laadt niets van andere sites. De enige uitzondering is de pagina van de afstandsbediening via internet. De site staat op GitHub Pages, en GitHub bewaart serverlogboeken met IP-adressen.

De extensie Open in Zenith werkt alleen op YouTube-pagina's en verstuurt niets over het netwerk.

## Contact

privacy@zenithplayer.me (tonieninja). In de EU kun je ook een klacht indienen bij je privacytoezichthouder.
