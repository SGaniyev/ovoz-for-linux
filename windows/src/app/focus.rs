//! Asks the active app, through UI Automation, what has the keyboard focus.

use ovoz_core::delivery::Focus;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::UI::Accessibility::*;
use windows::core::{HRESULT, Interface, Result};

/// Runs on the main thread, so a hung app must not hold it for long.
const TIMEOUT_MS: u32 = 300;
const TIMED_OUT: HRESULT = HRESULT(UIA_E_TIMEOUT as i32);

pub struct Element {
    automation: IUIAutomation,
    element: IUIAutomationElement,
}

impl PartialEq for Element {
    fn eq(&self, other: &Element) -> bool {
        unsafe { self.automation.CompareElements(&self.element, &other.element) }.is_ok_and(|same| same.as_bool())
    }
}

pub struct FocusReader {
    automation: Option<IUIAutomation>,
}

impl FocusReader {
    pub fn new() -> FocusReader {
        let create = || -> Result<IUIAutomation> {
            unsafe {
                let automation: IUIAutomation2 = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
                automation.SetConnectionTimeout(TIMEOUT_MS)?;
                automation.SetTransactionTimeout(TIMEOUT_MS)?;
                automation.cast()
            }
        };
        FocusReader { automation: create().ok() }
    }

    pub fn current(&self) -> Focus<Element> {
        let Some(automation) = &self.automation else { return Focus::Unknown };
        let read = || -> Result<Focus<Element>> {
            let element = unsafe { automation.GetFocusedElement() }?;
            Ok(match is_text(&element)? {
                Some(true) => Focus::Text(Element { automation: automation.clone(), element }),
                Some(false) => Focus::NotText,
                None => Focus::Unknown,
            })
        };
        read().unwrap_or_else(|e| if e.code() == TIMED_OUT { Focus::NoAnswer } else { Focus::Unknown })
    }
}

/// `None`: it can be either, as a spreadsheet cell, a terminal or a web page.
#[allow(non_upper_case_globals)]
fn is_text(element: &IUIAutomationElement) -> Result<Option<bool>> {
    Ok(match unsafe { element.CurrentControlType() }? {
        UIA_EditControlTypeId => Some(is_read_only(element) != Some(true)),
        // A web page is a read-only document, but may hold an editor that does not say so.
        UIA_DocumentControlTypeId | UIA_ComboBoxControlTypeId => (is_read_only(element) == Some(false)).then_some(true),
        // Windows Terminal calls itself a text label.
        UIA_TextControlTypeId => {
            let class = unsafe { element.CurrentClassName() }?.to_string();
            (!class.contains("Term")).then_some(false)
        }
        UIA_ButtonControlTypeId
        | UIA_CheckBoxControlTypeId
        | UIA_RadioButtonControlTypeId
        | UIA_SplitButtonControlTypeId
        | UIA_MenuControlTypeId
        | UIA_MenuItemControlTypeId
        | UIA_MenuBarControlTypeId
        | UIA_SliderControlTypeId
        | UIA_ImageControlTypeId
        | UIA_HyperlinkControlTypeId
        | UIA_ListControlTypeId
        | UIA_ListItemControlTypeId
        | UIA_TreeControlTypeId
        | UIA_TreeItemControlTypeId
        | UIA_ScrollBarControlTypeId
        | UIA_TabControlTypeId
        | UIA_TabItemControlTypeId
        | UIA_ToolBarControlTypeId
        | UIA_TitleBarControlTypeId
        | UIA_StatusBarControlTypeId
        | UIA_ProgressBarControlTypeId => Some(false),
        _ => None,
    })
}

/// `None` if the element does not say.
fn is_read_only(element: &IUIAutomationElement) -> Option<bool> {
    unsafe {
        if let Ok(value) = element.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId) {
            return value.CurrentIsReadOnly().ok().map(|r| r.as_bool());
        }
        // Word has no value, only a text.
        let text: IUIAutomationTextPattern = element.GetCurrentPatternAs(UIA_TextPatternId).ok()?;
        let attribute = text.DocumentRange().ok()?.GetAttributeValue(UIA_IsReadOnlyAttributeId).ok()?;
        bool::try_from(&attribute).ok()
    }
}
