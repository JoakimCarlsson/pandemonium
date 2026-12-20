//! The answers being given to a form of questions the agent asked, and what pressing its buttons does.

use crate::areas::ChatEvent;
use crate::target::Target;
use pm_harness::{Inquiry, Question, Reply};
use rustle::TextFieldState;

use crate::state::{Outgoing, Page, WorkspaceState};

/// The most answers of a question that have a button to open their mockup larger, which is what fits between the buttons' first name and the next name taken.
const MOCKUPS: usize = 40;

/// A form of questions and how far the reader is in answering it.
#[derive(Clone, Debug, PartialEq)]
pub struct Draft {
    /// What the agent asked.
    pub inquiry: Inquiry,
    /// The question being answered, by position.
    pub step: usize,
    /// The alternatives picked for each question, by position.
    pub picks: Vec<Vec<usize>>,
    /// What was typed as an answer of the reader's own for each question.
    pub others: Vec<TextFieldState>,
    /// Whether the form is folded down to its title.
    pub folded: bool,
}

impl Draft {
    /// A form of `inquiry` with no question answered.
    pub fn new(inquiry: Inquiry) -> Self {
        let count = inquiry.questions.len();
        Self {
            inquiry,
            step: 0,
            picks: vec![Vec::new(); count],
            others: (0..count).map(|_| TextFieldState::default()).collect(),
            folded: false,
        }
    }

    /// The question being answered.
    pub fn question(&self) -> &Question {
        &self.inquiry.questions[self.step]
    }

    /// Whether the question being answered is the last.
    pub fn last(&self) -> bool {
        self.step + 1 >= self.inquiry.questions.len()
    }

    /// Whether the question being answered has an answer.
    pub fn answered(&self) -> bool {
        !self.picks[self.step].is_empty() || !self.others[self.step].text().trim().is_empty()
    }

    /// Picks the alternative at `option` of the question being answered, or takes the pick back when it was picked.
    fn toggle(&mut self, option: usize) {
        let picks = &mut self.picks[self.step];
        if let Some(at) = picks.iter().position(|held| *held == option) {
            picks.remove(at);
        } else if self.inquiry.questions[self.step].multiple {
            picks.push(option);
        } else {
            *picks = vec![option];
        }
    }

    /// What was answered to each question.
    fn replies(&self) -> Vec<Reply> {
        self.inquiry
            .questions
            .iter()
            .enumerate()
            .map(|(index, question)| Reply {
                picks: self.picks[index]
                    .iter()
                    .filter_map(|pick| question.alternatives.get(*pick))
                    .map(|alternative| alternative.label.clone())
                    .collect(),
                other: self.others[index].text().to_owned(),
            })
            .collect()
    }
}

impl WorkspaceState {
    /// The form the open session's agent waits on, if it waits on one.
    pub fn draft(&self) -> Option<&Draft> {
        self.open().and_then(|session| session.inquiry.as_ref())
    }

    /// The form of the open session, to change.
    fn draft_mut(&mut self) -> Option<&mut Draft> {
        match self.page {
            Page::Session(open) => self.sessions.get_mut(open)?.inquiry.as_mut(),
            _ => None,
        }
    }

    /// The field the reader types their own answer in, while a form is open.
    pub fn other_field(&self) -> Option<&TextFieldState> {
        self.draft().map(|draft| &draft.others[draft.step])
    }

    /// What pressing the key that goes back a question presses, while a form is open, not folded and past its first question.
    pub fn inquiry_back_hotkey(&self) -> Option<Target> {
        self.draft()
            .filter(|draft| !draft.folded && draft.step > 0)
            .map(|_| Target::Chat(ChatEvent::Back))
    }

    /// What pressing the key for the number `digit` presses, while a form is open and not folded.
    pub fn inquiry_hotkey(&self, digit: usize) -> Option<Target> {
        let draft = self.draft().filter(|draft| !draft.folded)?;
        let count = draft.question().alternatives.len();
        match digit.checked_sub(1)? {
            index if index < count => Some(Target::Chat(ChatEvent::InquiryPick(index))),
            index if index == count => Some(Target::Chat(ChatEvent::TypeOwn)),
            _ => None,
        }
    }

    /// What pressing the button `id` does to the open form, when it is one of the form's.
    pub fn press_inquiry(&mut self, id: Target) -> bool {
        let options = self
            .draft()
            .map_or(0, |draft| draft.question().alternatives.len());
        if let Target::Chat(ChatEvent::InquiryPick(index)) = id
            && index < options
        {
            if let Some(draft) = self.draft_mut() {
                draft.toggle(index);
            }
            return true;
        }
        if let Target::Chat(ChatEvent::MockupOpen(index)) = id
            && index < options.min(MOCKUPS)
        {
            self.open_mockup(index);
            return true;
        }
        match id {
            Target::Chat(ChatEvent::Next) => self.advance(true),
            Target::Chat(ChatEvent::Back) => {
                if let Some(draft) = self.draft_mut() {
                    draft.step = draft.step.saturating_sub(1);
                }
            }
            Target::Chat(ChatEvent::Skip) => self.advance(false),
            Target::Chat(ChatEvent::Close) => self.hand_over(false),
            Target::Chat(ChatEvent::Fold) => {
                if let Some(draft) = self.draft_mut() {
                    draft.folded = !draft.folded;
                }
            }
            Target::Chat(ChatEvent::TypeOwn) => {}
            _ => return false,
        }
        true
    }

