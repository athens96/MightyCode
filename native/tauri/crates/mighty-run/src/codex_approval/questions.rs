//! MC-347. Only structured questions enter the card. Never interpret an agent's prose as consent.
use super::*;
use crate::acp::elicitation::AcpElicitationForm;
use crate::questionnaire::{MAXIMUM_OPTIONS, MAXIMUM_QUESTIONS, UserQuestionAnswer, agent};

pub(super) const INPUT: &str = "item/tool/requestUserInput";
pub(super) const FORM: &str = "mcpServer/elicitation/request";

pub(super) enum Question {
    Input(Vec<(String, String, bool)>),
    Form(AcpElicitationForm),
    Message,
}

pub(crate) fn items(questions: &Value, message: bool) -> Option<Vec<agent::Item>> {
    let list = questions.as_array().filter(|q| (1..=MAXIMUM_QUESTIONS).contains(&q.len()))?;
    list.iter()
        .map(|q| {
            if !matches!(q.get("isSecret"), None | Some(Value::Bool(false))) {
                return None;
            }
            let question = q.get(if message { "title" } else { "question" })?.as_str()?.to_owned();
            let header = q
                .get("header")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| strings::get("questionnaire.header.agent"));
            let options = match q.get("options") {
                None | Some(Value::Null) => vec![],
                Some(Value::Array(options)) if options.len() <= MAXIMUM_OPTIONS => options
                    .iter()
                    .map(|opt| {
                        if message {
                            Some((opt.as_str()?.to_owned(), String::new()))
                        } else {
                            Some((
                                opt.get("label")?.as_str()?.to_owned(),
                                opt.get("description").and_then(Value::as_str).unwrap_or("").to_owned(),
                            ))
                        }
                    })
                    .collect::<Option<Vec<_>>>()?,
                _ => return None,
            };
            Some(agent::Item { header, question, multi_select: false, options })
        })
        .collect()
}

/// MC-347: MCP's form schema has no secret marker, so a field named or titled like a password, token or key is refused.
fn secret_name(text: &str) -> bool {
    let folded: String = text.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
    ["password", "passwd", "passphrase", "secret", "token", "apikey", "privatekey", "credential", "비밀번호", "암호"]
        .iter()
        .any(|word| folded.contains(word))
}

impl Question {
    pub(super) fn read(method: &str, params: &Value, session: &str) -> Option<(Self, ToolPermissionRequest)> {
        if params.to_string().len() > MAXIMUM_INPUT_BYTES {
            return None;
        }
        let id = wire::new_id();
        let card = |item: &str, items: &[agent::Item]| agent::request(&id, session, item, items);
        if method == FORM {
            if params.get("mode")?.as_str()? != "form" {
                return None;
            }
            let properties = params.get("requestedSchema")?.get("properties")?.as_object()?;
            if properties.iter().any(|(name, p)| {
                p.get("format").and_then(Value::as_str) == Some("password")
                    || p.get("writeOnly") == Some(&Value::Bool(true))
                    || secret_name(name)
                    || ["title", "description"].iter().any(|k| p.get(*k).and_then(Value::as_str).is_some_and(secret_name))
            }) {
                return None;
            }
            let form = AcpElicitationForm::read(params.as_object()?, false)?;
            let display = card(&id, &form.items)?;
            return Some((Self::Form(form), display));
        }
        let message = method == "item/completed";
        let data = if message { params.get("item")? } else { params };
        let item = data.get(if message { "id" } else { "itemId" })?.as_str().filter(|s| wire::identifier(s))?;
        let questions = data.get("questions")?;
        let entries = items(questions, message)?;
        let mut display = card(item, &entries)?;
        if message {
            // Only a free-form follow-up accepts a subset. RPC forms still require all fields.
            if entries.len() > 1 {
                let mut data: Value = serde_json::from_str(&display.input_json).ok()?;
                data["allowPartial"] = json!(true);
                display.input_json = data.to_string();
            }
            return Some((Self::Message, display));
        }
        let mut seen = HashSet::new();
        let mut fields = vec![];
        for (q, entry) in questions.as_array()?.iter().zip(entries) {
            let key = q.get("id")?.as_str()?;
            if key.trim().is_empty() || key.len() > 256 || !seen.insert(key) {
                return None;
            }
            let free = entry.options.is_empty() || q.get("isOther").and_then(Value::as_bool).unwrap_or(true);
            fields.push((key.to_owned(), entry.question, free));
        }
        Some((Self::Input(fields), display))
    }

    pub(super) fn result(&self, display: &ToolPermissionRequest, answers: &IndexMap<String, UserQuestionAnswer>) -> Result<Value> {
        let checked =
            if matches!(self, Self::Message) { agent::message_answers(display, answers)? } else { agent::answers(display, answers)? };
        match self {
            Self::Form(form) => Ok(json!({"action":"accept","content":form.content(&checked)?,"_meta":null})),
            Self::Input(fields) => {
                let mut result = Map::new();
                for (id, question, free) in fields {
                    let (picks, typed) = &checked[question];
                    if !*free && !typed.is_empty() {
                        return Err(RunError::Invalid(strings::get("questionnaire.error.choicesOnly")));
                    }
                    let answer = picks.first().unwrap_or(typed);
                    result.insert(id.clone(), json!({"answers":[answer]}));
                }
                Ok(json!({"answers":result}))
            }
            Self::Message => Ok(Value::String(
                checked
                    .into_iter()
                    .map(|(q, (picks, typed))| format!("{q}\n{}", picks.first().unwrap_or(&typed)))
                    .collect::<Vec<_>>()
                    .join("\n\n"),
            )),
        }
    }
}
