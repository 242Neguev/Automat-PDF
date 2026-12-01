//! Page web en PDF (1.4.0) : la page est chargée par le moteur d'affichage de l'application
//! (WebView2 sous Windows, WebKit sous macOS) dans une fenêtre cachée, puis enregistrée en PDF
//! avec sa mise en page d'impression : pages au format choisi, texte sélectionnable, fonds
//! imprimés. La fenêtre n'a aucune permission : la page ne peut rien demander à l'application, et
//! ses vidéos restent muettes. Une adresse qui mène à un PDF est simplement téléchargée.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use serde::Deserialize;
use tauri::webview::PageLoadEvent;
use tauri::{AppHandle, Runtime, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

use crate::erreur::Erreur;
use crate::navigation::adresse_sure;

/// Le chargement de la page attendu au plus.
const CHARGEMENT_MAX: Duration = Duration::from_secs(60);
/// L'impression attendue au plus.
const IMPRESSION_MAX: Duration = Duration::from_secs(120);
/// Le temps laissé à la page après son chargement (scripts, polices), puis aux images qu'elle ne
/// chargeait qu'à l'approche de l'écran.
const APRES_CHARGEMENT: Duration = Duration::from_millis(1500);
/// Un PDF téléchargé au plus.
const PDF_MAX: u64 = 500 * 1024 * 1024;
/// Largeur de la fenêtre cachée : celle d'un écran d'ordinateur, pour la mise en page du site.
const LARGEUR_FENETRE: f64 = 1200.0;
/// Marges des pages, en pouces (1 cm).
const MARGE: f64 = 0.3937;

/// Script posé dans chaque page avant elle : ses vidéos et ses sons restent muets.
const MUET: &str = "(() => { const couper = (e) => { const m = e.target; if (m && 'muted' in m) { m.muted = true; m.pause(); } }; document.addEventListener('play', couper, true); })();";
/// Script lancé après le chargement : les images chargées à l'approche de l'écran le sont tout de
/// suite, pour être imprimées.
const IMAGES: &str = "document.querySelectorAll('img[loading=\"lazy\"]').forEach((image) => { image.loading = 'eager'; });";

/// Format du papier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Papier {
    #[default]
    A4,
    Lettre,
}

/// Réglages de Page web en PDF.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OptionsPageWeb {
    pub papier: Papier,
    pub paysage: bool,
}

impl OptionsPageWeb {
    /// Largeur et hauteur de la feuille, en pouces, orientation comprise.
    fn feuille(&self) -> (f64, f64) {
        let (largeur, hauteur) = match self.papier {
            Papier::A4 => (8.2677, 11.6929),
            Papier::Lettre => (8.5, 11.0),
        };
        if self.paysage {
            (hauteur, largeur)
        } else {
            (largeur, hauteur)
        }
    }
}

/// L'adresse d'une page web, rendue sûre : « www.… » devient « http://www.… » ; seules les pages
/// web (http, https) sont acceptées.
pub fn adresse_de_page(adresse: &str) -> Result<String, Erreur> {
    let adresse = adresse.trim();
    // Un protocole (« https: », « mailto: », « javascript: ») : le texte avant le premier deux-points,
    // sans point (« exemple.com:8080 » n'en a pas).
    let protocole = adresse.find(':').is_some_and(|deux_points| {
        let debut = &adresse[..deux_points];
        !debut.is_empty()
            && !debut.contains('.')
            && debut
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '+' || c == '-')
    });
    let complete = if !protocole && adresse.contains('.') && !adresse.contains(' ') {
        format!("https://{adresse}")
    } else {
        adresse.to_string()
    };
    adresse_sure(&complete)
        .filter(|sure| {
            let minuscules = sure.to_ascii_lowercase();
            minuscules.starts_with("http://") || minuscules.starts_with("https://")
        })
        .ok_or_else(|| {
            Erreur::simple(
                "Cette adresse n'est pas celle d'une page web : elle doit commencer par https:// (ou http://), comme dans un navigateur.",
            )
        })
}

