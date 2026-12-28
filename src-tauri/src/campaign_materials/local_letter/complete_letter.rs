//! Generated passages for the second writer. The caller retains the evidence verbatim.
use super::{FactKind, Language, Style};

pub(super) fn greeting(language: Language) -> &'static str {
    match language {
        Language::Italian => "Buongiorno,",
        Language::SwissFrench => "Madame, Monsieur,",
    }
}

pub(super) fn application(language: Language, style: Style, role: &str) -> String {
    match (language, style) {
        (Language::Italian, Style::Regular) => format!(
            "Vi presento la mia candidatura per la posizione «{role}», accompagnata da un breve quadro del mio percorso."
        ),
        (Language::Italian, Style::ShortSentences) => format!(
            "Mi candido per la posizione «{role}». Presento un breve quadro del mio percorso."
        ),
        (Language::SwissFrench, Style::Regular) => format!(
            "Je vous adresse ma candidature au poste « {role} », en vous présentant un aperçu de mon parcours."
        ),
        (Language::SwissFrench, Style::ShortSentences) => {
            format!("Je postule au poste « {role} ». Je présente un aperçu de mon parcours.")
        }
    }
}

pub(super) fn contribution_introduction(
    language: Language,
    style: Style,
    kind: FactKind,
    previous: Option<FactKind>,
) -> String {
    match language {
        Language::Italian => {
            let context = kind.italian();
            match (style, previous) {
                (Style::Regular, None) => {
                    format!("Della mia {context} riporto anzitutto il seguente contributo:")
                }
                (Style::ShortSentences, None) => {
                    format!("Ecco un contributo. Riguarda la mia {context}:")
                }
                (Style::Regular, Some(previous)) if previous == kind => {
                    "Nello stesso ambito, presento inoltre il seguente contributo:".into()
                }
                (Style::ShortSentences, Some(previous)) if previous == kind => {
                    "Nello stesso ambito, un altro contributo:".into()
                }
                (Style::Regular, Some(_)) => {
                    format!("A questo si aggiunge un contributo relativo alla mia {context}:")
                }
                (Style::ShortSentences, Some(_)) => {
                    format!("Aggiungo un contributo. Riguarda la mia {context}:")
                }
            }
        }
        Language::SwissFrench => {
            let context = kind.swiss_french();
            match (style, previous) {
                (Style::Regular, None) => format!(
                    "Dans le cadre de mon {context}, je présente la contribution suivante :"
                ),
                (Style::ShortSentences, None) => {
                    format!("Voici une contribution. Elle relève de mon {context} :")
                }
                (Style::Regular, Some(previous)) if previous == kind => {
                    "Dans le même domaine, je présente également la contribution suivante :".into()
                }
                (Style::ShortSentences, Some(previous)) if previous == kind => {
                    "Dans le même domaine, une autre contribution :".into()
                }
                (Style::Regular, Some(_)) => {
                    format!("À cela s’ajoute une contribution relative à mon {context} :")
                }
                (Style::ShortSentences, Some(_)) => {
                    format!("Voici une autre contribution. Elle concerne mon {context} :")
                }
            }
        }
    }
}

pub(super) fn literal_introduction(language: Language, style: Style) -> String {
    match (language, style) {
        (Language::Italian, Style::Regular) => {
            "A questi contributi si aggiunge il seguente passaggio tratto dalla documentazione:"
        }
        (Language::Italian, Style::ShortSentences) => {
            "Aggiungo un passaggio. È tratto dalla documentazione:"
        }
        (Language::SwissFrench, Style::Regular) => {
            "À ces contributions s’ajoute le passage suivant, tiré de la documentation :"
        }
        (Language::SwissFrench, Style::ShortSentences) => {
            "J’ajoute un passage. Il est tiré de la documentation :"
        }
    }
    .into()
}

pub(super) fn closing(language: Language) -> &'static str {
    match language {
        Language::Italian => "Cordiali saluti.",
        Language::SwissFrench => "Je vous adresse mes salutations distinguées.",
    }
}
