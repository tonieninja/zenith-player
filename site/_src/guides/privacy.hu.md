# Adatvédelmi tájékoztató

Ez egy rövidített magyar változat. A teljes és irányadó szöveg az [angol változat](/privacy/), amely minden kapcsolatot külön felsorol.

## Röviden

- Nincs Zenith-fiók, nincs használati elemzés, nincs reklám.
- Az adataid a gépeden maradnak. Csak két dolog kerül a szerző szerverére: egy jelentés összeomlás vagy lefagyás után, és egy telepítésszámláló, verziónként egyszer. Kezdetben mindkettő be van kapcsolva, és egyetlen kapcsolóval kikapcsolható.
- A Zenith a YouTube Musichoz, a dalszövegforrásokhoz és a GitHubhoz kapcsolódik. Minden más csak akkor történik, ha bekapcsolod vagy használod.

## Ami a gépeden marad

Beállítások, kedvencek, hallgatási előzmények, letöltések, mentett borítók és dalszövegek, bővítmények és egy legfeljebb 2 MB-os napló. A naplóban nincs süti, token, e-mail-cím és felhasználónév. Privát munkamenetben nem kerül lemezre.

A Google-bejelentkezés után a munkamenet sütijei egy fájlban vannak, amelyet a Windows-fiókod, a macOS Kulcskarikája, a GNOME Keyring vagy a KWallet titkosít. Linuxon kulcstároló nélkül a fájl nincs titkosítva, és ezt a beállítások jelzik. A sütik csak a Google-höz és a YouTube-hoz jutnak el.

Ha mindent törölnél, jelentkezz ki, és töröld a Zenith mappáit. Az elérési utak az [angol változatban](/privacy/#data-on-your-computer) vannak.

## Amit a Zenith magától küld

- YouTube Music és Google: a kéréseid, bejelentkezve pedig a Google-sütijeid is. A YouTube tokent kér a lejátszás előtt, ezért a Zenith megnyit egy üres YouTube-lejátszót egy rejtett ablakban. Ez az oldal nem kapja meg a bejelentkezési sütiket.
- Dalszövegforrások: a dal címe, előadója és hossza. A YouTube Music és az Unison a YouTube-azonosítót is megkapja. Minden forrásnak saját kapcsolója van.
- GitHub: frissítések és YouTube-javítások keresése és letöltése. Ha a GitHub nem válaszol, a Zenith a zenithplayer.me-t kérdezi.

## Ami csak akkor történik, ha használod

- Az összekapcsolt szolgáltatások, például a Last.fm, a ListenBrainz, a Spotify, a Discord vagy a saját zeneszervered megkapják, mit hallgatsz vagy kérsz.
- A keresőbe beillesztett link és a lejátszási lista importálása kérés ahhoz a szolgáltatáshoz, ahonnan a link származik. A dalfelismerés hangujjlenyomatot küld a Shazamnak, nem a felvételt.
- A közös hallgatás, az internetes távirányító és a közös könyvtár titkosítva megy az ntfy.sh-n vagy a saját szervereden át. Az az IP-címet látja, a tartalmat nem.
- A hangszóró vagy a tévé a hang címét, a dal címét és a borítót kapja meg.
- A dalszöveg fordítása a sorokat a Google Fordítónak küldi.
- A nyilvános adatbázisokba küldött dalszövegeket és a YouTube-hozzászólásokat mindenki látja.
- A karaoke és a többi mikrofonos funkció a gépeden dolgozik. Nem vesz fel és nem küld semmit.

Minden szolgáltatásnak saját tájékoztatója van. A [kapcsolatok teljes listája](/privacy/#network-connections) angol nyelvű.

## Összeomlás-jelentések és telepítésszámláló

Ha a Zenith összeomlik vagy 10 másodpercnél tovább lefagy, a következő indításkor jelentést küld a crash.zenithplayer.me címre, tonieninja kis szerverére. Kikapcsolható a windowsos telepítőben, az első képernyőn vagy a beállításokban. Privát munkamenet soha nem küld jelentést.

- A jelentésben a Zenith és a rendszer verziója, a processzor típusa, a videokártyák, a hiba helye a kódban, a bekapcsolt bővítmények és a napló utolsó 80 sora van, útvonalak, linkek, e-mail-címek, sütik és dalazonosítók nélkül. Néha a hibás szál memóriaképe is, amelyből a kódcímeken kívül mindent törlünk.
- A telepítésszámláló a Zenith és a rendszer verzióját, a processzor típusát és azt tartalmazza, hogy új telepítés vagy frissítés volt-e. Azonosító nincs benne.
- A szerver nem naplózza az IP-címeket. A jelentések 30 nap után törlődnek, csak hibajavításra szolgálnak, és senki nem adja el vagy osztja meg őket.

A jogalap a működő alkalmazáshoz fűződő jogos érdek (GDPR 6. cikk (1) bekezdés f) pont). A jelentésben semmi nem utal rád, ezért egy adott jelentést kérésre sem megtalálni, sem törölni nem lehet.

## Weboldal és böngészőbővítmény

A zenithplayer.me nem használ sütiket és elemzést, és semmit nem tölt be más oldalakról. Az egyetlen kivétel az internetes távirányító oldala. Az oldal a GitHub Pagesen fut, és a GitHub IP-címeket is tartalmazó szervernaplót vezet.

Az Open in Zenith bővítmény csak YouTube-oldalakon működik, és semmit nem küld a hálózaton.

## Kapcsolat

privacy@zenithplayer.me (tonieninja). Az EU-ban az adatvédelmi hatóságnál is tehetsz panaszt.