/// Ce que dit le site avant que la page ne soit ouverte : un PDF (téléchargé tel quel), ou autre
/// chose (une page, ouverte dans la fenêtre cachée).
enum Reponse {
    Pdf(Vec<u8>),
    Page,
}

/// Demande la page au site : un site injoignable s'annonce tout de suite, plutôt qu'une page
/// d'erreur imprimée ; une adresse qui mène à un PDF le donne directement.
fn demander(adresse: &str) -> Result<Reponse, Erreur> {
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(30))
        .user_agent(concat!("Automat-PDF/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|erreur| Erreur::simple(format!("La page n'a pas pu être demandée : {erreur}")))?;
    let reponse = client.get(adresse).send().map_err(|erreur| {
        let mut injoignable = Erreur::simple(
            "La page n'a pas pu être ouverte : le site ne répond pas, ou l'ordinateur n'est pas relié à Internet.",
        );
        injoignable.details.push(erreur.to_string());
        injoignable
    })?;
    let pdf = reponse
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|sorte| sorte.to_str().ok())
        .is_some_and(|sorte| sorte.to_ascii_lowercase().starts_with("application/pdf"));
    if !pdf {
        return Ok(Reponse::Page);
    }
    if !reponse.status().is_success() {
        return Err(Erreur::simple(format!(
            "Le PDF n'a pas pu être téléchargé : le site a répondu {}.",
            reponse.status()
        )));
    }
    let mut octets = Vec::new();
    std::io::Read::read_to_end(&mut std::io::Read::take(reponse, PDF_MAX), &mut octets).map_err(
        |erreur| Erreur::simple(format!("Le PDF n'a pas pu être téléchargé : {erreur}")),
    )?;
    Ok(Reponse::Pdf(octets))
}

/// Enregistre dans `sortie` la page web `adresse` en PDF ; rend le chemin du fichier écrit.
pub fn enregistrer<R: Runtime>(
    app: &AppHandle<R>,
    adresse: &str,
    sortie: &str,
    options: OptionsPageWeb,
) -> Result<String, Erreur> {
    let adresse = adresse_de_page(adresse)?;
    if let Reponse::Pdf(octets) = demander(&adresse)? {
        crate::fichiers::enregistrer(sortie, &octets)?;
        return Ok(sortie.to_string());
    }
    let url: tauri::Url = adresse
        .parse()
        .map_err(|_| Erreur::simple("Cette adresse n'a pas pu être lue."))?;
    static NUMERO: AtomicU32 = AtomicU32::new(0);
    let etiquette = format!("page-web-{}", NUMERO.fetch_add(1, Ordering::Relaxed));
    let (charge, chargee) = mpsc::channel();
    let fenetre = WebviewWindowBuilder::new(app, &etiquette, WebviewUrl::External(url))
        .title("Page web en PDF")
        .visible(false)
        .focused(false)
        .skip_taskbar(true)
        .inner_size(LARGEUR_FENETRE, 900.0)
        .initialization_script(MUET)
        .on_page_load(move |_, evenement| {
            if evenement.event() == PageLoadEvent::Finished {
                let _ = charge.send(());
            }
        })
        .build()
        .map_err(|erreur| Erreur::simple(format!("La page n'a pas pu être ouverte : {erreur}")))?;
    let resultat = (|| {
        chargee.recv_timeout(CHARGEMENT_MAX).map_err(|_| {
            Erreur::simple(
                "La page met trop de temps à s'ouvrir : réessayez, ou vérifiez l'adresse.",
            )
        })?;
        std::thread::sleep(APRES_CHARGEMENT);
        let _ = fenetre.eval(IMAGES);
        std::thread::sleep(APRES_CHARGEMENT);
        imprimer(&fenetre, sortie, options)
    })();
    let _ = fenetre.destroy();
    resultat?;
    let ecrit = std::fs::metadata(sortie).map(|f| f.len()).unwrap_or(0);
    if ecrit == 0 {
        return Err(Erreur::simple(
            "Le PDF de la page n'a pas pu être écrit : le moteur d'affichage n'a rien imprimé.",
        ));
    }
    Ok(sortie.to_string())
}

