# Personvernerklæring

Dette er en kort utgave på norsk. Den fullstendige og bindende teksten er den [engelske utgaven](/privacy/), som nevner hver tilkobling for seg.

## Kort sagt

- Det finnes ingen Zenith-konto, ingen bruksstatistikk og ingen reklame.
- Dataene dine blir på datamaskinen din. Bare to ting går til en server som utvikleren driver: en rapport etter et krasj eller en frys og en telling av installasjoner, én gang per versjon. Begge er på fra starten, og én bryter slår dem av.
- Zenith kobler til YouTube Music, sangtekstkildene og GitHub. Alt annet skjer først når du slår det på eller bruker det.

## Det som blir på datamaskinen

Innstillinger, favoritter, lyttehistorikk, nedlastinger, lagrede omslag og sangtekster, programtillegg og en logg på høyst 2 MB. Loggen inneholder ingen informasjonskapsler, tokener, e-postadresser eller brukernavnet ditt. I en privat økt skrives den ikke til disken.

Når du har logget inn på Google, ligger øktens informasjonskapsler i en fil som er kryptert med Windows-kontoen din, Nøkkelring i macOS, GNOME Keyring eller KWallet. På Linux uten nøkkelring er filen ikke kryptert, og det står i innstillingene. Informasjonskapslene sendes bare til Google og YouTube.

Vil du slette alt, logger du ut og fjerner Zenith-mappene. Banene står i den [engelske utgaven](/privacy/#data-on-your-computer).

## Det Zenith sender uten at du slår på noe

- YouTube Music og Google: forespørslene dine og, hvis du er logget inn, informasjonskapslene fra Google. YouTube vil ha et token før avspilling, så Zenith åpner en tom YouTube-spiller i et skjult vindu. Den siden får ikke innloggingskapslene dine.
- Sangtekstkilder: tittel, artist og lengde på sangen. YouTube Music og Unison får også id-en på YouTube. Hver kilde har sin egen bryter.
- GitHub: søk etter og nedlasting av oppdateringer og rettelser for YouTube. Svarer ikke GitHub, spør Zenith zenithplayer.me.

## Det som først skjer når du bruker det

- Tilkoblede tjenester som Last.fm, ListenBrainz, Spotify, Discord eller din egen musikkserver får det du lytter til eller ber om.
- En lenke i søkefeltet eller import av en spilleliste er en forespørsel til tjenesten lenken kommer fra. Sanggjenkjenning sender et lydavtrykk til Shazam, ikke opptaket.
- Lytterommet, fjernkontrollen over internett og det felles biblioteket går kryptert gjennom ntfy.sh eller din egen server. Den ser IP-adressen, men ikke innholdet.
- En høyttaler eller TV får adressen til lyden, tittelen og omslaget.
- Oversettelse av sangtekster sender linjene til Google Oversetter.
- Sangtekster du sender til åpne databaser, og kommentarer på YouTube er synlige for alle.
- Karaoke og andre funksjoner med mikrofon arbeider på datamaskinen din. De tar ikke opp og sender ingenting.

Hver tjeneste har sin egen personvernerklæring. Den [fullstendige listen over tilkoblinger](/privacy/#network-connections) er på engelsk.

## Krasjrapporter og telling av installasjoner

Hvis Zenith krasjer eller fryser i mer enn 10 sekunder, sender det ved neste start en rapport til crash.zenithplayer.me, en liten server som drives av tonieninja. Du kan slå det av i installasjonsprogrammet for Windows, på den første skjermen eller i innstillingene. En privat økt sender aldri noen rapport.

- Rapporten inneholder versjonen av Zenith og systemet, prosessortype, skjermkort, stedet i koden, aktive programtillegg og de siste 80 linjene i loggen uten baner, lenker, e-postadresser, informasjonskapsler og sang-id-er. Noen ganger følger et minnebilde av tråden som feilet med, renset for alt unntatt kodeadresser.
- Tellingen inneholder versjonen av Zenith og systemet, prosessortype og om det var en ny installasjon eller en oppdatering. Den har ingen id.
- Serveren logger ikke IP-adresser. Rapporter slettes etter 30 dager, brukes bare til å rette feil og blir verken solgt eller delt.

Rettsgrunnlaget er den berettigede interessen i at appen virker (GDPR artikkel 6 nr. 1 bokstav f). Ingenting i en rapport peker på deg, så en enkelt rapport kan ikke finnes eller slettes på forespørsel.

## Nettsted og nettleserutvidelse

zenithplayer.me har ingen informasjonskapsler eller statistikk og laster ingenting fra andre nettsteder. Eneste unntak er siden for fjernkontrollen over internett. Nettstedet ligger på GitHub Pages, og GitHub lagrer serverlogger med IP-adresser.

Utvidelsen Open in Zenith virker bare på YouTube-sider og sender ingenting over nettet.

## Kontakt

privacy@zenithplayer.me (tonieninja). I EØS kan du også klage til datatilsynsmyndigheten, i Norge Datatilsynet.
