use serde_json::{Value, value::RawValue};
use std::collections::BTreeMap;

pub(super) fn set(source: &str, keys: &[&str], value: &Value) -> serde_json::Result<String> {
    let members: BTreeMap<String, &RawValue> = serde_json::from_str(source)?;
    let Some((key, rest)) = keys.split_first() else {
        return Ok(source.to_owned());
    };
    let offset = |member: &RawValue| member.get().as_ptr().addr() - source.as_ptr().addr();
    if let Some(member) = members.get(*key) {
        let start = offset(member);
        let end = start + member.get().len();
        let replaced = if rest.is_empty() {
            value.to_string()
        } else {
            set(member.get(), rest, value)?
        };
        return Ok(format!("{}{replaced}{}", &source[..start], &source[end..]));
    }
    let added = rest.iter().rev().fold(value.clone(), |inner, key| {
        Value::Object([((*key).to_owned(), inner)].into_iter().collect())
    });
    let open = source.find('{').map_or(0, |at| at + 1);
    let lead = &source[open..source.len() - source[open..].trim_start().len()];
    let name = Value::from(*key);
    let written = match lead.rfind('\n') {
        Some(at) => serde_json::to_string_pretty(&added)?.replace('\n', &lead[at..]),
        None => added.to_string(),
    };
    let last = members
        .values()
        .map(|member| offset(member) + member.get().len())
        .max();
    Ok(match last {
        Some(at) => format!("{},{lead}{name}: {written}{}", &source[..at], &source[at..]),
        None => format!("{}{name}: {written}{}", &source[..open], &source[open..]),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agent(source: &str) -> String {
        set(source, &["voyager", "agent"], &Value::from("two")).unwrap()
    }

    #[test]
    fn a_present_value_is_the_only_text_that_changes() {
        let source = "{\n\t\"voice\": {\"talkOver\":\"off\"},\n\t\"voyager\": {   \"agent\":\"one\" }\n}\n\n";
        assert_eq!(agent(source), source.replace("\"one\"", "\"two\""));
    }

    #[test]
    fn a_missing_key_joins_its_object_in_the_layout_around_it() {
        assert_eq!(
            agent(
                "{\n    \"voyager\": {\n        \"prompt\": \"a}.md\"\n    },\n    \"reducedMotion\": true\n}\n"
            ),
            "{\n    \"voyager\": {\n        \"prompt\": \"a}.md\",\n        \"agent\": \"two\"\n    },\n    \"reducedMotion\": true\n}\n"
        );
        assert_eq!(
            agent("{\n  \"voice\": {}\n}"),
            "{\n  \"voice\": {},\n  \"voyager\": {\n    \"agent\": \"two\"\n  }\n}"
        );
        assert_eq!(
            agent(r#"{"reducedMotion":true}"#),
            r#"{"reducedMotion":true,"voyager": {"agent":"two"}}"#
        );
        assert_eq!(agent("{}"), r#"{"voyager": {"agent":"two"}}"#);
    }
}
