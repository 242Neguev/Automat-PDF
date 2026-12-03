# Automat-PDF

*Une solution développée par **Eau sèche**. Contact : +242 06 853 26 77 · gneguev@gmail.com*

Application de bureau (Windows et Mac) pour **fusionner, séparer, organiser, protéger et diffuser des PDF** : bulletins de paie séparés et nommés d'après une liste Excel puis envoyés à chacun, scans remis dans l'ordre, documents allégés, protégés ou convertis.

Automat-PDF est né du module « Outils PDF » d'Automat-Process, l'application de remplissage automatique (cartes de visite, signatures e-mail, visuels, courriers Word). Les deux applications ont été séparées le 30 octobre 2026, car elles servent des usages différents.

## Télécharger

L'installateur Windows (`.exe`) et l'image disque Mac (`.dmg`, une seule pour les Mac Intel et Apple Silicon, macOS 11 ou plus récent) de la dernière version se trouvent sur la page [**Releases**](https://github.com/242Neguev/Automat-PDF/releases) du projet. Automat-PDF est un logiciel libre et gratuit, sous [licence MIT](LICENSE).

> **Windows** : l'installateur n'est pas encore signé : Windows affiche l'avertissement « Windows a protégé votre ordinateur ». Il faut cliquer sur **Informations complémentaires**, puis sur **Exécuter quand même**.
>
> **Mac** : ouvrir le `.dmg`, puis glisser Automat-PDF dans le dossier **Applications**. L'application n'est pas encore signée par Apple : à sa première ouverture, macOS refuse de l'ouvrir (« Apple n'a pas pu vérifier… »). Cliquer sur **Terminé**, ouvrir **Réglages Système › Confidentialité et sécurité**, puis, en bas, cliquer sur **Ouvrir quand même** en face d'Automat-PDF (macOS demande le mot de passe de l'ordinateur). Il ne le demande qu'une fois.
>
> Voir la [politique de signature du code](#politique-de-signature-du-code-code-signing-policy).

## Feuille de route de la première version

| Étape | Fonctions | État |
|---|---|---|
| **PDF-0** | **Fusionner** plusieurs PDF dans l'ordre voulu ; **séparer** un PDF par page ou toutes les N pages, fichiers nommés d'après une liste Excel (`{{Prénom}} {{NOM}}`) ; pages recopiées telles quelles, CMJN compris | ✅ |
| **PDF-1** | **Organiser** : pages de plusieurs PDF en vignettes, réorganisation par glisser-déposer (une page ou une sélection), pages pivotées, supprimées ou extraites, annulation, aperçu en grand ; **intercaler** deux PDF (rectos et versos scannés séparément, versos à l'envers ou non) | ✅ |
| **PDF-2** | **Images en PDF** (JPG, PNG, WEBP, TIFF, BMP, GIF ; JPEG repris sans perte, photos redressées d'après leur orientation, transparence gardée ; A4 ou page ajustée à l'image) ; **PDF en images** (PNG ou JPG, pages choisies, 96 à 300 ppp) ; **pages par feuille** : 2 ou 4 par feuille, pages à la suite ou chaque page répétée (une invitation en 4 exemplaires à découper, posés à leur format fini avec des traits de coupe, recto verso compris ; d'office pour un PDF d'une page), livret à plier, format A4 (champs de formulaire remplis conservés) | ✅ |
| **PDF-3a** | **Numéros de page** (4 présentations, 6 positions, premier numéro, pages choisies) et **tampon** (« COPIE », « CONFIDENTIEL », « PAYÉ »… en filigrane transparent ou tampon encadré), avec aperçu fidèle ; **signature ou cachet** placé à la souris (déplacement, taille, flèches du clavier) sur une page, la dernière, toutes ou certaines ; à l'endroit même sur les pages tournées | ✅ |
| **PDF-3b** | **Caviardage** : zones tracées à la souris, page par page ; sous les zones, les caractères du texte (même invisible, sur une page numérisée), les pixels des images, les dessins couverts et les annotations sont supprimés du fichier ; le texte restant garde sa place ; page remplacée par son image quand un élément ne peut pas être nettoyé autrement (ou toutes, au choix) ; signets, informations et formulaires du document retirés | ✅ |
| **PDF-4** | **Mot de passe** : protéger en AES-256 (impression, copie du texte, modification permises ou non ; mot de passe du propriétaire facultatif), ou retirer le mot de passe d'un PDF dont on le connaît ; **compression** en trois niveaux (300, 200 ou 150 ppp) : chaque image ramenée à cette résolution d'après sa taille sur la page, puis en JPEG si cela allège nettement (photos, scans), sans perte sinon (dessins) ; objets en double fusionnés, vignettes et données d'édition retirées ; le fichier d'origine est gardé si rien n'est gagné | ✅ |
| **PDF-5a** | **Séparer par personne** (bulletins de paie, attestations) : texte de chaque page lu avec sa position (y compris le texte invisible des scans reconnus) ; chaque page attribuée d'après la liste (matricule ou nom, confirmé par une autre information de la personne) ou d'après un repère imprimé (« Matricule : ») ; dans le doute (récapitulatif qui cite plusieurs personnes, page sans identifiant, matricule trouvé par hasard dans un montant), la page n'est attribuée à personne et va dans « _Pages à vérifier.pdf » ; bulletin sur plusieurs pages rattaché à la page précédente au choix ; **mot de passe par personne** pris dans la liste (AES-256, impression permise, ni copie ni modification) | ✅ |
| **PDF-5b** | **Envoi de chaque PDF par Outlook** (version classique, pilotée par PowerShell ; messages transmis par un fichier temporaire, jamais par la ligne de commande) : objet et message à balises, brouillons à vérifier ou envoi direct après confirmation, essai à sa propre adresse, avancement affiché, fichiers sans adresse signalés ; **enchaînements enregistrés** dans l'application (repérage, noms, mot de passe, message, liste et colonnes choisies), repris d'un clic | ✅ |
| **PDF-6a** | **Office en PDF** : documents Word, classeurs Excel et présentations PowerPoint convertis par Microsoft Office, piloté sans l'afficher (LibreOffice en repli) ; **PDF en Word** modifiable, par Word ; fichiers protégés refusés sans bloquer, application qui ne répond plus arrêtée, raison donnée pour chaque fichier non converti, aucun fichier existant écrasé | ✅ |
| **PDF-6b** | **Clic droit dans l'Explorateur** : sous-menu « Automat-PDF » posé par l'installateur (NSIS) et retiré à la désinstallation, sur les PDF (Organiser, Fusionner, Compresser, Protéger, Séparer par personne, Convertir en Word ou en images), les images (Mettre en PDF) et les documents Office (Convertir en PDF) ; plusieurs fichiers choisis réunis dans **une seule fenêtre** ; **glisser-déposer** dans l'outil affiché, ou choix de l'outil s'il ne prend pas ces fichiers ; une liste Excel déposée sur Séparer est importée | ✅ |
| **PDF-7** | [**Fiche de test sous Windows**](docs/test-windows/README.md) : compilation, clic droit, glisser-déposer, Office, Outlook, avec des fichiers d'essai fictifs | ✅ |
| **PDF-8** | [**Premiers essais sous Windows**](docs/test-windows/README.md#premier-passage-sous-windows-4-novembre-2026) : compilation par le script, installation, clic droit, une seule fenêtre, conversions Office réelles. Corrigés : script de compilation bloqué par npm 10, plusieurs fichiers choisis l'application fermée (seul le premier arrivait), PDF en Word bloqué par le message de conversion de Word, présentations PowerPoint jamais converties (« power-point » transmis au script, qui attend « powerpoint »), PowerPoint de l'utilisateur refermé, Office laissé caché après un abandon ou une interruption du script ; LibreOffice prend désormais le relais d'une application d'Office inutilisable | ✅ |
| **PDF-9a** | **Envoi sans Outlook** : chaque PDF part de la messagerie de l'utilisateur (SMTP : Gmail, Yahoo, messagerie de l'organisation…), sous Windows comme sous macOS ; connexion chiffrée par le système (STARTTLS ou SSL/TLS), mot de passe gardé par le Gestionnaire d'identification de Windows ou le trousseau de macOS, jamais dans un fichier ; réglages des messageries courantes proposés d'après l'adresse, test de la connexion, essai à sa propre adresse ; destinataire refusé signalé sans arrêter les autres, message renvoyé quand le serveur demande d'attendre, messages non partis signalés si la connexion se perd ; Outlook reste au choix | ✅ |
| **PDF-9b** | **Office en PDF sans Office** : LibreOffice trouvé où qu'il soit installé (registre, dossiers des programmes) ; s'il manque, la page le dit avant toute conversion et propose de l'installer par son installateur officiel (winget : téléchargement, accord de l'administrateur demandé par Windows, suivi de l'installation), ou ouvre sa page de téléchargement ; **PDF en Word** prévient d'emblée quand Word manque | ✅ |
| **PDF-10** | **PDF en Word sans Word** : quand Word manque ou ne répond pas, Automat-PDF convertit lui-même, sans rien installer. Chaque page du PDF devient une page du document, au même format ; texte modifiable en paragraphes (police, taille, gras, italique, couleur, alignement, retraits, interlignes), lignes coupées par la largeur de la page remises ensemble ; colonnes d'un tableau alignées par des tabulations, cellules serrées ou tronquées d'Excel comprises, sans couper un mot ni un montant ; images reprises à leur place, filets et dessins gardés derrière le texte ; page faite seulement de dessins, ou scan sans texte reconnu, reprise en image. Documents relus par Word et LibreOffice | ✅ |
| **PDF-11** | **Édition libre** : licence MIT, dépôt public, version 0.1.0 publiée (installateur pas encore signé, demande déposée auprès de SignPath Foundation) | ✅ |
| **PDF-12** | **Prise en main sans formation** : **accueil** « Que voulez-vous faire ? » (tâches en grand ; recherche avec les mots de tous les jours : « signer », « alléger », « réunir », « bulletins de paie »… ; fichiers déposés ou choisis sur l'accueil, et l'application propose les outils qui conviennent) ; sur chaque outil, une grande zone « Glissez votre PDF ici » ; nouveau fichier proposé **à côté de l'original** ; une fois le travail fait, un encadré **Ouvrir** / **Afficher dans le dossier** (seuls les PDF, documents Word et images que l'application crée s'ouvrent ainsi) ; bouton grisé accompagné de ce qu'il manque (« Ajoutez au moins deux PDF. ») ; **Séparer** et **Séparer par personne** en étapes numérotées, colonnes de la liste ajoutées d'un clic dans les noms de fichiers et les messages, colonne du mot de passe choisie dans une liste ; vocabulaire simplifié (« Masquer des passages », « Rectos et versos », « Réglages enregistrés » ; ni AES-256, ni CMJN, ni ppp à l'écran) ; textes d'aide plus contrastés, erreurs affichées 15 secondes | ✅ |
| **PDF-13** | **Mises à jour et statistiques** : au démarrage puis chaque jour, Automat-PDF regarde sur GitHub si une nouvelle version est publiée ; un bandeau la propose, et **Mettre à jour** la télécharge, vérifie sa signature, l'installe puis rouvre l'application (recherche désactivable dans « À propos ») ; **statistiques anonymes** envoyées seulement après un « Oui » à la question posée au premier lancement (un signal par ouverture : numéro tiré au hasard, version, Windows, langue), reçues pour Eau sèche par le site de SI-Tech Global Consulting et affichées sur son tableau de bord : e-mail à chaque nouvelle installation, résumé chaque lundi avec les téléchargements et les recherches de mise à jour comptés par GitHub ([confidentialité](#confidentialité-privacy-policy)) | ✅ |
| **PDF-14** | **Petits écrans** : sur un portable dont l'affichage est agrandi (1920 × 1080 à 150 %, 175 % ou 200 %), la fenêtre agrandie ne passe plus sous la barre des tâches : elle exigeait 680 pixels de haut, plus que l'écran n'en offre ; elle en demande 460 (et 900 de large) ; à l'ouverture, elle ne dépasse plus de l'écran ; le **bouton principal** de chaque outil reste à l'écran, collé en bas de la fenêtre, quand la page est plus haute qu'elle (avec ce qu'il manque quand il est grisé) ; les boutons de la question du premier lancement et des réglages de la messagerie restent visibles ; une fois le travail fait, l'encadré du résultat vient à l'écran ; l'aperçu en grand d'**Organiser** se règle sur la taille de la fenêtre ; dans **Signature ou cachet**, **Masquer des passages** et **Numéros et tampon**, la page passe sous les réglages quand la fenêtre est étroite | ✅ |
| **PDF-15** | **Version Mac** (macOS 11 ou plus récent, une seule application pour les Mac Intel et Apple Silicon) : image disque `.dmg`, compilée sur un Mac par un double-clic (`scripts/compiler-mac.command`) et publiée avec l'installateur Windows, compilé lui aussi sur le Mac (`scripts/publier.command`) ; **clic droit dans le Finder** par les services « Automat-PDF : Compresser »… (mêmes actions que sous Windows), **Ouvrir avec** et dépôt sur l'icône du Dock, sans prendre la place d'Aperçu ; une seule fenêtre ; **Office en PDF et PDF en Word par Microsoft Office pour Mac**, piloté par AppleScript : chaque document est confié à Word, Excel ou PowerPoint dans son propre dossier, où son bac à sable le laisse travailler sans rien demander, puis le fichier créé est rangé à sa place (LibreOffice ou Automat-PDF lui-même en relais, comme sous Windows ; jamais un document de l'utilisateur fermé) ; **envoi par Mail** (brouillons ou envoi direct) à la place d'Outlook ; mot de passe de la messagerie dans le trousseau de macOS ; barre des menus et textes adaptés au Mac (⌘, Finder, Mail) ; mises à jour installées puis application relancée ; statistiques avec la version de macOS ; [fiche de test sous Mac](docs/test-mac/README.md) | ✅ |
| **PDF-16** | **Thème sombre** : Automat-PDF suit le mode clair ou sombre de l'ordinateur (Windows comme Mac) et change avec lui, sans redémarrer ; gris de l'Encre d'Eau sèche, textes secondaires au même contraste qu'en clair (5,8) ; aperçus des pages toujours blancs ; logos inversés | ✅ |
| **PDF-17** | **Lecteur de PDF** : un PDF déposé seul ou choisi sur l'accueil s'ouvre dans le lecteur, comme par **Ouvrir dans le lecteur** en tête du clic droit de l'Explorateur (Windows) ou par « Ouvrir avec » (Mac) ; un outil affiché qui prend les PDF, ou demandé par le clic droit, le reçoit comme avant ; pages à la suite, dessinées par hayro à la largeur affichée quand elles approchent de l'écran ; zoom (largeur, page entière, ⌘ + / − / 0), « Page … sur … », colonne de vignettes ; **recherche** dans le texte (⌘F ou Ctrl+F, sans tenir compte des majuscules ni des accents ; Entrée : résultat suivant), mots trouvés surlignés ; **texte sélectionnable et copiable** (couche de texte invisible, placée mot par mot) ; à côté, les outils qui s'appliquent au PDF, ouverts avec lui d'un clic ; ouverture dans l'application habituelle (pour imprimer) | ✅ |
| **PDF-18** | **Nouvelle apparence** : fond aux halos de couleur et panneaux de **verre dépoli**, en clair comme en sombre ; une **couleur par groupe d'outils** (cartes de l'accueil, pastilles, panneaux et numéros d'étape de chaque outil, texte foncé au contraste de 7 au moins) ; barre latérale en verre, outils rangés par groupes repliables ; **documents récents** (gardés sur l'ordinateur, avec leur première page) dans la barre latérale, sur l'accueil (« Reprendre ») et en puces dans chaque outil ; sur Mac, **fenêtre transparente** sur le bureau flouté, sans barre de titre (déplacée par sa bande du haut) ; panneaux opaques quand le système demande moins de transparence (`prefers-reduced-transparency`) | ✅ |
| **PDF-19** | **Éditeur de PDF**, dans le lecteur (bouton **Annoter**), gratuit : **surligner** (en glissant sur les mots, ou un cadre sur une page numérisée), **note** (vraie annotation PDF, modifiable dans Acrobat ou Aperçu), **texte** et **image** (signature, cachet, logo) posés sur la page ; **corriger** un mot ou un montant (ses caractères retirés du fichier, le nouveau texte écrit à sa place : même ligne de base, même taille, même couleur, gras et italique, dans la police du document quand elle a toutes les lettres du nouveau texte, sinon une police standard proche ; un montant garde son bord droit) ; **correcteur blanc** (ce qui est sous le cadre retiré du fichier, puis recouvert de blanc) ; **gomme** ; sélectionner, déplacer, supprimer ; annuler et rétablir ; **Enregistrer le PDF annoté…** : un nouveau PDF à côté de l'original (« … - annoté.pdf »), jamais par-dessus, affiché ensuite dans le lecteur | ✅ |
| **PDF-20** | **Lecteur complet**, gratuit : **PDF protégés** par un mot de passe (déchiffrés en mémoire seulement, tant que leur onglet est ouvert) ; **signets** en panneau et **liens** cliquables (un site s'ouvre après confirmation) ; **impression** depuis le lecteur, annotations en cours comprises : sous Windows, fenêtre d'impression d'Automat-PDF avec **aperçu**, imprimante, pages, copies, **couleur ou noir et blanc** (garanti), recto verso, taille, orientation, papier, réglages du pilote ; sur Mac, fenêtre de macOS ; **commentaires** : souligner, barrer, formes (rectangle, ellipse, ligne, flèche), dessin à main levée, tampons prêts datés (APPROUVÉ, PAYÉ, REÇU…), vraies annotations PDF ; **liste des commentaires** (aller à, supprimer), y compris ceux d'un **PDF reçu** (auteur, date ; texte modifiable, suppression, appliqués à la copie en mémoire et gardés par le PDF annoté) ; **affichage** : deux pages côte à côte, rotation, plein écran ; **onglets** (page, zoom et rotation gardés pour chacun) ; **lecteur de PDF par défaut** proposé, au choix de l'utilisateur (fenêtre de choix de Windows, confirmation de macOS) | ✅ |
| **PDF-21** | **Remplir et signer**, gratuit : **formulaires PDF** remplis dans le lecteur (zones de texte sur une ou plusieurs lignes ou en cases, cases à cocher, boutons radio, listes ; champs obligatoires signalés ; Tab de champ en champ ; annuler et rétablir), enregistrés modifiables ou **aplatis** (« … - rempli.pdf »), avec une apparence dessinée par Automat-PDF qui s'affiche pareil dans tous les lecteurs ; **signature et initiales dessinées** (souris, pavé tactile, stylet ; bleu marine ou noir ; gardées sur l'ordinateur si on le veut), posées d'un clic ou dans un champ « Signer ici » (« … - signé.pdf ») ; **signatures numériques d'un PDF reçu vérifiées**, sans Internet : version signée intacte, modifications faites depuis, identité jugée par le magasin de certificats de Windows ou le trousseau de macOS, horodatage, certifications ; bandeau vert, orange ou rouge, panneau des détails et du certificat, **version signée** ouverte dans un onglet ; un PDF signé annoté, rempli ou signé à la main s'enregistre à la suite de sa version signée, et ses signatures restent valables ; cases cochées affichées partout (lecteur, vignettes, impression, PDF en images) | ✅ |
| **PDF-22** | **Les scans deviennent du texte**, gratuit, sur l'ordinateur et sans Internet : **reconnaissance du texte** (OCR) par le moteur du système (Windows.Media.Ocr sous Windows, Vision sur Mac), en français et en anglais, posée invisible sous l'image de chaque page ; dans le **lecteur** (bandeau « Ce PDF semble numérisé », texte reconnu en mémoire, recherche et copie aussitôt, « … - texte reconnu.pdf » enregistré à part), dans **Séparer par personne** (bulletins scannés) et dans l'outil **Reconnaître le texte** (plusieurs PDF d'un coup) ; **Numériser** depuis le scanner, branché ou sur le réseau (vitre ou chargeur, recto verso, couleur, gris ou noir et blanc, 150 à 600 ppp ; pages tournées, retirées, remises dans l'ordre ; PDF à la taille réelle des pages, cherchable), par ImageCaptureCore sur Mac et Windows.Devices.Scanners (WIA) sous Windows ; **PDF en texte** (fichiers .txt : lignes de la page, colonnes séparées par des tabulations, texte des scans reconnu) ; moteur d'affichage hayro 0.9, les pages numérisées affichées plus vite | ✅ |
| **PDF-23** | **Prendre dans un PDF ce dont on a besoin**, gratuit : **Extraire des pages** en les voyant (vignettes à cocher, la page choisie en grand à côté, flèches ; Maj + clic ou numéros tapés, « 2, 5-7 » ; en un PDF, « … - page 3.pdf », ou un PDF par page ; depuis le lecteur, la page lue déjà choisie ; le même choix dans **PDF en images**, et **Agrandir** dans Organiser) ; **Capturer** une partie d'une page dans le lecteur (un cadre tracé, la page assombrie autour : **copier** l'image ou le texte, **enregistrer** en PNG ou JPG de 150 à 600 ppp, ou en **PDF** qui ne garde que le cadre, texte compris, le reste vraiment retiré) ; les **photos** du PDF dans leur qualité d'origine (**clic droit** sur une image : enregistrer, copier ; outil **Extraire les images**, plusieurs PDF, chaque image une fois, JPEG tel quel, sinon PNG avec sa transparence, petites images laissées) ; **Recadrer les pages** (un cadre tracé ou ajusté au contenu, pour toutes les pages choisies, ou chaque page à son contenu ; hors du cadre, retiré ; signets et liens gardés) ; presse-papiers du système par arboard | ✅ |
| **PDF-24** | **Protéger, archiver, mettre en forme**, gratuit : **Rechercher et masquer** dans Masquer des passages (un mot, une liste de noms séparés par « ; », les téléphones, les e-mails, les IBAN et RIB, les numéros de sécurité sociale, dans tout le document, la recherche gardée d'un PDF à l'autre ; passages encadrés, un clic en laisse un visible ; caractères retirés du fichier) ; **Informations cachées** (auteur, logiciel, dates, métadonnées XMP, pièces jointes, scripts et actions automatiques, calques masqués, anciennes versions, données des logiciels ; au choix commentaires, liens et signets ; « … - nettoyé.pdf ») ; **Organiser** : pages blanches, pages remplacées par celles d'un autre PDF ; **Numéros et filigrane** (nouveau nom de Numéros et tampon) : en-tête et pied de page (texte, numéro, date, nom du fichier), **numérotation Bates** continuée d'un PDF à l'autre, **filigrane libre** (texte ou image, transparence, inclinaison, sous ou sur le texte) ; **Archiver en PDF/A** (PDF/A-2b, ou PDF/A-3b avec les pièces jointes ; polices incorporées, profil de couleur, métadonnées XMP ; une page dont la police manque enregistrée en image, son texte gardé ; conformité vérifiée avec veraPDF dans les essais) ; **Corriger** dans la **police du document** quand elle a toutes les lettres (même objet de police, même espacement des lettres ; dit pendant la frappe ; mot validé dessiné tel qu'il sera enregistré) ; dans le lecteur, **pièces jointes** (un PDF joint ouvert dans un onglet ; enregistrer une pièce jointe ou toutes ; trombone cliquable sur sa page ; jamais lancées) et **calques** (montrés ou masqués à l'affichage, dans la recherche et à l'impression, le fichier inchangé ; groupes exclusifs, calques verrouillés) | ✅ |
| **PDF-25** | **Le bureau complet** (1.0.0), gratuit : **Comparer deux PDF**, dans un nouveau groupe, **Relire** (différences mot à mot : modifié, ajouté, supprimé, déplacé ; les deux versions côte à côte, page par page, surlignées ; la nouvelle version annotée, « … - différences.pdf » ; en-têtes et pieds de page répétés laissés de côté ; texte des scans reconnu en mémoire) ; **Rechercher dans des PDF** (tout un dossier et ses sous-dossiers, sans tenir compte des majuscules, des accents ni des espaces en trop ; chaque passage avec sa page et le texte autour ; un clic ouvre le PDF dans le lecteur, sur ce passage ; texte gardé en mémoire pour les recherches suivantes) ; **traitement par lot** (Compresser, Mot de passe, Numéros et filigrane, Archiver en PDF/A sur plusieurs PDF ou tout un dossier ; rien d'écrasé ; un PDF en échec n'arrête pas les autres ; compte rendu PDF par PDF ; numéros Bates qui se suivent d'un PDF au suivant) ; **PDF en Excel**, sans Excel (colonnes des tableaux reconstituées ; montants, pourcentages et dates en vrais nombres, affichés comme dans le PDF, devise comprise ; codes, téléphones et IBAN gardés en texte ; une feuille par page ou une seule ; scans reconnus) ; **Créer un formulaire** (places à remplir détectées : lignes, pointillés, cases de tableau, cadres, cases à cocher, ligne de signature, nommées d'après le texte voisin ; champs tracés à la main : texte, case à cocher, boutons radio, liste déroulante, signature ; déplacés, agrandis, réglés ; « … - formulaire.pdf ») ; **Signer avec un certificat** (PAdES, certificat `.p12` ou `.pfx` lu sans OpenSSL, mot de passe jamais gardé ; signature visible placée à la souris, avec la signature manuscrite gardée, ou dans un champ de signature, ou invisible ; plusieurs PDF d'un coup ; horodatage RFC 3161 facultatif par DigiCert ; signatures vérifiées par le lecteur et par OpenSSL) | ✅ |
| **PDF-26** | **Des signatures qui durent** (1.1.0), gratuit : **certificats de l'ordinateur** pour signer (trousseau de macOS, magasin de Windows, cartes à puce et clés USB de signature ; la clé ne quitte pas le système ; seuls les certificats de signature de documents, comme Acrobat) ; **certifier un PDF** (DocMDP : rien, remplir et signer, ou aussi commenter ; le lecteur dit ce que l'auteur permet, et prévient si l'on enregistre des commentaires qu'il ne permet pas) ; **validation à long terme** (PAdES B-LT puis B-LTA : chaînes du signataire et de l'autorité d'horodatage, réponses OCSP ou listes de révocation demandées et vérifiées, `/DSS` et `/VRI`, puis un horodatage du document qui les protège ; à la signature, ou ajoutée depuis le lecteur à un PDF déjà signé ; jugée sans Internet par le lecteur) ; **Horodater un PDF** (horodatage du document RFC 3161, sans certificat à soi, un PDF ou tout un lot, validé à long terme ; jeton vérifié par OpenSSL) | ✅ |
| **PDF-27** | **Le lecteur au complet** (1.2.0), gratuit : **Lire à voix haute** (les voix de l'ordinateur seulement, françaises d'abord, nommées sans répéter leur langue ; la page ou jusqu'à la fin ; mots coupés en fin de ligne recollés, abréviations, titres à part ; mot prononcé surligné, page qui suit la voix ; pause, reprise, arrêt, Échap ; trois vitesses ; page numérisée lue une fois son texte reconnu ; trouvé par la recherche de l'accueil) ; **réponses et statuts des commentaires** (fils de discussion dans la liste des commentaires ; répondre, signé du nom gardé sur l'ordinateur ; statut Accepté, Refusé, Terminé, Annulé ; écrits selon ISO 32000, `/IRT` et `/State` + `/StateModel`, et relus, chaînes de statuts comprises ; un PDF signé répondu garde sa signature) | ✅ |
| **PDF-28** | **Les images du PDF** (1.3.0), gratuit : **Images du PDF**, nouvel outil de l'éditeur (chaque image que la page dessine encadrée, image intégrée au contenu comprise ; déplacer, redimensionner par un coin sans déformer ; **remplacer** par un fichier, centré, transparence gardée, JPEG repris tel quel ; supprimer, rétablir ; **recadrer**, l'image entière montrée autour de la partie gardée, huit poignées, bords coupés cachés et non effacés ; **pivoter** d'un quart de tour, **retourner** de gauche à droite ou de haut en bas ; chaque geste s'annule, « Image d'origine » ; rejoué depuis le PDF d'origine, le dessin de l'image entouré d'un `q … cm … Q`, une découpe pour le recadrage ; une image d'un formulaire XObject, comme un en-tête répété, ne se modifie pas) | ✅ |
| **PDF-29** | **PowerPoint, vidéos et pages web** (1.4.0), gratuit : **PDF en PowerPoint**, sans PowerPoint (une diapositive par page, au format de la première, une page d'un autre format centrée ; texte dans des zones modifiables, à sa place, avec sa police, sa taille, sa couleur et son alignement, les lignes d'un paragraphe dans une zone qui passe à la ligne aux mêmes mots, colonnes, puces et texte tourné gardés ; images posées à leur place, rognées, tournées et retournées comme sur la page, JPEG sans leurs métadonnées Exif ; tracés rendus en fond de diapositive, toute la page sans son texte quand une forme est dessinée sur une image ; vérifié dans PowerPoint pour Mac : aucune coupure de ligne différente, lignes à 0,7 point près en moyenne) ; **vidéos et sons d'un PDF**, joués dans le lecteur, à leur place, après un clic (écran `/Screen` joué par une action `/Rendition`, la sienne ou celle d'un lien ou d'un bouton, contenu riche `/RichMedia`, film `/Movie`, son `/Sound` rejoué en WAV ; MP4, MOV, WebM, MP3, M4A, WAV ; un autre format enregistré, une vidéo sur Internet ouverte dans le navigateur après accord, rien chargé d'Internet par le lecteur) ; **Page web en PDF** (adresse http ou https, A4 ou Lettre US, portrait ou paysage ; site interrogé d'abord : injoignable signalé, PDF téléchargé tel quel ; page ouverte dans une fenêtre cachée, sans aucune permission, vidéos muettes, puis imprimée avec sa mise en page d'impression par WebView2 sous Windows et WebKit sous macOS) | ✅ |
| **PDF-30** | **Signets, liens et optimiseur** (1.5.0), gratuit : **modifier les signets** dans le lecteur, en mode Annoter (ajouter vers l'endroit affiché, renommer, monter, descendre, mettre en retrait, supprimer, chaque geste annulable ; **d'après les titres** du document, trouvés par leur taille, leur graisse et leur isolement, en-têtes et pieds de page répétés, numéros de page, puces et lignes de tableau écartés, niveaux d'après les styles ; sommaire réécrit, `/Count` selon le repli, cibles d'origine gardées, nouvelles cibles `/XYZ`, page tournée comprise) ; **ajouter ou modifier un lien** dans l'éditeur (outil Lien : zone tracée ou mot cliqué, vers une page `/Dest`, un site ou un e-mail `/URI`, adresse reprise du texte cliqué, écrite en ASCII ; annotation `/Link` sans bordure ; liens du PDF redirigés en gardant leur apparence, ou supprimés ; suivis dès l'éditeur fermé) ; **ce qui pèse** dans Compresser (place de chaque objet lue dans le fichier, de son début à son `endobj`, flux d'objets partagés à proportion de leur contenu ; images, polices, pages, commentaires et formulaire, pièces jointes, vidéos et sons, signatures, métadonnées, signets, balises, vignettes, profils de couleur, données privées, structure du fichier ; images et polices les plus lourdes, exemplaires d'une police réunis ; PDF signé prévenu) et **réglages avancés** (résolution 50 à 600 ppp et qualité JPEG, ou images gardées telles quelles ; retirer aussi les métadonnées XMP, les pièces jointes, les balises d'accessibilité ; avant et après) | ✅ |
| **PDF-31** | **Chaînes d'outils et accessibilité** (1.6.0), gratuit : **enchaîner des outils** (groupe Automatiser : reconnaître le texte, numéros et filigrane, informations cachées, compresser, PDF/A, horodater ou mot de passe, dans un ordre fixe où aucun ne défait le travail d'un autre ; chaque PDF écrit une fois, à la fin, rien d'écrasé ; un PDF signé n'est pas réécrit, sauf pour l'horodater ; le mot de passe exclut le PDF/A et l'horodatage ; numéros Bates suivis d'un PDF au suivant ; quatre chaînes prêtes, chaînes enregistrées sans mot de passe ; compte rendu outil par outil) ; **vérifier l'accessibilité** (outil Accessibilité, groupe Relire : 30 règles d'après PDF/UA-1 et le protocole Matterhorn : document, contenu des pages parcouru opération par opération, commentaires et liens, polices, formulaires, textes de remplacement, tableaux, listes, titres ; ordre de lecture et contraste à vérifier soi-même) ; **rendre accessible** (balisage d'après le contenu : paragraphes, titres sans niveau sauté, listes, tableaux et leurs en-têtes, figures décrites ou décoratives, en-têtes, pieds de page et numéros de page en artefacts, liens, champs et commentaires à leur place, contenu balisé dans l'ordre de lecture ; un PDF déjà balisé complété ; langue, titre affiché, métadonnées XMP, ordre de tabulation, vidéos décrites, polices standard incorporées ; déclaration PDF/UA-1 quand la vérification ne trouve plus rien, schéma décrit pour un PDF/A) | ✅ |
| **PDF-32** | **Accessibilité, colonnes et listes** (1.7.0), gratuit : **une page en colonnes lue colonne par colonne** quand on la rend accessible (zones dans l'ordre de lecture : bandes sur toute la largeur et colonnes de texte, de part et d'autre d'une gouttière trouvée au creux du texte ; un tableau ou un formulaire n'est pas coupé ; trois colonnes, colonnes sous une bande ; une image dans la zone de son centre ; le compte rendu compte les pages en colonnes) ; **les listes** à puces dessinées (petits tracés juste avant la ligne), à puces de Word (Symbol, Wingdings) ou à puce seule avant une tabulation, chaque élément avec toutes ses lignes ; **les intertitres des colonnes** trouvés, pour le balisage et les signets d'après les titres | ✅ |

## Développer (Mac ou Windows)

Prérequis :

- [Node.js LTS](https://nodejs.org) ;
- [Rust stable](https://rustup.rs) ;
- **sur Mac** : les outils en ligne de commande Xcode (`xcode-select --install`), ou le script `scripts/compiler-mac.command`, qui installe tout ce qu'il faut (voir plus bas) ;
- **sur Windows** : les *Build Tools* C++ de Visual Studio (voir plus bas).

```bash
npm install            # dépendances de l'interface
npm run tauri dev      # lance l'application en mode développement (rechargement automatique)
npm run verifier       # TypeScript, tests de l'interface, mise en forme et lints Rust, tests du cœur
```

Sur un Mac, `scripts/verifier.command` fait les vérifications complètes, pour macOS **et pour Windows** (lints Clippy et compilation des tests du cœur Windows, depuis le Mac) : c'est ce que faisait le workflow « Vérifications » de GitHub Actions, désactivé depuis le 19/11/2026 (voir [Publier une version](#publier-une-version-sur-un-mac)). Il installe ce qui manque, comme `compiler-mac.command` ; `--sans-windows` saute la partie Windows. Les tests du cœur Windows eux-mêmes se lancent sur un PC (`cargo test`).

La première compilation Rust est longue (plusieurs minutes) ; les suivantes sont rapides. En développement, l'interface est servie sur le port 1440 : Automat-Process (port 1420) peut tourner en même temps.

Sur Mac, ce qui passe par le système ne s'essaie qu'avec l'application compilée et rangée dans **Applications** : services du clic droit dans le Finder, « Ouvrir avec », dépôt sur l'icône du Dock, et autorisation de piloter Office et Mail au nom d'Automat-PDF (en développement, macOS la demande au nom du Terminal). `cargo test -- --ignored` convertit pour de vrai les fichiers d'essai avec Office (ou LibreOffice), sous Windows comme sur Mac.

## Obtenir l'installateur Windows

### Option 1 : compiler sur un PC Windows (un double-clic)

1. **Récupérer le projet** de l'une de ces deux façons :
   - sur la page GitHub du dépôt, cliquer sur **Code**, puis sur **Download ZIP**, et décompresser l'archive ;
   - ou, avec Git (`winget install --id Git.Git`), lancer `git clone https://github.com/242Neguev/Automat-PDF.git`.
2. **Double-cliquer** sur `scripts\compiler-windows.cmd`. Lors de la première utilisation, le script installe ce qui manque :
   - Node.js LTS ;
   - les outils C++ de Visual Studio (plusieurs Go) ;
   - Rust.

   Windows peut demander d'autoriser ces installations. Compter de 30 à 60 minutes la première fois, quelques minutes ensuite.
3. À la fin, le dossier contenant l'installateur `.exe` s'ouvre tout seul : `src-tauri\target\release\bundle\nsis\`, ou `%LOCALAPPDATA%\Automat-PDF-compilation\target\release\bundle\nsis\` si le projet est dans OneDrive (la compilation se fait alors hors de OneDrive, qui enverrait sinon plusieurs Go de fichiers intermédiaires dans le nuage).

Pour produire aussi un `.msi`, lancer `scripts\compiler-windows.cmd -Msi` dans un terminal. Seul l'installateur `.exe` pose le sous-menu « Automat-PDF » du clic droit.

Pour essayer l'application sous Windows, suivre la [fiche de test](docs/test-windows/README.md).

> L'exécutable n'est pas encore signé : Windows affiche l'avertissement « Windows a protégé votre ordinateur ». Il faut cliquer sur **Informations complémentaires**, puis sur **Exécuter quand même**. La signature est prévue par SignPath Foundation, qui signe gratuitement les logiciels libres : voir la [politique de signature du code](#politique-de-signature-du-code-code-signing-policy).

### Option 2 : compiler sur un Mac

`scripts/publier.command --essai --sans-mac` compile l'installateur Windows sur un Mac à puce Apple (compilation croisée prévue par Tauri : NSIS seulement, pas de `.msi`), avec une clé de mise à jour jetable, sans rien envoyer : l'installateur est dans `dist-publication/`. Voir [Publier une version](#publier-une-version-sur-un-mac).

## Obtenir l'application Mac

### Option 1 : compiler sur un Mac (un double-clic)

1. **Récupérer le projet** (**Code**, puis **Download ZIP** sur GitHub, ou `git clone https://github.com/242Neguev/Automat-PDF.git`).
2. **Double-cliquer** sur `scripts/compiler-mac.command` : le script s'ouvre dans le Terminal. Si macOS refuse de l'ouvrir parce qu'il vient d'internet, faire un clic droit dessus, puis **Ouvrir**. Lors de la première utilisation, il installe ce qui manque, sans droits d'administrateur :
   - les outils de ligne de commande d'Apple : une fenêtre d'Apple propose de les installer, cliquer sur **Installer** puis **Accepter** ;
   - Rust (dans `~/.cargo`) et Node.js LTS (dans `~/.local/share/automat-pdf-compilation`).

   Compter 20 à 40 minutes la première fois, quelques minutes ensuite.
3. À la fin, le Finder montre l'image disque : `src-tauri/target/universal-apple-darwin/release/bundle/dmg/Automat-PDF_0.10.0_universal.dmg`, une seule pour les Mac Intel et Apple Silicon (ou dans `~/Library/Caches/Automat-PDF-compilation/target/` si le projet est dans iCloud Drive, qui enverrait sinon plusieurs Go de fichiers intermédiaires dans le nuage).

`scripts/compiler-mac.command --natif` compile seulement pour le processeur de ce Mac, deux fois plus vite : pour un essai.

> Si la fenêtre d'Apple ne propose aucune installation (« logiciel non disponible »), c'est que macOS est trop ancien pour les outils publiés : le mettre à jour (**Réglages Système › Général › Mise à jour de logiciels**), puis relancer le script. Le script se sert aussi d'outils d'Apple déballés dans `~/.local/share/automat-pdf-compilation/CommandLineTools`, s'il y en a.

Pour essayer l'application sur Mac, suivre la [fiche de test sous Mac](docs/test-mac/README.md).

## Publier une version (sur un Mac)

Depuis le 19/11/2026, les versions se compilent et se publient **sur un Mac à puce Apple**, sans service payant : les workflows de GitHub Actions (`.github/workflows`) sont désactivés, et GitHub ne sert plus qu'à héberger le code et les publications. `scripts/publier.command` fait ce que faisait le workflow « Installateurs » :

1. il vérifie que le dossier n'a pas de modification, que le commit est le dernier de `main` sur GitHub, que le numéro de version est le même partout et que les notes de version sont écrites (`notes-de-version/X.Y.Z.md`) ;
2. il vérifie que la clé de mise à jour est bien celle des Automat-PDF installés (voir plus bas) ;
3. il compile l'installateur Windows (depuis le Mac) et l'application Mac universelle, signée par le certificat d'Eau sèche (voir [plus bas](#politique-de-signature-du-code-code-signing-policy)), avec leurs fichiers de mise à jour signés, et vérifie chaque signature comme le feront les applications installées ;
4. il écrit `latest.json` (Windows, Mac Intel et Apple Silicon) ;
5. il crée la **publication GitHub en brouillon** : installateur `.exe` et sa signature, image disque `.dmg`, mise à jour Mac (`.app.tar.gz`) et sa signature, `latest.json` ; notes de version complétées des empreintes SHA-256.

Il reste à relire le brouillon, à **essayer les installateurs** (fiches de test [Windows](docs/test-windows/README.md) et [Mac](docs/test-mac/README.md)), puis à publier : `gh release edit vX.Y.Z --draft=false` (ou **Publish release** sur GitHub). C'est la publication qui crée l'étiquette `vX.Y.Z` ; dès lors, les Automat-PDF installés proposent la mise à jour, sous Windows comme sur Mac.

Avant la première publication, sur le Mac :

- copier la **clé privée** des mises à jour dans `~/.tauri/automat-pdf.key` (hors de tout dépôt ; `--cle FICHIER` pour un autre emplacement) ; son mot de passe est demandé une fois, puis gardé dans le trousseau de macOS (« automat-pdf-cle-mises-a-jour ») ;
- écrire l'adresse qui reçoit les statistiques anonymes dans `~/.config/automat-pdf/statistiques` (une ligne `https://…`) : sans elle, l'application ne pose pas la question et n'envoie rien ;
- installer le **certificat de signature Mac** : double-cliquer une fois sur `scripts/certificat-mac.command`, qui le crée (ou le reprend de sa sauvegarde avec `--restaurer`), l'installe dans le trousseau et le fait approuver par macOS pour signer du code (macOS demande deux fois le mot de passe de la session). Sa sauvegarde, `~/.tauri/automat-pdf-certificat-mac.p12`, se garde en lieu sûr avec son mot de passe, comme la clé des mises à jour. Sans lui, le script refuse de publier.

La première fois, le script installe aussi ce qu'il faut pour compiler Windows sur le Mac, dans `~/.local/share/automat-pdf-compilation` (environ 2 Go à télécharger, vérifiés) : LLVM (`clang-cl`, `lld-link`, `llvm-rc`), NSIS (`makensis`, compilé depuis ses sources) et `cargo-xwin`, qui télécharge les bibliothèques et en-têtes Windows de Microsoft, sous la licence de Microsoft. Chez Tauri, cette compilation croisée est encore dite expérimentale : c'est pourquoi l'installateur Windows s'essaie sur un PC avant chaque publication.

`scripts/publier.command --essai` fait tout avec une clé jetable, sans rien envoyer (fichiers dans `dist-publication/`) : pour essayer la chaîne, ou un installateur. Autres options : `--sans-windows`, `--sans-mac`, `--remplacer` (refaire un brouillon).

## Signature des mises à jour

Chaque mise à jour est signée par une clé propre au projet : avant d'installer une nouvelle version, Automat-PDF vérifie sa signature avec la clé publique écrite dans `src-tauri/tauri.conf.json`. La clé privée et son mot de passe sont gardés par le mainteneur : sur le Mac qui publie (voir plus haut) et, en lieu sûr, ailleurs ; perdue, elle obligerait chaque utilisateur à réinstaller Automat-PDF à la main. Seul `scripts/publier.command` produit les fichiers de mise à jour (`src-tauri/tauri.publication.conf.json`) : une compilation pour essai, sur un PC ou un Mac, n'a pas besoin de la clé. Chaque signature porte le numéro de la version : une ancienne version ne peut pas être resservie comme une nouvelle (`requireSignedVersion`).

Quand SignPath signera l'installateur, cette signature le modifiera : il faudra refaire ensuite sa signature de mise à jour (`tauri signer sign --app-version X.Y.Z`) et la reporter dans `latest.json`, sinon les Automat-PDF installés refuseront la mise à jour.

Sur Mac, la mise à jour est l'application elle-même, compressée (`Automat-PDF.app.tar.gz`) : une fois sa signature vérifiée, elle remplace l'application installée (macOS demande le mot de passe de l'ordinateur si le dossier Applications l'exige), puis Automat-PDF se relance. `latest.json` la désigne pour les deux processeurs (`darwin-aarch64` et `darwin-x86_64`).

## Organisation du code

```
src/                     Interface React + TypeScript (Mantine)
  Accueil.tsx            Accueil : « Que voulez-vous faire ? », recherche d'une tâche, « Reprendre », cartes des groupes
  outils.tsx             Les outils, rangés par groupes (avec leur couleur) : menu, accueil, fichiers reçus
  theme.ts               Couleurs (Eau sèche, teintes des groupes), verre et halos, en clair et en sombre
  textes.ts              Tous les textes de l'interface (traduction future), adaptés au système (Windows ou Mac)
  systeme.ts             Le système de l'ordinateur (Mac ou Windows), d'après la vue web
  coeur.ts               Accès typé aux commandes du cœur
  MiseAJour.tsx          Mises à jour : recherche au démarrage puis chaque jour, bandeau, téléchargement et installation
  Confidentialite.tsx    Question du premier lancement (statistiques anonymes), réglages dans « À propos »
  donnees/               Listes Excel/CSV, correspondances, contrôle des données, noms de fichiers,
                         repérage des personnes dans le texte des pages, enchaînements enregistrés,
                         réglages de la messagerie (messageries courantes reconnues d'après l'adresse),
                         ce qui manque pour convertir (Office, LibreOffice), recherche d'une tâche
                         avec les mots de tous les jours, chemins (fichier proposé à côté de l'original),
                         destination des fichiers reçus (outil, lecteur ou question), documents récents,
                         recherche dans le texte d'un PDF, annotations de l'éditeur (historique pour
                         annuler, surlignage d'après les mots, mots à corriger, montants, retouches des
                         commentaires d'un PDF reçu), signets, impression (pages, aperçu de la feuille),
                         affichage (deux pages, rotation), lecteur par défaut, avancement d'un travail
                         sur une liste de fichiers (page par page pour la reconnaissance du texte),
                         numérisation (nom du PDF, réglages gardés)
  pages/commun/reception.ts  Fichiers reçus de l'Explorateur ou du Finder (clic droit, glisser-déposer), confiés aux outils
  pages/lecteur/         Lecteur de PDF : pages, vignettes, zoom, recherche, couche de texte, outils à côté,
                         onglets, deux pages, rotation ; mot de passe (MotDePasseLecture.tsx), signets
                         (Signets.tsx), impression (Impression.tsx), plein écran (PleinEcran.tsx), lecteur
                         par défaut (LecteurParDefaut.tsx) ; éditeur (Annotations.tsx) : barre d'annotation
                         et couche posée sur chaque page ; liste des commentaires (Commentaires.tsx) ;
                         formulaires (Formulaire.tsx), signature dessinée (FenetreSignature.tsx),
                         signatures numériques vérifiées (Signatures.tsx), PDF numérisé (Numerise.tsx)
  pages/                 Un dossier par outil (organiser/, mise-en-page/, fusion/, intercaler/, images/,
                         separation/, annoter/, securite/, optimiser/, convertir/), et commun/, partagé :
                         zone de dépôt, étapes numérotées, bouton d'action qui dit ce qu'il manque,
                         barre qui le garde à l'écran (collée en bas de la fenêtre), encadré du
                         résultat (Ouvrir, Afficher dans le dossier), modèles à balises, étape Liste
                         et vignettes
src-tauri/               Cœur Rust (Tauri)
  src/operations.rs      Ce que fait chaque commande, sans dépendre de Tauri (testé de bout en bout)
  src/commandes.rs       Commandes appelées par l'interface, exécutées hors du fil principal
  src/pdf.rs             Fusion, séparation, assemblage de pages choisies (ordre, rotation) ; pages recopiées
                         telles quelles, liens internes vers des pages écartées retirés ; PDF signé
                         enregistré par une révision ajoutée à la suite (ses signatures restent valables)
  src/rendu.rs           Pages rendues en images (vignettes, aperçus, export PNG/JPG) par hayro, en Rust
  src/capture.rs         Capturer une zone d'une page : son image, à copier ou à enregistrer (PNG, JPG), ou un
                         PDF qui ne garde qu'elle (le reste de la page vraiment retiré)
  src/images_pdf.rs      Images d'un PDF dans leur définition d'origine : une (clic droit dans le lecteur) ou
                         toutes (« Extraire les images ») ; JPEG repris tels quels, les autres en PNG
  src/texte.rs           Texte des pages lu par hayro : lignes, mots et colonnes reconstitués d'après les positions ;
                         mots placés d'une page, pour la couche de texte du lecteur
  src/mesures.rs         Mesures du rendu (test lancé à la main, en version optimisée) : ouverture et dessin d'un gros PDF
  src/envoi.rs           Messages à envoyer, suivi du compte rendu et bilan, communs à la messagerie, à Outlook et à Mail
  src/messagerie.rs      Envoi par la messagerie (SMTP, chiffré par le système), mot de passe dans le coffre du système
  src/outlook.rs         Envoi par Outlook (Windows), par le script scripts/outlook.ps1
  src/mail.rs            Envoi par Mail (Mac), par le script scripts/macos/mail.applescript
  src/office.rs          Office en PDF et PDF en Word, par le script scripts/office.ps1 (Windows) ou les
                         scripts AppleScript (Mac) ; LibreOffice, ou pour PDF en Word Automat-PDF lui-même, en repli
  src/office_mac.rs      Office pour Mac : documents copiés dans le conteneur de Word, Excel ou PowerPoint
                         (où leur bac à sable les laisse écrire sans rien demander), fichiers créés rangés à leur place
  src/pdf_en_word.rs     PDF en Word sans Word : lignes, paragraphes, colonnes et images remis en page
  src/pdf_en_texte.rs    PDF en texte : le texte des pages dans des fichiers .txt (lignes de la page, colonnes
                         séparées par des tabulations) ; celui des pages numérisées reconnu en mémoire
  src/pdf_en_excel.rs    PDF en Excel : une ligne de la feuille par ligne de texte, colonnes des tableaux mises
                         en commun, montants, pourcentages et dates en vrais nombres (affichés comme dans le
                         PDF)
  src/xlsx.rs            Classeur Excel (XLSX) écrit directement : feuilles, textes, nombres et dates avec leur
                         format, gras, largeur des colonnes
  src/pdf_en_powerpoint.rs PDF en PowerPoint : une diapositive par page ; texte en zones modifiables (paragraphes
                         coupés aux mêmes mots que sur la page), images posées, rognées et tournées, tracés en fond
  src/pptx.rs            Présentation PowerPoint (PPTX) écrite directement : diapositives, fond, images rognées et
                         tournées, zones de texte à hauteur de ligne exacte
  src/page_web.rs        Page web en PDF : adresse vérifiée, site interrogé, page ouverte dans une fenêtre cachée
                         sans permission, imprimée par WebView2 (Windows) ou WebKit (macOS)
  src/contenu.rs         Contenu des pages lu par hayro : caractères (police, taille, couleur), images
  src/docx.rs            Document Word (DOCX) écrit directement : sections, paragraphes, taquets, images
  src/libreoffice.rs     LibreOffice trouvé (registre, dossiers des programmes), ou installé par winget
  src/pilotage.rs        Ce que rend un script qui pilote une application (Office, Outlook, Mail)
  src/powershell.rs      Lancement des scripts PowerShell (Windows) : données par fichier, compte rendu JSON, chien de garde
  src/applescript.rs     Lancement des scripts AppleScript (Mac, par osascript), de la même façon
  src/services.rs        Mac : clic droit dans le Finder (services « Automat-PDF : … » déclarés dans Info.plist)
  src/images.rs          Images en PDF (JPEG repris tels quels, orientation EXIF, transparence, taille
                         réelle d'une page numérisée)
  src/imposition.rs      Pages par feuille : formulaires PDF placés à l'échelle, annotations incrustées
  src/marques.rs         Surimpressions : numéros, tampon, filigrane, image (signature, cachet)
  src/caviardage.rs      Caviardage : caractères, pixels, dessins et annotations sous les zones supprimés ;
                         le même nettoyage, en blanc (correcteur) ou limité aux caractères (correction)
  src/annotations.rs     Éditeur : surlignages, soulignements, ratures, notes, formes, dessins et tampons
                         (annotations PDF), texte, images et signatures dessinées sur la page (dans des
                         annotations sur un PDF signé numériquement), mots corrigés (retirés puis
                         réécrits), correcteur blanc
  src/commentaires.rs    Commentaires d'un PDF reçu : listés (auteur, date, texte, place), supprimés ou
                         changés (avec leur bulle et leurs réponses)
  src/comparaison.rs     Comparer deux PDF : texte ajouté, supprimé, modifié ou déplacé, mot à mot, avec sa
                         place sur les pages des deux versions ; pages mises en regard
  src/recherche_dossier.rs Rechercher dans les PDF d'un dossier (sous-dossiers compris) : passages, page et
                         texte autour, trouvés comme dans le lecteur ; texte des pages gardé en mémoire
  src/formulaires.rs     Formulaires PDF : champs lus (place sur la page), remplis (valeur et apparence),
                         aplatis ; champs de signature
  src/preparation.rs     Créer un formulaire : places à remplir détectées (lignes, pointillés, cases d'un
                         tableau, cadres, cases à cocher), nommées d'après le texte voisin
  src/signatures.rs      Signatures numériques d'un PDF reçu : plages signées, version signée, ce qui a
                         changé depuis (révisions comparées objet par objet)
  src/cms.rs             Signatures CMS : ASN.1 (DER et BER), certificats X.509, empreintes et signatures
                         RSA, RSA-PSS et ECDSA vérifiées (RustCrypto), horodatages
  src/signer.rs          Signer avec un certificat (PAdES) : signature CMS à la façon CAdES, champ et apparence,
                         révision ajoutée à la suite, horodatage RFC 3161
  src/pkcs12.rs          Certificat et clé d'un fichier .p12 ou .pfx (PKCS #12), lus sans OpenSSL : mot de passe
                         contrôlé, PBES2 (AES, 3DES) et anciens chiffrements
  src/certificats_systeme.rs  Certificats de l'ordinateur qui signent des documents (trousseau de macOS,
                         magasin de Windows, cartes) : leur clé signe sans quitter le système
  src/ltv.rs             Validation à long terme (PAdES B-LT) : chaînes, réponses OCSP et listes de
                         révocation demandées et vérifiées, /DSS et /VRI ; jugées ensuite sans Internet
  src/der.rs             Écriture DER (ASN.1) : signature CMS, ses attributs, demande d'horodatage
  src/confiance.rs       Certificat d'une signature jugé par le système (magasin de Windows, trousseau de
                         macOS), sans Internet
  src/ocr.rs             Reconnaissance du texte des scans (OCR) par le moteur du système, hors ligne
                         (Vision sur Mac, Windows.Media.Ocr sous Windows) ; couche de texte invisible
                         posée mot par mot sur l'image des pages
  src/volume.rs          Volume traité à la fois : le point de contrôle des opérations sur un lot de
                         documents (sans plafond pour l'instant)
  src/lot.rs             Traitement par lot : compresser, protéger ou retirer le mot de passe, numéroter et
                         marquer, archiver en PDF/A, signer ; plusieurs PDF, rien d'écrasé, un échec n'arrête
                         pas les autres
  src/chaines.rs         Enchaîner des outils : étapes dans un ordre fixe, chaque PDF écrit une fois à la fin,
                         numéros Bates suivis, PDF signé non réécrit (sauf horodatage)
  src/numerisation.rs    Numériser depuis le scanner : ImageCaptureCore (Mac), Windows.Devices.Scanners
                         (WIA, Windows) ; pages en images dans le cache, puis PDF à leur taille réelle,
                         texte reconnu si demandé. examples/numeriser.rs : numériser depuis le terminal
  src/pieces_jointes.rs  Pièces jointes d'un PDF, pour le lecteur : liste, contenu enregistré, PDF joint ouvert
                         ; jamais lancées
  src/calques.rs         Calques d'un PDF, pour le lecteur : liste, visibilité, affichage choisi appliqué à une
                         copie en mémoire
  src/medias.rs          Vidéos et sons d'un PDF, pour le lecteur : écrans et actions Rendition, contenus riches,
                         films, sons (rejoués en WAV) ; contenu donné au lecteur ou enregistré
  src/informations_cachees.rs Informations cachées : inventaire (métadonnées, pièces jointes, scripts, calques
                         masqués, anciennes versions…) et retrait de ce qui est choisi
  src/navigation.rs      Signets et liens d'un PDF ; adresses de sites et d'e-mails seules ouvertes
  src/signets.rs         Signets modifiés dans le lecteur : sommaire réécrit (niveaux, /Count, cibles d'origine
                         gardées, nouvelles cibles /XYZ)
  src/titres.rs          Titres d'un document, pour en faire des signets : taille, gras, isolement ; en-têtes,
                         pieds de page, puces et lignes de tableau écartés
  src/liens.rs           Liens de l'éditeur : cible d'un lien (page, site, e-mail), liens du PDF redirigés
  src/impression.rs      Impression : PDFKit (Mac) ; imprimantes, réglages du pilote et pages par GDI (Windows)
  src/lecteur_defaut.rs  Lecteur de PDF par défaut : qui ouvre les PDF, fenêtre de choix du système
  src/pixels.rs          Pixels des images (8 bits) : noircis (caviardage) ou blanchis (correcteur), réduits pour la compression
  src/securite.rs        Mot de passe : chiffrement AES-256 et droits, ou protection retirée
  src/compression.rs     Compression : images ramenées à la résolution utile (ou choisie), objets en double
                         fusionnés ; réglages avancés (métadonnées, pièces jointes, balises retirées)
  src/poids.rs           Ce qui pèse dans un PDF : place de chaque objet lue dans le fichier, rattachée à une
                         sorte de contenu ; images et polices les plus lourdes
  src/accessibilite.rs   Vérifier l'accessibilité : 30 règles d'après PDF/UA (balises, contenu des pages,
                         langue, titre, polices, textes de remplacement, tableaux, listes, titres)
  src/balisage.rs        Rendre accessible : balisage d'après le contenu (contenu balisé, ordre de lecture,
                         artefacts), figures décrites, langue, titre, XMP, polices standard, PDF/UA
  src/colonnes.rs        Ordre de lecture d'une page en colonnes : gouttières (creux du texte), bandes sur
                         toute la largeur et colonnes de texte, lues l'une après l'autre
  src/pdfa.rs            Archiver en PDF/A (2b, ou 3b avec les pièces jointes) : métadonnées XMP, profil de
                         couleur, polices incorporées ; une page sans sa police enregistrée en image, son texte
                         gardé
  src/icc.rs             Profils de couleur ICC écrits ici (sRGB, CMJN simple), pour le PDF/A
  src/geometrie.rs       Matrices, cadre visible et repère de la page affichée (rotation comprise)
  src/police.rs          Helvetica standard en codage WinAnsi (accents), largeurs pour aligner
  src/police_origine.rs  Nouveau texte écrit dans une police du PDF (corriger dans la police d'origine) : codes,
                         glyphes et largeurs lus par hayro-font
  src/codages.rs         Codages des polices simples : le nom du glyphe de chaque code (ISO 32000-1, annexe D)
  src/memoire.rs         Derniers PDF ouverts gardés en mémoire pour les vignettes ; PDF déchiffré avec son
                         mot de passe, ou retouché (commentaires), en mémoire seulement
  src/fichiers.rs        Lecture contrôlée des fichiers choisis, écriture des dossiers de résultats
  src/ouverture.rs       Fichier créé ouvert dans l'application habituelle, ou affiché dans son dossier
  src/confidentialite.rs Réglages de confidentialité ; signal d'ouverture des statistiques anonymes, avec l'accord de l'utilisateur
  scripts/               Scripts PowerShell intégrés au programme (Outlook, Office), en ASCII
  scripts/macos/         Scripts AppleScript intégrés au programme (Mail ; Word, Excel et PowerPoint), en ASCII
  windows/clic-droit.nsh Sous-menu du clic droit et inscription parmi les lecteurs de PDF (« Ouvrir avec »),
                         posés et retirés par l'installateur NSIS (pas par le MSI)
  Info.plist             Mac : services du clic droit, raison donnée pour piloter Office et Mail, langue
  tauri.macos.conf.json  Mac : fenêtre transparente sans barre de titre (la reprendre en entier si celle de
                         tauri.conf.json change), « Ouvrir avec » (PDF, images, documents Office), signature, image disque
  macos/                 Mac : autorisations de l'application signée (piloter d'autres applications)
scripts/                 Compilation de l'installateur Windows sur un PC, et de l'application Mac sur un Mac
```

## Licence

Automat-PDF est un logiciel libre, publié sous **licence MIT** ([LICENSE](LICENSE)) : chacun peut l'utiliser, le copier, le modifier et le redistribuer, à condition de conserver la mention de copyright et le texte de la licence. © 2026 Eau sèche.

Les bibliothèques utilisées gardent leur propre licence, toutes libres (MIT, Apache-2.0, BSD, MPL-2.0, Zlib, Unicode…).

La licence porte sur le code et les fichiers du projet. Elle ne donne pas le droit d'utiliser le nom ou le logo d'Eau sèche pour présenter un autre produit, ou une version modifiée, comme venant d'Eau sèche.

## Politique de signature du code (Code signing policy)

Les installateurs seront signés gratuitement par [SignPath Foundation](https://signpath.org), qui signe les logiciels libres, dès que le projet aura été accepté. D'ici là, ils ne sont pas signés.

*Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org).*

- Seules les versions compilées automatiquement depuis ce dépôt, par GitHub Actions, seront signées, chacune après une approbation manuelle. (Les versions actuelles, non signées, sont compilées sur un Mac par `scripts/publier.command` ; quand SignPath acceptera le projet, la compilation de Windows reviendra à GitHub Actions, gratuit pour ce dépôt public, condition de cette signature.)
- **Auteurs et relecteurs** (*committers and reviewers*) : Eau sèche ([@242Neguev](https://github.com/242Neguev)). Toute contribution proposée par une autre personne (pull request) est relue avant d'être acceptée.
- **Approbation des signatures** (*approvers*) : Eau sèche ([@242Neguev](https://github.com/242Neguev)).

*In English: Windows releases of Automat-PDF will be signed for free by [SignPath.io](https://about.signpath.io), with a certificate issued to [SignPath Foundation](https://signpath.org), once the project is accepted. Only releases built automatically from this repository by GitHub Actions, each one approved manually by the maintainer ([@242Neguev](https://github.com/242Neguev)), will be signed.*

**Mac** : l'application est signée par un certificat d'Eau sèche, **auto-signé** (« Eau sèche - Automat-PDF », créé par `scripts/certificat-mac.command`), et non par Apple : macOS affiche donc toujours son avertissement à la première ouverture (voir [Télécharger](#télécharger)). Ce certificat donne à l'application la même identité d'une version à l'autre : après une mise à jour, macOS lui garde ses autorisations (mot de passe de la messagerie dans le trousseau, pilotage de Word, Excel, PowerPoint et Mail), qu'une signature « ad hoc », propre à chaque compilation, ferait redemander. Signée par un certificat *Developer ID* et notarisée par Apple, elle s'ouvrirait sans avertissement : il faut pour cela un compte Apple Developer (99 $ par an), puis donner son identité de signature à `scripts/publier.command` (à ajouter le jour venu ; l'identité de l'application changera alors une dernière fois).

*In English: the Mac application is signed with a self-signed certificate of Eau sèche, not by Apple, so macOS still warns at first launch; the certificate keeps the application's identity stable across updates, so that macOS keeps its permissions (keychain, automation of Word, Excel, PowerPoint and Mail).*

### Confidentialité (Privacy policy)

Automat-PDF ne transmet aucune information à d'autres systèmes en réseau, sauf à la demande expresse de l'utilisateur ou de la personne qui l'installe ou l'utilise, avec une seule exception : la recherche des mises à jour, qui n'envoie rien sur l'utilisateur ni sur ses fichiers et se désactive dans « À propos ».
*This program will not transfer any information to other networked systems unless specifically requested by the user or the person installing or operating it, with one exception: the update check, which sends no data about the user or their files and can be turned off in "About". Anonymous usage statistics are sent only if the user opts in when asked at first launch, and can be turned off at any time in "About". They are received on behalf of Eau sèche by the website of SI-Tech Global Consulting, hosted by LWS; IP addresses are not stored; each signal is kept for 13 months, and an installation's record is deleted 24 months after its last signal. To have yours deleted, write to dev@sitech-global.com. Reading aloud uses only voices installed on the computer, never an online voice, so the text read never leaves it. When the user asks for a timestamp, on a digital signature or on a whole document, only a hash of the signature or of the file is sent to DigiCert's timestamp authority. When the user asks for long-term validation, the OCSP responder of the authority that issued each certificate of the chain receives only that certificate's serial number (and hashes of its issuer's name and key); failing that, the authority's revocation list is downloaded, as are missing authority certificates. Signing with a certificate of the computer (macOS keychain, Windows certificate store, smart card) never takes its private key out of the system. Saving a web page as PDF visits that page, as a browser would, only when the user asks. A video of a PDF that is stored on the Internet is opened in the browser only after the user agrees; videos and sounds stored in the PDF are played from the PDF itself.*

En pratique :

- les PDF, les listes et les documents sont traités sur l'ordinateur, sans compte ni publicité ;
- **recherche des mises à jour** (activée d'emblée, rappelée au premier lancement, désactivable dans « À propos ») : au démarrage puis une fois par jour, Automat-PDF lit sur GitHub le fichier `latest.json` de la dernière version publiée. Comme pour toute page web, GitHub voit l'adresse IP de l'ordinateur ([déclaration de confidentialité de GitHub](https://docs.github.com/fr/site-policy/privacy-policies/github-general-privacy-statement)) ; rien d'autre n'est envoyé. Une nouvelle version n'est téléchargée et installée que si l'utilisateur clique sur **Mettre à jour**, et seulement si elle porte la signature du projet ;
- **statistiques anonymes** (rien n'est envoyé tant que l'utilisateur n'a pas répondu « Oui » à la question posée au premier lancement ; réponse modifiable à tout moment dans « À propos ») : à chaque ouverture, un signal part vers Eau sèche. Il contient un numéro tiré au hasard pour l'installation, la version d'Automat-PDF, celle de Windows ou de macOS, la langue et l'édition ; jamais un fichier, un nom ni une adresse. Eau sèche s'en sert seulement pour savoir combien de personnes utilisent Automat-PDF, et à quelle fréquence ; ces données ne sont ni vendues ni partagées.
  - **Destinataire** : Eau sèche. Les signaux sont reçus et gardés pour son compte par le site web de SI-Tech Global Consulting ([sitech-global.com](https://www.sitech-global.com)), hébergé chez LWS.
  - **Adresse IP** : le site ne la conserve pas. Pour limiter le nombre d'envois par connexion, il n'en garde qu'une empreinte, renouvelée chaque jour, effacée au bout de deux heures et jamais rangée avec un signal. Comme pour toute page web, l'hébergeur LWS voit l'adresse IP dans ses journaux techniques, qui ne servent pas à ces statistiques ([mentions légales et confidentialité de LWS](https://www.lws.fr/a_propos_infos.php)).
  - **Durée de conservation** : chaque signal est gardé 13 mois ; la fiche d'une installation est effacée 24 mois après son dernier signal.
  - **Effacement** : écrire à [dev@sitech-global.com](mailto:dev@sitech-global.com) en donnant le numéro de l'installation, inscrit dans le fichier `%APPDATA%\com.eauseche.automatpdf\confidentialite.json` sous Windows, `~/Library/Application Support/com.eauseche.automatpdf/confidentialite.json` sur Mac (ligne `installation`). Pour qu'aucun signal ne reparte ensuite, désactiver **Envoyer des statistiques anonymes à Eau sèche** dans « À propos » : sinon, la prochaine ouverture crée une nouvelle fiche ;
- un e-mail ne part que lorsque l'utilisateur le demande, par sa propre messagerie (le serveur qu'il a réglé), par Outlook (Windows) ou par Mail (Mac) ; le mot de passe de la messagerie reste dans le coffre du système (Gestionnaire d'identification de Windows, trousseau de macOS) ;
- LibreOffice n'est téléchargé, par winget, que lorsque l'utilisateur clique sur « Installer LibreOffice » et donne l'accord de l'administrateur (Windows ; sur Mac, l'application n'ouvre que sa page de téléchargement) ;
- les conversions par Microsoft Office ou LibreOffice se font sur l'ordinateur, par ces logiciels ; sur Mac, la copie confiée à Office, dans son propre dossier, est effacée aussitôt la conversion faite ;
- la reconnaissance du texte des pages numérisées (OCR) est faite sur l'ordinateur, par le moteur du système (Windows.Media.Ocr sous Windows, Vision sur Mac) : aucune page n'est envoyée ;
- les images et le texte que l'on copie (« Capturer », clic droit sur une photo) passent par le presse-papiers de l'ordinateur, comme un copier-coller, et ne sont envoyés nulle part ;
- masquer des passages, retirer les informations cachées et archiver en PDF/A se font sur l'ordinateur, sans rien envoyer ; une pièce jointe PDF ouverte dans le lecteur est copiée dans le dossier temporaire de l'ordinateur (« Automat-PDF/Pièces jointes »), et une pièce jointe n'est jamais lancée par Automat-PDF ;
- comparer deux PDF, chercher dans les PDF d'un dossier (le texte lu reste en mémoire, pas sur le disque), convertir en Excel et créer un formulaire se font sur l'ordinateur, sans rien envoyer ;
- **lire à voix haute** se fait par une voix de l'ordinateur : seules les voix installées sur l'ordinateur sont proposées (une voix « en ligne », comme Windows en propose parfois, enverrait le texte sur Internet), et le texte lu n'est envoyé nulle part. Répondre à un commentaire et lui donner un statut se font aussi sur l'ordinateur ; le nom qui signe vos réponses y est gardé, et n'apparaît que dans les PDF que vous enregistrez ;
- **modifier les images d'un PDF** (déplacer, remplacer, recadrer, pivoter, supprimer) se fait sur l'ordinateur, sans rien envoyer : l'image qui en remplace une autre est lue sur le disque et copiée dans le PDF enregistré. Une image recadrée garde ses bords coupés dans le fichier, cachés ; pour effacer pour de bon une partie d'une image, « Masquer des passages » ;
- **convertir un PDF en PowerPoint** se fait sur l'ordinateur, sans PowerPoint et sans rien envoyer. **Les vidéos et les sons d'un PDF** se lisent depuis le PDF lui-même : le lecteur ne charge rien d'Internet, et une vidéo qui est sur Internet ne s'ouvre dans le navigateur qu'après accord, comme un lien ;
- **enchaîner des outils**, **vérifier l'accessibilité** d'un PDF et le **rendre accessible** se font sur l'ordinateur, sans rien envoyer (une chaîne qui horodate passe par internet, comme l'horodatage seul) ; les chaînes enregistrées sont gardées sur l'ordinateur, sans leur mot de passe ;
- **modifier les signets et les liens** d'un PDF, et voir **ce qui pèse** dans un PDF avant de le compresser, se font sur l'ordinateur, sans rien envoyer ; depuis le lecteur, un lien vers un site ou un e-mail ne s'ouvre qu'après accord ;
- **Page web en PDF** ouvre la page demandée comme un navigateur : le site, et ceux dont la page charge des éléments (images, polices, mesure d'audience), voient cette visite et l'adresse IP de l'ordinateur. La page est ouverte dans une fenêtre cachée, qui n'a accès ni à Automat-PDF ni aux fichiers de l'ordinateur, puis enregistrée en PDF sur l'ordinateur ; rien d'autre ne part ;
- **signer avec un certificat** se fait sur l'ordinateur : le certificat (`.p12`, `.pfx`) est lu à chaque signature, et son mot de passe n'est enregistré nulle part (seul le chemin du fichier est gardé, pour la fois suivante). **L'horodatage**, seulement s'il est coché : une empreinte SHA-256 de la signature, jamais le document ni son nom, part vers l'autorité d'horodatage de DigiCert (`http://timestamp.digicert.com`), qui renvoie la date signée ; comme pour toute page web, DigiCert voit l'adresse IP de l'ordinateur. Un certificat de l'ordinateur (trousseau de macOS, magasin de Windows, carte à puce, clé USB de signature) signe sans que sa clé quitte le système. **La validation à long terme**, seulement si elle est cochée, ou demandée dans le lecteur (« Ajouter la validation à long terme… ») : pour chaque certificat de la chaîne (du signataire et de l'autorité d'horodatage), une demande OCSP, qui ne contient que le numéro du certificat et l'empreinte du nom et de la clé de son autorité, part vers le répondant de l'autorité qui l'a émis, à l'adresse que donne le certificat ; à défaut, sa liste de révocation est téléchargée, ainsi que les certificats d'autorité qui manquent ; ni le document ni son nom ne partent. **Horodater un PDF** n'envoie, de même, qu'une empreinte SHA-256 du fichier à l'autorité d'horodatage de DigiCert ;
- la numérisation passe par le service du système (WIA sous Windows, ImageCaptureCore sur Mac), entre l'ordinateur et le scanner, branché ou sur le réseau local. Les pages numérisées sont gardées dans le dossier de cache de l'application, et effacées par « Tout effacer » ou au démarrage suivant.
