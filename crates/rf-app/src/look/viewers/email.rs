//! E-mail files (.eml): subject, sender, recipients, date, the attachments and the message text
//! (the plain part, or text taken from the HTML part).

use gpui::*;
use rf_ui::selection::SelectableText;
use rf_ui::tokens::{space, typography};
use rf_ui::{h_flex, v_flex};

use crate::look::viewer::{Loaded, Prepared, Probe, Viewer};
use crate::t;

const READ_MAX: u64 = 32 << 20;

#[derive(Default)]
pub struct EmailViewer {
    mail: Option<Mail>,
    paragraphs: Vec<std::sync::Arc<rf_ui::text::Rich>>,
    error: Option<String>,
    loaded: Option<LoadedEmail>,
}

enum EmailLoadError {
    Io(String),
    Unreadable,
}

struct LoadedEmail {
    result: Result<(Mail, Vec<std::sync::Arc<rf_ui::text::Rich>>), EmailLoadError>,
}

fn load_email(path: &std::path::Path) -> LoadedEmail {
    use std::io::Read;
    let mut buf = Vec::new();
    let result = match std::fs::File::open(path).and_then(|file| file.take(READ_MAX).read_to_end(&mut buf)) {
        Ok(_) => match parse(&buf) {
            Some(m) => {
                // Keep the existing limit on custom wrapping for very large messages.
                let paragraphs = if m.body.len() <= 2 << 20 && crate::rtl::has_rtl(&m.body) {
                    rf_ui::text::mail_paragraphs(&m.body)
                } else {
                    Vec::new()
                };
                Ok((m, paragraphs))
            }
            None => Err(EmailLoadError::Unreadable),
        },
        Err(e) => Err(EmailLoadError::Io(e.to_string())),
    };
    LoadedEmail { result }
}

#[derive(Debug, Default, PartialEq)]
pub(crate) struct Mail {
    pub subject: SharedString,
    pub from: SharedString,
    pub to: SharedString,
    pub cc: SharedString,
    pub date: SharedString,
    pub body: SharedString,
    /// (name, size in bytes)
    pub attachments: Vec<(String, usize)>,
}

fn addresses(a: Option<mail_parser::AddressList>) -> String {
    let Some(a) = a else { return String::new() };
    a.mailboxes()
        .map(|x| match (x.name(), x.address()) {
            (Some(n), Some(e)) if !n.is_empty() => format!("{n} <{e}>"),
            (_, Some(e)) => e.to_string(),
            (Some(n), None) => n.to_string(),
            _ => String::new(),
        })
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(", ")
}

pub(crate) fn parse(bytes: &[u8]) -> Option<Mail> {
    let m = mail_parser::MessageParser::default().parse(bytes)?;
    let date = m.date().map(|d| {
        let ms = d.to_timestamp() * 1000;
        rf_core::format::datetime_full(ms)
    });
    // (a picture in the middle of a plain mail splits its text into parts, and they are all the message)
    let body = m.text_bodies().map(|b| b.trim().to_string()).filter(|b| !b.is_empty()).collect::<Vec<_>>().join("\n\n");
    Some(Mail {
        subject: m.subject().unwrap_or_default().into(),
        from: addresses(m.from()).into(),
        to: addresses(m.to()).into(),
        cc: addresses(m.cc()).into(),
        date: date.unwrap_or_default().into(),
        body: body.into(),
        attachments: m.attachments().map(|a| (a.attachment_name().unwrap_or("?").to_string(), a.decoded_len())).collect(),
    })
}

