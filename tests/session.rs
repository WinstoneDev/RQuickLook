//! Lot P1 : contrat de sélection, réducteur et politique clavier.
use rquicklook::keys::{decide, KeyAction, KeyContext, Shortcut, Surface};
use rquicklook::preview::{Kind, Payload, Preview, PreviewError};
use rquicklook::selection::{
    FakeSelectionSource, Monitor, Rect, Selection, SelectionError, SelectionSource, WindowId,
};
use rquicklook::session::{Effect, Event, Phase, Session};

fn monitor() -> Monitor {
    Monitor {
        work: Rect::new(0, 0, 1920, 1040),
        dpi: 96,
    }
}

fn selection(path: &str) -> Selection {
    Selection {
        generation: 0,
        path: path.into(),
        editable: false,
        monitor: monitor(),
        window: WindowId(7),
    }
}

fn preview(generation: u64, text: &str) -> Preview {
    Preview {
        generation,
        kind: Kind::Text,
        truncated: false,
        payload: Payload::text(text),
        details: Default::default(),
    }
}

/// Exécute les demandes de sélection avec le faux fournisseur et renvoie les autres effets.
fn drive(session: &mut Session, source: &mut FakeSelectionSource, event: Event) -> Vec<Effect> {
    let mut rest = Vec::new();
    let mut queue = session.apply(event);
    while !queue.is_empty() {
        let effect = queue.remove(0);
        if let Effect::Resolve {
            generation,
            opening,
        } = effect
        {
            let result = source.current(generation, opening);
            queue.extend(session.apply(Event::Resolved { generation, result }));
        } else {
            rest.push(effect);
        }
    }
    rest
}

fn load_generation(effects: &[Effect]) -> u64 {
    effects
        .iter()
        .find_map(|e| match e {
            Effect::Load { request } => Some(request.generation),
            _ => None,
        })
        .expect("un chargement était attendu")
}

fn shown_text(session: &Session) -> String {
    match &session.shown().expect("aperçu visible").outcome {
        Ok(p) => match &p.payload {
            Payload::Text(t) => t.text.to_string(),
            other => panic!("charge inattendue {other:?}"),
        },
        Err(e) => panic!("erreur inattendue {e:?}"),
    }
}

fn open(session: &mut Session, source: &mut FakeSelectionSource, path: &str) {
    source.push(Ok(selection(path)));
    let generation = load_generation(&drive(session, source, Event::Toggle));
    session.apply(Event::Loaded {
        generation,
        result: Ok(preview(generation, path)),
    });
}

#[test]
fn a_late_answer_for_a_never_replaces_b() {
    let (mut s, mut src) = (Session::default(), FakeSelectionSource::default());
    src.push(Ok(selection("A")));
    let a = load_generation(&drive(&mut s, &mut src, Event::Toggle));
    src.push(Ok(selection("B")));
    let b = load_generation(&drive(&mut s, &mut src, Event::SelectionChanged));
    assert!(b > a);

    s.apply(Event::Loaded {
        generation: b,
        result: Ok(preview(b, "B")),
    });
    let late = s.apply(Event::Loaded {
        generation: a,
        result: Ok(preview(a, "A")),
    });
    assert!(late.is_empty(), "la réponse tardive ne produit aucun effet");
    assert_eq!(shown_text(&s), "B");
}

#[test]
fn a_answering_before_b_is_ignored_too() {
    let (mut s, mut src) = (Session::default(), FakeSelectionSource::default());
    src.push(Ok(selection("A")));
    let a = load_generation(&drive(&mut s, &mut src, Event::Toggle));
    src.push(Ok(selection("B")));
    drive(&mut s, &mut src, Event::SelectionChanged);
    s.apply(Event::Loaded {
        generation: a,
        result: Ok(preview(a, "A")),
    });
    assert_eq!(s.phase(), Phase::Loading);
    assert!(s.shown().is_none());
}

#[test]
fn stale_selection_is_ignored() {
    let mut s = Session::default();
    s.apply(Event::Toggle);
    s.apply(Event::SelectionChanged);
    let effects = s.apply(Event::Resolved {
        generation: 1,
        result: Ok(selection("A")),
    });
    assert!(effects.is_empty());
}