    /// Opens the mockup of the answer at `option` of the question being answered, larger and live, in a tab of the session's browser that is sealed from the network; nothing when the answer has none.
    fn open_mockup(&mut self, option: usize) {
        let pictured = self.draft().and_then(|draft| {
            let alternative = draft.question().alternatives.get(option)?;
            Some((alternative.label.clone(), alternative.mockup.clone()?))
        });
        if let Some((label, html)) = pictured {
            self.open_sealed_document(crate::inquiry::recommended(&label).0, &html);
        }
    }

    /// Moves to the next question, keeping what was answered to this one when `keep`, and hands the answers over after the last.
    fn advance(&mut self, keep: bool) {
        let Some(draft) = self.draft_mut() else {
            return;
        };
        if keep && !draft.answered() {
            return;
        }
        if !keep {
            let step = draft.step;
            draft.picks[step].clear();
            draft.others[step] = TextFieldState::default();
        }
        if !draft.last() {
            draft.step += 1;
            return;
        }
        self.hand_over(true);
    }

    /// Takes the form off the open session and queues its answers, or, when `answers` is false, its abandoning, which aborts what the agent was doing with it.
    fn hand_over(&mut self, answers: bool) {
        let Page::Session(open) = self.page else {
            return;
        };
        let Some(draft) = self
            .sessions
            .get_mut(open)
            .and_then(|session| session.inquiry.take())
        else {
            return;
        };
        self.outbox.push(Outgoing::Answer {
            session: open,
            ticket: draft.inquiry.ticket,
            replies: answers.then(|| draft.replies()),
        });
    }
}

#[cfg(test)]
/// Tests for answering a form whose answers have mockups.
mod tests {
    use pm_harness::{Alternative, Event};

    use super::*;
    use crate::state::Tab;

    /// The sample workspace with its first session open and waiting on one question with three answers, two of them with mockups, picked one at a time or several as `multiple` says.
    fn asked(multiple: bool) -> WorkspaceState {
        let alternative = |label: &str, mockup: Option<&str>| Alternative {
            label: label.to_owned(),
            description: String::new(),
            mockup: mockup.map(str::to_owned),
        };
        let mut state = WorkspaceState::sample();
        state.page = Page::Session(0);
        state.hear_in_place(
            0,
            Event::Inquire(Inquiry {
                ticket: 4,
                questions: vec![Question {
                    header: "Layout".to_owned(),
                    text: "Which layout?".to_owned(),
                    multiple,
                    alternatives: vec![
                        alternative("Sidebar", Some("<p>a</p>")),
                        alternative("Tabs", Some("<p>b</p>")),
                        alternative("Neither", None),
                    ],
                }],
            }),
        );
        state
    }

    /// Pressing a tile picks its answer as pressing a row does: one at a time for a single choice, a second press takes the pick back, and the key for a number presses the same tile.
    #[test]
    fn a_tile_picks_one_answer_of_a_single_choice() {
        let mut state = asked(false);
        assert!(state.press_inquiry(Target::Chat(ChatEvent::InquiryPick(0))));
        assert!(state.press_inquiry(Target::Chat(ChatEvent::InquiryPick(1))));
        assert_eq!(state.draft().unwrap().picks[0], vec![1]);
        assert!(state.press_inquiry(Target::Chat(ChatEvent::InquiryPick(1))));
        assert!(state.draft().unwrap().picks[0].is_empty());
        assert_eq!(
            state.inquiry_hotkey(2),
            Some(Target::Chat(ChatEvent::InquiryPick(1)))
        );
        assert_eq!(
            state.inquiry_hotkey(4),
            Some(Target::Chat(ChatEvent::TypeOwn))
        );
    }

    /// A question that takes several answers keeps every tile pressed, and the answers go to the agent by their labels.
    #[test]
    fn tiles_of_a_multiple_choice_are_picked_together() {
        let mut state = asked(true);
        state.press_inquiry(Target::Chat(ChatEvent::InquiryPick(0)));
        state.press_inquiry(Target::Chat(ChatEvent::InquiryPick(2)));
        assert_eq!(state.draft().unwrap().picks[0], vec![0, 2]);
        state.press_inquiry(Target::Chat(ChatEvent::Next));
        assert!(state.draft().is_none());
        assert!(state.outbox.iter().any(|asked| matches!(
            asked,
            Outgoing::Answer { ticket: 4, replies: Some(replies), .. }
                if replies[0].picks == ["Sidebar", "Neither"]
        )));
    }

