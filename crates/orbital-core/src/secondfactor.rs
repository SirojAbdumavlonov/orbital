//! Keyboard-interactive sign-in: the server asks questions and each gets an answer. The password
//! answers its own question; a one-time code is asked of the user (the sign-in stops, the app
//! asks, and connects again with the answer). Codes are used once and never saved.

/// Words that mark a question as asking for a second factor, whatever else it says
/// ("One-time password (OATH)" is not the account's password).
const CODE_WORDS: [&str; 10] = [
    "code",
    "otp",
    "one-time",
    "one time",
    "verification",
    "token",
    "passcode",
    "duo",
    "factor",
    "pin:",
];

pub(crate) fn asks_for_code(question: &str) -> bool {
    let q = question.to_lowercase();
    CODE_WORDS.iter().any(|w| q.contains(w))
}

/// The server's question as it is shown: one short line, no control characters.
pub(crate) fn clean_question(question: &str) -> String {
    let line: String = question.chars().map(|c| if c.is_control() { ' ' } else { c }).take(200).collect();
    let line = line.trim();
    if line.is_empty() {
        "One-time code:".into()
    } else {
        line.into()
    }
}

/// What one sign-in may still answer with. Each is given at most once.
pub(crate) struct Answers<'a> {
    pub password: Option<&'a str>,
    pub code: Option<&'a str>,
}

impl<'a> Answers<'a> {
    /// The replies to one round of questions, or the question only the user can answer.
    pub(crate) fn reply(&mut self, questions: &[String]) -> Result<Vec<String>, String> {
        questions
            .iter()
            .map(|q| {
                let next = if asks_for_code(q) {
                    self.code.take()
                } else {
                    self.password.take().or_else(|| self.code.take())
                };
                next.map(String::from).ok_or_else(|| clean_question(q))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn the_password_answers_its_question_and_a_code_is_asked() {
        let mut a = Answers {
            password: Some("pw"),
            code: None,
        };
        assert_eq!(a.reply(&q(&["Password: "])), Ok(vec!["pw".into()]));
        assert_eq!(a.reply(&q(&["Verification code: "])), Err("Verification code:".into()));
        let mut a = Answers {
            password: Some("pw"),
            code: Some("123456"),
        };
        assert_eq!(
            a.reply(&q(&["Password:", "Verification code:"])),
            Ok(vec!["pw".into(), "123456".into()])
        );
    }

    #[test]
    fn nothing_is_answered_twice_and_a_code_is_never_given_the_password() {
        let mut a = Answers {
            password: Some("pw"),
            code: Some("1"),
        };
        assert!(a.reply(&q(&["One-time password (OATH) for `ann':"])).is_ok());
        assert_eq!(a.password, Some("pw"));
        assert!(a.reply(&q(&["Duo passcode or option (1-3):"])).is_err());
        let mut a = Answers {
            password: Some("pw"),
            code: None,
        };
        a.reply(&q(&["Password:"])).unwrap();
        assert!(a.reply(&q(&["Password:"])).is_err());
        assert_eq!(a.reply(&[]), Ok(vec![]));
    }

    #[test]
    fn a_question_is_shown_as_one_clean_line() {
        assert_eq!(clean_question("  Enter\x1b[2J code:\n"), "Enter [2J code:");
        assert_eq!(clean_question(""), "One-time code:");
        assert_eq!(clean_question(&"x".repeat(500)).len(), 200);
    }
}
