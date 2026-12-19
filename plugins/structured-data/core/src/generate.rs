//! Generate data declarations only. Never evaluate field names as code.
use crate::{Document, Kind, MAX_INPUT, Node, within_limits};
use std::collections::HashSet;

type Result<T> = std::result::Result<T, &'static str>;

fn shape(a: &Node, b: &Node) -> bool {
    match (&a.kind, &b.kind) {
        (Kind::Object(a), Kind::Object(b)) => {
            a.len() == b.len()
                && a.iter()
                    .zip(b)
                    .all(|((k, v), (l, w))| k == l && shape(v, w))
        }
        (Kind::Array(a), Kind::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(x, y)| shape(x, y))
        }
        (a, b) => std::mem::discriminant(a) == std::mem::discriminant(b),
    }
}

struct Writer {
    java: bool,
    next: usize,
    declarations: String,
}
impl Writer {
    fn field_type(&mut self, n: &Node) -> Result<String> {
        let java = self.java;
        let any = if java { "Object" } else { "any" };
        Ok(match &n.kind {
            Kind::Null => any.into(),
            Kind::Bool(_) => if java { "Boolean" } else { "bool" }.into(),
            Kind::String(_) => if java { "String" } else { "string" }.into(),
            Kind::Number => if java {
                "java.math.BigDecimal"
            } else {
                "json.Number"
            }
            .into(),
            Kind::Array(items) => {
                let ty = if let Some(first) = items.first()
                    && items[1..].iter().all(|v| shape(first, v))
                {
                    self.field_type(first)?
                } else {
                    any.into()
                };
                if java {
                    format!("java.util.List<{ty}>")
                } else {
                    format!("[]{ty}")
                }
            }
            Kind::Object(_) => {
                self.next += 1;
                let name = format!("Record{}", self.next);
                self.object(n, &name)?;
                name
            }
        })
    }
    fn object(&mut self, n: &Node, name: &str) -> Result<()> {
        let Kind::Object(fields) = &n.kind else {
            return Err("object_only");
        };
        let mut code = if !self.java {
            format!("type {name} struct {{\n")
        } else if name == "Root" {
            "public class Root {\n".into()
        } else {
            format!("  public static class {name} {{\n")
        };
        let mut names = HashSet::new();
        for (i, (key, value)) in fields.iter().enumerate() {
            if key.is_empty()
                || key.chars().any(char::is_control)
                || (!self.java
                    && (key == "-"
                        || key.chars().any(|c| {
                            !c.is_alphanumeric() && !"!#$%&()*+-./:;<=>?@[]^_{|}~ ".contains(c)
                        })))
            {
                return Err("bad_field");
            }
            let mut field = String::new();
            let mut capitalize = !self.java;
            if self.java {
                field.push_str("field");
                capitalize = true;
            }
            for c in key.chars() {
                if c.is_ascii_alphanumeric() {
                    if field.is_empty() && c.is_ascii_digit() {
                        field.push('F')
                    }
                    field.push(if capitalize {
                        c.to_ascii_uppercase()
                    } else {
                        c
                    });
                    capitalize = false;
                } else {
                    capitalize = true;
                }
            }
            if field.is_empty() {
                field.push_str("Field")
            }
            if !names.insert(field.clone()) {
                field = format!("{}_{}", field, i + 1);
                names.insert(field.clone());
            }
            let ty = self.field_type(value)?;
            let quoted = serde_json::to_string(key).map_err(|_| "bad_field")?;
            if self.java {
                code.push_str(&format!("    @com.fasterxml.jackson.annotation.JsonProperty({quoted})\n    public {ty} {field};\n"));
            } else {
                code.push_str(&format!("    {field} {ty} `json:{quoted}`\n"));
            }
            if code.len() + self.declarations.len() > MAX_INPUT {
                return Err("limit");
            }
        }
        if self.java && name == "Root" {
            code.push_str(&self.declarations);
            self.declarations = code;
            self.declarations.push_str("}\n");
        } else {
            code.push_str(if self.java { "  }\n" } else { "}\n\n" });
            self.declarations.push_str(&code);
        }
        Ok(())
    }
}

pub fn generate(doc: &Document, java: bool) -> Result<String> {
    let mut writer = Writer {
        java,
        next: 0,
        declarations: String::new(),
    };
    writer.object(&doc.root, "Root")?;
    let mut text = writer.declarations;
    if !java && (text.contains(" json.Number") || text.contains("]json.Number")) {
        text.insert_str(0, "import \"encoding/json\"\n\n");
    }
    if !within_limits(&text) {
        return Err("limit");
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nested_fields() {
        let d=Document::parse(r#"{"user-id":123456789012345678901,"user_id":true,"teams":[{"name":"A"},{"name":"B"}],"x":[1,"2"]}"#).unwrap();
        let go = generate(&d, false).unwrap();
        assert!(
            go.contains("UserId json.Number")
                && go.contains("UserId_2 bool")
                && go.contains("[]Record1")
                && go.contains("[]any")
        );
        let java = generate(&d, true).unwrap();
        assert!(
            java.contains("JsonProperty(\"user-id\")")
                && java.contains("List<Record1>")
                && java.contains("static class Record1")
        );
        assert_eq!(
            generate(&Document::parse(r#"{"unsafe,key":0}"#).unwrap(), false),
            Err("bad_field")
        );
    }
}