impl Viewer for EmailViewer {
    fn name(&self) -> &'static str {
        "email"
    }
    fn priority(&self) -> i32 {
        -4
    }
    fn can_handle(&self, f: &Probe) -> bool {
        f.is_file() && f.ext == "eml"
    }
    fn loader(&self) -> Option<fn(&Probe) -> Loaded> {
        Some(|f| Box::new(load_email(&f.path)))
    }
    fn take_loaded(&mut self, loaded: Loaded) {
        self.loaded = loaded.downcast::<LoadedEmail>().ok().map(|l| *l);
    }
    fn prepare(&mut self, f: &Probe, _cx: &mut App) -> Prepared {
        self.mail = None;
        self.paragraphs.clear();
        self.error = None;
        let loaded = self.loaded.take().unwrap_or_else(|| load_email(&f.path));
        match loaded.result {
            Ok((m, paragraphs)) => {
                self.paragraphs = paragraphs;
                self.mail = Some(m);
            }
            Err(EmailLoadError::Unreadable) => self.error = Some(t!("E-posta okunamadı").to_string()),
            Err(EmailLoadError::Io(e)) => self.error = Some(e),
        }
        Prepared::new((860.0, 760.0), super::file_name(&f.path))
    }
    fn render(&mut self, window: &mut Window, cx: &mut App) -> AnyElement {
        let p = crate::theme::Palette::for_window(window);
        let Some(m) = &self.mail else {
            return div().size_full().p_4().text_color(p.danger).child(self.error.clone().unwrap_or_default()).into_any_element();
        };
        // the subject, the addresses and the text can be selected and copied (an address to write to, a line to quote)
        let field = |id: &'static str, label: &'static str, value: &SharedString| {
            typography::BODY.apply(h_flex()).gap(space::MD)
                .child(div().w(px(64.)).flex_shrink_0().text_color(p.text_tertiary).child(label))
                .child(div().min_w_0().text_color(p.text_secondary).child(SelectableText::new(id, value.clone())))
        };
        let mut head = v_flex()
            .gap_1p5()
            .px_6()
            .pt_5()
            .pb_4()
            .border_b_1()
            .border_color(p.divider)
            .child(typography::TITLE.apply(div()).text_color(p.text).child(if m.subject.is_empty() {
                t!("(konu yok)").into_any_element()
            } else {
                SelectableText::new("dl-email-subject", m.subject.clone()).into_any_element()
            }))
            .child(div().h(px(4.)))
            .child(field("dl-email-from", t!("Kimden"), &m.from))
            .child(field("dl-email-to", t!("Kime"), &m.to));
        if !m.cc.is_empty() {
            head = head.child(field("dl-email-cc", t!("Bilgi (Cc)"), &m.cc));
        }
        if !m.date.is_empty() {
            head = head.child(field("dl-email-date", t!("Tarih"), &m.date));
        }
        if !m.attachments.is_empty() {
            let mut chips = h_flex().gap_2().flex_wrap().pt_2();
            for (name, size) in &m.attachments {
                chips = chips.child(
                    h_flex()
                        .gap_2()
                        .px_3()
                        .py_1()
                        .rounded(crate::theme::RADIUS_SM)
                        .bg(p.hover)
                        .text_sm()
                        .child(div().text_color(p.text).child(name.clone()))
                        .child(div().text_color(p.text_tertiary).child(rf_core::format::size(*size as u64))),
                );
            }
            head = head.child(chips);
        }
        v_flex()
            .size_full()
            .bg(p.content_bg)
            .child(head)
            .child(
                div()
                    .id("dl-email-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px_6()
                    .py_4()
                    .text_color(p.text)
                    .text_sm()
                    .line_height(px(22.))
                    .whitespace_normal()
                    .child(if self.paragraphs.is_empty() {
                        SelectableText::new("dl-email-text", m.body.clone()).into_any_element()
                    } else {
                        rf_ui::text::mail_body(&self.paragraphs, window, cx)
                    }),
            )
            .into_any_element()
    }
    fn cleanup(&mut self) {
        self.mail = None;
        self.paragraphs.clear();
        self.error = None;
        self.loaded = None;
    }
}

#[cfg(test)]
mod tests {
    use super::{EmailLoadError, EmailViewer, Probe, Viewer};

    fn probe(path: std::path::PathBuf) -> Probe {
        Probe { ext: Probe::ext_of(&path), path, head: Vec::new(), is_dir: false, exists: true }
    }

    #[test]
    fn mixed_direction_mail_keeps_literal_punctuation_and_indentation() {
        let source = "שלום רות,\r\n\r\n# not a heading\r\n- a *b* [c](d)\r\n  indented\r\n\r\nתודה,\r\nדני";
        let paragraphs = rf_ui::text::mail_paragraphs(source);
        assert_eq!(paragraphs.len(), 3);
        assert_eq!(paragraphs.iter().map(|p| p.literal()).collect::<Vec<_>>().join("\n"), source.replace("\r\n", "\n"));
    }