#[test]
fn closed_loading_visible_closed() {
    let (mut s, mut src) = (Session::default(), FakeSelectionSource::default());
    assert_eq!(s.phase(), Phase::Closed);
    src.push(Ok(selection("A")));
    let g = load_generation(&drive(&mut s, &mut src, Event::Toggle));
    assert_eq!(s.phase(), Phase::Loading);
    s.apply(Event::Loaded {
        generation: g,
        result: Ok(preview(g, "A")),
    });
    assert_eq!(s.phase(), Phase::Visible);
    let effects = s.apply(Event::Close);
    assert_eq!(s.phase(), Phase::Closed);
    assert!(effects.contains(&Effect::Hide));
    assert!(effects.contains(&Effect::RestoreFocus(WindowId(7))));
}

#[test]
fn answer_after_close_does_not_reopen() {
    let (mut s, mut src) = (Session::default(), FakeSelectionSource::default());
    src.push(Ok(selection("A")));
    let g = load_generation(&drive(&mut s, &mut src, Event::Toggle));
    let effects = s.apply(Event::Close);
    assert!(effects.contains(&Effect::Cancel));
    assert!(s
        .apply(Event::Loaded {
            generation: g,
            result: Ok(preview(g, "A"))
        })
        .is_empty());
    assert_eq!(s.phase(), Phase::Closed);
}

#[test]
fn renaming_or_missing_selection_gives_the_key_back() {
    let mut editing = selection("A");
    editing.editable = true;
    for answer in [
        Ok(editing),
        Err(SelectionError::Empty),
        Err(SelectionError::Multiple),
        Err(SelectionError::NotFileSystem),
    ] {
        let (mut s, mut src) = (Session::default(), FakeSelectionSource::default());
        src.push(answer);
        assert_eq!(
            drive(&mut s, &mut src, Event::Toggle),
            vec![Effect::ReplayKey]
        );
        assert_eq!(s.phase(), Phase::Closed);
    }
}

/// À l'ouverture d'un dossier, Windows met un élément en évidence sans le sélectionner.
#[test]
fn space_adopts_the_focused_item_but_following_never_does() {
    let (mut s, mut src) = (Session::default(), FakeSelectionSource::default());
    src.focused = Some(selection("A"));
    let g = load_generation(&drive(&mut s, &mut src, Event::Toggle));
    s.apply(Event::Loaded {
        generation: g,
        result: Ok(preview(g, "A")),
    });
    // Changer de dossier aperçu ouvert ne doit pas sélectionner un fichier tout seul.
    src.focused = Some(selection("B"));
    assert!(drive(&mut s, &mut src, Event::SelectionChanged).is_empty());
    assert_eq!(shown_text(&s), "A");
}

#[test]
fn losing_the_selection_while_following_keeps_the_preview() {
    let (mut s, mut src) = (Session::default(), FakeSelectionSource::default());
    open(&mut s, &mut src, "A");
    src.push(Err(SelectionError::Multiple));
    assert!(drive(&mut s, &mut src, Event::SelectionChanged).is_empty());
    assert_eq!(shown_text(&s), "A");
}

#[test]
fn same_file_is_not_loaded_twice() {
    let (mut s, mut src) = (Session::default(), FakeSelectionSource::default());
    open(&mut s, &mut src, "A");
    src.push(Ok(selection("A")));
    assert!(drive(&mut s, &mut src, Event::SelectionChanged).is_empty());
    assert_eq!(s.phase(), Phase::Visible);
}

#[test]
fn load_error_is_shown_and_can_be_left() {
    let (mut s, mut src) = (Session::default(), FakeSelectionSource::default());
    src.push(Ok(selection("A")));
    let g = load_generation(&drive(&mut s, &mut src, Event::Toggle));
    s.apply(Event::Loaded {
        generation: g,
        result: Err(PreviewError::NotFound),
    });
    assert_eq!(s.phase(), Phase::Failed);
    src.push(Ok(selection("B")));
    let g = load_generation(&drive(&mut s, &mut src, Event::SelectionChanged));
    s.apply(Event::Loaded {
        generation: g,
        result: Ok(preview(g, "B")),
    });
    assert_eq!(s.phase(), Phase::Visible);
}

