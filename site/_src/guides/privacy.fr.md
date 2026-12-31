# Politique de confidentialité

Ceci est une version abrégée en français. La version complète, qui fait foi, est la [version anglaise](/privacy/) : elle détaille chaque connexion.

## En bref

- Pas de compte Zenith, pas de mesure d'audience, pas de publicité.
- Vos données restent sur votre ordinateur. Deux choses seulement partent vers un serveur de l'auteur : un rapport après un plantage ou un blocage, et un comptage des installations, une fois par version. Les deux sont activés au départ et un seul interrupteur les désactive.
- Zenith se connecte à YouTube Music, aux sources de paroles et à GitHub. Le reste n'a lieu que si vous l'activez ou l'utilisez.

## Ce qui reste sur votre ordinateur

Les paramètres, les favoris, l'historique d'écoute, les téléchargements, les pochettes et paroles enregistrées, les modules et un journal de 2 Mo au plus. Le journal ne contient ni cookies, ni jetons, ni adresses e-mail, ni votre nom d'utilisateur. En session privée, il n'est pas écrit sur le disque.

Après la connexion à Google, les cookies de session sont gardés dans un fichier chiffré avec votre compte Windows, le Trousseau de macOS, GNOME Keyring ou KWallet. Sous Linux sans trousseau, le fichier n'est pas chiffré et les paramètres le signalent. Les cookies ne sont envoyés qu'à Google et YouTube.

Pour tout effacer, déconnectez-vous et supprimez les dossiers de Zenith. Leurs chemins sont dans la [version anglaise](/privacy/#data-on-your-computer).

## Ce que Zenith envoie sans rien activer

- YouTube Music et Google : vos requêtes et, si vous êtes connecté, vos cookies Google. YouTube demande un jeton avant de lire un titre, Zenith ouvre donc un lecteur YouTube vide dans une fenêtre cachée. Cette page ne reçoit pas vos cookies de connexion.
- Sources de paroles : titre, artiste et durée du morceau. YouTube Music et Unison reçoivent aussi son identifiant YouTube. Chaque source a son interrupteur.
- GitHub : recherche et téléchargement des mises à jour et des correctifs pour YouTube. Si GitHub ne répond pas, Zenith demande à zenithplayer.me.

## Ce qui n'a lieu que si vous l'utilisez

- Les services reliés, comme Last.fm, ListenBrainz, Spotify, Discord ou votre propre serveur de musique, reçoivent ce que vous écoutez ou demandez.
- Un lien collé dans la recherche ou l'import d'une playlist est une requête au service d'où vient le lien. La reconnaissance d'un morceau envoie une empreinte audio à Shazam, pas l'enregistrement.
- La salle d'écoute, la télécommande par internet et la bibliothèque partagée passent, chiffrées, par ntfy.sh ou votre serveur, qui voit l'adresse IP mais pas le contenu.
- Une enceinte ou un téléviseur reçoit l'adresse du flux, le titre et la pochette.
- La traduction des paroles envoie les vers à Google Traduction.
- Les paroles envoyées à des bases publiques et les commentaires YouTube sont visibles par tous.
- Le karaoké et les autres fonctions avec micro tournent sur votre ordinateur. Rien n'est enregistré ni envoyé.

Chaque service a sa propre politique de confidentialité. La [liste complète des connexions](/privacy/#network-connections) est en anglais.

## Rapports de plantage et comptage des installations

Si Zenith plante ou se bloque plus de 10 secondes, il envoie au démarrage suivant un rapport à crash.zenithplayer.me, un petit serveur tenu par tonieninja. Vous pouvez le désactiver dans l'installateur Windows, sur le premier écran ou dans les paramètres. Une session privée n'envoie jamais de rapport.

- Le rapport contient la version de Zenith et du système, le type de processeur, les cartes graphiques, l'endroit du code en cause, les modules actifs et les 80 dernières lignes du journal, sans chemins, liens, adresses e-mail, cookies ni identifiants de morceaux. Il peut s'y ajouter une image mémoire du fil fautif, vidée de tout sauf des adresses de code.
- Le comptage des installations contient la version de Zenith et du système, le type de processeur et s'il s'agit d'une nouvelle installation ou d'une mise à jour. Il n'a aucun identifiant.
- Le serveur n'enregistre pas les adresses IP. Les rapports sont effacés après 30 jours, ne servent qu'à corriger des bugs et ne sont ni vendus ni partagés.

La base légale est l'intérêt légitime à faire fonctionner l'application (article 6, paragraphe 1, point f du RGPD). Rien dans un rapport ne vous désigne, il est donc impossible d'en retrouver ou d'en effacer un sur demande.

## Site et extension de navigateur

zenithplayer.me n'a ni cookies ni mesure d'audience et ne charge rien depuis d'autres sites. Seule exception : la page de la télécommande par internet. Le site est hébergé sur GitHub Pages, et GitHub garde des journaux de serveur avec les adresses IP.

L'extension Open in Zenith ne fonctionne que sur les pages YouTube et n'envoie rien sur le réseau.

## Contact

privacy@zenithplayer.me (tonieninja). Dans l'UE, vous pouvez aussi saisir votre autorité de protection des données.
