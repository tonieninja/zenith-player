# Politica de confidențialitate

Aceasta este o versiune scurtă în română. Cea completă și obligatorie este [versiunea în engleză](/privacy/), care descrie fiecare conexiune.

## Pe scurt

- Nu există cont Zenith, statistici de utilizare sau reclame.
- Datele tale rămân pe calculatorul tău. Doar două lucruri ajung la un server al autorului: un raport după o cădere sau o blocare și o numărătoare a instalărilor, o dată pe versiune. Ambele sunt pornite la început și un singur comutator le oprește.
- Zenith se conectează la YouTube Music, la sursele de versuri și la GitHub. Orice altceva se întâmplă doar dacă pornești sau folosești funcția respectivă.

## Ce rămâne pe calculator

Setările, favoritele, istoricul ascultărilor, descărcările, coperțile și versurile salvate, pluginurile și un jurnal de cel mult 2 MB. În jurnal nu apar cookie-uri, tokenuri, adrese de e-mail sau numele tău de utilizator. O sesiune privată nu îl scrie pe disc.

După conectarea la Google, cookie-urile sesiunii stau într-un fișier criptat cu contul tău Windows, Keychain din macOS, GNOME Keyring sau KWallet. Pe Linux fără un astfel de depozit fișierul nu este criptat, iar setările spun asta. Cookie-urile ajung doar la Google și YouTube.

Ca să ștergi tot, deconectează-te și șterge folderele Zenith. Căile sunt în [versiunea în engleză](/privacy/#data-on-your-computer).

## Ce trimite Zenith fără să pornești nimic

- YouTube Music și Google: cererile tale și, dacă ești conectat, cookie-urile Google. YouTube cere un token înainte de redare, așa că Zenith deschide un player YouTube gol într-o fereastră ascunsă. Pagina aceea nu primește cookie-urile de conectare.
- Sursele de versuri: titlul, artistul și durata piesei. YouTube Music și Unison primesc și identificatorul ei de pe YouTube. Fiecare sursă are propriul comutator.
- GitHub: căutarea și descărcarea actualizărilor și a corecțiilor pentru YouTube. Dacă GitHub nu răspunde, Zenith întreabă zenithplayer.me.

## Ce se întâmplă doar când folosești

- Serviciile conectate, precum Last.fm, ListenBrainz, Spotify, Discord sau propriul server de muzică, primesc ce asculți sau ce ceri.
- Un link lipit în căutare sau importul unui playlist este o cerere către serviciul de la care vine linkul. Recunoașterea pieselor trimite la Shazam o amprentă audio, nu înregistrarea.
- Camera de ascultare, telecomanda prin internet și biblioteca comună trec criptate prin ntfy.sh sau prin serverul tău, care vede adresa IP, dar nu și conținutul.
- O boxă sau un televizor primește adresa sunetului, titlul și coperta.
- Traducerea versurilor trimite rândurile la Google Traducere.
- Versurile trimise în baze publice și comentariile de pe YouTube sunt vizibile pentru toți.
- Karaoke și celelalte funcții cu microfon lucrează pe calculatorul tău. Nu înregistrează și nu trimit nimic.

Fiecare serviciu are propria politică. [Lista completă a conexiunilor](/privacy/#network-connections) este în engleză.

## Rapoarte de eroare și numărarea instalărilor

Dacă Zenith cade sau se blochează mai mult de 10 secunde, la următoarea pornire trimite un raport la crash.zenithplayer.me, un server mic administrat de tonieninja. Îl poți opri în programul de instalare pentru Windows, pe primul ecran sau în setări. O sesiune privată nu trimite niciodată rapoarte.

- Raportul conține versiunea Zenith și a sistemului, tipul de procesor, plăcile video, locul erorii din cod, pluginurile pornite și ultimele 80 de rânduri din jurnal, fără căi, linkuri, adrese de e-mail, cookie-uri sau identificatori de piese. Uneori include și o imagine de memorie a firului cu eroarea, din care se șterge tot în afară de adresele de cod.
- Numărătoarea instalărilor conține versiunea Zenith și a sistemului, tipul de procesor și dacă a fost instalare nouă sau actualizare. Nu are niciun identificator.
- Serverul nu înregistrează adrese IP. Rapoartele se șterg după 30 de zile, servesc doar la repararea erorilor și nu sunt vândute sau distribuite.

Temeiul legal este interesul legitim ca aplicația să funcționeze (art. 6 alin. (1) lit. f) din RGPD). Nimic dintr-un raport nu duce la tine, deci un anumit raport nu poate fi găsit sau șters la cerere.

## Site-ul și extensia de browser

zenithplayer.me nu are cookie-uri sau statistici și nu încarcă nimic de pe alte site-uri. Singura excepție este pagina telecomenzii prin internet. Site-ul stă pe GitHub Pages, iar GitHub păstrează jurnale de server cu adrese IP.

Extensia Open in Zenith funcționează doar pe paginile YouTube și nu trimite nimic prin rețea.

## Contact

privacy@zenithplayer.me (tonieninja). În UE poți depune și o plângere la autoritatea pentru protecția datelor.