/// Imprime la page de la fenêtre dans `sortie`, et attend la fin.
fn imprimer<R: Runtime>(
    fenetre: &WebviewWindow<R>,
    sortie: &str,
    options: OptionsPageWeb,
) -> Result<(), Erreur> {
    let (fin, finie) = mpsc::channel::<Result<(), String>>();
    systeme::lancer(fenetre, sortie, options, fin)?;
    match finie.recv_timeout(IMPRESSION_MAX) {
        Ok(Ok(())) => Ok(()),
        Ok(Err(message)) => Err(Erreur::simple(format!(
            "Le PDF de la page n'a pas pu être écrit : {message}"
        ))),
        Err(_) => Err(Erreur::simple(
            "Le PDF de la page n'a pas pu être écrit : l'impression a pris trop de temps.",
        )),
    }
}

#[cfg(windows)]
mod systeme {
    use super::*;
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_PRINT_ORIENTATION_LANDSCAPE, COREWEBVIEW2_PRINT_ORIENTATION_PORTRAIT,
        ICoreWebView2_7, ICoreWebView2Environment6,
    };
    use webview2_com::PrintToPdfCompletedHandler;
    use windows::core::{HSTRING, Interface};

    /// WebView2 imprime la page dans le fichier PDF (PrintToPdf) ; la fin arrive par `fin`.
    pub fn lancer<R: Runtime>(
        fenetre: &WebviewWindow<R>,
        sortie: &str,
        options: OptionsPageWeb,
        fin: mpsc::Sender<Result<(), String>>,
    ) -> Result<(), Erreur> {
        let sortie = HSTRING::from(sortie);
        let (largeur, hauteur) = options.feuille();
        fenetre
            .with_webview(move |vue| {
                let lancee = (|| -> windows::core::Result<()> {
                    // SAFETY : objets COM de la vue, utilisés sur son fil (celui de la fenêtre).
                    unsafe {
                        let coeur: ICoreWebView2_7 = vue.controller().CoreWebView2()?.cast()?;
                        let environnement: ICoreWebView2Environment6 = vue.environment().cast()?;
                        let reglages = environnement.CreatePrintSettings()?;
                        reglages.SetOrientation(if options.paysage {
                            COREWEBVIEW2_PRINT_ORIENTATION_LANDSCAPE
                        } else {
                            COREWEBVIEW2_PRINT_ORIENTATION_PORTRAIT
                        })?;
                        reglages.SetPageWidth(largeur)?;
                        reglages.SetPageHeight(hauteur)?;
                        reglages.SetMarginTop(MARGE)?;
                        reglages.SetMarginBottom(MARGE)?;
                        reglages.SetMarginLeft(MARGE)?;
                        reglages.SetMarginRight(MARGE)?;
                        reglages.SetShouldPrintBackgrounds(true)?;
                        reglages.SetShouldPrintHeaderAndFooter(false)?;
                        let envoi = fin.clone();
                        let rappel = PrintToPdfCompletedHandler::create(Box::new(
                            move |resultat: windows::core::Result<()>, reussi: bool| {
                                let _ = envoi.send(match resultat {
                                    Ok(()) if reussi => Ok(()),
                                    Ok(()) => Err("WebView2 a refusé l'impression.".into()),
                                    Err(erreur) => Err(erreur.message()),
                                });
                                Ok(())
                            },
                        ));
                        coeur.PrintToPdf(&sortie, &reglages, &rappel)
                    }
                })();
                if let Err(erreur) = lancee {
                    let _ = fin.send(Err(erreur.message()));
                }
            })
            .map_err(|erreur| {
                Erreur::simple(format!("La page n'a pas pu être imprimée : {erreur}"))
            })
    }
}

#[cfg(target_os = "macos")]
mod systeme {
    use std::ffi::c_void;
    use std::sync::Mutex;

