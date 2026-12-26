//! Exposition à UI Automation : le document et ses lignes, les boutons, les curseurs.
//!
//! La fenêtre est dessinée, donc muette pour un lecteur d'écran sans ce fournisseur.
//! Les appels lisent une copie de la scène ; une action est postée à la fenêtre.
use crate::window;
use rquicklook::lang::tr;
use std::sync::{Mutex, MutexGuard, PoisonError};
use windows::core::{implement, w, IUnknown, Interface, Result, BSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{ClientToScreen, ScreenToClient};
use windows::Win32::System::Com::SAFEARRAY;
use windows::Win32::System::Ole::{SafeArrayCreateVector, SafeArrayPutElement};
use windows::Win32::System::Variant::{VARIANT, VT_I4};
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

/// Lignes exposées une à une ; au-delà, un lecteur d'écran n'est plus le bon outil.
pub const MAX_LINES: usize = 500;

/// Gauche, haut, droite, bas, en pixels de la fenêtre.
type Place = (f32, f32, f32, f32);

#[derive(Clone, PartialEq)]
pub struct Control {
    pub id: u32,
    pub label: &'static str,
    pub place: Place,
    pub enabled: bool,
}

#[derive(Clone, PartialEq)]
pub struct Slider {
    pub id: u32,
    pub label: &'static str,
    pub place: Place,
    pub value: f64,
    pub max: f64,
    /// Pas des flèches.
    pub step: f64,
}

/// Commandes visibles, relevées à chaque dessin.
#[derive(Default)]
pub struct Controls {
    pub view: Place,
    pub controls: Vec<Control>,
    pub sliders: Vec<Slider>,
    pub focus: Option<u32>,
}

struct Scene {
    title: String,
    lines: Vec<String>,
    shown: Controls,
}

static SCENE: Mutex<Scene> = Mutex::new(Scene {
    title: String::new(),
    lines: Vec::new(),
    shown: Controls {
        view: (0.0, 0.0, 0.0, 0.0),
        controls: Vec::new(),
        sliders: Vec::new(),
        focus: None,
    },
});

fn scene() -> MutexGuard<'static, Scene> {
    SCENE.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Node {
    Root,
    Document,
    Slider(u32),
    Control(u32),
    Line(u32),
}

impl Node {
    fn id(self) -> i32 {
        (match self {
            Self::Root => 0,
            Self::Document => 1,
            Self::Slider(i) => 0x100 + i,
            Self::Control(i) => 0x200 + i,
            Self::Line(i) => 0x1000 + i,
        }) as i32
    }
}

impl Scene {
    fn children(&self, node: Node) -> Vec<Node> {
        match node {
            Node::Root => std::iter::once(Node::Document)
                .chain(self.shown.sliders.iter().map(|s| Node::Slider(s.id)))
                .chain(self.shown.controls.iter().map(|c| Node::Control(c.id)))
                .collect(),
            Node::Document => (0..self.lines.len() as u32).map(Node::Line).collect(),
            _ => Vec::new(),
        }
    }

    fn slider(&self, id: u32) -> Option<&Slider> {
        self.shown.sliders.iter().find(|s| s.id == id)
    }

    fn control(&self, id: u32) -> Option<&Control> {
        self.shown.controls.iter().find(|c| c.id == id)
    }

    fn name(&self, node: Node) -> String {
        match node {
            Node::Root | Node::Document => self.title.clone(),
            Node::Slider(id) => self.slider(id).map_or("", |s| s.label).into(),
            Node::Control(id) => self.control(id).map_or("", |c| c.label).into(),
            Node::Line(i) => self.lines.get(i as usize).cloned().unwrap_or_default(),
        }
    }

    fn place(&self, node: Node) -> Place {
        match node {
            Node::Slider(id) => self.slider(id).map(|s| s.place),
            Node::Control(id) => self.control(id).map(|c| c.place),
            _ => None,
        }
        .unwrap_or(self.shown.view)
    }

    fn focused(&self) -> Node {
        self.shown.focus.map_or(Node::Document, Node::Control)
    }
}

/// Réussite sans objet, au sens de COM.
fn nothing<T>() -> Result<T> {
    Err(windows::core::Error::empty())
}

#[implement(
    IRawElementProviderSimple,
    IRawElementProviderFragment,
    IRawElementProviderFragmentRoot,
    IInvokeProvider,
    IRangeValueProvider
)]
struct Provider(HWND, Node);

impl Provider {
    fn on(&self, node: Node) -> Provider {
        Provider(self.0, node)
    }
}

