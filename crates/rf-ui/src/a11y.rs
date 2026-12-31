//! One place that puts a drawn control into the accessibility tree (UI Automation on Windows,
//! through AccessKit): a role, the name already shown on screen, and its state. Screen readers
//! and on-screen agents alike only see elements that carry both an id and a role, so a menu
//! row drawn as a plain div is invisible to them however plainly it is drawn.

use gpui::{Div, Role, SharedString, Stateful, StatefulInteractiveElement, Toggled};

/// A menu level: the container its rows belong to.
pub fn menu(el: Stateful<Div>, label: impl Into<SharedString>) -> Stateful<Div> {
    el.role(Role::Menu).aria_label(label)
}

/// One menu row. `checked` is `Some` only for a row that can be ticked, `expanded` only for a
/// row that opens a submenu; `highlighted` is the row the keyboard is on.
pub fn menu_item(
    el: Stateful<Div>,
    label: impl Into<SharedString>,
    enabled: bool,
    checked: Option<bool>,
    expanded: Option<bool>,
    highlighted: bool,
) -> Stateful<Div> {
    let role = if checked.is_some() { Role::MenuItemCheckBox } else { Role::MenuItem };
    let mut el = el.role(role).aria_label(label).aria_disabled(!enabled).aria_selected(highlighted);
    if let Some(on) = checked {
        el = el.aria_toggled(if on { Toggled::True } else { Toggled::False });
    }
    if let Some(open) = expanded {
        el = el.aria_expanded(open);
    }
    if highlighted {
        el = el.aria_active_descendant();
    }
    el
}

/// An icon-only button in a menu (a quick action, a row's side button): its tooltip is its name.
pub fn menu_button(el: Stateful<Div>, label: impl Into<SharedString>, enabled: bool) -> Stateful<Div> {
    el.role(Role::Button).aria_label(label).aria_disabled(!enabled)
}


/// A switch: its state word is its name until a caller can pass the setting's own.
pub fn switch(el: Stateful<Div>, label: impl Into<SharedString>, on: bool, enabled: bool) -> Stateful<Div> {
    el.role(Role::Switch)
        .aria_label(label)
        .aria_toggled(if on { Toggled::True } else { Toggled::False })
        .aria_disabled(!enabled)
}

/// A field that opens a list of choices; its current value is its name.
pub fn combobox(el: Stateful<Div>, label: impl Into<SharedString>, expanded: bool) -> Stateful<Div> {
    el.role(Role::ComboBox).aria_label(label).aria_expanded(expanded)
}

/// A plain button; its visible text or tooltip is its name.
pub fn button(el: Stateful<Div>, label: impl Into<SharedString>) -> Stateful<Div> {
    el.role(Role::Button).aria_label(label)
}

/// A button that stays on or off (a chip, a toolbar toggle): pressed state is its toggled state.
pub fn toggle_button(el: Stateful<Div>, label: impl Into<SharedString>, on: bool) -> Stateful<Div> {
    el.role(Role::Button)
        .aria_label(label)
        .aria_toggled(if on { Toggled::True } else { Toggled::False })
        .aria_selected(on)
}

/// One tab; selected is the tab in front.
pub fn tab(el: Stateful<Div>, label: impl Into<SharedString>, selected: bool) -> Stateful<Div> {
    el.role(Role::Tab).aria_label(label).aria_selected(selected)
}

/// One choice in a list of choices.
pub fn option(el: Stateful<Div>, label: impl Into<SharedString>, selected: bool) -> Stateful<Div> {
    el.role(Role::ListBoxOption).aria_label(label).aria_selected(selected)
}

/// One row in a list (a file, a result, a setting): clicking it picks or opens it.
pub fn list_item(el: Stateful<Div>, label: impl Into<SharedString>, selected: bool) -> Stateful<Div> {
    el.role(Role::ListItem).aria_label(label).aria_selected(selected)
}

/// One row in a tree; expanded is `Some` only for a row that opens.
pub fn tree_item(el: Stateful<Div>, label: impl Into<SharedString>, selected: bool, expanded: Option<bool>) -> Stateful<Div> {
    let mut el = el.role(Role::TreeItem).aria_label(label).aria_selected(selected);
    if let Some(open) = expanded {
        el = el.aria_expanded(open);
    }
    el
}

/// A tick box beside its words.
pub fn checkbox(el: Stateful<Div>, label: impl Into<SharedString>, checked: bool) -> Stateful<Div> {
    el.role(Role::CheckBox)
        .aria_label(label)
        .aria_toggled(if checked { Toggled::True } else { Toggled::False })
}

/// One choice of a set where only one can be on.
pub fn radio(el: Stateful<Div>, label: impl Into<SharedString>, checked: bool) -> Stateful<Div> {
    el.role(Role::RadioButton)
        .aria_label(label)
        .aria_toggled(if checked { Toggled::True } else { Toggled::False })
        .aria_selected(checked)
}

/// Words that open something else when clicked.
pub fn link(el: Stateful<Div>, label: impl Into<SharedString>) -> Stateful<Div> {
    el.role(Role::Link).aria_label(label)
}

/// A question or a form in front of the window. `about` is the text that says what it is about: plain text is not in the tree, so
/// without it "Delete permanently?" does not say which file (issue 2346).
pub fn dialog(el: Stateful<Div>, title: impl Into<SharedString>, about: Option<SharedString>) -> Stateful<Div> {
    let el = el.role(Role::Dialog).aria_label(title);
    match about {
        Some(about) => el.aria_description(about),
        None => el,
    }
}

/// A slider; value is where it sits between min and max.
pub fn slider(el: Stateful<Div>, label: impl Into<SharedString>, value: f64, min: f64, max: f64) -> Stateful<Div> {
    el.role(Role::Slider)
        .aria_label(label)
        .aria_numeric_value(value)
        .aria_min_numeric_value(min)
        .aria_max_numeric_value(max)
}