    use objc2::rc::Retained;
    use objc2::runtime::{AnyObject, Bool, NSObject};
    use objc2::{AnyThread, DefinedClass, define_class, msg_send, sel};
    use objc2_app_kit::{
        NSPaperOrientation, NSPrintInfo, NSPrintJobSavingURL, NSPrintOperation, NSPrintSaveJob,
        NSPrintingPaginationMode,
    };
    use objc2_foundation::{NSRect, NSSize, NSString, NSURL};

    use super::*;

    define_class!(
        // SAFETY : NSObject n'impose rien à ses sous-classes ; pas de Drop.
        #[unsafe(super(NSObject))]
        #[name = "AutomatPdfFinImpressionPageWeb"]
        #[ivars = Mutex<Option<mpsc::Sender<Result<(), String>>>>]
        struct FinImpression;

        impl FinImpression {
            /// Appelée par AppKit à la fin de l'impression (didRunSelector).
            #[unsafe(method(impression:finie:contexte:))]
            fn impression_finie(&self, _operation: *mut AnyObject, reussie: Bool, _contexte: *mut c_void) {
                if let Some(envoi) = self.ivars().lock().ok().and_then(|mut envoi| envoi.take()) {
                    let _ = envoi.send(if reussie.as_bool() {
                        Ok(())
                    } else {
                        Err("WebKit n'a pas pu imprimer la page.".into())
                    });
                }
            }
        }
    );

    /// Les délégués des impressions : AppKit ne les garde pas. Ceux des impressions finies (leur
    /// envoi pris) sont libérés au début de l'impression suivante, jamais pendant leur appel.
    static DELEGUES: Mutex<Vec<Retained<FinImpression>>> = Mutex::new(Vec::new());

    impl FinImpression {
        fn nouveau(fin: mpsc::Sender<Result<(), String>>) -> Retained<Self> {
            let this = Self::alloc().set_ivars(Mutex::new(Some(fin)));
            // SAFETY : l'init de NSObject.
            unsafe { msg_send![super(this), init] }
        }
    }

