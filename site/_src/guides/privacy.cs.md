# Zásady ochrany soukromí

Toto je zkrácená verze v češtině. Úplná a závazná je [anglická verze](/privacy/), která uvádí každé připojení zvlášť.

## Stručně

- Žádný účet Zenith, žádná analytika, žádné reklamy.
- Vaše data zůstávají ve vašem počítači. Na server autora odcházejí jen dvě věci: hlášení po pádu nebo zamrznutí a počítadlo instalací, jednou za verzi. Obojí je na začátku zapnuté a vypne se jedním přepínačem.
- Zenith se připojuje k YouTube Music, ke zdrojům textů a ke GitHubu. Cokoli dalšího se děje, až když to zapnete nebo použijete.

## Co zůstává v počítači

Nastavení, oblíbené, historie poslechu, stažené skladby, uložené obaly a texty, pluginy a protokol do 2 MB. V protokolu nejsou cookies, tokeny, e-mailové adresy ani uživatelské jméno. Soukromá relace ho na disk nezapisuje.

Po přihlášení ke Googlu leží cookies relace v souboru zašifrovaném účtem Windows, Klíčenkou macOS, GNOME Keyring nebo KWallet. Na Linuxu bez klíčenky soubor zašifrovaný není a nastavení to říká. Cookies se posílají jen Googlu a YouTube.

Chcete-li smazat všechno, odhlaste se a odstraňte složky Zenithu. Cesty jsou v [anglické verzi](/privacy/#data-on-your-computer).

## Co Zenith posílá, aniž byste něco zapínali

- YouTube Music a Google: vaše požadavky a po přihlášení i vaše cookies Googlu. YouTube chce před přehráváním token, proto Zenith otevře prázdný přehrávač YouTube ve skrytém okně. Tato stránka přihlašovací cookies nedostane.
- Zdroje textů: název, interpret a délka skladby. YouTube Music a Unison dostanou i její ID na YouTube. Každý zdroj má vlastní přepínač.
- GitHub: hledání a stahování aktualizací a oprav pro YouTube. Když GitHub neodpoví, Zenith se zeptá zenithplayer.me.

## Co se děje, až když to použijete

- Propojené služby, třeba Last.fm, ListenBrainz, Spotify, Discord nebo vlastní hudební server, dostanou to, co posloucháte nebo o co žádáte.
- Odkaz vložený do hledání a import playlistu jsou požadavek na službu, ze které odkaz pochází. Rozpoznávání skladeb posílá do Shazamu otisk zvuku, ne nahrávku.
- Společný poslech, ovladač přes internet a společná knihovna jdou zašifrovaně přes ntfy.sh nebo váš server. Ten vidí IP adresu, obsah ne.
- Reproduktor nebo televize dostane adresu zvuku, název a obal.
- Překlad textu posílá verše do Překladače Google.
- Texty poslané do veřejných databází a komentáře na YouTube vidí všichni.
- Karaoke a další funkce s mikrofonem pracují ve vašem počítači. Nic nenahrávají ani neposílají.

Každá služba má vlastní zásady. [Úplný seznam připojení](/privacy/#network-connections) je v angličtině.

## Hlášení o pádech a počítadlo instalací

Když Zenith spadne nebo zamrzne na víc než 10 sekund, při dalším spuštění pošle hlášení na crash.zenithplayer.me, malý server, který provozuje tonieninja. Vypnout to jde v instalátoru pro Windows, na první obrazovce i v nastavení. Soukromá relace hlášení nikdy neposílá.

- Hlášení obsahuje verzi Zenithu a systému, typ procesoru, grafické karty, místo chyby v kódu, zapnuté pluginy a posledních 80 řádků protokolu bez cest, odkazů, e-mailových adres, cookies a ID skladeb. Někdy i výpis paměti vlákna, ve kterém nastala chyba, vyčištěný od všeho kromě adres v kódu.
- Počítadlo instalací obsahuje verzi Zenithu a systému, typ procesoru a to, zda šlo o novou instalaci, nebo aktualizaci. Žádný identifikátor v něm není.
- Server neukládá IP adresy. Hlášení se po 30 dnech mažou, slouží jen k opravám chyb a nikomu se neprodávají ani nesdílejí.

Právním základem je oprávněný zájem na fungující aplikaci (čl. 6 odst. 1 písm. f GDPR). Nic v hlášení neukazuje na vás, takže jedno konkrétní hlášení nejde na žádost najít ani smazat.

## Web a rozšíření prohlížeče

zenithplayer.me nemá cookies ani analytiku a nenačítá nic z jiných webů. Jedinou výjimkou je stránka ovladače přes internet. Web běží na GitHub Pages a GitHub ukládá protokoly serveru s IP adresami.

Rozšíření Open in Zenith funguje jen na stránkách YouTube a po síti nic neposílá.

## Kontakt

privacy@zenithplayer.me (tonieninja). V EU můžete také podat stížnost u úřadu pro ochranu osobních údajů.