    #[test]
    fn parses_a_multipart_mail_with_an_attachment() {
        let raw = "From: =?UTF-8?Q?=C3=96zer_G=C3=BCzel?= <ozer@example.com>\r\n\
To: Ali <ali@example.com>, veli@example.com\r\n\
Cc: =?UTF-8?Q?Ay=C5=9Fe?= <ayse@example.com>, can@example.com\r\n\
Subject: =?UTF-8?B?VGVzdCDDp8O2emfDvA==?=\r\n\
Date: Sun, 08 Nov 2026 10:30:00 +0300\r\n\
MIME-Version: 1.0\r\n\
Content-Type: multipart/mixed; boundary=\"b1\"\r\n\
\r\n\
--b1\r\n\
Content-Type: text/plain; charset=utf-8\r\n\
\r\n\
Merhaba, ekte rapor var.\r\n\
--b1\r\n\
Content-Type: application/pdf; name=\"rapor.pdf\"\r\n\
Content-Disposition: attachment; filename=\"rapor.pdf\"\r\n\
Content-Transfer-Encoding: base64\r\n\
\r\n\
JVBERi0xLjQK\r\n\
--b1--\r\n";
        let m = super::parse(raw.as_bytes()).expect("parses");
        assert_eq!(m.subject, "Test çözgü");
        assert_eq!(m.from, "Özer Güzel <ozer@example.com>");
        assert_eq!(m.to, "Ali <ali@example.com>, veli@example.com");
        assert_eq!(m.cc, "Ayşe <ayse@example.com>, can@example.com");
        assert!(m.body.starts_with("Merhaba, ekte rapor var."));
        assert_eq!(m.attachments, vec![("rapor.pdf".to_string(), 9)]);
        assert!(!m.date.is_empty());
    }

    /// A picture put in the middle of a plain mail (as Apple Mail sends it) splits the text into two parts.
    #[test]
    fn the_text_after_a_picture_in_the_mail_is_shown_too() {
        let raw = "From: Ali <ali@example.com>\r\n\
Subject: Photo\r\n\
MIME-Version: 1.0\r\n\
Content-Type: multipart/mixed; boundary=\"b1\"\r\n\
\r\n\
--b1\r\n\
Content-Type: text/plain; charset=utf-8\r\n\
\r\n\
Here is the photo.\r\n\
--b1\r\n\
Content-Type: image/jpeg; name=\"a.jpg\"\r\n\
Content-Disposition: inline; filename=\"a.jpg\"\r\n\
Content-Transfer-Encoding: base64\r\n\
\r\n\
/9j/4AAQ\r\n\
--b1\r\n\
Content-Type: text/plain; charset=utf-8\r\n\
\r\n\
The meeting moved to Friday.\r\n\
--b1--\r\n";
        let m = super::parse(raw.as_bytes()).expect("parses");
        assert_eq!(&*m.body, "Here is the photo.\n\nThe meeting moved to Friday.");
        // the plain and the HTML form of one text are one message, not two
        let both = "Content-Type: multipart/alternative; boundary=\"b1\"\r\n\r\n--b1\r\nContent-Type: text/plain\r\n\r\nHello\r\n\
--b1\r\nContent-Type: text/html\r\n\r\n<p>Hello</p>\r\n--b1--\r\n";
        assert_eq!(&*super::parse(both.as_bytes()).expect("parses").body, "Hello");
    }

    #[test]
    fn loader_populates_mail_and_rtl_paragraphs_and_cleanup_clears_it() {
        let path = std::env::temp_dir().join(format!("rf-email-load-{}.eml", std::process::id()));
        let raw = "From: Ali <ali@example.com>\r\n\
To: Sara <sara@example.com>\r\n\
Subject: RTL test\r\n\
Content-Type: text/plain; charset=utf-8\r\n\
\r\n\
مرحبا بالعالم\r\n\r\nSecond paragraph.\r\n";
        std::fs::write(&path, raw.as_bytes()).expect("write temp eml");

        let mut viewer = EmailViewer::default();
        let loader = viewer.loader().expect("email viewer has a loader");
        viewer.take_loaded(loader(&probe(path.clone())));
        let _ = std::fs::remove_file(&path);

        let (mail, paragraphs) = viewer.loaded.as_ref().and_then(|l| l.result.as_ref().ok()).expect("email loaded");
        assert_eq!(&*mail.subject, "RTL test");
        assert_eq!(paragraphs.len(), 2);

        viewer.cleanup();
        assert!(viewer.loaded.is_none());
    }

    #[test]
    fn loader_reports_io_and_unreadable_errors() {
        let mut viewer = EmailViewer::default();
        let loader = viewer.loader().expect("email viewer has a loader");

        let missing = std::env::temp_dir().join(format!("rf-email-missing-{}.eml", std::process::id()));
        viewer.take_loaded(loader(&probe(missing)));
        assert!(matches!(viewer.loaded.as_ref().map(|l| &l.result), Some(Err(EmailLoadError::Io(_)))));

        let bad = std::env::temp_dir().join(format!("rf-email-bad-{}.eml", std::process::id()));
        std::fs::write(&bad, b"not an email at all").expect("write temp bad eml");
        viewer.take_loaded(loader(&probe(bad.clone())));
        let _ = std::fs::remove_file(&bad);
        assert!(matches!(viewer.loaded.as_ref().map(|l| &l.result), Some(Err(EmailLoadError::Unreadable))));

        viewer.cleanup();
        assert!(viewer.loaded.is_none());
    }
}
