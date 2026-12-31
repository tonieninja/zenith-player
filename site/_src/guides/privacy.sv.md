# Integritetspolicy

Det här är en kort version på svenska. Den fullständiga och bindande texten är den [engelska versionen](/privacy/), som räknar upp varje anslutning.

## I korthet

- Det finns inget Zenith-konto, ingen användningsstatistik och ingen reklam.
- Dina uppgifter stannar på din dator. Bara två saker går till en server som utvecklaren driver: en rapport efter en krasch eller låsning och en räkning av installationer, en gång per version. Båda är på från början och en enda knapp stänger av dem.
- Zenith ansluter till YouTube Music, låttextkällorna och GitHub. Allt annat sker först när du slår på eller använder det.

## Det som stannar på datorn

Inställningar, favoriter, lyssningshistorik, nedladdningar, sparade omslag och låttexter, tillägg och en logg på högst 2 MB. Loggen innehåller inga kakor, token, e-postadresser eller ditt användarnamn. I en privat session skrivs den inte till disken.

När du har loggat in på Google ligger sessionens kakor i en fil som är krypterad med ditt Windows-konto, Nyckelring i macOS, GNOME Keyring eller KWallet. På Linux utan nyckelring är filen inte krypterad, och det står i inställningarna. Kakorna skickas bara till Google och YouTube.

Vill du ta bort allt loggar du ut och raderar Zeniths mappar. Sökvägarna finns i den [engelska versionen](/privacy/#data-on-your-computer).

## Det Zenith skickar utan att du slår på något

- YouTube Music och Google: dina förfrågningar och, om du är inloggad, dina Google-kakor. YouTube vill ha en token före uppspelning, så Zenith öppnar en tom YouTube-spelare i ett dolt fönster. Den sidan får inte dina inloggningskakor.
- Låttextkällor: låtens titel, artist och längd. YouTube Music och Unison får också dess id på YouTube. Varje källa har en egen knapp.
- GitHub: söka efter och hämta uppdateringar och rättningar för YouTube. Om GitHub inte svarar frågar Zenith zenithplayer.me.

## Det som sker först när du använder det

- Anslutna tjänster som Last.fm, ListenBrainz, Spotify, Discord eller din egen musikserver får det du lyssnar på eller ber om.
- En länk i sökfältet eller import av en spellista är en förfrågan till tjänsten som länken kommer från. Låtigenkänning skickar ett ljudavtryck till Shazam, inte inspelningen.
- Lyssningsrummet, fjärrkontrollen via internet och det delade biblioteket går krypterat via ntfy.sh eller din server. Den ser IP-adressen men inte innehållet.
- En högtalare eller tv får ljudets adress, titeln och omslaget.
- Översättning av låttexter skickar raderna till Google Översätt.
- Låttexter som du skickar till öppna databaser och kommentarer på YouTube syns för alla.
- Karaoke och andra funktioner med mikrofon arbetar på din dator. De spelar inte in och skickar ingenting.

Varje tjänst har en egen integritetspolicy. Den [fullständiga listan över anslutningar](/privacy/#network-connections) är på engelska.

## Kraschrapporter och installationsräkning

Om Zenith kraschar eller låser sig i mer än 10 sekunder skickas vid nästa start en rapport till crash.zenithplayer.me, en liten server som drivs av tonieninja. Du kan stänga av det i installationsprogrammet för Windows, på den första skärmen eller i inställningarna. En privat session skickar aldrig någon rapport.

- Rapporten innehåller versionen av Zenith och systemet, processortyp, grafikkort, platsen i koden, påslagna tillägg och loggens sista 80 rader utan sökvägar, länkar, e-postadresser, kakor och låt-id:n. Ibland följer en minnesdump av den felande tråden med, rensad på allt utom kodadresser.
- Installationsräkningen innehåller versionen av Zenith och systemet, processortyp och om det var en ny installation eller en uppdatering. Den har inget id.
- Servern loggar inga IP-adresser. Rapporterna raderas efter 30 dagar, används bara för att rätta fel och varken säljs eller delas.

Den rättsliga grunden är det berättigade intresset av en app som fungerar (artikel 6.1 f i GDPR). Inget i en rapport pekar på dig, så en enskild rapport går inte att hitta eller radera på begäran.

## Webbplats och webbläsartillägg

zenithplayer.me har inga kakor och ingen statistik och laddar inget från andra webbplatser. Enda undantaget är sidan för fjärrkontrollen via internet. Webbplatsen ligger på GitHub Pages, och GitHub sparar serverloggar med IP-adresser.

Tillägget Open in Zenith fungerar bara på YouTubes sidor och skickar inget över nätet.

## Kontakt

privacy@zenithplayer.me (tonieninja). I EU kan du också klaga hos din dataskyddsmyndighet.