#[test]
fn closing_source_window_hides_without_stealing_focus() {
    let (mut s, mut src) = (Session::default(), FakeSelectionSource::default());
    open(&mut s, &mut src, "A");
    assert!(s.apply(Event::SourceGone(WindowId(99))).is_empty());
    let effects = s.apply(Event::SourceGone(WindowId(7)));
    assert!(effects.contains(&Effect::Hide));
    assert!(!effects.iter().any(|e| matches!(e, Effect::RestoreFocus(_))));
}

#[test]
fn page_change_keeps_content_until_the_new_page_arrives() {
    let (mut s, mut src) = (Session::default(), FakeSelectionSource::default());
    open(&mut s, &mut src, "A");
    let g = load_generation(&s.apply(Event::ShowPage(2)));
    assert_eq!(shown_text(&s), "A");
    s.apply(Event::Loaded {
        generation: g,
        result: Ok(preview(g, "page 3")),
    });
    assert_eq!(shown_text(&s), "page 3");
}

#[test]
fn slow_loading_becomes_visible_only_for_the_current_request() {
    let (mut s, mut src) = (Session::default(), FakeSelectionSource::default());
    src.push(Ok(selection("A")));
    let g = load_generation(&drive(&mut s, &mut src, Event::Toggle));
    assert!(s.apply(Event::StillLoading(g - 1)).is_empty());
    assert_eq!(s.apply(Event::StillLoading(g)), vec![Effect::Present]);
}

#[test]
fn cloud_files_need_consent_which_does_not_leak_to_the_next_file() {
    let (mut s, mut src) = (Session::default(), FakeSelectionSource::default());
    open(&mut s, &mut src, "A");
    let consent = |effects: &[Effect]| {
        effects.iter().any(|e| match e {
            Effect::Load { request } => request.allow_download,
            _ => false,
        })
    };
    assert!(consent(&s.apply(Event::AllowDownload)));
    src.push(Ok(selection("B")));
    assert!(!consent(&drive(&mut s, &mut src, Event::SelectionChanged)));
}

const FREE: KeyContext = KeyContext {
    surface: Surface::FileList,
    preview_open: false,
    replayed: false,
    repeat: false,
    typing: false,
};

fn space(ctx: KeyContext) -> KeyAction {
    decide(&Shortcut::default(), Shortcut::default(), ctx)
}

#[test]
fn space_stays_native_in_text_fields_and_other_apps() {
    for surface in [Surface::TextField, Surface::Other, Surface::Preview] {
        for preview_open in [false, true] {
            let ctx = KeyContext {
                surface,
                preview_open,
                ..FREE
            };
            assert_eq!(space(ctx), KeyAction::Pass, "{surface:?}");
        }
    }
}

#[test]
fn space_toggles_in_file_list_but_not_during_type_ahead_or_replay() {
    assert_eq!(space(FREE), KeyAction::Toggle);
    assert_eq!(
        space(KeyContext {
            typing: true,
            ..FREE
        }),
        KeyAction::Pass
    );
    assert_eq!(
        space(KeyContext {
            replayed: true,
            ..FREE
        }),
        KeyAction::Pass
    );
    assert_eq!(
        space(KeyContext {
            repeat: true,
            ..FREE
        }),
        KeyAction::Swallow
    );
}

#[test]
fn escape_is_captured_only_while_previewing() {
    let esc = Shortcut::parse("escape").unwrap();
    let act = |ctx| decide(&Shortcut::default(), esc, ctx);
    assert_eq!(act(FREE), KeyAction::Pass);
    let open = KeyContext {
        preview_open: true,
        ..FREE
    };
    assert_eq!(act(open), KeyAction::Close);
    assert_eq!(
        act(KeyContext {
            surface: Surface::TextField,
            ..open
        }),
        KeyAction::Pass
    );
}

#[test]
fn shortcuts_parse_and_round_trip() {
    for text in ["space", "ctrl+space", "ctrl+alt+p", "shift+f3"] {
        assert_eq!(Shortcut::parse(text).unwrap().to_string(), text);
    }
    assert_eq!(
        Shortcut::parse(" Ctrl + SPACE ").unwrap().to_string(),
        "ctrl+space"
    );
    // Une lettre seule casserait la saisie prédictive ; Échap est réservé à la fermeture.
    for bad in ["", "ctrl", "p", "shift+p", "hyper+x", "f99", "space+a"] {
        assert!(Shortcut::parse(bad).is_err(), "{bad}");
    }
    assert!(Shortcut::parse_activation("escape").is_err());
}
