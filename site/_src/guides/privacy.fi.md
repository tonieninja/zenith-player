# Tietosuojaseloste

Tämä on lyhennetty suomenkielinen versio. Täydellinen ja sitova teksti on [englanninkielinen versio](/privacy/), jossa jokainen yhteys on lueteltu erikseen.

## Lyhyesti

- Zenith-tiliä, käyttöseurantaa tai mainoksia ei ole.
- Tietosi pysyvät tietokoneellasi. Tekijän palvelimelle lähtee vain kaksi asiaa: raportti kaatumisen tai jumiutumisen jälkeen ja asennusten laskuri kerran versiota kohti. Molemmat ovat aluksi päällä, ja yksi kytkin sammuttaa molemmat.
- Zenith ottaa yhteyden YouTube Musiciin, sanoituslähteisiin ja GitHubiin. Kaikki muu tapahtuu vasta, kun otat sen käyttöön.

## Mitä jää tietokoneelle

Asetukset, suosikit, kuunteluhistoria, lataukset, tallennetut kannet ja sanoitukset, liitännäiset ja enintään 2 Mt:n loki. Lokissa ei ole evästeitä, tunnuksia, sähköpostiosoitteita eikä käyttäjänimeäsi. Yksityisessä istunnossa sitä ei kirjoiteta levylle.

Google-kirjautumisen jälkeen istunnon evästeet ovat tiedostossa, joka on salattu Windows-tililläsi, macOS:n Avainnipulla, GNOME Keyringillä tai KWalletilla. Linuxissa ilman avainnippua tiedostoa ei ole salattu, ja asetukset kertovat siitä. Evästeet lähetetään vain Googlelle ja YouTubelle.

Jos haluat poistaa kaiken, kirjaudu ulos ja poista Zenithin kansiot. Polut ovat [englanninkielisessä versiossa](/privacy/#data-on-your-computer).

## Mitä Zenith lähettää ilman, että otat mitään käyttöön

- YouTube Music ja Google: pyyntösi ja kirjautuneena myös Google-evästeesi. YouTube vaatii tunnuksen ennen toistoa, joten Zenith avaa tyhjän YouTube-soittimen piilotetussa ikkunassa. Se sivu ei saa kirjautumisevästeitäsi.
- Sanoituslähteet: kappaleen nimi, esittäjä ja pituus. YouTube Music ja Unison saavat myös sen YouTube-tunnisteen. Jokaisella lähteellä on oma kytkin.
- GitHub: päivitysten ja YouTube-korjausten haku ja lataus. Jos GitHub ei vastaa, Zenith kysyy osoitteesta zenithplayer.me.

## Mitä tapahtuu vasta, kun käytät sitä

- Yhdistetyt palvelut, kuten Last.fm, ListenBrainz, Spotify, Discord tai oma musiikkipalvelimesi, saavat sen, mitä kuuntelet tai pyydät.
- Hakuun liitetty linkki tai soittolistan tuonti on pyyntö sille palvelulle, josta linkki on. Kappaleen tunnistus lähettää Shazamille äänen sormenjäljen, ei tallennetta.
- Kuunteluhuone, kauko-ohjain internetin kautta ja yhteinen kirjasto kulkevat salattuina ntfy.sh:n tai oman palvelimesi kautta. Se näkee IP-osoitteen mutta ei sisältöä.
- Kaiutin tai televisio saa äänen osoitteen, nimen ja kannen.
- Sanoitusten käännös lähettää rivit Google Kääntäjälle.
- Avoimiin tietokantoihin lähettämäsi sanoitukset ja YouTube-kommentit näkyvät kaikille.
- Karaoke ja muut mikrofonitoiminnot toimivat tietokoneellasi. Ne eivät tallenna eivätkä lähetä mitään.

Jokaisella palvelulla on oma tietosuojaselosteensa. [Täydellinen luettelo yhteyksistä](/privacy/#network-connections) on englanniksi.

## Kaatumisraportit ja asennuslaskuri

Jos Zenith kaatuu tai jumiutuu yli 10 sekunniksi, se lähettää seuraavassa käynnistyksessä raportin osoitteeseen crash.zenithplayer.me, joka on tonieninjan ylläpitämä pieni palvelin. Voit poistaa sen käytöstä Windowsin asennusohjelmassa, ensimmäisessä näkymässä tai asetuksissa. Yksityinen istunto ei koskaan lähetä raporttia.

- Raportissa on Zenithin ja järjestelmän versio, suorittimen tyyppi, näytönohjaimet, virheen kohta koodissa, käytössä olevat liitännäiset ja lokin viimeiset 80 riviä ilman polkuja, linkkejä, sähköpostiosoitteita, evästeitä ja kappaletunnisteita. Joskus mukana on virheen saaneen säikeen muistivedos, josta on poistettu kaikki paitsi koodiosoitteet.
- Asennuslaskurissa on Zenithin ja järjestelmän versio, suorittimen tyyppi ja se, oliko kyse uudesta asennuksesta vai päivityksestä. Siinä ei ole tunnistetta.
- Palvelin ei tallenna IP-osoitteita. Raportit poistetaan 30 päivän jälkeen, niitä käytetään vain virheiden korjaamiseen eikä niitä myydä tai jaeta.

Oikeusperuste on oikeutettu etu pitää sovellus toimivana (GDPR 6 artiklan 1 kohdan f alakohta). Mikään raportissa ei viittaa sinuun, joten yksittäistä raporttia ei voi etsiä tai poistaa pyynnöstä.

## Verkkosivusto ja selainlaajennus

zenithplayer.me ei käytä evästeitä tai seurantaa eikä lataa mitään muilta sivustoilta. Ainoa poikkeus on internetin kautta toimivan kauko-ohjaimen sivu. Sivusto on GitHub Pagesissa, ja GitHub säilyttää palvelinlokeja, joissa on IP-osoitteita.

Open in Zenith -laajennus toimii vain YouTuben sivuilla eikä lähetä mitään verkon yli.

## Yhteystiedot

privacy@zenithplayer.me (tonieninja). EU:ssa voit myös tehdä valituksen tietosuojaviranomaiselle.
