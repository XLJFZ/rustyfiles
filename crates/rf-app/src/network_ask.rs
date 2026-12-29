//! Linux: the login a network place wants (`smb://server`), asked in the app's own dialog with the FTP dialog's fields:
//! the password, and the user name when the address has none. Answered, the place is connected with it.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::*;

use crate::ftp_ask::Form;
use crate::prompt::{Body, Button, Kind};
use crate::t;
use crate::workspace::Workspace;

pub fn ask(uri: String, refused: bool, open: Option<crate::workspace::OpenConnected>, ws: WeakEntity<Workspace>, window: &mut Window, cx: &mut App) {
    let named = rf_win::kio::user_of(&uri);
    let server = uri.split_once("://").map_or("", |(_, r)| r).split('/').next().unwrap_or("");
    let title = t!("Sign in to {server}").replace("{server}", server);
    let msg = if refused {
        t!("The server did not accept this sign-in. Try again.")
    } else {
        t!("The server asks for a sign-in. The password is not saved.")
    };
    let form: Rc<RefCell<Option<Entity<Form>>>> = Rc::default();
    let (made, with_name) = (form.clone(), named.is_none());
    let body: crate::prompt::MakeBody = Box::new(move |submit, window, cx| {
        let view = cx.new(|cx| Form::new(with_name, submit, window, cx));
        *made.borrow_mut() = Some(view.clone());
        let (keys, enter) = (view.clone(), view.clone());
        Body {
            view: view.into(),
            has_keys: Rc::new(move |window: &Window, cx: &App| keys.read(cx).at(window, cx).is_some()),
            enter: Rc::new(move |first: bool, window: &mut Window, cx: &mut App| enter.update(cx, |f, cx| f.enter(first, window, cx))),
        }
    });
    let ok = Button::new(t!("Tamam"), Kind::Primary, move |_, window, cx| {
        let typed: Vec<String> = form.borrow().iter().flat_map(|f| f.read(cx).fields.iter().map(|i| i.read(cx).value().to_string()).collect::<Vec<_>>()).collect();
        let login = match (&named, typed.as_slice()) {
            (Some(user), [password]) => (user.clone(), password.clone()),
            (None, [user, password]) if !user.trim().is_empty() => (user.trim().to_string(), password.clone()),
            _ => return Err(t!("Enter a user name.").to_string()),
        };
        let (uri, open) = (uri.clone(), open.clone());
        let _ = ws.update(cx, |ws, cx| ws.connect_with_login(uri, login, open, window, cx));
        Ok(())
    });
    crate::prompt::show_form(title, Some(msg.to_string()), body, vec![ok, Button::cancel()], window, cx);
}
