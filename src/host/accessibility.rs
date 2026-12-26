//! Exposition minimale à UI Automation : un document dont le nom porte le contenu.
//!
//! La fenêtre est dessinée, donc muette pour un lecteur d'écran sans ce fournisseur.
use std::sync::{Mutex, PoisonError};
use windows::core::{implement, w, IUnknown, Interface, Result, BSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;

static DESCRIPTION: Mutex<String> = Mutex::new(String::new());

#[implement(IRawElementProviderSimple)]
struct Provider(HWND);

impl IRawElementProviderSimple_Impl for Provider_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider | ProviderOptions_UseComThreading)
    }
    fn GetPatternProvider(&self, _: UIA_PATTERN_ID) -> Result<IUnknown> {
        // Réussite sans objet : aucun modèle de contrôle n'est offert.
        Err(windows::core::Error::empty())
    }
    #[allow(non_upper_case_globals)]
    fn GetPropertyValue(&self, property: UIA_PROPERTY_ID) -> Result<VARIANT> {
        Ok(match property {
            UIA_NamePropertyId => {
                let text = DESCRIPTION.lock().unwrap_or_else(PoisonError::into_inner);
                VARIANT::from(BSTR::from(text.as_str()))
            }
            UIA_ControlTypePropertyId => VARIANT::from(UIA_DocumentControlTypeId.0),
            UIA_IsKeyboardFocusablePropertyId => VARIANT::from(true),
            _ => VARIANT::default(),
        })
    }
    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        // SAFETY : la fenêtre vit aussi longtemps que le processus.
        unsafe { UiaHostProviderFromHwnd(self.0) }
    }
}

/// Réponse à WM_GETOBJECT, ou `None` pour le traitement par défaut.
pub fn answer(window: HWND, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
    if lparam.0 as i32 != UiaRootObjectId {
        return None;
    }
    let provider: IRawElementProviderSimple = Provider(window).into();
    // SAFETY : UI Automation prend sa propre référence sur le fournisseur.
    Some(unsafe { UiaReturnRawElementProvider(window, wparam, lparam, &provider) })
}

/// Met à jour le nom et l'annonce si un lecteur d'écran écoute.
pub fn changed(window: HWND, text: &str) {
    {
        let mut current = DESCRIPTION.lock().unwrap_or_else(PoisonError::into_inner);
        current.clear();
        current.push_str(text);
    }
    notify(window, text);
}

/// Annonce un événement sans changer la description du contenu.
pub fn notify(window: HWND, text: &str) {
    // SAFETY : le fournisseur vit pendant l'appel, les chaînes aussi.
    unsafe {
        if !UiaClientsAreListening().as_bool() {
            return;
        }
        let provider: IRawElementProviderSimple = Provider(window).into();
        debug_assert!(provider.cast::<IUnknown>().is_ok());
        let _ = UiaRaiseNotificationEvent(
            &provider,
            NotificationKind_Other,
            NotificationProcessing_MostRecent,
            &BSTR::from(text),
            &BSTR::from_wide(w!("rquicklook.preview").as_wide()),
        );
    }
}
