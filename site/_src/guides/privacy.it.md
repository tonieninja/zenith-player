# Informativa sulla privacy

Questa è una versione breve in italiano. Quella completa e vincolante è la [versione inglese](/privacy/), che elenca ogni connessione.

## In breve

- Non esistono account Zenith, statistiche d'uso né pubblicità.
- I tuoi dati restano sul tuo computer. Solo due cose arrivano a un server dell'autore: un rapporto dopo un arresto anomalo o un blocco e un conteggio delle installazioni, una volta per versione. All'inizio sono attivi entrambi e un solo interruttore li spegne.
- Zenith si collega a YouTube Music, alle fonti dei testi e a GitHub. Tutto il resto avviene solo se lo attivi o lo usi.

## Che cosa resta sul computer

Impostazioni, preferiti, cronologia di ascolto, download, copertine e testi salvati, plugin e un registro fino a 2 MB. Nel registro non ci sono cookie, token, indirizzi e-mail né il tuo nome utente. In una sessione privata non viene scritto sul disco.

Dopo l'accesso a Google, i cookie della sessione stanno in un file cifrato con il tuo account Windows, il Portachiavi di macOS, GNOME Keyring o KWallet. Su Linux senza portachiavi il file non è cifrato e le impostazioni lo dicono. I cookie vanno solo a Google e YouTube.

Per cancellare tutto, esci dall'account ed elimina le cartelle di Zenith. I percorsi sono nella [versione inglese](/privacy/#data-on-your-computer).

## Che cosa invia Zenith senza attivare nulla

- YouTube Music e Google: le tue richieste e, se hai fatto l'accesso, i tuoi cookie di Google. YouTube chiede un token prima di riprodurre, quindi Zenith apre un lettore YouTube vuoto in una finestra nascosta. Quella pagina non riceve i cookie di accesso.
- Fonti dei testi: titolo, artista e durata del brano. YouTube Music e Unison ricevono anche l'identificativo YouTube. Ogni fonte ha il suo interruttore.
- GitHub: ricerca e download degli aggiornamenti e delle correzioni per YouTube. Se GitHub non risponde, Zenith chiede a zenithplayer.me.

## Che cosa avviene solo quando lo usi

- I servizi collegati, come Last.fm, ListenBrainz, Spotify, Discord o il tuo server musicale, ricevono ciò che ascolti o chiedi.
- Un link incollato nella ricerca o l'importazione di una playlist è una richiesta al servizio da cui viene il link. Il riconoscimento dei brani invia a Shazam un'impronta audio, non la registrazione.
- La stanza d'ascolto, il telecomando via internet e la libreria condivisa passano cifrati da ntfy.sh o dal tuo server, che vede l'indirizzo IP ma non il contenuto.
- Un altoparlante o un televisore riceve l'indirizzo dell'audio, il titolo e la copertina.
- La traduzione dei testi invia i versi a Google Traduttore.
- I testi inviati a basi pubbliche e i commenti su YouTube sono visibili a tutti.
- Il karaoke e le altre funzioni con il microfono lavorano sul tuo computer. Non registrano e non inviano nulla.

Ogni servizio ha la propria informativa. L'[elenco completo delle connessioni](/privacy/#network-connections) è in inglese.

## Rapporti sugli arresti anomali e conteggio delle installazioni

Se Zenith si arresta o si blocca per più di 10 secondi, all'avvio successivo invia un rapporto a crash.zenithplayer.me, un piccolo server gestito da tonieninja. Puoi disattivarlo nel programma di installazione per Windows, nella prima schermata o nelle impostazioni. Una sessione privata non invia mai rapporti.

- Il rapporto contiene la versione di Zenith e del sistema, il tipo di processore, le schede grafiche, il punto del codice in cui c'è stato l'errore, i plugin attivi e le ultime 80 righe del registro, senza percorsi, link, indirizzi e-mail, cookie né identificativi dei brani. A volte c'è anche un'immagine della memoria del thread bloccato, ripulita di tutto tranne gli indirizzi di codice.
- Il conteggio contiene la versione di Zenith e del sistema, il tipo di processore e se si tratta di una nuova installazione o di un aggiornamento. Non ha alcun identificativo.
- Il server non registra gli indirizzi IP. I rapporti vengono cancellati dopo 30 giorni, servono solo a correggere errori e non vengono venduti né condivisi.

La base giuridica è il legittimo interesse a far funzionare l'app (art. 6, par. 1, lett. f del GDPR). Nulla in un rapporto riconduce a te, quindi non è possibile trovarne o cancellarne uno su richiesta.

## Sito ed estensione del browser

zenithplayer.me non ha cookie né statistiche e non carica nulla da altri siti. L'unica eccezione è la pagina del telecomando via internet. Il sito è su GitHub Pages e GitHub conserva registri del server con gli indirizzi IP.

L'estensione Open in Zenith funziona solo sulle pagine di YouTube e non invia nulla in rete.

## Contatti

privacy@zenithplayer.me (tonieninja). Nell'UE puoi anche presentare un reclamo all'autorità per la protezione dei dati, in Italia il Garante.
