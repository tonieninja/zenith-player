# Privatlivspolitik

Dette er en kort udgave på dansk. Den fulde og bindende tekst er den [engelske udgave](/privacy/), som nævner hver forbindelse for sig.

## Kort fortalt

- Der er ingen Zenith-konto, ingen brugsstatistik og ingen reklamer.
- Dine data bliver på din computer. Kun to ting går til en server, som udvikleren driver: en rapport efter et nedbrud eller en fastfrysning og en optælling af installationer, én gang pr. version. Begge er slået til fra starten, og én kontakt slår dem fra.
- Zenith forbinder til YouTube Music, sangtekstkilderne og GitHub. Alt andet sker først, når du slår det til eller bruger det.

## Det, der bliver på computeren

Indstillinger, favoritter, lyttehistorik, downloads, gemte covers og sangtekster, plugins og en log på højst 2 MB. Loggen indeholder ingen cookies, tokens, e-mailadresser eller dit brugernavn. I en privat session skrives den ikke til disken.

Når du er logget ind på Google, ligger sessionens cookies i en fil, der er krypteret med din Windows-konto, Nøglering i macOS, GNOME Keyring eller KWallet. På Linux uden nøglering er filen ikke krypteret, og det står i indstillingerne. Cookies sendes kun til Google og YouTube.

Vil du slette alt, så log ud og fjern Zeniths mapper. Stierne står i den [engelske udgave](/privacy/#data-on-your-computer).

## Det, Zenith sender, uden at du slår noget til

- YouTube Music og Google: dine forespørgsler og, hvis du er logget ind, dine Google-cookies. YouTube vil have et token før afspilning, så Zenith åbner en tom YouTube-afspiller i et skjult vindue. Den side får ikke dine login-cookies.
- Sangtekstkilder: sangens titel, kunstner og længde. YouTube Music og Unison får også dens id på YouTube. Hver kilde har sin egen kontakt.
- GitHub: søgning efter og hentning af opdateringer og rettelser til YouTube. Svarer GitHub ikke, spørger Zenith zenithplayer.me.

## Det, der først sker, når du bruger det

- Forbundne tjenester som Last.fm, ListenBrainz, Spotify, Discord eller din egen musikserver får det, du lytter til eller beder om.
- Et link i søgefeltet eller import af en playliste er en forespørgsel til den tjeneste, linket kommer fra. Sanggenkendelse sender et lydaftryk til Shazam, ikke optagelsen.
- Lytterummet, fjernbetjeningen via internettet og det fælles bibliotek går krypteret gennem ntfy.sh eller din egen server. Den ser IP-adressen, men ikke indholdet.
- En højttaler eller et tv får lydens adresse, titlen og coveret.
- Oversættelse af sangtekster sender linjerne til Google Oversæt.
- Sangtekster, du sender til offentlige databaser, og kommentarer på YouTube kan ses af alle.
- Karaoke og andre funktioner med mikrofon arbejder på din computer. De optager og sender ikke noget.

Hver tjeneste har sin egen privatlivspolitik. Den [fulde liste over forbindelser](/privacy/#network-connections) er på engelsk.

## Nedbrudsrapporter og optælling af installationer

Hvis Zenith går ned eller fryser i mere end 10 sekunder, sender det ved næste start en rapport til crash.zenithplayer.me, en lille server drevet af tonieninja. Du kan slå det fra i installationsprogrammet til Windows, på den første skærm eller i indstillingerne. En privat session sender aldrig en rapport.

- Rapporten indeholder versionen af Zenith og systemet, processortype, grafikkort, stedet i koden, aktive plugins og de sidste 80 linjer af loggen uden stier, links, e-mailadresser, cookies og sang-id'er. Nogle gange følger et hukommelsesbillede af den fejlramte tråd med, renset for alt undtagen kodeadresser.
- Optællingen indeholder versionen af Zenith og systemet, processortype og om det var en ny installation eller en opdatering. Den har intet id.
- Serveren logger ikke IP-adresser. Rapporter slettes efter 30 dage, bruges kun til at rette fejl og bliver hverken solgt eller delt.

Retsgrundlaget er den legitime interesse i, at appen virker (GDPR artikel 6, stk. 1, litra f). Intet i en rapport peger på dig, så en enkelt rapport kan ikke findes eller slettes på anmodning.

## Websted og browserudvidelse

zenithplayer.me har ingen cookies eller statistik og henter intet fra andre websteder. Eneste undtagelse er siden til fjernbetjeningen via internettet. Webstedet ligger på GitHub Pages, og GitHub gemmer serverlogge med IP-adresser.

Udvidelsen Open in Zenith virker kun på YouTubes sider og sender intet over nettet.

## Kontakt

privacy@zenithplayer.me (tonieninja). I EU kan du også klage til din databeskyttelsesmyndighed.