    /// The button on a tile opens its mockup in a sealed tab of the browser without picking the answer, and an answer with no mockup has nothing to open.
    #[test]
    fn a_mockup_opens_larger_without_picking_its_answer() {
        let mut state = asked(false);
        assert!(state.press_inquiry(Target::Chat(ChatEvent::MockupOpen(1))));
        assert!(state.draft().unwrap().picks[0].is_empty());
        let browser = state.browser.as_ref().unwrap();
        assert_eq!(&*browser.sealed.as_ref().unwrap().html, "<p>b</p>");
        assert_eq!(state.tab, Tab::Browser);
        let tabs = browser.tabs.len();
        assert!(state.press_inquiry(Target::Chat(ChatEvent::MockupOpen(2))));
        assert_eq!(state.browser.as_ref().unwrap().tabs.len(), tabs);
        assert!(!state.press_inquiry(Target::Chat(ChatEvent::MockupOpen(3))));
    }

    /// The sample workspace with its first session open and waiting on three questions, the middle one taking several answers when `multiple`, each with two answers.
    fn asked_three(multiple: bool) -> WorkspaceState {
        let question = |text: &str, multiple: bool| Question {
            header: text.to_owned(),
            text: text.to_owned(),
            multiple,
            alternatives: ["A", "B"]
                .map(|label| Alternative {
                    label: label.to_owned(),
                    description: String::new(),
                    mockup: None,
                })
                .to_vec(),
        };
        let mut state = WorkspaceState::sample();
        state.page = Page::Session(0);
        state.hear_in_place(
            0,
            Event::Inquire(Inquiry {
                ticket: 9,
                questions: vec![
                    question("One?", false),
                    question("Two?", multiple),
                    question("Three?", false),
                ],
            }),
        );
        state
    }

    /// Presses `event` of the open form, which must be one of the form's.
    fn press(state: &mut WorkspaceState, event: ChatEvent) {
        assert!(state.press_inquiry(Target::Chat(event)));
    }

    /// The picks and the own answer of each reply of the answers queued, as the agent is told them.
    fn sent(state: &WorkspaceState) -> Option<Vec<(Vec<String>, String)>> {
        state.outbox.iter().find_map(|sent| match sent {
            Outgoing::Answer {
                ticket: 9,
                replies: Some(replies),
                ..
            } => Some(
                replies
                    .iter()
                    .map(|reply| (reply.picks.clone(), reply.other.clone()))
                    .collect(),
            ),
            _ => None,
        })
    }

    /// What the reader typed as their own answer is kept with its question: the next question starts empty and the first has it again after going back.
    #[test]
    fn typed_text_belongs_to_its_question() {
        let mut state = asked_three(false);
        state.other_field().unwrap().set_text("mine");
        press(&mut state, ChatEvent::Next);
        assert_eq!(state.other_field().unwrap().text(), "");
        state.other_field().unwrap().set_text("second");
        press(&mut state, ChatEvent::Back);
        assert_eq!(state.other_field().unwrap().text(), "mine");
        press(&mut state, ChatEvent::Next);
        assert_eq!(state.other_field().unwrap().text(), "second");
    }

    /// Going back shows the question with its answers in place and changeable, going forward keeps the later answers, and the replies are what the reader last chose for each question, for a single and a multiple choice alike.
    #[test]
    fn going_back_keeps_answers_and_sends_the_last_choices() {
        for multiple in [false, true] {
            let mut state = asked_three(multiple);
            press(&mut state, ChatEvent::InquiryPick(0));
            press(&mut state, ChatEvent::Next);
            press(&mut state, ChatEvent::InquiryPick(0));
            press(&mut state, ChatEvent::InquiryPick(1));
            state.other_field().unwrap().set_text("extra");
            press(&mut state, ChatEvent::Next);
            press(&mut state, ChatEvent::Back);
            assert_eq!(state.draft().unwrap().step, 1);
            let second = if multiple { vec![0, 1] } else { vec![1] };
            assert_eq!(state.draft().unwrap().picks[1], second);
            assert_eq!(state.other_field().unwrap().text(), "extra");
            press(&mut state, ChatEvent::Back);
            assert_eq!(state.draft().unwrap().picks[0], vec![0]);
            press(&mut state, ChatEvent::InquiryPick(1));
            assert_eq!(state.draft().unwrap().picks[0], vec![1]);
            press(&mut state, ChatEvent::Next);
            press(&mut state, ChatEvent::Next);
            press(&mut state, ChatEvent::InquiryPick(1));
            press(&mut state, ChatEvent::Next);
            assert!(state.draft().is_none());
            let both = |labels: &[&str]| labels.iter().map(|label| (*label).to_owned()).collect();
            let wanted = vec![
                (both(&["B"]), String::new()),
                (
                    if multiple {
                        both(&["A", "B"])
                    } else {
                        both(&["B"])
                    },
                    "extra".to_owned(),
                ),
                (both(&["B"]), String::new()),
            ];
            assert_eq!(sent(&state), Some(wanted));
        }
    }

    /// There is nothing before the first question to go back to, so going back there changes nothing.
    #[test]
    fn the_first_question_has_no_back() {
        let mut state = asked_three(false);
        press(&mut state, ChatEvent::Back);
        assert_eq!(state.draft().unwrap().step, 0);
    }
}
