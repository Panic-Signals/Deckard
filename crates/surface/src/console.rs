//! Running a line of Lua against the loaded scripts, for whoever is writing one: the
//! app's script workshop asks what a value is, or calls a function, while a page is up.
//!
//! The line runs in the scripts' own state, with their sandbox (no `io`, no `os`).

use crate::Surface;
use mlua::{MultiValue, Value};

/// How many of a table's entries [`shown`] writes.
const ENTRIES: usize = 24;

/// A value as the console writes it: a table's entries one level deep, the rest as Lua's
/// `tostring` has them.
fn shown(lua: &mlua::Lua, value: &Value, deep: bool) -> String {
    match value {
        Value::Nil => "nil".into(),
        Value::Boolean(b) => b.to_string(),
        Value::Integer(n) => n.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) if deep => s.to_string_lossy(),
        Value::String(s) => format!("{:?}", s.to_string_lossy()),
        Value::Table(t) if deep => {
            let mut parts = Vec::new();
            let mut more = false;
            for pair in t.clone().pairs::<Value, Value>() {
                let Ok((k, v)) = pair else { break };
                if parts.len() == ENTRIES {
                    more = true;
                    break;
                }
                let key = match &k {
                    Value::String(s) => s.to_string_lossy(),
                    other => format!("[{}]", shown(lua, other, false)),
                };
                parts.push(format!("{key} = {}", shown(lua, &v, false)));
            }
            parts.sort();
            if more {
                parts.push("…".into());
            }
            format!("{{ {} }}", parts.join(", "))
        }
        other => lua
            .globals()
            .get::<mlua::Function>("tostring")
            .and_then(|f| f.call::<String>(other.clone()))
            .unwrap_or_else(|_| other.type_name().to_string()),
    }
}

impl Surface {
    /// Run `code` in the loaded scripts' state: an expression gives its value (`1 + 1`,
    /// `deckard.state().page`), a statement runs (`x = 3`) and gives nothing. `Err` is
    /// Lua's message, or that no scripts are loaded.
    pub fn console(&self, code: &str) -> Result<String, String> {
        let run = self.run.as_ref().ok_or("no scripts are loaded")?;
        let lua = &run.lua;
        // (As Lua's own console does: an expression first, then a statement.)
        let values: MultiValue = match lua.load(format!("return {code}")).set_name("=console").call(()) {
            Ok(v) => v,
            Err(mlua::Error::SyntaxError { .. }) => lua.load(code).set_name("=console").call(()).map_err(|e| e.to_string())?,
            Err(e) => return Err(e.to_string()),
        };
        Ok(values.iter().map(|v| shown(lua, v, true)).collect::<Vec<_>>().join("\t"))
    }
}