impl IRawElementProviderSimple_Impl for Provider_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider | ProviderOptions_UseComThreading)
    }
    #[allow(non_upper_case_globals)]
    fn GetPatternProvider(&self, pattern: UIA_PATTERN_ID) -> Result<IUnknown> {
        let same = self.on(self.1);
        match (pattern, self.1) {
            (UIA_InvokePatternId, Node::Control(_)) => {
                let provider: IInvokeProvider = same.into();
                provider.cast()
            }
            (UIA_RangeValuePatternId, Node::Slider(_)) => {
                let provider: IRangeValueProvider = same.into();
                provider.cast()
            }
            _ => nothing(),
        }
    }
    #[allow(non_upper_case_globals)]
    fn GetPropertyValue(&self, property: UIA_PROPERTY_ID) -> Result<VARIANT> {
        let scene = scene();
        let node = self.1;
        Ok(match property {
            UIA_NamePropertyId => VARIANT::from(BSTR::from(scene.name(node))),
            UIA_ControlTypePropertyId => VARIANT::from(match node {
                Node::Root => UIA_WindowControlTypeId.0,
                Node::Document => UIA_DocumentControlTypeId.0,
                Node::Slider(_) => UIA_SliderControlTypeId.0,
                Node::Control(_) => UIA_ButtonControlTypeId.0,
                Node::Line(_) => UIA_TextControlTypeId.0,
            }),
            UIA_IsKeyboardFocusablePropertyId => {
                VARIANT::from(matches!(node, Node::Document | Node::Control(_)))
            }
            UIA_HasKeyboardFocusPropertyId => {
                // SAFETY : lecture de la fenêtre active.
                let active = unsafe { GetForegroundWindow() } == self.0;
                VARIANT::from(active && node == scene.focused())
            }
            UIA_IsEnabledPropertyId => VARIANT::from(match node {
                Node::Control(id) => scene.control(id).is_some_and(|c| c.enabled),
                _ => true,
            }),
            _ => VARIANT::default(),
        })
    }
    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        if self.1 != Node::Root {
            return nothing();
        }
        // SAFETY : la fenêtre vit aussi longtemps que le processus.
        unsafe { UiaHostProviderFromHwnd(self.0) }
    }
}

impl IRawElementProviderFragment_Impl for Provider_Impl {
    #[allow(non_upper_case_globals)]
    fn Navigate(&self, direction: NavigateDirection) -> Result<IRawElementProviderFragment> {
        let scene = scene();
        let parent = match self.1 {
            Node::Root => None,
            Node::Line(_) => Some(Node::Document),
            _ => Some(Node::Root),
        };
        let beside = |step: isize| {
            let family = scene.children(parent?);
            let at = family.iter().position(|n| *n == self.1)?;
            family.get(at.checked_add_signed(step)?).copied()
        };
        let found = match direction {
            NavigateDirection_Parent => parent,
            NavigateDirection_NextSibling => beside(1),
            NavigateDirection_PreviousSibling => beside(-1),
            NavigateDirection_FirstChild => scene.children(self.1).first().copied(),
            NavigateDirection_LastChild => scene.children(self.1).last().copied(),
            _ => None,
        };
        found.map_or_else(nothing, |node| Ok(self.on(node).into()))
    }
    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        if self.1 == Node::Root {
            return Ok(std::ptr::null_mut());
        }
        // SAFETY : tableau neuf de deux entiers, dont l'appelant devient propriétaire.
        unsafe {
            let array = SafeArrayCreateVector(VT_I4, 0, 2);
            for (index, value) in [UiaAppendRuntimeId as i32, self.1.id()].iter().enumerate() {
                SafeArrayPutElement(array, &(index as i32), (&raw const *value).cast())?;
            }
            Ok(array)
        }
    }
    fn BoundingRectangle(&self) -> Result<UiaRect> {
        if self.1 == Node::Root {
            return Ok(UiaRect::default());
        }
        let (left, top, right, bottom) = scene().place(self.1);
        let mut corner = POINT::default();
        // SAFETY : structure locale.
        let _ = unsafe { ClientToScreen(self.0, &mut corner) };
        Ok(UiaRect {
            left: f64::from(corner.x) + f64::from(left),
            top: f64::from(corner.y) + f64::from(top),
            width: f64::from(right - left),
            height: f64::from(bottom - top),
        })
    }
    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        Ok(std::ptr::null_mut())
    }
    fn SetFocus(&self) -> Result<()> {
        if let Node::Control(id) = self.1 {
            window::focus_control(id);
        }
        Ok(())
    }
    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        Ok(self.on(Node::Root).into())
    }
}

