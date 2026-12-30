//! The pages over an area: the sign-in, the code of another device, "Was ist neu" and the licences.

use swiftly_design::tokens_generated::{color as tone, touch};
use swiftly_l10n::tr;
use swiftly_layout::{Align, Alignment, FlexFrame};
use swiftly_music_vm as vm;
use swiftly_ui::Node;
use swiftly_ui::a11y::{A11yNode, Role};
use swiftly_ui::components::color;
use swiftly_ui::window_rows::{self as win, metric as rule};

use super::super::{Do, Field, sign_in};
use super::{Deeper, Pen, SettingsDo, style};
use crate::view::kit;
use crate::{licences, metric};

/// The glyph beside a line of "Was ist neu".
const GLYPH: f32 = 17.0;

impl Pen<'_> {
    /// The title and what stands under it.
    pub(super) fn over(&self, page: &Deeper) -> (String, Vec<Node>) {
        let named = |title: &str, content| (title.to_owned(), content);
        match page {
            Deeper::AddAccount => named(tr("Konto hinzufügen"), self.sign_in()),
            Deeper::AddServer => named(tr("Server hinzufügen"), self.sign_in()),
            Deeper::SignInAgain => named(tr("Neu anmelden"), self.sign_in()),
            Deeper::QuickConnect => named(&self.p.approval.title, self.approval()),
            Deeper::News => named(tr("Was ist neu"), self.news()),
            Deeper::Licences => named(tr("Open-Source-Lizenzen"), self.licences()),
            Deeper::Licence(id) => match licences::parts().iter().find(|p| p.id == *id) {
                Some(part) => named(&part.name, self.licence(part)),
                None => named(tr("Open-Source-Lizenzen"), self.licences()),
            },
        }
    }

    /// The sign-in's own fields, in the middle of the page.
    fn sign_in(&self) -> Vec<Node> {
        let Some(s) = &self.p.sign_in else {
            return Vec::new();
        };
        vec![sign_in::column(self.kit, s, self.env, self.width)]
    }

    /// "Quick Connect": the code another device shows.
    fn approval(&self) -> Vec<Node> {
        let (v, kit) = (&self.p.approval, self.kit);
        let code = &self.p.code;
        let mut rows = vec![
            kit.centred(&v.hint, kit::QUIET, tone::TEXT_SECONDARY, 4),
            sign_in::field(
                kit,
                self.env,
                Field::Code,
                ("", &v.code_label, "000000"),
                code,
                false,
            )
            .padding(kit::insets(touch::SPACE_XL, 0.0, 0.0, 0.0)),
        ];
        let said = match (&v.done, &v.error) {
            (Some(done), _) => Some((done, kit::accent())),
            (None, Some(error)) => Some((error, tone::STATE_ERROR)),
            (None, None) => None,
        };
        if let Some((line, ink)) = said {
            rows.push(
                kit.centred(line, touch::TEXT_LABEL_TILE, ink, 4)
                    .a11y_label(Role::Status, line.as_str())
                    .padding(kit::insets(touch::SPACE_MD, 0.0, 0.0, 0.0)),
            );
        }
        let rests = matches!(
            v.step,
            vm::DeviceApprovalStep::Sending | vm::DeviceApprovalStep::Approved
        );
        let ready = !rests && code.text.trim().chars().count() >= 4;
        rows.push(
            kit.main_button(
                "settings-code",
                None,
                &v.button_label,
                ready.then_some(Do::Settings(SettingsDo::SendCode)),
            )
            .padding(kit::insets(touch::SPACE_XL, 0.0, 0.0, 0.0)),
        );
        let width = touch::SIZE_FORM_WIDTH.min(self.width);
        let form = Node::vstack(Align::Center, Some(0.0), rows)
            .frame(Some(width), None, Alignment::TOP)
            .padding(kit::insets(touch::SPACE_XL, 0.0, 0.0, 0.0));
        vec![kit::wide(form, Alignment::TOP)]
    }

    fn news(&self) -> Vec<Node> {
        let kit = self.kit;
        let lines = [
            ("audio-lines", tr("Deine Musik vom eigenen Server")),
            ("mic-vocal", tr("Songtexte, die mitlaufen")),
            ("arrow-circle-down", tr("Smart Downloads")),
            ("sliders-horizontal", tr("Equalizer und Überblenden")),
        ];
        let mut column = vec![
            kit.text(crate::VERSION, kit::HEADING, tone::TEXT_PRIMARY, 1)
                .a11y_label(Role::Heading, crate::VERSION)
                .padding(kit::insets(0.0, 0.0, touch::SPACE_SM, 0.0)),
        ];
        column.extend(lines.into_iter().map(|(glyph, line)| {
            Node::hstack(
                Align::Center,
                Some(touch::SPACE_LG),
                vec![
                    kit.icon(glyph, GLYPH, kit::accent()).frame(
                        Some(metric::NEWS_GLYPH),
                        None,
                        Alignment::CENTER,
                    ),
                    kit.text(line, style(rule::ROW_TITLE), tone::TEXT_PRIMARY, 2),
                ],
            )
            .flex_frame(FlexFrame {
                min_h: Some(metric::NEWS_ROW),
                align: Some(Alignment::LEADING),
                ..FlexFrame::default()
            })
        }));
        column
    }

    fn licences(&self) -> Vec<Node> {
        let parts = licences::parts();
        if parts.is_empty() {
            let missing = tr(
                "Die Lizenzliste fehlt in dieser Fassung. Du findest sie auf GitHub in THIRD-PARTY-NOTICES.md.",
            );
            return vec![self.kit.text(missing, kit::BODY, tone::TEXT_SECONDARY, 5)];
        }
        let rows = parts.iter().map(|part| {
            let to = Deeper::Licence(part.id.clone());
            self.leads(
                &format!("settings-licence:{}", part.id),
                (&part.name, &part.under),
                "caret-right",
                Do::Settings(SettingsDo::Deeper(to)),
            )
        });
        vec![win::card(rows.collect())]
    }

    /// A row that leads somewhere as a whole.
    fn leads(&self, key: &str, (title, under): (&str, &str), arrow: &str, what: Do) -> Node {
        let kit = self.kit;
        let _ = kit.on(key, what);
        let row = self.fact((title, under), vec![win::arrow(&kit.icons, arrow, false)]);
        let said = A11yNode::new(key, Role::Button, title)
            .with_value(under)
            .merged();
        win::pressed_whole(row, key, said)
    }

    fn fact(&self, (title, under): (&str, &str), end: Vec<Node>) -> Node {
        let words = win::RowWords {
            title,
            under: Some(under),
            ..win::RowWords::default()
        };
        win::row(&self.kit.cx, &words, None, end)
    }

    fn licence(&self, part: &licences::Part) -> Vec<Node> {
        let source = (part.source.as_str(), tr("Quelle"));
        let mut facts = vec![
            self.fact((&part.version, tr("Fassung")), Vec::new()),
            self.fact((&part.licence, tr("Lizenz")), Vec::new()),
            self.fact((&part.author, tr("Urheber")), Vec::new()),
            if part.source.starts_with("http") {
                let what = Do::Link(part.source.clone());
                self.leads("licence-source", source, "arrow-up-right", what)
            } else {
                self.fact(source, Vec::new())
            },
        ];
        if let Some(note) = &part.note {
            facts.push(self.reading(note));
        }
        let mut column = vec![win::card(facts)];
        for text in part.texts() {
            let text = match text {
                Some(paragraphs) => paragraphs.iter().map(|p| self.reading(p)).collect(),
                None => vec![self.reading(tr("Der Text fehlt in dieser Fassung."))],
            };
            column.push(self.group_card(tr("Lizenztext"), win::card_plain(text)));
        }
        column
    }

    fn reading(&self, paragraph: &str) -> Node {
        let (across, down) = rule::ROW_PAD;
        Node::text(
            &self.kit.cx,
            paragraph,
            &swiftly_text::TextStyle::from(style(rule::ROW_VALUE)),
            color(tone::TEXT_SECONDARY),
            None,
            swiftly_text::Align::Start,
        )
        .padding(kit::insets(down, across, down, across))
    }
}