    /// WebKit imprime la page dans le fichier PDF, par une opération d'impression « modale » sur la
    /// fenêtre cachée (une opération lancée d'un bloc boucle sans fin avec WebKit) ; la fin
    /// arrive par `fin`.
    pub fn lancer<R: Runtime>(
        fenetre: &WebviewWindow<R>,
        sortie: &str,
        options: OptionsPageWeb,
        fin: mpsc::Sender<Result<(), String>>,
    ) -> Result<(), Erreur> {
        let sortie = sortie.to_string();
        let (largeur, hauteur) = options.feuille();
        fenetre
            .with_webview(move |vue| {
                // SAFETY : la vue WKWebView et sa fenêtre, sur le fil principal (with_webview).
                unsafe {
                    let webkit = &*(vue.inner().cast::<AnyObject>());
                    let fenetre = &*(vue.ns_window().cast::<AnyObject>());
                    // Les fonds de la page (couleurs, images de fond) : imprimés (macOS 13.3).
                    let configuration: *mut AnyObject = msg_send![webkit, configuration];
                    let preferences: *mut AnyObject = msg_send![configuration, preferences];
                    let sait: bool = msg_send![preferences, respondsToSelector: sel!(setShouldPrintBackgrounds:)];
                    if sait {
                        let _: () = msg_send![preferences, setShouldPrintBackgrounds: true];
                    }
                    let info = NSPrintInfo::new();
                    info.setJobDisposition(NSPrintSaveJob);
                    let fichier = NSURL::fileURLWithPath(&NSString::from_str(&sortie));
                    let dictionnaire: *mut AnyObject = msg_send![&*info, dictionary];
                    let _: () = msg_send![dictionnaire, setObject: &*fichier, forKey: NSPrintJobSavingURL];
                    info.setPaperSize(NSSize::new(largeur * 72.0, hauteur * 72.0));
                    info.setOrientation(NSPaperOrientation::Portrait);
                    info.setTopMargin(MARGE * 72.0);
                    info.setBottomMargin(MARGE * 72.0);
                    info.setLeftMargin(MARGE * 72.0);
                    info.setRightMargin(MARGE * 72.0);
                    info.setHorizontalPagination(NSPrintingPaginationMode::Fit);
                    info.setVerticalPagination(NSPrintingPaginationMode::Automatic);
                    info.setHorizontallyCentered(false);
                    info.setVerticallyCentered(false);
                    let operation: Option<Retained<NSPrintOperation>> =
                        msg_send![webkit, printOperationWithPrintInfo: &*info];
                    let Some(operation) = operation else {
                        let _ = fin.send(Err("WebKit ne sait pas imprimer cette page.".into()));
                        return;
                    };
                    operation.setShowsPrintPanel(false);
                    operation.setShowsProgressPanel(false);
                    // La vue imprimée a la taille de la page affichée (sinon, des pages blanches).
                    let cadre: NSRect = msg_send![webkit, bounds];
                    let vue_imprimee: *mut AnyObject = msg_send![&*operation, view];
                    if !vue_imprimee.is_null() {
                        let _: () = msg_send![vue_imprimee, setFrame: cadre];
                    }
                    let delegue = FinImpression::nouveau(fin);
                    if let Ok(mut delegues) = DELEGUES.lock() {
                        delegues.retain(|ancien| {
                            ancien.ivars().lock().map(|envoi| envoi.is_some()).unwrap_or(false)
                        });
                        delegues.push(delegue.clone());
                    }
                    let _: () = msg_send![
                        &*operation,
                        runOperationModalForWindow: fenetre,
                        delegate: &*delegue,
                        didRunSelector: sel!(impression:finie:contexte:),
                        contextInfo: std::ptr::null_mut::<c_void>()
                    ];
                }
            })
            .map_err(|erreur| {
                Erreur::simple(format!("La page n'a pas pu être imprimée : {erreur}"))
            })
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod systeme {
    use super::*;

    pub fn lancer<R: Runtime>(
        _fenetre: &WebviewWindow<R>,
        _sortie: &str,
        _options: OptionsPageWeb,
        _fin: mpsc::Sender<Result<(), String>>,
    ) -> Result<(), Erreur> {
        Err(Erreur::simple(
            "Page web en PDF n'est possible que sous Windows et macOS.",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn n_accepte_que_l_adresse_d_une_page_web() {
        assert_eq!(
            adresse_de_page(" https://www.exemple.com/article?id=3 ").unwrap(),
            "https://www.exemple.com/article?id=3"
        );
        assert_eq!(
            adresse_de_page("http://exemple.com").unwrap(),
            "http://exemple.com"
        );
        // Sans protocole : la page sûre.
        assert_eq!(
            adresse_de_page("www.exemple.com").unwrap(),
            "https://www.exemple.com"
        );
        assert_eq!(
            adresse_de_page("exemple.com/page").unwrap(),
            "https://exemple.com/page"
        );
        // Un port n'est pas un protocole ; « mailto: » en est un (refusé plus bas).
        assert_eq!(
            adresse_de_page("exemple.com:8080/page").unwrap(),
            "https://exemple.com:8080/page"
        );
        for refusee in [
            "",
            "file:///C:/Windows/win.ini",
            "javascript:alert(1)",
            "mailto:a@b.c",
            "ftp://exemple.com",
            "une phrase. avec un point",
        ] {
            assert!(adresse_de_page(refusee).is_err(), "{refusee}");
        }
    }

    #[test]
    fn donne_la_feuille_dans_son_orientation() {
        let a4 = OptionsPageWeb::default();
        assert_eq!(a4.feuille(), (8.2677, 11.6929));
        let lettre_paysage = OptionsPageWeb {
            papier: Papier::Lettre,
            paysage: true,
        };
        assert_eq!(lettre_paysage.feuille(), (11.0, 8.5));
    }
}