impl IRawElementProviderFragmentRoot_Impl for Provider_Impl {
    fn ElementProviderFromPoint(&self, x: f64, y: f64) -> Result<IRawElementProviderFragment> {
        let mut at = POINT {
            x: x as i32,
            y: y as i32,
        };
        // SAFETY : structure locale.
        let _ = unsafe { ScreenToClient(self.0, &mut at) };
        let (x, y) = (at.x as f32, at.y as f32);
        let scene = scene();
        let family = scene.children(Node::Root);
        let node = family.into_iter().skip(1).find(|n| {
            let (left, top, right, bottom) = scene.place(*n);
            x >= left && x < right && y >= top && y < bottom
        });
        Ok(self.on(node.unwrap_or(Node::Document)).into())
    }
    fn GetFocus(&self) -> Result<IRawElementProviderFragment> {
        Ok(self.on(scene().focused()).into())
    }
}

impl IInvokeProvider_Impl for Provider_Impl {
    fn Invoke(&self) -> Result<()> {
        if let Node::Control(id) = self.1 {
            window::invoke_control(id);
        }
        Ok(())
    }
}

impl Provider_Impl {
    fn slider(&self) -> Option<Slider> {
        match self.1 {
            Node::Slider(id) => scene().slider(id).cloned(),
            _ => None,
        }
    }
}

impl IRangeValueProvider_Impl for Provider_Impl {
    fn SetValue(&self, value: f64) -> Result<()> {
        if let Some(s) = self.slider().filter(|_| value.is_finite()) {
            window::set_slider(s.id, value.clamp(0.0, s.max));
        }
        Ok(())
    }
    fn Value(&self) -> Result<f64> {
        Ok(self.slider().map_or(0.0, |s| s.value))
    }
    fn IsReadOnly(&self) -> Result<windows::core::BOOL> {
        Ok(false.into())
    }
    fn Maximum(&self) -> Result<f64> {
        Ok(self.slider().map_or(0.0, |s| s.max))
    }
    fn Minimum(&self) -> Result<f64> {
        Ok(0.0)
    }
    fn LargeChange(&self) -> Result<f64> {
        Ok(self.slider().map_or(0.0, |s| s.step))
    }
    fn SmallChange(&self) -> Result<f64> {
        self.LargeChange()
    }
}

/// Réponse à WM_GETOBJECT, ou `None` pour le traitement par défaut.
pub fn answer(window: HWND, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
    if lparam.0 as i32 != UiaRootObjectId {
        return None;
    }
    let provider: IRawElementProviderSimple = Provider(window, Node::Root).into();
    // SAFETY : UI Automation prend sa propre référence sur le fournisseur.
    Some(unsafe { UiaReturnRawElementProvider(window, wparam, lparam, &provider) })
}

fn listening() -> bool {
    // SAFETY : lecture d'un état global.
    unsafe { UiaClientsAreListening() }.as_bool()
}

/// Remplace le contenu exposé, puis l'annonce si un lecteur d'écran écoute.
pub fn content(window: HWND, title: String, lines: Vec<String>, said: &str) {
    {
        let mut scene = scene();
        scene.title = title;
        scene.lines = lines;
    }
    if listening() {
        let root: IRawElementProviderSimple = Provider(window, Node::Root).into();
        let change = StructureChangeType_ChildrenInvalidated;
        // SAFETY : le fournisseur vit pendant l'appel ; aucun identifiant à transmettre.
        let _ = unsafe { UiaRaiseStructureChangedEvent(&root, change, std::ptr::null_mut(), 0) };
        notify(window, said);
    }
}

/// Relève les commandes après un dessin.
pub fn controls(window: HWND, shown: Controls) {
    let moved = {
        let mut scene = scene();
        let moved = shown.focus.is_some() && shown.focus != scene.shown.focus;
        scene.shown = shown;
        moved.then(|| scene.focused())
    };
    if let Some(node) = moved.filter(|_| listening()) {
        let provider: IRawElementProviderSimple = Provider(window, node).into();
        // SAFETY : le fournisseur vit pendant l'appel.
        let _ = unsafe { UiaRaiseAutomationEvent(&provider, UIA_AutomationFocusChangedEventId) };
    }
}

/// Annonce un événement sans changer le contenu exposé.
pub fn notify(window: HWND, text: &str) {
    if text.is_empty() || !listening() {
        return;
    }
    let provider: IRawElementProviderSimple = Provider(window, Node::Root).into();
    // SAFETY : le fournisseur vit pendant l'appel, les chaînes aussi.
    unsafe {
        let _ = UiaRaiseNotificationEvent(
            &provider,
            NotificationKind_Other,
            NotificationProcessing_MostRecent,
            &BSTR::from(text),
            &BSTR::from_wide(w!("rquicklook.preview").as_wide()),
        );
    }
}

pub fn selected(window: HWND, text: &str) {
    if listening() {
        let short: String = text.chars().take(200).collect();
        notify(
            window,
            &format!("{short} {}", tr("sélectionné", "selected")),
        );
    }
}
